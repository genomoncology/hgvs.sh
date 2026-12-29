//! Column-oriented O(N) conversion from Rust SDK types to R data frames and lists.

use crate::{
    client::{CallOutcome, RowOutcome, VectorOutcome},
    errors::{error_envelope, ok_envelope},
};
use hgvs_sh::{
    AlleleKey, AnnotationResult, AsHaplotype, AssemblyInfo, AtPlace, CToGResult, ClinVar,
    ClinVarClassification, ClinVarCombination, ClinVarCondition, ClinVarPartner, ClinVarRecord,
    ClinVarStatement, ClinVarSubmission, GToCResult, Gene, GeneGroup, GeneReason, GeneTranscript,
    GeneVariant, Gnomad, GnomadGroup, ListedByName, NameLocation, NormalizeResult, NotHeld,
    OnlyTogether, OpenWith, ParseResult, Problem, ProteinProjectionResult, ReferenceCheck,
    SameNumber, SearchResult, ServiceInfo, SomaticOnly, SummaryLine, TranscriptName,
    ValidationIssue, ValidationResult, Way, cells, wants_path,
};
use savvy::{
    NullSexp, OwnedIntegerSexp, OwnedListSexp, OwnedLogicalSexp, OwnedRealSexp, OwnedStringSexp,
    Result, Sexp,
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Protected R value kept alive until attached to a protected parent.
pub(crate) enum OwnedValue {
    Null,
    Bool(OwnedLogicalSexp),
    Integer(OwnedIntegerSexp),
    Real(OwnedRealSexp),
    String(OwnedStringSexp),
    List(OwnedListSexp),
}

impl From<OwnedValue> for Sexp {
    fn from(value: OwnedValue) -> Self {
        match value {
            OwnedValue::Null => NullSexp.into(),
            OwnedValue::Integer(v) => v.into(),
            OwnedValue::Bool(v) => v.into(),
            OwnedValue::Real(v) => v.into(),
            OwnedValue::String(v) => v.into(),
            OwnedValue::List(v) => v.into(),
        }
    }
}

// Compare in i128 so that saturation at u64::MAX or i64::MAX cannot pass.
pub(crate) fn exact_double(value: impl Into<i128>) -> Result<f64> {
    let n = value.into();
    let number = n as f64;
    if number as i128 != n {
        return Err(savvy::Error::new(format!(
            "R cannot represent {n} exactly as a double."
        )));
    }
    Ok(number)
}

pub(crate) fn integer(n: impl Into<u64>) -> Result<i32> {
    let n = n.into();
    i32::try_from(n).map_err(|_| savvy::Error::new(format!("{n} exceeds R's integer range.")))
}

pub(crate) fn conversion_error(error: savvy::Error) -> Result<OwnedListSexp> {
    match error {
        savvy::Error::GeneralError(message) => {
            crate::errors::local_error_envelope("limit_exceeded", &message)
        }
        other => Err(other),
    }
}

pub(crate) fn make_data_frame(mut cols: OwnedListSexp, nrows: usize) -> Result<OwnedListSexp> {
    cols.set_class(["data.frame"])?;
    let row_names = if nrows == 0 {
        OwnedIntegerSexp::new(0)?
    } else {
        let mut rn = OwnedIntegerSexp::new(2)?;
        rn.set_na(0)?;
        let count = integer(nrows as u64)?;
        rn.set_elt(1, count.saturating_neg())?;
        rn
    };
    // Keep `row_names` protected in savvy's preserved list until `set_attrib` attaches it.
    cols.set_attrib("row.names", Sexp(row_names.inner()))?;
    drop(row_names);
    Ok(cols)
}

pub(crate) fn set_opt_str(
    col: &mut OwnedStringSexp,
    idx: usize,
    value: Option<&str>,
) -> Result<()> {
    match value {
        Some(text) => col.set_elt(idx, text),
        None => col.set_na(idx),
    }
}

fn set_opt_u32(
    col: &mut OwnedIntegerSexp,
    idx: usize,
    value: Option<std::num::NonZeroU32>,
) -> Result<()> {
    match value {
        Some(num) => col.set_elt(idx, integer(num.get())?),
        None => col.set_na(idx),
    }
}

fn str_vec_to_owned(items: &[String]) -> Result<OwnedStringSexp> {
    let mut out = OwnedStringSexp::new(items.len())?;
    for (i, item) in items.iter().enumerate() {
        out.set_elt(i, item)?;
    }
    Ok(out)
}

fn named_str_map_to_owned(map: &BTreeMap<String, String>) -> Result<OwnedStringSexp> {
    let mut vals = OwnedStringSexp::new(map.len())?;
    let mut keys = Vec::with_capacity(map.len());
    for (i, (k, v)) in map.iter().enumerate() {
        keys.push(k.as_str());
        vals.set_elt(i, v)?;
    }
    vals.set_names(&keys)?;
    Ok(vals)
}

pub(crate) fn json_value_to_owned(value: Value) -> Result<OwnedValue> {
    match value {
        Value::Null => Ok(OwnedValue::Null),
        Value::Bool(b) => Ok(OwnedValue::Bool(OwnedLogicalSexp::try_from_scalar(b)?)),
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                Ok(OwnedValue::Real(OwnedRealSexp::try_from_scalar(
                    exact_double(i)?,
                )?))
            } else if let Some(u) = num.as_u64() {
                Ok(OwnedValue::Real(OwnedRealSexp::try_from_scalar(
                    exact_double(u)?,
                )?))
            } else {
                let f = num.as_f64().unwrap_or(f64::NAN);
                Ok(OwnedValue::Real(OwnedRealSexp::try_from_scalar(f)?))
            }
        }
        Value::String(s) => Ok(OwnedValue::String(OwnedStringSexp::try_from_scalar(&s)?)),
        Value::Array(items) => {
            let mut out = OwnedListSexp::new(items.len(), false)?;
            for (i, item) in items.into_iter().enumerate() {
                out.set_value(i, json_value_to_owned(item)?)?;
            }
            Ok(OwnedValue::List(out))
        }
        Value::Object(map) => {
            let mut out = OwnedListSexp::new(map.len(), true)?;
            for (i, (k, v)) in map.into_iter().enumerate() {
                out.set_name_and_value(i, &k, json_value_to_owned(v)?)?;
            }
            Ok(OwnedValue::List(out))
        }
    }
}

fn json_map_to_owned(map: BTreeMap<String, Value>) -> Result<OwnedListSexp> {
    let mut out = OwnedListSexp::new(map.len(), true)?;
    for (i, (k, v)) in map.into_iter().enumerate() {
        out.set_name_and_value(i, &k, json_value_to_owned(v)?)?;
    }
    Ok(out)
}

include!("convert_gen.rs");

struct ErrorColumns {
    code: OwnedStringSexp,
    message: OwnedStringSexp,
    request_id: OwnedStringSexp,
    details: OwnedListSexp,
    docs_url: OwnedStringSexp,
}

impl ErrorColumns {
    fn new(n: usize) -> Result<Self> {
        Ok(Self {
            code: OwnedStringSexp::new(n)?,
            message: OwnedStringSexp::new(n)?,
            request_id: OwnedStringSexp::new(n)?,
            details: OwnedListSexp::new(n, false)?,
            docs_url: OwnedStringSexp::new(n)?,
        })
    }

    fn set(&mut self, i: usize, error: Option<&Problem>) -> Result<()> {
        set_opt_str(&mut self.code, i, error.map(|e| e.code.as_str()))?;
        set_opt_str(&mut self.message, i, error.map(|e| e.message.as_str()))?;
        set_opt_str(
            &mut self.request_id,
            i,
            error.and_then(|e| e.request_id.as_deref()),
        )?;
        if let Some(details) = error.and_then(|e| e.details.as_ref()) {
            self.details
                .set_value(i, json_value_to_owned(details.clone())?)?;
        }
        set_opt_str(
            &mut self.docs_url,
            i,
            error.and_then(|e| e.docs_url.as_deref()),
        )
    }

    /// Puts the first three columns at `start` and the other two at `rest`.
    fn insert(self, df: &mut OwnedListSexp, start: usize, rest: usize, prefix: &str) -> Result<()> {
        df.set_name_and_value(start, &format!("{prefix}error_code"), self.code)?;
        df.set_name_and_value(start + 1, &format!("{prefix}error_message"), self.message)?;
        df.set_name_and_value(
            start + 2,
            &format!("{prefix}error_request_id"),
            self.request_id,
        )?;
        df.set_name_and_value(rest, &format!("{prefix}error_details"), self.details)?;
        df.set_name_and_value(rest + 1, &format!("{prefix}error_docs_url"), self.docs_url)
    }
}

/// Only what the line names, so that the list goes into the next call as it is.
fn open_with_to_owned(open: &OpenWith) -> Result<OwnedListSexp> {
    let mut parts = Vec::new();
    if let Some(fields) = &open.fields {
        parts.push(("fields", str_vec_to_owned(fields)?));
    }
    for (name, text) in [
        ("transcripts", &open.transcripts),
        ("address", &open.address),
    ] {
        if let Some(text) = text {
            parts.push((name, OwnedStringSexp::try_from_scalar(text)?));
        }
    }
    let mut out = OwnedListSexp::new(parts.len(), true)?;
    for (i, (name, value)) in parts.into_iter().enumerate() {
        out.set_name_and_value(i, name, value)?;
    }
    Ok(out)
}

fn issues_to_df(issues: &[ValidationIssue]) -> Result<OwnedListSexp> {
    let n = issues.len();
    let mut code = OwnedStringSexp::new(n)?;
    let mut message = OwnedStringSexp::new(n)?;
    for (i, issue) in issues.iter().enumerate() {
        match issue {
            ValidationIssue::InvalidInput { message: msg, .. } => {
                code.set_elt(i, "invalid_input")?;
                message.set_elt(i, msg)?;
            }
            ValidationIssue::ReferenceMismatch { message: msg, .. } => {
                code.set_elt(i, "reference_mismatch")?;
                message.set_elt(i, msg)?;
            }
        }
    }
    let mut df = OwnedListSexp::new(2, true)?;
    df.set_name_and_value(0, "code", code)?;
    df.set_name_and_value(1, "message", message)?;
    make_data_frame(df, n)
}

struct LocationColumns {
    region: OwnedStringSexp,
    number: OwnedIntegerSexp,
    total: OwnedIntegerSexp,
}

impl LocationColumns {
    fn new(n: usize) -> Result<Self> {
        Ok(Self {
            region: OwnedStringSexp::new(n)?,
            number: OwnedIntegerSexp::new(n)?,
            total: OwnedIntegerSexp::new(n)?,
        })
    }

    fn set(&mut self, i: usize, location: Option<&NameLocation>) -> Result<()> {
        let region = location.and_then(|loc| loc.region).map(|r| r.to_string());
        set_opt_str(&mut self.region, i, region.as_deref())?;
        set_opt_u32(&mut self.number, i, location.and_then(|loc| loc.number))?;
        set_opt_u32(&mut self.total, i, location.and_then(|loc| loc.total))
    }

    fn insert(self, df: &mut OwnedListSexp, start: usize) -> Result<()> {
        df.set_name_and_value(start, "location_region", self.region)?;
        df.set_name_and_value(start + 1, "location_number", self.number)?;
        df.set_name_and_value(start + 2, "location_total", self.total)
    }
}

fn transcript_names_to_df(rows: &[TranscriptName]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut transcript = OwnedStringSexp::new(n)?;
    let mut catalog = OwnedStringSexp::new(n)?;
    let mut gene = OwnedStringSexp::new(n)?;
    let mut strand = OwnedStringSexp::new(n)?;
    let mut canonical = OwnedLogicalSexp::new(n)?;
    let mut label = OwnedStringSexp::new(n)?;
    let mut chosen_version = OwnedStringSexp::new(n)?;
    let mut hgvs_c = OwnedStringSexp::new(n)?;
    let mut protein_prediction = OwnedStringSexp::new(n)?;
    let mut hgvs_p = OwnedStringSexp::new(n)?;
    let mut protein_errors = ErrorColumns::new(n)?;
    let mut location = LocationColumns::new(n)?;
    let mut mane_ensembl = OwnedStringSexp::new(n)?;
    let mut consequence = OwnedStringSexp::new(n)?;
    let mut so_terms = OwnedListSexp::new(n, false)?;
    let mut errors = ErrorColumns::new(n)?;
    let mut note_code = OwnedStringSexp::new(n)?;
    let mut note_message = OwnedStringSexp::new(n)?;
    let mut gene_today = OwnedStringSexp::new(n)?;
    let mut from_splice_site = OwnedRealSexp::new(n)?;

    for (i, row) in rows.iter().enumerate() {
        transcript.set_elt(i, &row.transcript)?;
        set_opt_str(&mut catalog, i, row.catalog.as_deref())?;
        gene.set_elt(i, &row.gene)?;
        let strand_text = row.strand.map(|s| s.to_string());
        set_opt_str(&mut strand, i, strand_text.as_deref())?;
        canonical.set_elt(i, row.canonical)?;
        set_opt_str(&mut label, i, row.label.as_deref())?;
        set_opt_str(&mut chosen_version, i, row.chosen_version.as_deref())?;
        set_opt_str(&mut hgvs_c, i, row.hgvs_c.as_deref())?;
        let protein = row.protein.as_ref();
        let prediction = protein.map(|p| p.prediction.to_string());
        set_opt_str(&mut protein_prediction, i, prediction.as_deref())?;
        set_opt_str(&mut hgvs_p, i, protein.and_then(|p| p.hgvs_p.as_deref()))?;
        protein_errors.set(i, protein.and_then(|p| p.error.as_ref()))?;
        set_opt_str(&mut mane_ensembl, i, row.mane_ensembl.as_deref())?;
        set_opt_str(&mut consequence, i, row.consequence.as_deref())?;
        if let Some(terms) = &row.so_terms {
            so_terms.set_value(i, str_vec_to_owned(terms)?)?;
        }
        location.set(i, row.location.as_ref())?;
        errors.set(i, row.error.as_ref())?;
        set_opt_str(&mut gene_today, i, row.gene_today.as_deref())?;
        set_opt_number(
            &mut from_splice_site,
            i,
            row.from_splice_site.map(exact_double).transpose()?,
        )?;
        let note = row.note.as_ref();
        set_opt_str(&mut note_code, i, note.map(|note| note.code.as_str()))?;
        set_opt_str(&mut note_message, i, note.map(|note| note.message.as_str()))?;
    }

    let mut df = OwnedListSexp::new(30, true)?;
    df.set_name_and_value(0, "transcript", transcript)?;
    df.set_name_and_value(1, "catalog", catalog)?;
    df.set_name_and_value(2, "gene", gene)?;
    df.set_name_and_value(3, "strand", strand)?;
    df.set_name_and_value(4, "canonical", canonical)?;
    df.set_name_and_value(5, "label", label)?;
    df.set_name_and_value(6, "chosen_version", chosen_version)?;
    df.set_name_and_value(7, "hgvs_c", hgvs_c)?;
    df.set_name_and_value(8, "protein_prediction", protein_prediction)?;
    df.set_name_and_value(9, "hgvs_p", hgvs_p)?;
    protein_errors.insert(&mut df, 10, 24, "protein_")?;
    location.insert(&mut df, 13)?;
    df.set_name_and_value(16, "mane_ensembl", mane_ensembl)?;
    df.set_name_and_value(17, "consequence", consequence)?;
    df.set_name_and_value(18, "so_terms", so_terms)?;
    errors.insert(&mut df, 19, 22, "")?;
    df.set_name_and_value(26, "note_code", note_code)?;
    df.set_name_and_value(27, "note_message", note_message)?;
    df.set_name_and_value(28, "gene_today", gene_today)?;
    df.set_name_and_value(29, "from_splice_site", from_splice_site)?;
    make_data_frame(df, n)
}

/// One table for each record, or no column when the field was not asked for.
fn record_tables<T>(
    records: &[ClinVarRecord],
    list: impl Fn(&ClinVarRecord) -> Option<&Vec<T>>,
    to_df: impl Fn(&[T]) -> Result<OwnedListSexp>,
) -> Result<Option<OwnedListSexp>> {
    if records.iter().all(|rec| list(rec).is_none()) {
        return Ok(None);
    }
    let mut tables = OwnedListSexp::new(records.len(), false)?;
    for (i, rec) in records.iter().enumerate() {
        if let Some(entries) = list(rec) {
            tables.set_value(i, to_df(entries)?)?;
        }
    }
    Ok(Some(tables))
}

fn clinvar_records_to_df(records: &[ClinVarRecord]) -> Result<OwnedListSexp> {
    let n = records.len();
    let mut variant_id = OwnedRealSexp::new(n)?;
    let mut classifications = OwnedListSexp::new(n, false)?;
    for (i, rec) in records.iter().enumerate() {
        variant_id.set_elt(i, exact_double(rec.variant_id.get())?)?;
        if let Some(entries) = &rec.classifications {
            classifications.set_value(i, classifications_to_df(entries)?)?;
        }
    }
    let named = [
        (
            "conditions",
            record_tables(records, |rec| rec.conditions.as_ref(), conditions_to_df)?,
        ),
        (
            "submissions",
            record_tables(records, |rec| rec.submissions.as_ref(), submissions_to_df)?,
        ),
    ];
    let mut columns = vec![("classifications", classifications)];
    if records.iter().any(|record| record.somatic_only.is_some()) {
        let mut notes = OwnedListSexp::new(n, false)?;
        for (i, record) in records.iter().enumerate() {
            if let Some(note) = &record.somatic_only {
                notes.set_value(i, somatic_only_to_owned(note)?)?;
            }
        }
        columns.push(("somatic_only", notes));
    }
    columns.extend(
        named
            .into_iter()
            .filter_map(|(name, tables)| tables.map(|tables| (name, tables))),
    );
    let mut df = OwnedListSexp::new(1 + columns.len(), true)?;
    df.set_name_and_value(0, "variant_id", variant_id)?;
    for (i, (name, column)) in columns.into_iter().enumerate() {
        df.set_name_and_value(i + 1, name, column)?;
    }
    make_data_frame(df, n)
}

fn build_names_cols(
    rows: &[RowOutcome<AnnotationResult>],
) -> Result<(OwnedStringSexp, OwnedListSexp, OwnedRealSexp, OwnedListSexp)> {
    let n = rows.len();
    let mut canonical_set = OwnedStringSexp::new(n)?;
    let mut names = OwnedListSexp::new(n, false)?;
    let mut names_available = OwnedRealSexp::new(n)?;
    let mut genes_without_canonical = OwnedListSexp::new(n, false)?;
    for (i, row) in rows.iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                set_opt_str(&mut canonical_set, i, res.canonical_set.as_deref())?;
                if let Some(list) = &res.names {
                    let mut table = transcript_names_to_df(list)?;
                    // A note on one transcript belongs to its row alone when the result is flattened.
                    if list.iter().any(|name| name.note.is_some()) {
                        let of_row = |name: &_| own_notes(res, res.notes_of_row(Some(name)));
                        table.set_attrib("notes", Sexp(note_col(list, of_row)?.inner()))?;
                    }
                    names.set_value(i, table)?;
                }
                match res.names_available {
                    Some(avail) => names_available.set_elt(i, exact_double(avail)?)?,
                    None => names_available.set_na(i)?,
                }
                if let Some(genes) = &res.genes_without_canonical {
                    genes_without_canonical.set_value(i, str_vec_to_owned(genes)?)?;
                }
            }
            RowOutcome::Refused { .. } => {
                canonical_set.set_na(i)?;
                names_available.set_na(i)?;
            }
        }
    }
    Ok((
        canonical_set,
        names,
        names_available,
        genes_without_canonical,
    ))
}

fn one_text(value: Option<&str>) -> Result<OwnedStringSexp> {
    let mut text = OwnedStringSexp::new(1)?;
    set_opt_str(&mut text, 0, value)?;
    Ok(text)
}

/// A row for each record that ClinVar lists under a name of the change.
/// Put the records on the table of the change's own ones, if there are any.
fn set_listed_by_name(table: &mut OwnedListSexp, listed: &[ListedByName]) -> Result<()> {
    if listed.is_empty() {
        return Ok(());
    }
    let listed = listed_by_name_to_df(listed)?;
    table.set_attrib("listed_by_name", Sexp(listed.inner()))
}

fn build_clinvar_cols(
    rows: &[RowOutcome<AnnotationResult>],
) -> Result<(OwnedStringSexp, OwnedListSexp)> {
    let n = rows.len();
    let mut status = OwnedStringSexp::new(n)?;
    let mut clinvar = OwnedListSexp::new(n, false)?;
    for (i, row) in rows.iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                let Some(found) = &res.clinvar else {
                    status.set_na(i)?;
                    continue;
                };
                // Without a record of the change itself, the table has no row.
                let records = match found {
                    ClinVar::Records { records, .. } => {
                        status.set_na(i)?;
                        records.as_slice()
                    }
                    ClinVar::Empty { .. } => {
                        let said = found.elsewhere();
                        status.set_elt(i, said.as_deref().unwrap_or("no_match"))?;
                        &[]
                    }
                };
                let (only_together, as_haplotype, listed_by_name, _) = found.beside();
                let mut table = clinvar_records_to_df(records)?;
                if let Some(found) = only_together {
                    let found = only_together_to_owned(found)?;
                    table.set_attrib("only_together", Sexp(found.inner()))?;
                }
                if let Some(found) = as_haplotype {
                    let found = as_haplotype_to_owned(found)?;
                    table.set_attrib("as_haplotype", Sexp(found.inner()))?;
                }
                if let Some(place) = found.at_place() {
                    let place = at_place_to_owned(place)?;
                    table.set_attrib("at_place", Sexp(place.inner()))?;
                }
                set_listed_by_name(&mut table, listed_by_name)?;
                clinvar.set_value(i, table)?;
            }
            RowOutcome::Refused { .. } => status.set_na(i)?,
        }
    }
    Ok((status, clinvar))
}

fn set_opt_number(column: &mut OwnedRealSexp, i: usize, number: Option<f64>) -> Result<()> {
    match number {
        Some(number) => column.set_elt(i, number),
        None => column.set_na(i),
    }
}

/// The columns for gnomAD's answer. A row without one, or without a part of it, has NA or NULL.
fn build_gnomad_cols(
    rows: &[RowOutcome<AnnotationResult>],
) -> Result<Vec<(&'static str, OwnedValue)>> {
    let n = rows.len();
    let answers: Vec<Option<&Gnomad>> = rows
        .iter()
        .map(|row| match row {
            RowOutcome::Ok(res) => res.gnomad.as_deref(),
            RowOutcome::Refused { .. } => None,
        })
        .collect();
    let mut status = OwnedStringSexp::new(n)?;
    let mut reason = OwnedStringSexp::new(n)?;
    let mut highest = OwnedListSexp::new(n, false)?;
    let mut groups = OwnedListSexp::new(n, false)?;
    let mut warnings = OwnedListSexp::new(n, false)?;
    for (i, gnomad) in answers.iter().enumerate() {
        let word = gnomad.map(|gnomad| gnomad.status.to_string());
        set_opt_str(&mut status, i, word.as_deref())?;
        set_opt_str(&mut reason, i, gnomad.and_then(|g| g.reason.as_deref()))?;
        let Some(gnomad) = gnomad else { continue };
        if let Some(group) = &gnomad.highest {
            highest.set_value(i, gnomad_groups_to_df(group.as_slice())?)?;
        }
        if let Some(entries) = &gnomad.groups {
            groups.set_value(i, gnomad_groups_to_df(entries)?)?;
        }
        if let Some(texts) = &gnomad.warnings {
            warnings.set_value(i, str_vec_to_owned(texts)?)?;
        }
    }
    type Number = fn(&Gnomad) -> Option<Result<f64>>;
    let numbers: [(&'static str, Number); 5] = [
        ("gnomad_allele_count", |g| g.allele_count.map(exact_double)),
        ("gnomad_allele_number", |g| {
            g.allele_number.map(exact_double)
        }),
        ("gnomad_frequency", |g| g.frequency.map(Ok)),
        ("gnomad_homozygotes", |g| g.homozygotes.map(exact_double)),
        ("gnomad_hemizygotes", |g| g.hemizygotes.map(exact_double)),
    ];
    let mut cols = vec![
        ("gnomad_status", OwnedValue::String(status)),
        ("gnomad_reason", OwnedValue::String(reason)),
    ];
    for (name, number) in numbers {
        let mut column = OwnedRealSexp::new(n)?;
        for (i, gnomad) in answers.iter().enumerate() {
            set_opt_number(&mut column, i, gnomad.and_then(number).transpose()?)?;
        }
        cols.push((name, OwnedValue::Real(column)));
    }
    cols.push(("gnomad_highest", OwnedValue::List(highest)));
    cols.push(("gnomad_groups", OwnedValue::List(groups)));
    cols.push(("gnomad_warnings", OwnedValue::List(warnings)));
    Ok(cols)
}

/// One of the texts about another place.
type PlaceText = fn(&SameNumber) -> Option<&str>;

/// Another place that each variant can mean, if it's a position without its genome build.
fn same_number_cols(
    places: &[Option<&SameNumber>],
) -> Result<Vec<(&'static str, OwnedStringSexp)>> {
    let texts: [(_, PlaceText); 5] = [
        ("same_number_assembly", |there| Some(&there.assembly)),
        ("same_number_hgvs_g", |there| Some(&there.hgvs_g)),
        ("same_number_gene", |there| there.gene.as_deref()),
        ("same_number_hgvs_c", |there| there.hgvs_c.as_deref()),
        ("same_number_message", |there| Some(&there.message)),
    ];
    let mut cols = Vec::with_capacity(texts.len());
    for (name, text) in texts {
        let mut column = OwnedStringSexp::new(places.len())?;
        for (i, there) in places.iter().enumerate() {
            set_opt_str(&mut column, i, there.and_then(text))?;
        }
        cols.push((name, column));
    }
    Ok(cols)
}

/// A `note` for each row, `NA` where there is nothing to say.
fn note_col<T>(rows: &[T], notes: impl Fn(&T) -> Vec<String>) -> Result<OwnedStringSexp> {
    let mut column = OwnedStringSexp::new(rows.len())?;
    for (i, row) in rows.iter().enumerate() {
        let said = notes(row).join(" ");
        set_opt_str(&mut column, i, Some(&*said).filter(|said| !said.is_empty()))?;
    }
    Ok(column)
}

/// Leave out the sentence about the same number on the other build, which has a column of its own.
fn own_notes(res: &AnnotationResult, mut said: Vec<String>) -> Vec<String> {
    let number = res.same_number_on_other_build.as_ref();
    said.retain(|one| number.is_none_or(|there| *one != there.message));
    said
}

/// The sentences about each variant, as in `note` of a search.
fn notes_of_variant(row: &RowOutcome<AnnotationResult>) -> Vec<String> {
    let RowOutcome::Ok(res) = row else {
        return Vec::new();
    };
    let said = res.notes_on(Way::Table).into_iter();
    own_notes(res, said.map(|one| one.text).collect())
}

/// Put `note` behind the columns of a command with one name for each input.
fn with_note<T>(
    notes: fn(&T) -> Vec<String>,
    to_df: fn(Vec<RowOutcome<T>>) -> Result<OwnedListSexp>,
) -> impl Fn(Vec<RowOutcome<T>>) -> Result<OwnedListSexp> {
    move |rows| {
        let note = note_col(&rows, |row| match row {
            RowOutcome::Ok(res) => notes(res),
            RowOutcome::Refused { .. } => Vec::new(),
        })?;
        let count = rows.len();
        // The table keeps its columns safe from R's collector until they stand in the new one.
        let table = to_df(rows)?;
        let columns = table.as_read_only();
        let mut df = OwnedListSexp::new(table.len() + 1, true)?;
        for (i, (name, column)) in columns.iter().enumerate() {
            df.set_name_and_value(i, name, column)?;
        }
        df.set_name_and_value(table.len(), "note", note)?;
        make_data_frame(df, count)
    }
}

/// Keep one slot per input. Missing lists and refused rows leave NULL in the column.
fn line_tables<T>(
    rows: &[RowOutcome<AnnotationResult>],
    list: impl Fn(&AnnotationResult) -> Option<&Vec<T>>,
    to_df: impl Fn(&[T]) -> Result<OwnedListSexp>,
) -> Result<OwnedValue> {
    let mut tables = OwnedListSexp::new(rows.len(), false)?;
    for (i, row) in rows.iter().enumerate() {
        let lines = match row {
            RowOutcome::Ok(res) => list(res),
            RowOutcome::Refused { .. } => None,
        };
        if let Some(lines) = lines {
            tables.set_value(i, to_df(lines)?)?;
        }
    }
    Ok(OwnedValue::List(tables))
}

/// Always reserve the three list columns, including for empty and all-refused batches.
fn summary_columns(
    rows: &[RowOutcome<AnnotationResult>],
) -> Result<[(&'static str, OwnedValue); 3]> {
    Ok([
        (
            "summary",
            line_tables(rows, |res| res.summary.as_ref(), summary_lines_to_df)?,
        ),
        (
            "nothing_found",
            line_tables(rows, |res| res.nothing_found.as_ref(), summary_lines_to_df)?,
        ),
        (
            "not_held",
            line_tables(rows, |res| res.not_held.as_ref(), not_held_to_df)?,
        ),
    ])
}

fn annotate_rows_to_df(
    fields: Option<&[String]>,
    is_annotation: bool,
    rows: &[RowOutcome<AnnotationResult>],
) -> Result<OwnedListSexp> {
    let n = rows.len();
    let want_names = fields.is_none_or(|f| wants_path(f, "names"));
    let want_clinvar = fields.is_none_or(|f| wants_path(f, "clinvar"));

    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut address = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
                set_opt_str(&mut address, i, res.address.as_deref())?;
                releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused {
                input: raw,
                error: err,
                ..
            } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                hgvs_g.set_na(i)?;
                address.set_na(i)?;
                errors.set(i, Some(err))?;
            }
        }
    }

    let mut cols: Vec<(&str, OwnedValue)> = vec![
        ("input", OwnedValue::String(input)),
        ("assembly", OwnedValue::String(assembly)),
        ("hgvs_g", OwnedValue::String(hgvs_g)),
    ];
    if want_names {
        let (canonical_set, names, names_available, genes_without_canonical) =
            build_names_cols(rows)?;
        cols.push(("canonical_set", OwnedValue::String(canonical_set)));
        cols.push(("names", OwnedValue::List(names)));
        cols.push(("names_available", OwnedValue::Real(names_available)));
        cols.push((
            "genes_without_canonical",
            OwnedValue::List(genes_without_canonical),
        ));
    }
    if want_clinvar {
        let (status, clinvar) = build_clinvar_cols(rows)?;
        cols.push(("clinvar_status", OwnedValue::String(status)));
        cols.push(("clinvar", OwnedValue::List(clinvar)));
    }
    if fields.is_some_and(|f| wants_path(f, "gnomad")) {
        cols.extend(build_gnomad_cols(rows)?);
    }
    cols.push(("releases", OwnedValue::List(releases)));
    let mut last = Vec::new();
    if is_annotation {
        let places = rows.iter().map(|row| match row {
            RowOutcome::Ok(res) => res.same_number_on_other_build.as_deref(),
            RowOutcome::Refused { .. } => None,
        });
        for (name, column) in same_number_cols(&places.collect::<Vec<_>>())? {
            last.push((name, OwnedValue::String(column)));
        }
        last.push((
            "note",
            OwnedValue::String(note_col(rows, notes_of_variant)?),
        ));
    }
    last.push(("address", OwnedValue::String(address)));
    if is_annotation {
        last.extend(summary_columns(rows)?);
    }
    let start = cols.len();
    let mut df = OwnedListSexp::new(start + 5 + last.len(), true)?;
    for (idx, (name, val)) in cols.into_iter().enumerate() {
        df.set_name_and_value(idx, name, val)?;
    }
    errors.insert(&mut df, start, start + 3, "")?;
    // At the end, so that every column from before keeps its place.
    for (at, (name, column)) in last.into_iter().enumerate() {
        df.set_name_and_value(start + 5 + at, name, column)?;
    }
    make_data_frame(df, n)
}

/// The name of a column in R, where the table of the command says `clinvar.records.variant_id`.
fn search_column_name(header: &str) -> String {
    let short = header
        .replace("classifications.review_status", "review_status")
        .replace("classifications.statements", "statements")
        .replace("protein.hgvs_p", "hgvs_p")
        .replace(".records.", ".");
    short.replace('.', "_")
}

/// Add one column of a table from text. An empty cell is `NA`.
fn add_text_column(
    df: &mut OwnedListSexp,
    place: usize,
    header: &str,
    cells: &[&str],
) -> Result<()> {
    let name = search_column_name(header);
    let n = cells.len();
    match header {
        "canonical"
        | "fits_canonical"
        | "read_as.chose_default_transcript"
        | "read_as.protein_agrees"
        | "read_as.rsid_agrees" => {
            let mut column = OwnedLogicalSexp::new(n)?;
            for (i, cell) in cells.iter().enumerate() {
                match cell.parse() {
                    Ok(flag) => column.set_elt(i, flag)?,
                    Err(_) => column.set_na(i)?,
                }
            }
            df.set_name_and_value(place, &name, column)
        }
        "bases_changed"
        | "bases_in_reference"
        | "read_as.other_places.count"
        | "position"
        | "location.number"
        | "location.total"
        | "clinvar.submissions"
        | "variants" => {
            let mut column = OwnedIntegerSexp::new(n)?;
            for (i, cell) in cells.iter().enumerate() {
                match cell.parse() {
                    Ok(count) => column.set_elt(i, count)?,
                    Err(_) => column.set_na(i)?,
                }
            }
            df.set_name_and_value(place, &name, column)
        }
        _ => {
            let mut column = OwnedStringSexp::new(n)?;
            for (i, cell) in cells.iter().enumerate() {
                set_opt_str(&mut column, i, Some(*cell).filter(|cell| !cell.is_empty()))?;
            }
            df.set_name_and_value(place, &name, column)
        }
    }
}

fn search_paths(
    found: &SearchResult,
    end: usize,
    addresses: &mut Vec<String>,
    on_y: &mut Vec<String>,
) {
    for meaning in found.meanings() {
        if meaning.changes.is_empty() && found.readings.is_some() {
            addresses.push(String::new());
            on_y.push(String::new());
        }
        for change in meaning.changes {
            addresses.push(change.address.clone().unwrap_or_default());
            on_y.push(change.address_on_y.clone().unwrap_or_default());
        }
    }
    for variant in found.variants.as_deref().unwrap_or_default() {
        addresses.push(variant.address.clone().unwrap_or_default());
        on_y.push(variant.address_on_y.clone().unwrap_or_default());
    }
    addresses.resize(end, found.address.clone().unwrap_or_default());
    on_y.resize(end, String::new());
}

/// A row for each candidate, so that several DNA changes for one name can't be overlooked.
fn search_rows_to_df(rows: Vec<RowOutcome<SearchResult>>) -> Result<OwnedListSexp> {
    let header = SearchResult::table_header();
    let mut lines = Vec::new();
    let mut typed = Vec::new();
    let mut answers = Vec::new();
    let mut addresses = Vec::new();
    let mut on_y = Vec::new();
    for (place, row) in (1..).zip(rows) {
        let known = lines.len();
        let mut agrees_on = None;
        let mut same_number = None;
        let input = match row {
            RowOutcome::Ok(mut found) => {
                same_number = found.same_number_on_other_build.take();
                let read = found.read_as.as_ref();
                agrees_on = read.and_then(|read| read.protein_agrees_on.clone());
                lines.extend(found.table_lines(true).into_iter().map(|line| (line, None)));
                search_paths(&found, lines.len(), &mut addresses, &mut on_y);
                if let Some(answer) = found.answer {
                    answers.push((known..lines.len(), answer));
                }
                Some(found.input)
            }
            RowOutcome::Refused { input, error, .. } => {
                addresses.push(String::new());
                on_y.push(String::new());
                lines.push((vec![String::new(); header.len()], Some(error)));
                input
            }
        };
        let count = typed.len() + lines.len() - known;
        typed.resize(count, (place, input, agrees_on, same_number));
    }
    let n = lines.len();
    let mut errors = ErrorColumns::new(n)?;
    let mut row = OwnedIntegerSexp::new(n)?;
    let mut input = OwnedStringSexp::new(n)?;
    let mut agrees_on = OwnedStringSexp::new(n)?;
    for (i, ((_, error), (place, name, on, _))) in lines.iter().zip(&typed).enumerate() {
        errors.set(i, error.as_ref())?;
        row.set_elt(i, *place)?;
        set_opt_str(&mut input, i, name.as_deref())?;
        set_opt_str(&mut agrees_on, i, on.as_deref())?;
    }
    // The table's own columns for the status and the error are the same in every result here.
    let shown: Vec<_> = header
        .iter()
        .enumerate()
        .filter(|(_, name)| !matches!(**name, "input" | "status" | "error_code" | "error_message"))
        .collect();
    let mut df = OwnedListSexp::new(shown.len() + 16, true)?;
    df.set_name_and_value(0, "row", row)?;
    df.set_name_and_value(1, "input", input)?;
    for (place, (at, name)) in shown.iter().enumerate() {
        let cells: Vec<_> = lines
            .iter()
            .zip(&typed)
            .map(|((line, _), (.., on, _))| match line.get(*at) {
                // The table says both in one cell. A column of its own names the transcript here.
                Some(_) if on.is_some() && **name == "read_as.protein_agrees" => "true",
                cell => cell.map_or("", String::as_str),
            })
            .collect();
        add_text_column(&mut df, place + 2, name, &cells)?;
    }
    let after = shown.len() + 2;
    df.set_name_and_value(after, "read_as_protein_agrees_on", agrees_on)?;
    let places: Vec<_> = typed.iter().map(|(.., there)| there.as_deref()).collect();
    for (at, (name, column)) in same_number_cols(&places)?.into_iter().enumerate() {
        df.set_name_and_value(after + 6 + at, name, column)?;
    }
    errors.insert(&mut df, after + 1, after + 4, "")?;
    for (at, (name, paths)) in [("address", addresses), ("address_on_y", on_y)]
        .iter()
        .enumerate()
    {
        let cells: Vec<_> = paths.iter().map(String::as_str).collect();
        add_text_column(&mut df, after + 11 + at, name, &cells)?;
    }
    let mut column = OwnedListSexp::new(n, false)?;
    for (rows, answer) in answers {
        for i in rows {
            let mut one = OwnedListSexp::new(2, true)?;
            one.set_name_and_value(0, "address", one_text(Some(&answer.address))?)?;
            one.set_name_and_value(1, "because", one_text(Some(&answer.because))?)?;
            column.set_value(i, one)?;
        }
    }
    df.set_name_and_value(after + 13, "answer", column)?;
    make_data_frame(df, n)
}

/// A table from lines of text, without the columns in `leave_out`.
fn lines_to_df(
    header: &[&str],
    lines: &[Vec<String>],
    leave_out: &[&str],
) -> Result<OwnedListSexp> {
    let shown = header.iter().enumerate();
    let shown: Vec<_> = shown
        .filter(|(_, name)| !leave_out.contains(name))
        .collect();
    let mut df = OwnedListSexp::new(shown.len(), true)?;
    for (place, (at, name)) in shown.iter().enumerate() {
        let cells = lines.iter();
        let cells: Vec<_> = cells
            .map(|line| line.get(*at).map_or("", String::as_str))
            .collect();
        add_text_column(&mut df, place, name, &cells)?;
    }
    make_data_frame(df, lines.len())
}

fn gene_lines(rows: &[GeneVariant], leave_out: &[&str]) -> Result<OwnedListSexp> {
    let mut header = GeneVariant::table_header().to_vec();
    header.push("address");
    let lines: Vec<_> = rows
        .iter()
        .map(|row| {
            let mut line = row.table_line(true);
            line.push(row.address.clone());
            line
        })
        .collect();
    lines_to_df(&header, &lines, leave_out)
}

fn gene_variants_to_df(rows: &[GeneVariant]) -> Result<OwnedListSexp> {
    gene_lines(rows, &[])
}

/// The variants to read first. What is the same for all of them stands with the gene.
fn gene_top_to_df(rows: &[GeneVariant]) -> Result<OwnedListSexp> {
    gene_lines(
        rows,
        &["input", "gene", "assembly", "canonical_set", "releases"],
    )
}

fn gene_group_to_owned(group: &GeneGroup) -> Result<OwnedListSexp> {
    let counts: Vec<_> = group
        .counts
        .iter()
        .map(|one| {
            let summary = one.summary();
            vec![
                one.kind.clone(),
                one.text.clone(),
                one.variants.to_string(),
                summary,
            ]
        })
        .collect();
    let header = ["kind", "text", "variants", "summary"];
    let mut out = OwnedListSexp::new(2, true)?;
    out.set_name_and_value(0, "counts", lines_to_df(&header, &counts, &[])?)?;
    out.set_name_and_value(1, "top", gene_top_to_df(&group.top)?)?;
    Ok(out)
}

fn gene_reasons_to_df(reasons: &[GeneReason]) -> Result<OwnedListSexp> {
    let lines = reasons.iter();
    let lines: Vec<_> = lines
        .map(|one| vec![one.reason.clone(), one.variants.to_string()])
        .collect();
    lines_to_df(&["reason", "variants"], &lines, &[])
}

fn gene_transcripts_to_df(rows: &[GeneTranscript]) -> Result<OwnedListSexp> {
    let text = |text: &Option<String>| text.clone().unwrap_or_default();
    let line = |one: &GeneTranscript| {
        vec![
            one.transcript.clone(),
            one.canonical.to_string(),
            one.catalog.clone(),
            one.strand.clone(),
            text(&one.label),
            text(&one.mane_ensembl),
            text(&one.protein),
        ]
    };
    let header = [
        "transcript",
        "canonical",
        "catalog",
        "strand",
        "label",
        "mane_ensembl",
        "protein",
    ];
    lines_to_df(&header, &rows.iter().map(line).collect::<Vec<_>>(), &[])
}

fn number(value: u32) -> Result<OwnedIntegerSexp> {
    OwnedIntegerSexp::try_from_scalar(integer(value)?)
}

fn opt_text(value: Option<&str>) -> Result<OwnedStringSexp> {
    let mut out = OwnedStringSexp::new(1)?;
    set_opt_str(&mut out, 0, value)?;
    Ok(out)
}

fn gene_to_owned(gene: &Gene) -> Result<OwnedListSexp> {
    let mut from = OwnedIntegerSexp::new(2)?;
    from.set_elt(0, integer(gene.gene_from.clinvar)?)?;
    from.set_elt(1, integer(gene.gene_from.transcripts)?)?;
    from.set_names(["clinvar", "transcripts"])?;
    let mut others = OwnedListSexp::new(3, true)?;
    let neighbors = gene.in_other_genes.as_ref();
    let genes = neighbors.map_or(&[][..], |others| others.genes.as_slice());
    let (count, pathogenic) = neighbors.map_or((0, 0), |n| (n.variants, n.pathogenic));
    others.set_name_and_value(0, "variants", number(count)?)?;
    others.set_name_and_value(1, "pathogenic", number(pathogenic)?)?;
    others.set_name_and_value(2, "genes", str_vec_to_owned(genes)?)?;
    let clinvar_names = gene.clinvar_names.as_deref().unwrap_or_default();
    let more = Some(cells::unknown_text(gene.unknown())).filter(|text| !text.is_empty());

    let mut out = OwnedListSexp::new(18, true)?;
    out.set_name_and_value(0, "input", opt_text(Some(&gene.input))?)?;
    out.set_name_and_value(1, "gene", opt_text(Some(&gene.gene))?)?;
    out.set_name_and_value(2, "clinvar_names", str_vec_to_owned(clinvar_names)?)?;
    out.set_name_and_value(3, "assembly", opt_text(Some(&gene.assembly))?)?;
    out.set_name_and_value(4, "canonical_set", opt_text(gene.canonical_set.as_deref())?)?;
    out.set_name_and_value(5, "releases", named_str_map_to_owned(&gene.releases)?)?;
    out.set_name_and_value(6, "variants", number(gene.variants)?)?;
    out.set_name_and_value(7, "gene_from", from)?;
    out.set_name_and_value(8, "in_other_genes", others)?;
    out.set_name_and_value(9, "pages", number(gene.pages)?)?;
    out.set_name_and_value(10, "inherited", gene_group_to_owned(&gene.inherited)?)?;
    out.set_name_and_value(11, "tumor", gene_group_to_owned(&gene.tumor)?)?;
    out.set_name_and_value(
        12,
        "without_classification",
        number(gene.without_classification)?,
    )?;
    out.set_name_and_value(13, "not_listed", gene_reasons_to_df(&gene.not_listed)?)?;
    out.set_name_and_value(14, "without_gene", gene_reasons_to_df(&gene.without_gene)?)?;
    out.set_name_and_value(15, "all", opt_text(gene.all.as_deref())?)?;
    out.set_name_and_value(
        16,
        "transcripts",
        gene_transcripts_to_df(&gene.transcripts)?,
    )?;
    out.set_name_and_value(17, "more", opt_text(more.as_deref())?)?;
    Ok(out)
}

/// A text for each row, without changing the columns of an existing table.
fn set_more(out: &mut OwnedListSexp, all: &[String]) -> Result<()> {
    if all.iter().all(String::is_empty) {
        return Ok(());
    }
    let mut more = OwnedStringSexp::new(all.len())?;
    for (i, one) in all.iter().enumerate() {
        set_opt_str(
            &mut more,
            i,
            Some(one.as_str()).filter(|text| !text.is_empty()),
        )?;
    }
    // Keep `more` protected until it is attached, as in `make_data_frame`.
    out.set_attrib("more", Sexp(more.inner()))?;
    drop(more);
    Ok(())
}

fn finish_vector<T>(
    outcome: VectorOutcome<T>,
    unknown: fn(&T) -> Map<String, Value>,
    to_df: impl FnOnce(Vec<RowOutcome<T>>) -> Result<OwnedListSexp>,
) -> Result<OwnedListSexp> {
    let to_df = |rows: Vec<RowOutcome<T>>| {
        let more = rows.iter().map(|row| match row {
            RowOutcome::Ok(answer) => cells::unknown_text(unknown(answer)),
            RowOutcome::Refused { unknown, .. } => unknown.clone(),
        });
        let more: Vec<_> = more.collect();
        let mut df = to_df(rows)?;
        set_more(&mut df, &more).map(|()| df)
    };
    match outcome {
        VectorOutcome::Done(rows) => ok_envelope(to_df(rows)?),
        VectorOutcome::Failed {
            completed,
            first_unfinished,
            failure,
        } => {
            let df = match completed {
                Some(rows) => Some(to_df(rows)?),
                None => None,
            };
            error_envelope(failure, df, first_unfinished)
        }
    }
}

/// Preserve the complete reading without changing the columns of a data frame.
fn with_reading(
    mut more: Map<String, Value>,
    read: Option<&hgvs_sh::ReadAs>,
) -> Map<String, Value> {
    if let Some(read) = read {
        more.insert("read_as".into(), serde_json::json!(read));
    }
    more
}

/// Keep `read_as.said` as the service sent it beside unknown fields, because the table glues it into `note`.
fn search_unknown(result: &SearchResult) -> Map<String, Value> {
    let mut out = result.unknown();
    if let Some(said) = result.read_as.as_ref().and_then(|read| read.said.as_ref()) {
        let items = said.iter().cloned().map(Value::String).collect();
        match out.get_mut("read_as").and_then(Value::as_object_mut) {
            Some(read) => {
                read.insert("said".to_owned(), Value::Array(items));
            }
            None => {
                let mut read = Map::new();
                read.insert("said".to_owned(), Value::Array(items));
                out.insert("read_as".to_owned(), Value::Object(read));
            }
        }
    }
    out
}

pub(crate) fn call_outcome_to_owned(outcome: CallOutcome) -> Result<OwnedListSexp> {
    convert_outcome(outcome).or_else(conversion_error)
}

fn convert_outcome(outcome: CallOutcome) -> Result<OwnedListSexp> {
    match outcome {
        CallOutcome::Info(Ok(info)) => {
            let more = cells::unknown_text(info.unknown());
            let mut out = service_info_to_owned(info)?;
            set_more(&mut out, &[more])?;
            ok_envelope(out)
        }
        CallOutcome::Info(Err(failure)) => error_envelope(failure, None, None),
        CallOutcome::Parse(vec) => finish_vector(vec, ParseResult::unknown, parse_rows_to_df),
        CallOutcome::Validate(vec) => finish_vector(
            vec,
            |row| with_reading(row.unknown(), row.read_as.as_deref()),
            with_note(ValidationResult::notes, validate_rows_to_df),
        ),
        CallOutcome::Normalize(vec) => finish_vector(
            vec,
            |row| with_reading(row.unknown(), row.read_as.as_deref()),
            with_note(NormalizeResult::notes, normalize_rows_to_df),
        ),
        CallOutcome::Search(vec) => finish_vector(vec, search_unknown, search_rows_to_df),
        CallOutcome::Gene(Ok(gene)) => ok_envelope(gene_to_owned(&gene)?),
        CallOutcome::Gene(Err(failure)) => error_envelope(failure, None, None),
        CallOutcome::GeneVariants(Ok((rows, None))) => ok_envelope(gene_variants_to_df(&rows)?),
        CallOutcome::GeneVariants(Ok((rows, Some(failure)))) => error_envelope(
            failure,
            Some(gene_variants_to_df(&rows)?),
            Some(rows.len() + 1),
        ),
        CallOutcome::GeneVariants(Err(failure)) => error_envelope(failure, None, None),
        CallOutcome::GToC(vec) => finish_vector(
            vec,
            |row| with_reading(row.unknown(), row.read_as.as_deref()),
            with_note(GToCResult::notes, g_to_c_rows_to_df),
        ),
        CallOutcome::CToG(vec) => finish_vector(
            vec,
            |row| with_reading(row.unknown(), row.read_as.as_deref()),
            with_note(CToGResult::notes, c_to_g_rows_to_df),
        ),
        CallOutcome::CToP(vec) => finish_vector(
            vec,
            |row| with_reading(row.unknown(), row.read_as.as_deref()),
            with_note(ProteinProjectionResult::notes, c_to_p_rows_to_df),
        ),
        CallOutcome::Transcripts(outcome) => finish_vector(
            outcome,
            |row| with_reading(row.unknown(), row.read_as.as_deref()),
            |rows| annotate_rows_to_df(Some(&["names".into()]), false, &rows),
        ),
        CallOutcome::Annotate { fields, outcome } => finish_vector(
            outcome,
            |row| with_reading(row.unknown(), row.read_as.as_deref()),
            |rows| annotate_rows_to_df(fields.as_deref(), true, &rows),
        ),
    }
}
