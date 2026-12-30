//! The lines of a VCF with the results in its INFO column.

use super::super::cells::{
    gnomad_cell, join_clinvar_classifications, join_clinvar_ids, json_text, needs_more,
};
use super::super::filter::Answer;
use super::super::{AnnotationResult, ClinVar, ClinVarRecord, TranscriptName, Way};
use super::{Header, Outcome, Row, meta_fields};
use std::fmt::Write as _;

const MATCHED_KEY: &str = "HGVS_matched";
const STATUS_KEY: &str = "HGVS_status";
/// Only a row that has something to say has it.
const ELSEWHERE_KEY: &str = "HGVS_clinvar_status";
const ELSEWHERE_LINE: &str = "##INFO=<ID=HGVS_clinvar_status,Number=A,Type=String,Description=\"Where ClinVar has the change if it has no record of its own, from hgvs, such as 'Only together with others'; '.' if there is nothing to say\">";
/// The same.
const WARNINGS_KEY: &str = "HGVS_warnings";
const WARNINGS_LINE: &str = "##INFO=<ID=HGVS_warnings,Number=A,Type=String,Description=\"What to know beside the answer for the allele, from hgvs, percent-encoded; '.' if there is nothing to say\">";
/// The fields that a sentence among the warnings can be about.
const QUALIFIED: [&str; 3] = ["HGVS_names", "HGVS_clinvar", "HGVS_gnomad"];
const RELEASE: &str = "##HGVS_clinvar_release=";
/// Every reply about gnomAD has it.
const GNOMAD_STATUS: &str = "gnomad.status";

/// Writes the lines of a VCF again with what was found out.
#[derive(Clone, Debug)]
pub struct AnnotatedVcf {
    fields: Vec<String>,
    /// Each with the line that describes it in the header.
    keys: Vec<(String, String)>,
}

impl AnnotatedVcf {
    /// `fields` are the parts of each reply to write, or none if nothing is looked up. With any of
    /// gnomAD's values goes the answer that it gives.
    pub fn new(is_filtered: bool, fields: Option<&[String]>) -> Self {
        let mut fields = fields.map(<[String]>::to_vec);
        if let Some(fields) = &mut fields
            && !fields.iter().any(|field| field == GNOMAD_STATUS)
            && let Some(first) = fields.iter().position(|field| field.starts_with("gnomad."))
        {
            // Without it, nobody could tell a variant that nobody has from one that gnomAD
            // doesn't cover.
            fields.insert(first, GNOMAD_STATUS.to_owned());
        }
        // An unfamiliar path may name a list or carry warnings beside the value.
        // Give all such paths one JSON value per allele and a fixed, safe INFO key.
        if let Some(fields) = &mut fields
            && needs_more(fields)
        {
            fields.retain(|field| super::super::VALID_FIELDS.contains(&field.as_str()));
            fields.push("more".into());
        }
        Self {
            keys: info_keys(is_filtered, fields.as_deref()),
            fields: fields.unwrap_or_default(),
        }
    }

    /// Whether ClinVar is looked up, so that its release belongs into the header.
    pub fn has_clinvar(&self) -> bool {
        self.fields.iter().any(|field| field.starts_with("clinvar"))
    }

    /// The header, from the lines of the file's own. `release` is that of ClinVar, as the service
    /// spells it.
    pub fn header(&self, header: &Header, lines: &[String], release: Option<&str>) -> String {
        let has_clinvar = self.has_clinvar();
        let mut out = String::new();
        let (lines, sign) = header.lines_to_write(lines);
        for line in lines {
            if line.starts_with("#CHROM") {
                if let Some(sign) = sign {
                    out.push_str(sign);
                    out.push('\n');
                }
                if has_clinvar && let Some(release) = release {
                    let release = release.replace(char::is_control, " ");
                    let _ = writeln!(out, "{RELEASE}{release}");
                }
                for (_, added) in &self.keys {
                    out.push_str(added);
                    out.push('\n');
                }
                if has_clinvar {
                    out.push_str(ELSEWHERE_LINE);
                    out.push('\n');
                }
                if !self.fields.is_empty() {
                    out.push_str(WARNINGS_LINE);
                    out.push('\n');
                }
            } else if has_clinvar && line.starts_with(RELEASE) {
                continue;
            } else if let Some(id) = meta_info_id(line) {
                if self.writes(id) {
                    continue;
                }
                if header.notes().is_misdescribed(id) {
                    out.push_str(&header.notes().header_line());
                    out.push('\n');
                    continue;
                }
            }
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    fn writes(&self, key: &str) -> bool {
        self.keys.iter().any(|(written, _)| written == key)
            || key == ELSEWHERE_KEY && self.has_clinvar()
            || key == WARNINGS_KEY && !self.fields.is_empty()
    }

    /// Add a row to `out`. There is an answer for each allele if there is a filter. If a value of an
    /// earlier lookup stays, so does what was said about it.
    pub fn line(
        &self,
        header: &Header,
        row: &Row<'_>,
        answers: Option<&[Answer]>,
        outcomes: &[&Outcome],
        out: &mut String,
    ) {
        out.push_str(row.prefix);
        out.push('\t');
        if self.keys.is_empty() {
            out.push_str(row.info);
        } else {
            let start = out.len();
            let (mut earlier, mut has_earlier) = ("", false);
            for entry in row.info.split(';') {
                let (key, value) = entry.split_once('=').unwrap_or((entry, ""));
                if key == WARNINGS_KEY && !header.has_other_warnings() {
                    earlier = value;
                }
                if matches!(entry, "" | ".") || self.writes(key) {
                    continue;
                }
                has_earlier |= QUALIFIED.iter().any(|part| key.starts_with(part));
                separate(out, start, ';');
                out.push_str(entry);
            }
            for (index, (key, _)) in self.keys.iter().enumerate() {
                separate(out, start, ';');
                out.push_str(key);
                out.push('=');
                // The fields come last, after the filter's answer and the status.
                let field = (index + self.fields.len())
                    .checked_sub(self.keys.len())
                    .and_then(|index| self.fields.get(index));
                let start = out.len();
                for (place, outcome) in outcomes.iter().enumerate() {
                    separate(out, start, ',');
                    let answer = answers.and_then(|answers| answers.get(place));
                    write_value(key, field, answer, outcome, out);
                }
            }
            let elsewhere = outcomes.iter().map(|outcome| {
                let clinvar = outcome.reply()?.clinvar.as_ref()?;
                clinvar.elsewhere().map(|said| encoded(&said))
            });
            write_if_any(ELSEWHERE_KEY, elsewhere, out);
            let earlier = if has_earlier { earlier } else { "" };
            let mut earlier = earlier.splitn(outcomes.len(), ',');
            let warnings = outcomes.iter().map(|outcome| {
                let earlier = earlier.next().filter(|text| *text != ".");
                let new = outcome.reply().map(|reply| reply.notes_on(Way::File));
                let new = new.into_iter().flatten().map(|one| encoded(&one.text));
                let said = joined(earlier.unwrap_or_default(), new);
                (!said.is_empty()).then_some(said)
            });
            write_if_any(WARNINGS_KEY, warnings, out);
        }
        if let Some(tail) = row.tail {
            out.push('\t');
            out.push_str(tail);
        }
        out.push('\n');
    }
}

/// What was said before with the new sentences behind it, each once. All are encoded.
fn joined(earlier: &str, new: impl Iterator<Item = String>) -> String {
    const SPACE: &str = "%20";
    let mut said = earlier.to_owned();
    for one in new {
        let has = format!("{SPACE}{said}{SPACE}").contains(&format!("{SPACE}{one}{SPACE}"));
        if !has {
            if !said.is_empty() {
                said.push_str(SPACE);
            }
            said.push_str(&one);
        }
    }
    said
}

/// A field that only a row has where something is to say about one of its alleles. The texts are encoded.
fn write_if_any(key: &str, said: impl Iterator<Item = Option<String>>, out: &mut String) {
    let said: Vec<_> = said.collect();
    if said.iter().all(Option::is_none) {
        return;
    }
    let _ = write!(out, ";{key}=");
    let start = out.len();
    for said in said {
        separate(out, start, ',');
        out.push_str(said.as_deref().unwrap_or("."));
    }
}

fn write_value(
    key: &str,
    field: Option<&String>,
    answer: Option<&Answer>,
    outcome: &Outcome,
    out: &mut String,
) {
    match key {
        MATCHED_KEY => {
            out.push(match answer {
                Some(Answer::Yes) => '1',
                Some(Answer::No) => '0',
                Some(Answer::Unknown) | None => '.',
            });
        }
        STATUS_KEY => {
            out.push_str(outcome.status());
            if let Outcome::Error { error, .. } = outcome {
                out.push(':');
                percent_encode_vcf(&error.code, out);
            }
        }
        _ => match (outcome, field) {
            (Outcome::Ok { result }, Some(field)) => {
                out.push_str(&format_field_value(result, field));
            }
            _ => out.push('.'),
        },
    }
}

fn info_key_for_field(field: &str) -> String {
    format!("HGVS_{}", field.replace('.', "_"))
}

fn meta_info_id(line: &str) -> Option<&str> {
    let inner = line
        .strip_prefix("##INFO=<")
        .and_then(|rest| rest.strip_suffix('>'))?;
    meta_fields(inner)
        .into_iter()
        .find_map(|(key, value)| (key == "ID").then_some(value))
}

fn info_description_for_field(field: &str) -> String {
    match field {
        "more" => "Additional fields and data releases from hgvs as percent-encoded JSON".to_owned(),
        "names" => {
            "Transcript names from hgvs (gene&transcript&hgvs_c&hgvs_p); '|' separates transcripts"
                .to_owned()
        }
        "names.hgvs_c" => {
            "Transcript HGVS descriptions from hgvs (names.hgvs_c); '|' separates transcripts"
                .to_owned()
        }
        "names.protein" | "names.protein.hgvs_p" => {
            "Protein HGVS predictions from hgvs; '|' separates transcripts".to_owned()
        }
        "names.so_terms" => {
            "Sequence Ontology terms from hgvs (names.so_terms); '|' separates transcripts and '&' separates terms for one transcript"
                .to_owned()
        }
        "clinvar" | "clinvar.records" => {
            "ClinVar records from hgvs; '|' separates records in ascending VariationID order"
                .to_owned()
        }
        "clinvar.records.variant_id" => {
            "ClinVar VariationIDs from hgvs (clinvar.records.variant_id); '|' separates records for one allele"
                .to_owned()
        }
        "clinvar.records.classifications" => {
            "ClinVar classifications from hgvs (kind:text, and behind the text of a tumor tier what it is about); '|' separates records (empty when a record has none) and '&' separates classifications within one record"
                .to_owned()
        }
        "clinvar.records.classifications.kind"
        | "clinvar.records.classifications.text"
        | "clinvar.records.classifications.review_status" => format!(
            "Requested field {field} from hgvs; '|' separates records and '&' separates classifications within one record"
        ),
        "gnomad.warnings" => {
            "gnomAD's own doubts about the reading, from hgvs (gnomad.warnings); '|' separates several"
                .to_owned()
        }
        _ if field.starts_with("gnomad.") => {
            format!("Requested field {field} from hgvs, for gnomAD's exomes")
        }
        _ => format!(
            "Requested field {field} from hgvs; '|' separates several values for one allele"
        ),
    }
}

/// The INFO keys that are written, with their header lines.
fn info_keys(filtered: bool, fields: Option<&[String]>) -> Vec<(String, String)> {
    let mut keys = Vec::new();
    let mut add = |key: String, kind: &str, meaning: &str| {
        let line = format!("##INFO=<ID={key},Number=A,Type={kind},Description=\"{meaning}\">");
        keys.push((key, line));
    };
    if filtered {
        let meaning = "1 if the allele meets the hgvs filter, 0 if not, '.' if a value the filter needs is missing";
        add(MATCHED_KEY.to_owned(), "Integer", meaning);
    }
    if let Some(fields) = fields {
        let meaning =
            "Per-allele lookup status from hgvs (ok, error with its code, or not_looked_up)";
        add(STATUS_KEY.to_owned(), "String", meaning);
        for field in fields {
            add(
                info_key_for_field(field),
                "String",
                &info_description_for_field(field),
            );
        }
    }
    keys
}

/// Whether an INFO line of the header with the name of ours describes another field.
pub(super) fn describes_other_warnings(fields: &[(&str, &str)]) -> bool {
    let is_ours = || {
        let line = WARNINGS_LINE.strip_prefix("##INFO=<");
        let ours = line.and_then(|line| line.strip_suffix('>'));
        let ours = meta_fields(ours.unwrap_or_default());
        ours.iter().all(|field| fields.contains(field))
    };
    fields.contains(&("ID", WARNINGS_KEY)) && !is_ours()
}

fn encoded(text: &str) -> String {
    let mut out = String::new();
    percent_encode_vcf(text, &mut out);
    out
}

/// Encode what would end the value, and every sign that steers a terminal.
pub(super) fn percent_encode_vcf(raw: &str, out: &mut String) {
    for ch in raw.chars() {
        let is_mark = matches!(ch, '%' | ',' | ';' | '=' | '|' | '&');
        if is_mark || ch.is_whitespace() || ch.is_control() {
            let mut bytes = [0u8; 4];
            for &byte in ch.encode_utf8(&mut bytes).as_bytes() {
                let _ = write!(out, "%{byte:02X}");
            }
        } else {
            out.push(ch);
        }
    }
}

fn vcf_clinvar_classifications(records: &[ClinVarRecord]) -> String {
    join_clinvar_classifications(records, |entry, out| {
        percent_encode_vcf(&entry.kind, out);
        out.push(':');
        if entry.text.is_some() {
            // One tier can stand for response to a drug or for resistance.
            percent_encode_vcf(&entry.summary(), out);
        }
        true
    })
}

fn vcf_clinvar_kind(records: &[ClinVarRecord]) -> String {
    join_clinvar_classifications(records, |entry, out| {
        percent_encode_vcf(&entry.kind, out);
        !entry.kind.is_empty()
    })
}

fn vcf_clinvar_text(records: &[ClinVarRecord]) -> String {
    join_clinvar_classifications(records, |entry, out| {
        if let Some(text) = &entry.text {
            percent_encode_vcf(&entry.summary(), out);
            !text.is_empty()
        } else {
            false
        }
    })
}

fn vcf_clinvar_review_status(records: &[ClinVarRecord]) -> String {
    join_clinvar_classifications(records, |entry, out| {
        if let Some(review) = &entry.review_status {
            percent_encode_vcf(review, out);
            !review.is_empty()
        } else {
            false
        }
    })
}

type ClinVarFieldFn = fn(&[ClinVarRecord]) -> String;

const CLINVAR_VCF_FIELDS: &[(&str, ClinVarFieldFn)] = &[
    ("clinvar", join_clinvar_ids),
    ("clinvar.records", join_clinvar_ids),
    ("clinvar.records.variant_id", join_clinvar_ids),
    (
        "clinvar.records.classifications",
        vcf_clinvar_classifications,
    ),
    ("clinvar.records.classifications.kind", vcf_clinvar_kind),
    ("clinvar.records.classifications.text", vcf_clinvar_text),
    (
        "clinvar.records.classifications.review_status",
        vcf_clinvar_review_status,
    ),
];

fn format_clinvar_vcf(clinvar: Option<&ClinVar>, field: &str, out: &mut String) {
    if field == "clinvar.listed_by_name" {
        if let Some(found) = clinvar {
            percent_encode_vcf(&found.listed_in_full().join(" "), out);
        }
        return;
    }
    let Some(ClinVar::Records { records, .. }) = clinvar else {
        return;
    };
    if field == "clinvar.records.somatic_only" {
        write_slots(
            records,
            |record, slot| {
                write_opt_encoded(
                    record.somatic_only.as_ref().map(|s| s.message.as_str()),
                    slot,
                )
            },
            out,
        );
    } else if let Some(&(_, format_fn)) =
        CLINVAR_VCF_FIELDS.iter().find(|&&(path, _)| path == field)
    {
        out.push_str(&format_fn(records));
    }
}

fn write_opt_encoded(value: Option<&str>, out: &mut String) -> bool {
    let Some(text) = value else {
        return false;
    };
    percent_encode_vcf(text, out);
    !text.is_empty()
}

fn vcf_name_summary(row: &TranscriptName, out: &mut String) -> bool {
    percent_encode_vcf(&row.gene, out);
    out.push('&');
    percent_encode_vcf(&row.transcript, out);
    out.push('&');
    if let Some(hgvs_c) = &row.hgvs_c {
        percent_encode_vcf(hgvs_c, out);
    }
    out.push('&');
    if let Some(hgvs_p) = row.protein.as_ref().and_then(|p| p.hgvs_p.as_deref()) {
        percent_encode_vcf(hgvs_p, out);
    }
    true
}

// An empty list still counts as an answer, so its slot stays when no transcript has a term.
fn vcf_name_so_terms(row: &TranscriptName, out: &mut String) -> bool {
    let Some(terms) = &row.so_terms else {
        return false;
    };
    for (idx, term) in terms.iter().enumerate() {
        if idx > 0 {
            out.push('&');
        }
        percent_encode_vcf(term, out);
    }
    true
}

fn vcf_name_location(row: &TranscriptName, out: &mut String) -> bool {
    let Some(loc) = &row.location else {
        return false;
    };
    match (loc.region, loc.number, loc.total) {
        (Some(region), Some(number), Some(total)) => {
            let _ = write!(out, "{region}:{number}/{total}");
            true
        }
        (Some(region), Some(number), None) => {
            let _ = write!(out, "{region}:{number}");
            true
        }
        (Some(region), None, Some(total)) => {
            let _ = write!(out, "{region}:/{total}");
            true
        }
        (Some(region), None, None) => {
            let _ = write!(out, "{region}");
            true
        }
        (None, Some(number), Some(total)) => {
            let _ = write!(out, "{number}/{total}");
            true
        }
        (None, Some(number), None) => {
            let _ = write!(out, "{number}");
            true
        }
        (None, None, Some(total)) => {
            let _ = write!(out, "/{total}");
            true
        }
        (None, None, None) => false,
    }
}

type NameFieldFn = fn(&TranscriptName, &mut String) -> bool;

const NAME_VCF_FIELDS: &[(&str, NameFieldFn)] = &[
    ("names", vcf_name_summary),
    ("names.transcript", |row, out| {
        write_opt_encoded(Some(&row.transcript), out)
    }),
    ("names.catalog", |row, out| {
        write_opt_encoded(row.catalog.as_deref(), out)
    }),
    ("names.gene", |row, out| {
        write_opt_encoded(Some(&row.gene), out)
    }),
    ("names.gene_today", |row, out| {
        write_opt_encoded(row.gene_today.as_deref(), out)
    }),
    ("names.from_splice_site", |row, out| {
        row.from_splice_site.is_some_and(|n| {
            let _ = write!(out, "{n}");
            true
        })
    }),
    ("names.strand", |row, out| {
        row.strand.is_some_and(|s| {
            let _ = write!(out, "{s}");
            true
        })
    }),
    ("names.canonical", |row, out| {
        out.push_str(if row.canonical { "true" } else { "false" });
        true
    }),
    ("names.label", |row, out| {
        write_opt_encoded(row.label.as_deref(), out)
    }),
    ("names.mane_ensembl", |row, out| {
        write_opt_encoded(row.mane_ensembl.as_deref(), out)
    }),
    ("names.chosen_version", |row, out| {
        write_opt_encoded(row.chosen_version.as_deref(), out)
    }),
    ("names.hgvs_c", |row, out| {
        write_opt_encoded(row.hgvs_c.as_deref(), out)
    }),
    ("names.protein", |row, out| {
        write_opt_encoded(row.protein.as_ref().and_then(|p| p.hgvs_p.as_deref()), out)
    }),
    ("names.protein.prediction", |row, out| {
        row.protein.as_ref().is_some_and(|p| {
            let _ = write!(out, "{}", p.prediction);
            true
        })
    }),
    ("names.protein.hgvs_p", |row, out| {
        write_opt_encoded(row.protein.as_ref().and_then(|p| p.hgvs_p.as_deref()), out)
    }),
    ("names.consequence", |row, out| {
        write_opt_encoded(row.consequence.as_deref(), out)
    }),
    ("names.so_terms", vcf_name_so_terms),
    ("names.location", vcf_name_location),
    ("names.location.region", |row, out| {
        row.location
            .as_ref()
            .and_then(|l| l.region)
            .is_some_and(|r| {
                let _ = write!(out, "{r}");
                true
            })
    }),
    ("names.location.number", |row, out| {
        row.location
            .as_ref()
            .and_then(|l| l.number)
            .is_some_and(|n| {
                let _ = write!(out, "{n}");
                true
            })
    }),
    ("names.location.total", |row, out| {
        row.location
            .as_ref()
            .and_then(|l| l.total)
            .is_some_and(|t| {
                let _ = write!(out, "{t}");
                true
            })
    }),
];

fn format_names_vcf(result: &AnnotationResult, field: &str, out: &mut String) {
    let Some(names) = &result.names else {
        return;
    };
    let Some(&(_, write_slot)) = NAME_VCF_FIELDS.iter().find(|&&(path, _)| path == field) else {
        return;
    };
    write_slots(names, write_slot, out);
}

fn write_slots<T>(rows: &[T], write_slot: fn(&T, &mut String) -> bool, out: &mut String) {
    let mut has_any = false;
    for (idx, row) in rows.iter().enumerate() {
        if idx > 0 {
            out.push('|');
        }
        has_any |= write_slot(row, out);
    }
    if !has_any {
        out.clear();
    }
}

fn format_field_value(result: &AnnotationResult, field: &str) -> String {
    let mut encoded = String::new();
    if field == "more" {
        let mut values = result.unknown();
        values.insert("releases".into(), serde_json::json!(result.releases));
        return self::encoded(&json_text(values));
    }
    if field.starts_with("clinvar") {
        format_clinvar_vcf(result.clinvar.as_ref(), field, &mut encoded);
    } else if field.starts_with("names") {
        format_names_vcf(result, field, &mut encoded);
    } else if field == "hgvs_g" {
        percent_encode_vcf(&result.hgvs_g, &mut encoded);
    } else if field == "address" {
        percent_encode_vcf(result.address.as_deref().unwrap_or_default(), &mut encoded);
    } else if let Some(gnomad) = &result.gnomad {
        let cell = gnomad_cell(gnomad, field).unwrap_or_default();
        for (idx, part) in cell.split('|').enumerate() {
            if idx > 0 {
                encoded.push('|');
            }
            percent_encode_vcf(part, &mut encoded);
        }
    }
    if encoded.is_empty() {
        ".".to_owned()
    } else {
        encoded
    }
}

/// Put `mark` before the next entry of a list that began at `start`.
fn separate(out: &mut String, start: usize, mark: char) {
    if out.len() > start {
        out.push(mark);
    }
}
