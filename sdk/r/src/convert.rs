//! Column-oriented O(N) conversion from Rust SDK types to R data frames and lists.

use crate::{
    client::{CallOutcome, RowOutcome, VectorOutcome},
    errors::{error_envelope, ok_envelope},
};
use hgvs_sh::{
    AlleleKey, AnnotationResult, AsHaplotype, AssemblyInfo, CToGResult, ClinVar,
    ClinVarClassification, ClinVarCondition, ClinVarPartner, ClinVarRecord, ClinVarStatement,
    ClinVarSubmission, GToCResult, Gene, GeneGroup, GeneReason, GeneTranscript, GeneVariant,
    Gnomad, GnomadGroup, ListedByName, NameLocation, NormalizeResult, OnlyTogether, ParseResult,
    Problem, ProteinProjectionResult, ReferenceCheck, SameNumber, SearchResult, ServiceInfo,
    TranscriptName, ValidationIssue, ValidationResult, cells, wants_path,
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
    Real(OwnedRealSexp),
    String(OwnedStringSexp),
    List(OwnedListSexp),
}

impl From<OwnedValue> for Sexp {
    fn from(value: OwnedValue) -> Self {
        match value {
            OwnedValue::Null => NullSexp.into(),
            OwnedValue::Bool(v) => v.into(),
            OwnedValue::Real(v) => v.into(),
            OwnedValue::String(v) => v.into(),
            OwnedValue::List(v) => v.into(),
        }
    }
}

fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

fn i64_to_f64(value: i64) -> f64 {
    value as f64
}

fn u32_to_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn make_data_frame(mut cols: OwnedListSexp, nrows: usize) -> Result<OwnedListSexp> {
    cols.set_class(["data.frame"])?;
    let row_names = if nrows == 0 {
        OwnedIntegerSexp::new(0)?
    } else {
        let mut rn = OwnedIntegerSexp::new(2)?;
        rn.set_na(0)?;
        let count = i32::try_from(nrows).unwrap_or(i32::MAX);
        rn.set_elt(1, count.saturating_neg())?;
        rn
    };
    // Keep `row_names` protected in savvy's preserved list until `set_attrib` attaches it.
    cols.set_attrib("row.names", Sexp(row_names.inner()))?;
    drop(row_names);
    Ok(cols)
}

fn set_opt_str(col: &mut OwnedStringSexp, idx: usize, value: Option<&str>) -> Result<()> {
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
        Some(num) => col.set_elt(idx, u32_to_i32(num.get())),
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

fn allele_key_to_owned(key: &AlleleKey) -> Result<OwnedListSexp> {
    let mut out = OwnedListSexp::new(4, true)?;
    out.set_name_and_value(0, "chrom", OwnedStringSexp::try_from_scalar(&key.chrom)?)?;
    out.set_name_and_value(
        1,
        "pos",
        OwnedRealSexp::try_from_scalar(u64_to_f64(key.pos))?,
    )?;
    out.set_name_and_value(2, "ref", OwnedStringSexp::try_from_scalar(&key.reference)?)?;
    out.set_name_and_value(3, "alt", OwnedStringSexp::try_from_scalar(&key.alt)?)?;
    Ok(out)
}

pub(crate) fn json_value_to_owned(value: Value) -> Result<OwnedValue> {
    match value {
        Value::Null => Ok(OwnedValue::Null),
        Value::Bool(b) => Ok(OwnedValue::Bool(OwnedLogicalSexp::try_from_scalar(b)?)),
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                Ok(OwnedValue::Real(OwnedRealSexp::try_from_scalar(
                    i64_to_f64(i),
                )?))
            } else if let Some(u) = num.as_u64() {
                Ok(OwnedValue::Real(OwnedRealSexp::try_from_scalar(
                    u64_to_f64(u),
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

fn assemblies_to_df(assemblies: &[AssemblyInfo]) -> Result<OwnedListSexp> {
    let n = assemblies.len();
    let mut name = OwnedStringSexp::new(n)?;
    let mut sources = OwnedListSexp::new(n, false)?;
    let mut fields = OwnedListSexp::new(n, false)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut catalogs = OwnedListSexp::new(n, false)?;
    let mut transcript_ranking = OwnedLogicalSexp::new(n)?;

    for (i, build) in assemblies.iter().enumerate() {
        name.set_elt(i, &build.name)?;
        sources.set_value(i, str_vec_to_owned(&build.sources)?)?;
        fields.set_value(i, str_vec_to_owned(&build.fields)?)?;
        releases.set_value(i, named_str_map_to_owned(&build.releases)?)?;
        catalogs.set_value(i, str_vec_to_owned(&build.catalogs)?)?;
        transcript_ranking.set_elt(i, build.transcript_ranking)?;
    }

    let mut df = OwnedListSexp::new(6, true)?;
    df.set_name_and_value(0, "name", name)?;
    df.set_name_and_value(1, "sources", sources)?;
    df.set_name_and_value(2, "fields", fields)?;
    df.set_name_and_value(3, "releases", releases)?;
    df.set_name_and_value(4, "catalogs", catalogs)?;
    df.set_name_and_value(5, "transcript_ranking", transcript_ranking)?;
    make_data_frame(df, n)
}

fn service_info_to_owned(info: ServiceInfo) -> Result<OwnedListSexp> {
    let mut limits = OwnedListSexp::new(6, true)?;
    limits.set_name_and_value(
        0,
        "max_batch_size",
        OwnedRealSexp::try_from_scalar(u64_to_f64(info.limits.max_batch_size.get()))?,
    )?;
    limits.set_name_and_value(
        1,
        "max_hgvs_len",
        OwnedRealSexp::try_from_scalar(u64_to_f64(info.limits.max_hgvs_len.get()))?,
    )?;
    limits.set_name_and_value(
        2,
        "max_indel_span",
        OwnedRealSexp::try_from_scalar(u64_to_f64(info.limits.max_indel_span.get()))?,
    )?;
    limits.set_name_and_value(
        3,
        "max_literal_insert_len",
        OwnedRealSexp::try_from_scalar(u64_to_f64(info.limits.max_literal_insert_len.get()))?,
    )?;
    limits.set_name_and_value(
        4,
        "max_body_bytes",
        OwnedRealSexp::try_from_scalar(u64_to_f64(info.limits.max_body_bytes.get()))?,
    )?;
    let mut max_transcripts = OwnedRealSexp::new(1)?;
    match info.limits.max_transcripts {
        Some(limit) => max_transcripts.set_elt(0, u64_to_f64(limit.get()))?,
        None => max_transcripts.set_na(0)?,
    }
    limits.set_name_and_value(5, "max_transcripts", max_transcripts)?;

    let mut out = OwnedListSexp::new(4, true)?;
    out.set_name_and_value(
        0,
        "version",
        OwnedStringSexp::try_from_scalar(&info.version)?,
    )?;
    out.set_name_and_value(1, "assemblies", assemblies_to_df(&info.assemblies)?)?;
    out.set_name_and_value(2, "transports", str_vec_to_owned(&info.transports)?)?;
    out.set_name_and_value(3, "limits", limits)?;
    Ok(out)
}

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

fn parse_rows_to_df(rows: Vec<RowOutcome<ParseResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut syntax = OwnedStringSexp::new(n)?;
    let mut hgvs = OwnedStringSexp::new(n)?;
    let mut accession = OwnedStringSexp::new(n)?;
    let mut molecule = OwnedStringSexp::new(n)?;
    let mut location = OwnedListSexp::new(n, false)?;
    let mut edit = OwnedListSexp::new(n, false)?;
    let mut predicted = OwnedLogicalSexp::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                syntax.set_elt(i, &res.syntax)?;
                hgvs.set_elt(i, &res.hgvs)?;
                set_opt_str(&mut accession, i, res.accession.as_deref())?;
                molecule.set_elt(i, &res.molecule)?;
                if let Some(loc) = res.location {
                    location.set_value(i, json_map_to_owned(loc)?)?;
                }
                edit.set_value(i, json_map_to_owned(res.edit)?)?;
                predicted.set_elt(i, res.predicted)?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused {
                input: raw,
                error: err,
                ..
            } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                syntax.set_na(i)?;
                hgvs.set_na(i)?;
                accession.set_na(i)?;
                molecule.set_na(i)?;
                predicted.set_na(i)?;
                errors.set(i, Some(&err))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(13, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "syntax", syntax)?;
    df.set_name_and_value(2, "hgvs", hgvs)?;
    df.set_name_and_value(3, "accession", accession)?;
    df.set_name_and_value(4, "molecule", molecule)?;
    df.set_name_and_value(5, "location", location)?;
    df.set_name_and_value(6, "edit", edit)?;
    df.set_name_and_value(7, "predicted", predicted)?;
    errors.insert(&mut df, 8, 11, "")?;
    make_data_frame(df, n)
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

fn validate_rows_to_df(rows: Vec<RowOutcome<ValidationResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut valid = OwnedLogicalSexp::new(n)?;
    let mut syntax_ok = OwnedLogicalSexp::new(n)?;
    let mut reference_ok = OwnedLogicalSexp::new(n)?;
    let mut expected_ref = OwnedStringSexp::new(n)?;
    let mut observed_ref = OwnedStringSexp::new(n)?;
    let mut matching_assembly = OwnedStringSexp::new(n)?;
    let mut matching_name = OwnedStringSexp::new(n)?;
    let mut issues = OwnedListSexp::new(n, false)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                valid.set_elt(i, res.valid)?;
                syntax_ok.set_elt(i, res.syntax_ok)?;
                match res.reference_ok {
                    ReferenceCheck::Checked(ok) => reference_ok.set_elt(i, ok)?,
                    ReferenceCheck::Unchecked => reference_ok.set_na(i)?,
                }
                set_opt_str(&mut expected_ref, i, res.expected_ref.as_deref())?;
                set_opt_str(&mut observed_ref, i, res.observed_ref.as_deref())?;
                set_opt_str(&mut matching_assembly, i, res.matching_assembly.as_deref())?;
                set_opt_str(&mut matching_name, i, res.matching_name.as_deref())?;
                issues.set_value(i, issues_to_df(&res.issues)?)?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused {
                input: raw,
                error: err,
                ..
            } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                valid.set_na(i)?;
                syntax_ok.set_na(i)?;
                reference_ok.set_na(i)?;
                expected_ref.set_na(i)?;
                observed_ref.set_na(i)?;
                matching_assembly.set_na(i)?;
                matching_name.set_na(i)?;
                errors.set(i, Some(&err))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(15, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "valid", valid)?;
    df.set_name_and_value(3, "syntax_ok", syntax_ok)?;
    df.set_name_and_value(4, "reference_ok", reference_ok)?;
    df.set_name_and_value(5, "expected_ref", expected_ref)?;
    df.set_name_and_value(6, "observed_ref", observed_ref)?;
    df.set_name_and_value(7, "issues", issues)?;
    errors.insert(&mut df, 8, 11, "")?;
    // At the end, so that every column from before keeps its place.
    df.set_name_and_value(13, "matching_assembly", matching_assembly)?;
    df.set_name_and_value(14, "matching_name", matching_name)?;
    make_data_frame(df, n)
}

fn normalize_rows_to_df(rows: Vec<RowOutcome<NormalizeResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut shift = OwnedStringSexp::new(n)?;
    let mut allele_key = OwnedListSexp::new(n, false)?;
    let mut edit_kind = OwnedStringSexp::new(n)?;
    let mut moved_by = OwnedRealSexp::new(n)?;
    let mut left_bound = OwnedRealSexp::new(n)?;
    let mut right_bound = OwnedRealSexp::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
                shift.set_elt(i, &res.shift.to_string())?;
                allele_key.set_value(i, allele_key_to_owned(&res.allele_key)?)?;
                edit_kind.set_elt(i, &res.edit_kind.to_string())?;
                moved_by.set_elt(i, i64_to_f64(res.moved_by))?;
                left_bound.set_elt(i, u64_to_f64(res.left_bound))?;
                right_bound.set_elt(i, u64_to_f64(res.right_bound))?;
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
                shift.set_na(i)?;
                edit_kind.set_na(i)?;
                moved_by.set_na(i)?;
                left_bound.set_na(i)?;
                right_bound.set_na(i)?;
                errors.set(i, Some(&err))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(14, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "hgvs_g", hgvs_g)?;
    df.set_name_and_value(3, "shift", shift)?;
    df.set_name_and_value(4, "allele_key", allele_key)?;
    df.set_name_and_value(5, "edit_kind", edit_kind)?;
    df.set_name_and_value(6, "moved_by", moved_by)?;
    df.set_name_and_value(7, "left_bound", left_bound)?;
    df.set_name_and_value(8, "right_bound", right_bound)?;
    errors.insert(&mut df, 9, 12, "")?;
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

fn g_to_c_rows_to_df(rows: Vec<RowOutcome<GToCResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut canonical_set = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut transcript = OwnedStringSexp::new(n)?;
    let mut catalog = OwnedStringSexp::new(n)?;
    let mut gene = OwnedStringSexp::new(n)?;
    let mut strand = OwnedStringSexp::new(n)?;
    let mut canonical = OwnedLogicalSexp::new(n)?;
    let mut label = OwnedStringSexp::new(n)?;
    let mut mane_ensembl = OwnedStringSexp::new(n)?;
    let mut chosen_version = OwnedStringSexp::new(n)?;
    let mut hgvs_c = OwnedStringSexp::new(n)?;
    let mut location = LocationColumns::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                set_opt_str(&mut canonical_set, i, res.canonical_set.as_deref())?;
                releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
                transcript.set_elt(i, &res.transcript)?;
                catalog.set_elt(i, &res.catalog)?;
                gene.set_elt(i, &res.gene)?;
                strand.set_elt(i, &res.strand.to_string())?;
                canonical.set_elt(i, res.canonical)?;
                set_opt_str(&mut label, i, res.label.as_deref())?;
                set_opt_str(&mut mane_ensembl, i, res.mane_ensembl.as_deref())?;
                set_opt_str(&mut chosen_version, i, res.chosen_version.as_deref())?;
                hgvs_c.set_elt(i, &res.hgvs_c)?;
                location.set(i, res.location.as_ref())?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused {
                input: raw, error, ..
            } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                canonical_set.set_na(i)?;
                hgvs_g.set_na(i)?;
                transcript.set_na(i)?;
                catalog.set_na(i)?;
                gene.set_na(i)?;
                strand.set_na(i)?;
                canonical.set_na(i)?;
                label.set_na(i)?;
                mane_ensembl.set_na(i)?;
                chosen_version.set_na(i)?;
                hgvs_c.set_na(i)?;
                location.set(i, None)?;
                errors.set(i, Some(&error))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(22, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "canonical_set", canonical_set)?;
    df.set_name_and_value(3, "releases", releases)?;
    df.set_name_and_value(4, "hgvs_g", hgvs_g)?;
    df.set_name_and_value(5, "transcript", transcript)?;
    df.set_name_and_value(6, "catalog", catalog)?;
    df.set_name_and_value(7, "gene", gene)?;
    df.set_name_and_value(8, "strand", strand)?;
    df.set_name_and_value(9, "canonical", canonical)?;
    df.set_name_and_value(10, "label", label)?;
    df.set_name_and_value(11, "mane_ensembl", mane_ensembl)?;
    df.set_name_and_value(12, "chosen_version", chosen_version)?;
    df.set_name_and_value(13, "hgvs_c", hgvs_c)?;
    location.insert(&mut df, 14)?;
    errors.insert(&mut df, 17, 20, "")?;
    make_data_frame(df, n)
}

fn c_to_g_rows_to_df(rows: Vec<RowOutcome<CToGResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut allele_key = OwnedListSexp::new(n, false)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
                allele_key.set_value(i, allele_key_to_owned(&res.allele_key)?)?;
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
                errors.set(i, Some(&err))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(10, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "releases", releases)?;
    df.set_name_and_value(3, "hgvs_g", hgvs_g)?;
    df.set_name_and_value(4, "allele_key", allele_key)?;
    errors.insert(&mut df, 5, 8, "")?;
    make_data_frame(df, n)
}

fn c_to_p_rows_to_df(rows: Vec<RowOutcome<ProteinProjectionResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut transcript = OwnedStringSexp::new(n)?;
    let mut prediction = OwnedStringSexp::new(n)?;
    let mut hgvs_p = OwnedStringSexp::new(n)?;
    let mut consequence = OwnedStringSexp::new(n)?;
    let mut so_terms = OwnedListSexp::new(n, false)?;
    let mut codon = OwnedIntegerSexp::new(n)?;
    let mut location = LocationColumns::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
                transcript.set_elt(i, &res.transcript)?;
                prediction.set_elt(i, &res.protein.prediction.to_string())?;
                set_opt_str(&mut hgvs_p, i, res.protein.hgvs_p.as_deref())?;
                consequence.set_elt(i, &res.consequence)?;
                so_terms.set_value(i, str_vec_to_owned(&res.so_terms)?)?;
                set_opt_u32(&mut codon, i, res.codon)?;
                location.set(i, res.location.as_ref())?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused {
                input: raw,
                error: err,
                ..
            } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                transcript.set_na(i)?;
                prediction.set_na(i)?;
                hgvs_p.set_na(i)?;
                consequence.set_na(i)?;
                codon.set_na(i)?;
                location.set(i, None)?;
                errors.set(i, Some(&err))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(17, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "releases", releases)?;
    df.set_name_and_value(3, "transcript", transcript)?;
    df.set_name_and_value(4, "protein_prediction", prediction)?;
    df.set_name_and_value(5, "hgvs_p", hgvs_p)?;
    df.set_name_and_value(6, "consequence", consequence)?;
    df.set_name_and_value(7, "so_terms", so_terms)?;
    df.set_name_and_value(8, "codon", codon)?;
    location.insert(&mut df, 9)?;
    errors.insert(&mut df, 12, 15, "")?;
    make_data_frame(df, n)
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
        let note = row.note.as_ref();
        set_opt_str(&mut note_code, i, note.map(|note| note.code.as_str()))?;
        set_opt_str(&mut note_message, i, note.map(|note| note.message.as_str()))?;
    }

    let mut df = OwnedListSexp::new(28, true)?;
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
    make_data_frame(df, n)
}

fn statements_to_df(entries: &[ClinVarStatement]) -> Result<OwnedListSexp> {
    let n = entries.len();
    let mut text = OwnedStringSexp::new(n)?;
    let mut assertion_type = OwnedStringSexp::new(n)?;
    let mut clinical_significance = OwnedStringSexp::new(n)?;
    let mut submissions = OwnedRealSexp::new(n)?;
    for (i, entry) in entries.iter().enumerate() {
        set_opt_str(&mut text, i, entry.text.as_deref())?;
        set_opt_str(&mut assertion_type, i, entry.assertion_type.as_deref())?;
        let says = entry.clinical_significance.as_deref();
        set_opt_str(&mut clinical_significance, i, says)?;
        submissions.set_elt(i, f64::from(entry.submissions))?;
    }
    let mut df = OwnedListSexp::new(4, true)?;
    df.set_name_and_value(0, "text", text)?;
    df.set_name_and_value(1, "assertion_type", assertion_type)?;
    df.set_name_and_value(2, "clinical_significance", clinical_significance)?;
    df.set_name_and_value(3, "submissions", submissions)?;
    make_data_frame(df, n)
}

fn classifications_to_df(entries: &[ClinVarClassification]) -> Result<OwnedListSexp> {
    let n = entries.len();
    let mut kind = OwnedStringSexp::new(n)?;
    let mut text = OwnedStringSexp::new(n)?;
    let mut review_status = OwnedStringSexp::new(n)?;
    let mut assertion_type = OwnedStringSexp::new(n)?;
    let mut clinical_significance = OwnedStringSexp::new(n)?;
    let mut statements = OwnedListSexp::new(n, false)?;
    let mut about = OwnedStringSexp::new(n)?;
    for (i, entry) in entries.iter().enumerate() {
        kind.set_elt(i, &entry.kind)?;
        set_opt_str(&mut text, i, entry.text.as_deref())?;
        set_opt_str(&mut review_status, i, entry.review_status.as_deref())?;
        set_opt_str(&mut assertion_type, i, entry.assertion_type.as_deref())?;
        let says = entry.clinical_significance.as_deref();
        set_opt_str(&mut clinical_significance, i, says)?;
        if let Some(entries) = &entry.statements {
            statements.set_value(i, statements_to_df(entries)?)?;
        }
        set_opt_str(&mut about, i, entry.about().as_deref())?;
    }
    let mut df = OwnedListSexp::new(7, true)?;
    df.set_name_and_value(0, "kind", kind)?;
    df.set_name_and_value(1, "text", text)?;
    df.set_name_and_value(2, "review_status", review_status)?;
    df.set_name_and_value(3, "assertion_type", assertion_type)?;
    df.set_name_and_value(4, "clinical_significance", clinical_significance)?;
    df.set_name_and_value(5, "statements", statements)?;
    df.set_name_and_value(6, "about", about)?;
    make_data_frame(df, n)
}

fn conditions_to_df(entries: &[ClinVarCondition]) -> Result<OwnedListSexp> {
    let n = entries.len();
    let mut accession = OwnedStringSexp::new(n)?;
    let mut kinds = OwnedListSexp::new(n, false)?;
    let mut names = OwnedListSexp::new(n, false)?;
    for (i, entry) in entries.iter().enumerate() {
        accession.set_elt(i, &entry.accession)?;
        kinds.set_value(i, str_vec_to_owned(&entry.kinds)?)?;
        names.set_value(i, str_vec_to_owned(&entry.names)?)?;
    }
    let mut df = OwnedListSexp::new(3, true)?;
    df.set_name_and_value(0, "accession", accession)?;
    df.set_name_and_value(1, "kinds", kinds)?;
    df.set_name_and_value(2, "names", names)?;
    make_data_frame(df, n)
}

fn submissions_to_df(entries: &[ClinVarSubmission]) -> Result<OwnedListSexp> {
    let n = entries.len();
    let mut submitter = OwnedStringSexp::new(n)?;
    let mut classifications = OwnedListSexp::new(n, false)?;
    let mut origins = OwnedListSexp::new(n, false)?;
    let mut conditions = OwnedListSexp::new(n, false)?;
    for (i, entry) in entries.iter().enumerate() {
        set_opt_str(&mut submitter, i, entry.submitter.as_deref())?;
        classifications.set_value(i, classifications_to_df(&entry.classifications)?)?;
        origins.set_value(i, str_vec_to_owned(&entry.origins)?)?;
        if let Some(names) = &entry.conditions {
            conditions.set_value(i, str_vec_to_owned(names)?)?;
        }
    }
    let mut df = OwnedListSexp::new(4, true)?;
    df.set_name_and_value(0, "submitter", submitter)?;
    df.set_name_and_value(1, "classifications", classifications)?;
    df.set_name_and_value(2, "origins", origins)?;
    df.set_name_and_value(3, "conditions", conditions)?;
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
        variant_id.set_elt(i, u64_to_f64(rec.variant_id.get()))?;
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
                    names.set_value(i, transcript_names_to_df(list)?)?;
                }
                match res.names_available {
                    Some(avail) => names_available.set_elt(i, u64_to_f64(avail))?,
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

fn one_number(value: u64) -> Result<OwnedRealSexp> {
    let mut number = OwnedRealSexp::new(1)?;
    number.set_elt(0, u64_to_f64(value))?;
    Ok(number)
}

fn one_text(value: Option<&str>) -> Result<OwnedStringSexp> {
    let mut text = OwnedStringSexp::new(1)?;
    set_opt_str(&mut text, 0, value)?;
    Ok(text)
}

/// The own record of a change and a table with a row for each combination.
fn only_together_to_list(found: &OnlyTogether) -> Result<OwnedListSexp> {
    let n = found.combinations.len();
    let mut variant_id = OwnedRealSexp::new(n)?;
    let mut with = OwnedListSexp::new(n, false)?;
    for (i, one) in found.combinations.iter().enumerate() {
        variant_id.set_elt(i, u64_to_f64(one.variant_id.get()))?;
        with.set_value(i, partners_to_df(&one.with)?)?;
    }
    let mut combinations = OwnedListSexp::new(2, true)?;
    combinations.set_name_and_value(0, "variant_id", variant_id)?;
    combinations.set_name_and_value(1, "with", with)?;
    let mut list = OwnedListSexp::new(2, true)?;
    list.set_name_and_value(0, "variant_id", one_number(found.variant_id.get())?)?;
    list.set_name_and_value(1, "combinations", make_data_frame(combinations, n)?)?;
    Ok(list)
}

fn partners_to_df(partners: &[ClinVarPartner]) -> Result<OwnedListSexp> {
    let n = partners.len();
    let mut variant_id = OwnedRealSexp::new(n)?;
    let mut name = OwnedStringSexp::new(n)?;
    let mut variant = OwnedStringSexp::new(n)?;
    for (i, one) in partners.iter().enumerate() {
        variant_id.set_elt(i, u64_to_f64(one.variant_id.get()))?;
        name.set_elt(i, &one.name)?;
        set_opt_str(&mut variant, i, one.variant.as_deref())?;
    }
    let mut df = OwnedListSexp::new(3, true)?;
    df.set_name_and_value(0, "variant_id", variant_id)?;
    df.set_name_and_value(1, "name", name)?;
    df.set_name_and_value(2, "variant", variant)?;
    make_data_frame(df, n)
}

fn as_haplotype_to_list(found: &AsHaplotype) -> Result<OwnedListSexp> {
    let mut list = OwnedListSexp::new(3, true)?;
    list.set_name_and_value(0, "variant_id", one_number(found.variant_id.get())?)?;
    list.set_name_and_value(1, "name", one_text(Some(&found.name))?)?;
    let kind = one_text(found.classified_for.as_deref())?;
    list.set_name_and_value(2, "classified_for", kind)?;
    Ok(list)
}

/// A row for each record that ClinVar lists under a name of the change.
fn listed_by_name_to_df(listed: &[ListedByName]) -> Result<OwnedListSexp> {
    let n = listed.len();
    let mut variant_id = OwnedRealSexp::new(n)?;
    let mut name = OwnedStringSexp::new(n)?;
    let mut change = OwnedStringSexp::new(n)?;
    let mut place = OwnedStringSexp::new(n)?;
    let mut bases = OwnedRealSexp::new(n)?;
    for (i, one) in listed.iter().enumerate() {
        variant_id.set_elt(i, u64_to_f64(one.variant_id.get()))?;
        name.set_elt(i, &one.name)?;
        set_opt_str(&mut change, i, one.change.as_deref())?;
        set_opt_str(&mut place, i, one.place.as_deref())?;
        set_opt_number(&mut bases, i, one.bases.map(u64_to_f64))?;
    }
    let mut df = OwnedListSexp::new(5, true)?;
    df.set_name_and_value(0, "variant_id", variant_id)?;
    df.set_name_and_value(1, "name", name)?;
    df.set_name_and_value(2, "change", change)?;
    df.set_name_and_value(3, "place", place)?;
    df.set_name_and_value(4, "bases", bases)?;
    make_data_frame(df, n)
}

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
                    let found = only_together_to_list(found)?;
                    table.set_attrib("only_together", Sexp(found.inner()))?;
                }
                if let Some(found) = as_haplotype {
                    let found = as_haplotype_to_list(found)?;
                    table.set_attrib("as_haplotype", Sexp(found.inner()))?;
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

fn gnomad_groups_to_df(entries: &[&GnomadGroup]) -> Result<OwnedListSexp> {
    let n = entries.len();
    let mut group = OwnedStringSexp::new(n)?;
    for (i, entry) in entries.iter().enumerate() {
        group.set_elt(i, &entry.group)?;
    }
    type Number = fn(&GnomadGroup) -> Option<f64>;
    let columns: [(&str, Number); 5] = [
        ("allele_count", |entry| Some(u64_to_f64(entry.allele_count))),
        ("allele_number", |entry| {
            Some(u64_to_f64(entry.allele_number))
        }),
        ("frequency", |entry| entry.frequency),
        ("homozygotes", |entry| entry.homozygotes.map(u64_to_f64)),
        ("hemizygotes", |entry| entry.hemizygotes.map(u64_to_f64)),
    ];
    let mut df = OwnedListSexp::new(1 + columns.len(), true)?;
    df.set_name_and_value(0, "group", group)?;
    for (place, (name, number)) in columns.into_iter().enumerate() {
        let mut column = OwnedRealSexp::new(n)?;
        for (i, entry) in entries.iter().enumerate() {
            set_opt_number(&mut column, i, number(entry))?;
        }
        df.set_name_and_value(place + 1, name, column)?;
    }
    make_data_frame(df, n)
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
            let group: Vec<_> = group.iter().collect();
            highest.set_value(i, gnomad_groups_to_df(&group)?)?;
        }
        if let Some(entries) = &gnomad.groups {
            let entries: Vec<_> = entries.iter().collect();
            groups.set_value(i, gnomad_groups_to_df(&entries)?)?;
        }
        if let Some(texts) = &gnomad.warnings {
            warnings.set_value(i, str_vec_to_owned(texts)?)?;
        }
    }
    type Number = fn(&Gnomad) -> Option<f64>;
    let numbers: [(&'static str, Number); 5] = [
        ("gnomad_allele_count", |g| g.allele_count.map(u64_to_f64)),
        ("gnomad_allele_number", |g| g.allele_number.map(u64_to_f64)),
        ("gnomad_frequency", |g| g.frequency),
        ("gnomad_homozygotes", |g| g.homozygotes.map(u64_to_f64)),
        ("gnomad_hemizygotes", |g| g.hemizygotes.map(u64_to_f64)),
    ];
    let mut cols = vec![
        ("gnomad_status", OwnedValue::String(status)),
        ("gnomad_reason", OwnedValue::String(reason)),
    ];
    for (name, number) in numbers {
        let mut column = OwnedRealSexp::new(n)?;
        for (i, gnomad) in answers.iter().enumerate() {
            set_opt_number(&mut column, i, gnomad.and_then(number))?;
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

/// The sentences about each variant, as in `note` of a search. The one about the same number on the
/// other build has a column of its own.
fn note_col(rows: &[RowOutcome<AnnotationResult>]) -> Result<OwnedStringSexp> {
    let mut column = OwnedStringSexp::new(rows.len())?;
    for (i, row) in rows.iter().enumerate() {
        let said = match row {
            RowOutcome::Ok(res) => {
                let number = res.same_number_on_other_build.as_ref();
                let mut said = res.notes_for_table();
                said.retain(|one| number.is_none_or(|there| *one != there.message));
                said.join(" ")
            }
            RowOutcome::Refused { .. } => String::new(),
        };
        set_opt_str(&mut column, i, Some(&*said).filter(|said| !said.is_empty()))?;
    }
    Ok(column)
}

fn annotate_rows_to_df(
    fields: &[String],
    has_notes: bool,
    rows: &[RowOutcome<AnnotationResult>],
) -> Result<OwnedListSexp> {
    let n = rows.len();
    let want_names = wants_path(fields, "names");
    let want_clinvar = wants_path(fields, "clinvar");

    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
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
    if wants_path(fields, "gnomad") {
        cols.extend(build_gnomad_cols(rows)?);
    }
    cols.push(("releases", OwnedValue::List(releases)));
    let places = rows.iter().map(|row| match row {
        RowOutcome::Ok(res) => res.same_number_on_other_build.as_deref(),
        RowOutcome::Refused { .. } => None,
    });
    let last = if has_notes {
        let mut last = same_number_cols(&places.collect::<Vec<_>>())?;
        last.push(("note", note_col(rows)?));
        last
    } else {
        Vec::new()
    };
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

/// A row for each candidate, so that several DNA changes for one name can't be overlooked.
fn search_rows_to_df(rows: Vec<RowOutcome<SearchResult>>) -> Result<OwnedListSexp> {
    let header = SearchResult::table_header();
    let mut lines = Vec::new();
    let mut typed = Vec::new();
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
                Some(found.input)
            }
            RowOutcome::Refused { input, error, .. } => {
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
    let mut df = OwnedListSexp::new(shown.len() + 13, true)?;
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

fn gene_lines(rows: &[GeneVariant]) -> Vec<Vec<String>> {
    rows.iter().map(|row| row.table_line(true)).collect()
}

fn gene_variants_to_df(rows: &[GeneVariant]) -> Result<OwnedListSexp> {
    let lines = gene_lines(rows);
    lines_to_df(GeneVariant::table_header(), &lines, &[])
}

/// The variants to read first. What is the same for all of them stands with the gene.
fn gene_top_to_df(rows: &[GeneVariant]) -> Result<OwnedListSexp> {
    let lines = gene_lines(rows);
    let shared = ["input", "gene", "assembly", "canonical_set", "releases"];
    lines_to_df(GeneVariant::table_header(), &lines, &shared)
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
    OwnedIntegerSexp::try_from_scalar(u32_to_i32(value))
}

fn opt_text(value: Option<&str>) -> Result<OwnedStringSexp> {
    let mut out = OwnedStringSexp::new(1)?;
    set_opt_str(&mut out, 0, value)?;
    Ok(out)
}

fn gene_to_owned(gene: &Gene) -> Result<OwnedListSexp> {
    let mut from = OwnedIntegerSexp::new(2)?;
    from.set_elt(0, u32_to_i32(gene.gene_from.clinvar))?;
    from.set_elt(1, u32_to_i32(gene.gene_from.transcripts))?;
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

/// Put the fields that this version doesn't know beside the answer, as one text for each input: JSON with
/// the place where each stood. They never make a column.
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
    match outcome {
        CallOutcome::Info(Ok(info)) => {
            let more = cells::unknown_text(info.unknown());
            let mut out = service_info_to_owned(info)?;
            set_more(&mut out, &[more])?;
            ok_envelope(out)
        }
        CallOutcome::Info(Err(failure)) => error_envelope(failure, None, None),
        CallOutcome::Parse(vec) => finish_vector(vec, ParseResult::unknown, parse_rows_to_df),
        CallOutcome::Validate(vec) => {
            finish_vector(vec, ValidationResult::unknown, validate_rows_to_df)
        }
        CallOutcome::Normalize(vec) => {
            finish_vector(vec, NormalizeResult::unknown, normalize_rows_to_df)
        }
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
        CallOutcome::GToC(vec) => finish_vector(vec, GToCResult::unknown, g_to_c_rows_to_df),
        CallOutcome::CToG(vec) => finish_vector(vec, CToGResult::unknown, c_to_g_rows_to_df),
        CallOutcome::CToP(vec) => {
            finish_vector(vec, ProteinProjectionResult::unknown, c_to_p_rows_to_df)
        }
        CallOutcome::Transcripts(outcome) => {
            finish_vector(outcome, AnnotationResult::unknown, |rows| {
                annotate_rows_to_df(&["names".into()], false, &rows)
            })
        }
        CallOutcome::Annotate { fields, outcome } => {
            finish_vector(outcome, AnnotationResult::unknown, |rows| {
                annotate_rows_to_df(&fields, true, &rows)
            })
        }
    }
}
