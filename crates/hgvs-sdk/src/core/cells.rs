//! The cells of a table of results. A cell never holds a tab or a line break.

pub use super::words::is_harmful;
use super::{
    AnnotationResult, ClinVar, ClinVarClassification, ClinVarRecord, Gnomad, NameLocation, Problem,
    TranscriptName, wants_path,
};
use super::{NEW_TERM, UPDATE, annotate::is_part, info::is_unsafe};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;

const ANNOTATE_NAME_COLUMNS: &[&str] = &[
    "transcript",
    "catalog",
    "gene",
    "strand",
    "canonical",
    "label",
    "mane_ensembl",
    "chosen_version",
    "hgvs_c",
    "protein.prediction",
    "protein.hgvs_p",
    "location.region",
    "location.number",
    "location.total",
    "name.error_code",
    "name.error_message",
    "names_available",
    "genes_without_canonical",
    "consequence",
    "so_terms",
];

const ANNOTATE_CLINVAR_COLUMNS: &[&str] = &[
    "clinvar.status",
    "clinvar.records.variant_id",
    "clinvar.records.classifications",
    "clinvar.records.classifications.review_status",
    "clinvar.records.classifications.statements",
];

// Its groups have no place in a table.
const ANNOTATE_GNOMAD_COLUMNS: &[&str] = &[
    "gnomad.status",
    "gnomad.reason",
    "gnomad.allele_count",
    "gnomad.allele_number",
    "gnomad.frequency",
    "gnomad.homozygotes",
    "gnomad.hemizygotes",
    "gnomad.warnings",
];

/// The text as one cell. A tab or a line break becomes a space, and so does any other sign that steers
/// a terminal.
pub fn sanitize(value: &str) -> String {
    if !value.contains(char::is_control) {
        return value.to_owned();
    }
    value.replace("\r\n", " ").replace(char::is_control, " ")
}

/// The text a saved cell holds before escaping it for a spreadsheet.
pub(super) fn unquoted(value: &str) -> String {
    sanitize(value).replace(is_unsafe, " ")
}

/// A text from a file as one cell. It can't run as a formula in a spreadsheet, and a quote at its
/// start can't take the cells behind it along. A number stays one.
pub fn inert(value: &str) -> String {
    let mut cell = unquoted(value);
    let is_number = cell.parse::<f64>().is_ok() || matches!(cell.as_str(), "+" | "-");
    if cell.starts_with(['=', '+', '-', '@', '"']) && !is_number {
        cell.insert(0, '\'');
    }
    cell
}

/// Several texts in one cell.
pub fn joined<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    let mut joined = String::new();
    for (idx, item) in items.into_iter().enumerate() {
        if idx > 0 {
            joined.push('|');
        }
        joined.push_str(&sanitize(item));
    }
    joined
}

/// The releases of the data that an answer comes from.
pub fn releases<'a>(releases: impl IntoIterator<Item = (&'a String, &'a String)>) -> String {
    let mut out = String::new();
    for (idx, (source, release)) in releases.into_iter().enumerate() {
        if idx > 0 {
            out.push('|');
        }
        out.push_str(&sanitize(source));
        out.push('=');
        out.push_str(&sanitize(release));
    }
    out
}

/// The same for a table of answers, which names no part that this version doesn't know.
pub fn known_releases(all: &BTreeMap<String, String>) -> String {
    releases(all.iter().filter(|(part, _)| is_part(part)))
}

/// The region, the number and the total of a location.
pub fn location(location: Option<&NameLocation>) -> [String; 3] {
    [
        location
            .and_then(|l| l.region)
            .map(|r| r.to_string())
            .unwrap_or_default(),
        location
            .and_then(|l| l.number)
            .map(|n| n.to_string())
            .unwrap_or_default(),
        location
            .and_then(|l| l.total)
            .map(|t| t.to_string())
            .unwrap_or_default(),
    ]
}

/// The text with its control characters written out.
pub fn escaped(text: &str) -> String {
    let quoted = format!("{text:?}");
    quoted
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(&quoted)
        .to_owned()
}

/// The unknown fields of an answer as [`json_text`], or an empty text when there are none.
pub fn unknown_text(unknown: serde_json::Map<String, serde_json::Value>) -> String {
    if unknown.is_empty() {
        return String::new();
    }
    json_text(unknown)
}

/// Fields as JSON on one line, with the characters that a terminal can't show written out. It stays JSON.
pub fn json_text(fields: serde_json::Map<String, serde_json::Value>) -> String {
    value_text(serde_json::Value::Object(fields))
}

fn value_text(value: serde_json::Value) -> String {
    let mut text = String::new();
    for sign in value.to_string().chars() {
        if matches!(sign, '"' | '\'' | '\\') || sign.escape_debug().count() == 1 {
            text.push(sign);
            continue;
        }
        for unit in sign.encode_utf16(&mut [0; 2]) {
            let _ = write!(text, "\\u{unit:04x}");
        }
    }
    text
}

/// The service's message. When only the details say which limit it means, the limit comes after it.
pub fn problem(error: &Problem) -> Cow<'_, str> {
    let detail = |name| error.details.as_ref().and_then(|details| details.get(name));
    let limit = detail("limit").and_then(serde_json::Value::as_u64);
    let dimension = detail("dimension").and_then(serde_json::Value::as_str);
    let states = |limit: u64| {
        let not_in_number = |c: char| !c.is_ascii_digit() && c != ',';
        let mut numbers = error.message.split(not_in_number);
        numbers.any(|number| number.replace(',', "") == limit.to_string())
    };
    match (dimension, limit) {
        (Some(name), Some(limit)) if !states(limit) => {
            let name = escaped(name);
            format!("{} The limit is {limit} ({name}).", error.message).into()
        }
        _ => error.message.as_str().into(),
    }
}

/// The `columns` cells of a line for an input that was refused.
pub fn error(input: &str, columns: usize, error: &Problem) -> Vec<String> {
    let mut cells = vec![inert(input), "error".to_owned()];
    cells.resize(columns.saturating_sub(2).max(2), String::new());
    cells.extend([sanitize(&error.code), sanitize(&problem(error))]);
    cells
}

pub(super) fn join_clinvar_ids(records: &[ClinVarRecord]) -> String {
    let mut out = String::new();
    for (idx, record) in records.iter().enumerate() {
        if idx > 0 {
            out.push('|');
        }
        let _ = write!(out, "{}", record.variant_id);
    }
    out
}

pub(super) fn join_clinvar_classifications(
    records: &[ClinVarRecord],
    mut write_entry: impl FnMut(&ClinVarClassification, &mut String) -> bool,
) -> String {
    let mut out = String::new();
    let mut has_any = false;
    for (rec_idx, record) in records.iter().enumerate() {
        if rec_idx > 0 {
            out.push('|');
        }
        if let Some(entries) = &record.classifications {
            for (entry_idx, entry) in entries.iter().enumerate() {
                if entry_idx > 0 {
                    out.push('&');
                }
                has_any |= write_entry(entry, &mut out);
            }
        }
    }
    if has_any { out } else { String::new() }
}

/// The status, the ids, the classifications, the review statuses and what the tumor tiers of a
/// ClinVar result are about.
pub fn clinvar(clinvar: Option<&ClinVar>) -> [String; 5] {
    match clinvar {
        Some(ClinVar::Records { records, .. }) => {
            let ids = join_clinvar_ids(records);
            let classes = join_clinvar_classifications(records, |entry, out| {
                out.push_str(&sanitize(&entry.kind));
                out.push(':');
                if let Some(text) = &entry.text {
                    out.push_str(&sanitize(text));
                }
                true
            });
            let reviews = join_clinvar_classifications(records, |entry, out| {
                if let Some(review) = &entry.review_status {
                    out.push_str(&sanitize(review));
                    !review.is_empty()
                } else {
                    false
                }
            });
            let uses = join_clinvar_classifications(records, |entry, out| {
                let about = entry.about().unwrap_or_default();
                out.push_str(&sanitize(&about));
                !about.is_empty()
            });
            [String::new(), ids, classes, reviews, uses]
        }
        Some(found @ ClinVar::Empty { .. }) => {
            let status = found
                .elsewhere()
                .map_or_else(|| "no_match".to_owned(), |said| sanitize(&said));
            let [ids, classes, reviews, uses] = Default::default();
            [status, ids, classes, reviews, uses]
        }
        None => Default::default(),
    }
}

/// The text of the field at `path`, or none for a field that is missing or has no place in a cell.
pub(super) fn gnomad_cell(gnomad: &Gnomad, path: &str) -> Option<String> {
    let number = |value: Option<u64>| value.map(|value| value.to_string());
    match path {
        "gnomad.status" => Some(gnomad.status.to_string()),
        "gnomad.reason" => gnomad.reason.clone(),
        "gnomad.allele_count" => number(gnomad.allele_count),
        "gnomad.allele_number" => number(gnomad.allele_number),
        "gnomad.frequency" => gnomad.frequency.map(|share| share.to_string()),
        "gnomad.homozygotes" => number(gnomad.homozygotes),
        "gnomad.hemizygotes" => number(gnomad.hemizygotes),
        "gnomad.warnings" => {
            let warnings = gnomad.warnings.as_deref()?;
            Some(joined(warnings.iter().map(String::as_str)))
        }
        _ => None,
    }
}

/// Every reply has an address, so a table shows it only to those who ask.
fn asks_address(fields: &[String]) -> bool {
    fields.iter().any(|field| field == "address")
}

/// Keep the old columns for selections the client already understands.
pub(super) fn needs_more(fields: &[String]) -> bool {
    fields
        .iter()
        .any(|field| !super::VALID_FIELDS.contains(&field.as_str()))
}

impl AnnotationResult {
    /// A line per additional source. Keep lists and nested evidence together.
    #[doc(hidden)]
    pub fn additional_lines(&self, fields: &[String]) -> Vec<String> {
        let extra = needs_more(fields);
        if !extra && self.more.keys().all(|key| !self.releases.contains_key(key)) {
            return Vec::new();
        }
        self.unknown()
            .into_iter()
            .filter_map(|(name, value)| {
                let release = self.releases.get(&name);
                if !extra && release.is_none() {
                    return None;
                }
                let date = release.map_or_else(String::new, |date| format!(" {}", escaped(date)));
                let mut line = format!("{}{date}", escaped(&name));
                match value {
                    serde_json::Value::Object(values) if !values.is_empty() => {
                        for (key, value) in values {
                            let _ = write!(line, "\t{} {}", escaped(&key), value_text(value));
                        }
                    }
                    value => {
                        let _ = write!(line, "\t{}", value_text(value));
                    }
                }
                Some(line)
            })
            .collect()
    }

    /// The headers of the table for a request for these fields.
    pub fn table_header(fields: &[String]) -> Vec<&'static str> {
        let mut columns = vec!["input", "status", "assembly", "canonical_set", "hgvs_g"];
        if asks_address(fields) {
            columns.push("address");
        }
        if wants_path(fields, "names") {
            columns.extend_from_slice(ANNOTATE_NAME_COLUMNS);
        }
        if wants_path(fields, "clinvar") {
            columns.extend_from_slice(ANNOTATE_CLINVAR_COLUMNS);
        }
        if wants_path(fields, "gnomad") {
            columns.extend_from_slice(ANNOTATE_GNOMAD_COLUMNS);
        }
        if needs_more(fields) {
            columns.push("more");
        }
        columns.extend_from_slice(&["releases", "error_code", "error_message"]);
        columns
    }

    /// The cells of each line of that table: one line for each transcript, or a single one.
    pub fn table_lines(&self, fields: &[String]) -> Vec<Vec<String>> {
        let names = self.names.as_deref().unwrap_or_default();
        if names.is_empty() {
            return vec![self.table_line(fields, None)];
        }
        let lines = names.iter().map(|name| self.table_line(fields, Some(name)));
        lines.collect()
    }

    fn table_extras(&self, fields: &[String]) -> (Option<String>, String) {
        let more = needs_more(fields).then(|| unknown_text(self.unknown()));
        let releases = if more.is_some() {
            releases(&self.releases)
        } else {
            known_releases(&self.releases)
        };
        (more, releases)
    }

    fn transcript_summary(&self) -> (String, String) {
        let names_avail = self
            .names_available
            .map(|n| n.to_string())
            .unwrap_or_default();
        let missing_genes = self
            .genes_without_canonical
            .as_deref()
            .map(|genes| joined(genes.iter().map(String::as_str)))
            .unwrap_or_default();
        (names_avail, missing_genes)
    }

    fn table_line(&self, fields: &[String], name: Option<&TranscriptName>) -> Vec<String> {
        let want_names = wants_path(fields, "names");
        let want_clinvar = wants_path(fields, "clinvar");
        let canonical_set = self.canonical_set.as_deref().unwrap_or("");
        let (more, releases) = self.table_extras(fields);
        let (names_avail, missing_genes) = self.transcript_summary();
        let strand = name
            .and_then(|r| r.strand)
            .map(|s| s.to_string())
            .unwrap_or_default();
        let canonical = name.map_or("", |r| if r.canonical { "true" } else { "false" });
        let pred = name
            .and_then(|r| r.protein.as_ref())
            .map(|p| p.prediction.to_string())
            .unwrap_or_default();
        let so_terms = name
            .and_then(|r| r.so_terms.as_deref())
            .map(|terms| joined(terms.iter().map(String::as_str)))
            .unwrap_or_default();
        let [loc_region, loc_num, loc_total] = location(name.and_then(|r| r.location.as_ref()));
        let [cv_status, cv_ids, cv_classes, cv_reviews, cv_uses] = clinvar(self.clinvar.as_ref());

        let mut cells: Vec<&str> = Vec::with_capacity(32);
        cells.extend_from_slice(&[
            &self.input,
            "ok",
            &self.assembly,
            canonical_set,
            &self.hgvs_g,
        ]);
        if asks_address(fields) {
            cells.push(self.address.as_deref().unwrap_or(""));
        }
        if want_names {
            cells.extend_from_slice(&[
                name.map_or("", |r| r.transcript.as_str()),
                name.and_then(|r| r.catalog.as_deref()).unwrap_or(""),
                name.map_or("", |r| r.gene.as_str()),
                &strand,
                canonical,
                name.and_then(|r| r.label.as_deref()).unwrap_or(""),
                name.and_then(|r| r.mane_ensembl.as_deref()).unwrap_or(""),
                name.and_then(|r| r.chosen_version.as_deref()).unwrap_or(""),
                name.and_then(|r| r.hgvs_c.as_deref()).unwrap_or(""),
                &pred,
                name.and_then(|r| r.protein.as_ref())
                    .and_then(|p| p.hgvs_p.as_deref())
                    .unwrap_or(""),
                &loc_region,
                &loc_num,
                &loc_total,
                name.and_then(|r| r.error.as_ref())
                    .map_or("", |e| e.code.as_str()),
                name.and_then(|r| r.error.as_ref())
                    .map_or("", |e| e.message.as_str()),
                &names_avail,
                &missing_genes,
                name.and_then(|r| r.consequence.as_deref()).unwrap_or(""),
                &so_terms,
            ]);
        }
        if want_clinvar {
            cells.extend_from_slice(&[&cv_status, &cv_ids, &cv_classes, &cv_reviews, &cv_uses]);
        }
        let gnomad: Vec<_> = ANNOTATE_GNOMAD_COLUMNS
            .iter()
            .map(|path| gnomad_cell(self.gnomad.as_deref()?, path))
            .map(Option::unwrap_or_default)
            .collect();
        if wants_path(fields, "gnomad") {
            cells.extend(gnomad.iter().map(String::as_str));
        }
        if let Some(more) = &more {
            cells.push(more);
        }
        cells.extend_from_slice(&[&releases, "", ""]);
        cells.into_iter().map(sanitize).collect()
    }
}

/// A message without its advice to update the program, for a web page, where nobody can.
pub fn without_update(message: &str) -> &str {
    let advice = [UPDATE, NEW_TERM].into_iter();
    let mut rest = advice.filter_map(|advice| message.strip_suffix(advice));
    rest.next().unwrap_or(message).trim_end()
}
