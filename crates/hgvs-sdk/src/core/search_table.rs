//! A search as a table: a row for each candidate, with the name as it was typed in every row.

use super::{
    AlsoListed, CanonicalHas, ClinVar, DnaChange, OlderCount, Reading, SearchKind, SearchResult,
    TranscriptName, cells,
};

const COLUMNS: &[&str] = &[
    "input",
    "status",
    "assembly",
    "canonical_set",
    "kind",
    "means",
    "gene",
    "transcript",
    "canonical",
    "hgvs_c",
    "hgvs_p",
    "hgvs_g",
    "hgvs_g_on_y",
    "hgvs_g.error_code",
    "hgvs_g.error_message",
    "bases_changed",
    "bases_in_reference",
    "fits_canonical",
    "canonical_has.transcript",
    "canonical_has.amino_acid",
    "older_count",
    "also_listed.name",
    "also_listed.variant",
    "also_listed.protein",
    "also_listed.clinvar.records.variant_id",
    "also_listed.clinvar.records.classifications",
    "also_listed.clinvar.records.classifications.review_status",
    "clinvar.status",
    "clinvar.records.variant_id",
    "clinvar.records.classifications",
    "clinvar.records.classifications.review_status",
    "clinvar.records.classifications.statements",
    "clinvar.records.submission_count",
    "read_as.name",
    "read_as.assembly",
    "read_as.assembly_from",
    "read_as.chose_default_transcript",
    "read_as.other_places.count",
    "read_as.other_places.first.name",
    "read_as.other_places.first.hgvs_g",
    "read_as.other_places.first.classification",
    "read_as.protein_agrees",
    "read_as.rsid_agrees",
    "read_as.also_fits",
    "read_as.not_compared",
    "read_as.old_name",
    "read_as.by_todays_numbers",
    "more",
    "note",
    "releases",
    "error_code",
    "error_message",
];

/// The candidates for one meaning of a name.
#[derive(Clone, Copy, Debug)]
pub struct Candidates<'a> {
    /// What the unclear part of the name means here. Empty when the name has one meaning.
    pub means: &'a str,
    /// The name with only this meaning. Empty when the name has one meaning.
    pub variant: &'a str,
    /// How many amino acids the count of the name leaves out, when it isn't today's.
    pub left_out: Option<u32>,
    /// The name as ClinVar lists it for this change, when its count isn't today's.
    pub clinvar_lists: Option<&'a str>,
    /// Whether today's number was typed too, as in `A4V (p.Ala5Val)`.
    pub is_beside: bool,
    /// Gene symbol, or empty.
    pub gene: &'a str,
    /// Today's symbol for this gene, if different.
    pub gene_today: Option<&'a str>,
    /// Whether the name fits on the gene's default transcript.
    pub fits_canonical: Option<bool>,
    /// What the default transcript has there, when the name doesn't fit on it.
    pub canonical_has: Option<&'a CanonicalHas>,
    /// What a paper with an older count may mean.
    pub older_count: &'a [OlderCount],
    /// Other variants that ClinVar lists under this name.
    pub also_listed: &'a [AlsoListed],
    /// The DNA changes.
    pub changes: &'a [DnaChange],
}

fn said(answer: Option<bool>) -> String {
    answer.map(|answer| answer.to_string()).unwrap_or_default()
}

fn number(count: Option<u32>) -> String {
    count.map(|count| count.to_string()).unwrap_or_default()
}

/// Whether a text has the number of a name such as `SOD1 A5V`. A gene can hold a number too.
fn has_number(text: &str, name: &str) -> bool {
    fn digits(word: &str) -> &str {
        word.trim_matches(|c: char| !c.is_ascii_digit())
    }
    let (gene, change) = name.rsplit_once(' ').unwrap_or(("", name));
    let mut words = text.split(|c: char| !c.is_ascii_alphanumeric());
    words.any(|word| !word.eq_ignore_ascii_case(gene) && digits(word) == digits(change))
}

/// One row by its columns. A column without a value stays empty.
#[derive(Default)]
struct Line(Vec<(&'static str, String)>);

fn other_warnings(others: &[AlsoListed]) -> impl Iterator<Item = String> {
    others
        .iter()
        .flat_map(|other| other.clinvar.iter().flat_map(ClinVar::tumor_notes))
}

impl Line {
    fn cells(&self) -> Vec<String> {
        let cell = |column: &&str| {
            let set = self.0.iter().find(|(name, _)| name == column);
            set.map(|(_, cell)| cells::sanitize(cell))
                .unwrap_or_default()
        };
        COLUMNS.iter().map(cell).collect()
    }

    /// The other variants with this name, `|` between them.
    fn also_listed(&mut self, others: &[AlsoListed]) {
        let all = |text: fn(&AlsoListed) -> Option<&String>| {
            let texts = others
                .iter()
                .map(|other| text(other).map_or("", String::as_str));
            cells::joined(texts)
        };
        let records = others
            .iter()
            .map(|other| cells::clinvar(other.clinvar.as_ref()));
        let [mut ids, mut classes, mut reviews] = [(); 3].map(|()| Vec::new());
        for [_, id, class, review, _] in records {
            ids.push(id);
            classes.push(class);
            reviews.push(review);
        }
        self.0.extend([
            ("also_listed.name", all(|other| Some(&other.name))),
            ("also_listed.variant", all(|other| Some(&other.variant))),
            ("also_listed.protein", all(|other| other.protein.as_ref())),
            ("also_listed.clinvar.records.variant_id", ids.join("|")),
            (
                "also_listed.clinvar.records.classifications",
                classes.join("|"),
            ),
            (
                "also_listed.clinvar.records.classifications.review_status",
                reviews.join("|"),
            ),
        ]);
    }

    fn clinvar(&mut self, clinvar: Option<&ClinVar>) {
        let [status, ids, classes, reviews, uses] = cells::clinvar(clinvar);
        let mut counts = Vec::new();
        if let Some(ClinVar::Records { records, .. }) = clinvar {
            counts.extend(records.iter().map(|r| number(r.submission_count)));
        }
        if counts.iter().all(String::is_empty) {
            counts.clear();
        }
        self.0.extend([
            ("clinvar.status", status),
            ("clinvar.records.variant_id", ids),
            ("clinvar.records.classifications", classes),
            ("clinvar.records.classifications.review_status", reviews),
            ("clinvar.records.classifications.statements", uses),
            ("clinvar.records.submission_count", counts.join("|")),
        ]);
    }
}

impl Candidates<'_> {
    /// That these changes are those of another name than the typed one, and why. An `X` is the only
    /// part of a name that keeps it and still has a meaning of its own.
    pub fn another_name(&self) -> Option<String> {
        let variant = cells::sanitize(self.variant);
        Some(match self.means {
            "" | "stop" | "any_change" => return None,
            "another_count" => {
                let counted = self.left_out.map(|left_out| match left_out {
                    1 => "without the first amino acid".to_owned(),
                    more => format!("without the first {more} amino acids"),
                });
                let listed = self.clinvar_lists.map(cells::sanitize);
                match (counted, listed) {
                    (Some(counted), Some(_)) => format!(
                        "This number isn't today's. Counted {counted}, the name is {variant}, and ClinVar lists it so."
                    ),
                    (Some(counted), None) if self.is_beside => format!(
                        "This number isn't today's. Counted {counted}, the name is {variant}."
                    ),
                    // Only the count ties them, so it can be a slip as well. No sure note begins so.
                    (Some(counted), None) => format!(
                        "ClinVar doesn't list that name, so check the number in your source. It isn't today's. Counted {counted}, the name is {variant}."
                    ),
                    (None, Some(listed)) => format!(
                        "This number isn't today's. ClinVar lists {listed} as another name for {variant}."
                    ),
                    (None, None) => {
                        format!("This number isn't today's. The name is {variant} today.")
                    }
                }
            }
            newer => {
                let newer = cells::sanitize(newer);
                format!("This name was read as another one, {variant} ({newer}).")
            }
        })
    }

    /// That a paper with an older count may mean another name than today's.
    pub fn older_name(&self) -> Option<String> {
        Self::older_meanings(std::slice::from_ref(self))
    }

    pub(crate) fn older_meanings(meanings: &[Self]) -> Option<String> {
        let names: Vec<_> = meanings.iter().flat_map(Self::older_names).collect();
        (!names.is_empty()).then(|| {
            let names = names.join(" or ");
            format!("A paper with an older count may mean {names}.")
        })
    }

    /// The names that a paper with an older count may mean, each with what ClinVar says about it.
    pub fn older_names(&self) -> Vec<String> {
        let names = self.older_count.iter().map(|older| {
            let variant = cells::sanitize(&older.variant);
            let [_, _, mut classes, ..] = cells::clinvar(older.clinvar.as_ref());
            for note in older.clinvar.iter().flat_map(ClinVar::tumor_notes) {
                classes.push_str(&format!(" ({note})"));
            }
            if classes.is_empty() {
                variant
            } else {
                format!("{variant} (ClinVar: {classes})")
            }
        });
        names.collect()
    }

    /// Today's symbol applies to this meaning, even if it has no DNA candidates.
    pub fn rename(&self) -> Option<String> {
        self.gene_today
            .map(|today| super::asides::renamed(self.gene, today))
    }

    /// What to say about a row, that it belongs to another name first.
    fn notes(&self, more: impl Iterator<Item = String>) -> String {
        let mut notes: Vec<_> = self.another_name().into_iter().collect();
        if self.older_count.iter().any(|older| older.clinvar.is_some()) {
            notes.extend(self.older_name());
        }
        notes.extend(other_warnings(self.also_listed));
        notes.extend(self.rename());
        notes.extend(more);
        notes.join(" ")
    }

    fn line(&self, change: Option<&DnaChange>) -> Line {
        let older = self.older_count.iter().map(|count| count.variant.as_str());
        let mut line = Line(vec![
            ("means", self.means.to_owned()),
            ("gene", self.gene.to_owned()),
            ("fits_canonical", said(self.fits_canonical)),
            ("older_count", cells::joined(older)),
            ("read_as.name", self.variant.to_owned()),
            (
                "read_as.old_name",
                self.clinvar_lists.unwrap_or_default().to_owned(),
            ),
        ]);
        if let Some(has) = self.canonical_has {
            line.0.extend([
                ("canonical_has.transcript", has.transcript.clone()),
                (
                    "canonical_has.amino_acid",
                    has.amino_acid.clone().unwrap_or_default(),
                ),
            ]);
        }
        line.also_listed(self.also_listed);
        let Some(change) = change else {
            line.0.push(("note", self.notes(std::iter::empty())));
            return line;
        };
        line.0.extend([
            ("transcript", change.transcript.clone()),
            ("canonical", change.canonical.to_string()),
            ("hgvs_c", change.hgvs_c.clone()),
            ("hgvs_p", change.hgvs_p.clone()),
            ("hgvs_g", change.hgvs_g.clone().unwrap_or_default()),
            (
                "hgvs_g_on_y",
                change.hgvs_g_on_y.clone().unwrap_or_default(),
            ),
            ("bases_changed", change.bases_changed.to_string()),
            ("bases_in_reference", number(change.bases_in_reference)),
        ]);
        if let Some(error) = &change.error {
            line.0.extend([
                ("hgvs_g.error_code", error.code.clone()),
                ("hgvs_g.error_message", cells::problem(error).into_owned()),
            ]);
        }
        line.clinvar(change.clinvar.as_ref());
        line.0.push(("note", self.notes(change.warnings())));
        line
    }
}

impl super::NumberedVariant {
    /// Qualifications of this change, including a name or build supplied only by ClinVar.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if let Some(build) = &self.only_on {
            notes.push(format!("Only on {}.", cells::sanitize(build)));
        }
        if let Some(name) = &self.clinvar_name
            && Some(name) != self.hgvs_c.as_ref()
        {
            notes.push(format!("ClinVar lists {}.", cells::sanitize(name)));
        }
        notes
    }
}

impl SearchResult {
    /// The candidates of each meaning. A name with one meaning has one entry.
    pub fn meanings(&self) -> Vec<Candidates<'_>> {
        let gene = self.gene.as_deref().unwrap_or_default();
        let Some(readings) = &self.readings else {
            return vec![Candidates {
                means: "",
                variant: "",
                left_out: None,
                clinvar_lists: None,
                is_beside: false,
                gene,
                gene_today: self.gene_today.as_deref(),
                fits_canonical: self.fits_canonical,
                canonical_has: self.canonical_has.as_deref(),
                older_count: self.older_count.as_deref().unwrap_or_default(),
                also_listed: self.also_listed.as_deref().unwrap_or_default(),
                changes: self.changes.as_deref().unwrap_or_default(),
            }];
        };
        let readings = readings.iter().map(|reading| {
            // Every field by its name, so that a new one doesn't get lost here.
            let Reading {
                means,
                variant,
                left_out,
                clinvar_lists,
                gene: own_gene,
                fits_canonical,
                canonical_has,
                older_count,
                also_listed,
                changes,
                more: _,
            } = reading;
            Candidates {
                means,
                variant,
                left_out: *left_out,
                clinvar_lists: clinvar_lists.as_deref(),
                is_beside: has_number(&self.input, variant),
                gene: own_gene.as_deref().unwrap_or(gene),
                gene_today: self
                    .gene_today
                    .as_deref()
                    .filter(|_| own_gene.as_deref().unwrap_or(gene) == gene),
                fits_canonical: *fits_canonical,
                canonical_has: canonical_has.as_ref(),
                older_count: older_count.as_deref().unwrap_or_default(),
                also_listed: also_listed.as_deref().unwrap_or_default(),
                changes,
            }
        });
        readings.collect()
    }

    /// The fields of an answer that is newer than this client, as JSON.
    pub fn more_text(&self) -> String {
        serde_json::to_string(&self.more).unwrap_or_default()
    }

    /// The headers of the table.
    pub fn table_header() -> &'static [&'static str] {
        COLUMNS
    }

    /// The cells of each row: one for each candidate, and at least one.
    pub fn table_lines(&self, all_releases: bool) -> Vec<Vec<String>> {
        let mut lines = match self.kind() {
            SearchKind::Changes | SearchKind::Readings => self.change_lines(),
            SearchKind::Variant => {
                let names = self.names.as_deref().unwrap_or_default();
                if names.is_empty() {
                    vec![self.variant_line(None)]
                } else {
                    let lines = names.iter().map(|name| self.variant_line(Some(name)));
                    lines.collect()
                }
            }
            SearchKind::Number => self
                .variants
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|variant| {
                    let mut line = Line(vec![
                        (
                            "read_as.name",
                            self.number.as_deref().unwrap_or_default().to_owned(),
                        ),
                        ("gene", variant.gene.clone().unwrap_or_default()),
                        ("hgvs_c", variant.hgvs_c.clone().unwrap_or_default()),
                        ("hgvs_p", variant.hgvs_p.clone().unwrap_or_default()),
                        ("hgvs_g", variant.hgvs_g.clone().unwrap_or_default()),
                        (
                            "hgvs_g_on_y",
                            variant.hgvs_g_on_y.clone().unwrap_or_default(),
                        ),
                        ("note", variant.notes().join(" ")),
                    ]);
                    if !matches!(variant.clinvar, Some(ClinVar::Records { .. })) {
                        line.0
                            .push(("clinvar.records.variant_id", variant.variant_id.to_string()));
                    }
                    line.clinvar(variant.clinvar.as_ref());
                    line
                })
                .collect(),
            SearchKind::Unknown => vec![Line(vec![
                ("gene", self.gene.clone().unwrap_or_default()),
                ("more", self.more_text()),
            ])],
        };
        let set = self.canonical_set.clone().unwrap_or_default();
        let releases = if all_releases {
            cells::releases(&self.releases)
        } else {
            cells::known_releases(&self.releases)
        };
        for line in &mut lines {
            line.0.extend([
                ("input", self.input.clone()),
                ("status", "ok".to_owned()),
                ("assembly", self.assembly.clone()),
                ("canonical_set", set.clone()),
                ("kind", self.kind().to_string()),
                ("releases", releases.clone()),
            ]);
        }
        lines.iter().map(Line::cells).collect()
    }

    fn change_lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        for meaning in self.meanings() {
            if meaning.changes.is_empty() {
                lines.push(meaning.line(None));
            }
            lines.extend(meaning.changes.iter().map(|c| meaning.line(Some(c))));
        }
        if lines.is_empty() {
            lines.push(Line::default());
        }
        lines
    }

    fn variant_line(&self, name: Option<&TranscriptName>) -> Line {
        let text = |text: Option<&String>| text.cloned().unwrap_or_default();
        let mut line = Line(vec![("hgvs_g", text(self.hgvs_g.as_ref()))]);
        if let Some(name) = name {
            let protein = name.protein.as_ref();
            line.0.extend([
                ("gene", name.gene.clone()),
                ("transcript", name.transcript.clone()),
                ("canonical", name.canonical.to_string()),
                ("hgvs_c", text(name.hgvs_c.as_ref())),
                ("hgvs_p", text(protein.and_then(|p| p.hgvs_p.as_ref()))),
            ]);
        }
        let mut notes = self.notes();
        if let Some(read) = &self.read_as {
            let parts = read.not_compared.as_deref().unwrap_or_default();
            let agrees = self.says_protein_on();
            let agrees = agrees.unwrap_or_else(|| said(read.protein_agrees));
            let places = read.other_places.as_ref();
            let first = places.and_then(|places| places.first.as_ref());
            line.0.extend([
                ("read_as.name", read.name.clone()),
                ("read_as.assembly", read.assembly.clone()),
                ("read_as.assembly_from", read.assembly_from.clone()),
                (
                    "read_as.chose_default_transcript",
                    read.chose_default_transcript.to_string(),
                ),
                (
                    "read_as.other_places.count",
                    places.map_or_else(String::new, |places| places.count.to_string()),
                ),
                (
                    "read_as.other_places.first.name",
                    text(first.map(|first| &first.name)),
                ),
                (
                    "read_as.other_places.first.hgvs_g",
                    text(first.map(|first| &first.hgvs_g)),
                ),
                (
                    "read_as.other_places.first.classification",
                    text(first.and_then(|first| first.classification.as_ref())),
                ),
                ("read_as.protein_agrees", agrees),
                ("read_as.rsid_agrees", said(read.rsid_agrees)),
                ("read_as.also_fits", text(read.also_fits.as_ref())),
                (
                    "read_as.not_compared",
                    cells::joined(parts.iter().map(String::as_str)),
                ),
                ("read_as.old_name", text(read.old_name.as_ref())),
                (
                    "read_as.by_todays_numbers",
                    text(read.by_todays_numbers.as_ref()),
                ),
            ]);
            let others = read.also_listed.as_deref().unwrap_or_default();
            line.also_listed(others);
            notes.extend(other_warnings(others));
        }
        line.clinvar(self.clinvar.as_deref());
        notes.extend(name.into_iter().flat_map(TranscriptName::warnings));
        line.0.push(("note", notes.join(" ")));
        line
    }
}
