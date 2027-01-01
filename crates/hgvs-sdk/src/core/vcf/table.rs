//! The columns that a table of results can have. The fields of a filter are columns too.

use super::super::{
    AnnotationResult, ClinVar,
    filter::owned::owned,
    filter::{Field, FilterError, Value},
    words::nearest_match,
};
use super::columns::Allele;
use super::frequency::frequency;
use super::reply::{TIER, classifications, kinds_of, stars};
use super::sort::{Word, character, comma_list, expected, fault};
use super::{COLUMNS, Column, Row, stars_fit};
use serde::Serialize;

/// What to say about a column with the filter's answer when there is no filter.
pub const NOTHING_MATCHED: &str =
    "The column matched holds the filter's answer. Add --filter, or leave the column out.";

/// Asked for when a column needs a reply and doesn't care what is in it.
const SMALLEST: &str = "clinvar.records.variant_id";

/// Where a column's value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The file, or the filter's answer. No lookup is needed.
    File,
    /// Any reply has it.
    AnyReply,
    /// This part of a reply.
    Reply(&'static str),
}

/// A column that isn't a field of the filter.
#[derive(Debug)]
pub struct OnlyColumn {
    /// Its name, which is also its header.
    pub name: &'static str,
    /// Where its value comes from.
    pub source: Source,
    /// What it means, in one or two sentences.
    pub meaning: &'static str,
}

/// A column of a table.
#[derive(Clone, Copy, Debug)]
pub enum TableColumn {
    /// The value of a filter's field.
    Field(&'static Field<Column>),
    /// The same for one person, as in `father.depth`, with the ID of that value.
    Of(&'static Field<Column>, Column),
    /// Something that a filter can't ask about.
    Only(&'static OnlyColumn),
}

const fn only(name: &'static str, source: Source, meaning: &'static str) -> OnlyColumn {
    OnlyColumn {
        name,
        source,
        meaning,
    }
}

pub(super) const WARNINGS: &str = "warnings";

/// The columns beside the fields in [`COLUMNS`].
pub static ONLY_COLUMNS: &[OnlyColumn] = &[
    only(
        "row",
        Source::File,
        "The place of the row in the file, counting from 1.",
    ),
    only(
        "matched",
        Source::File,
        "What the filter says about this line: yes, no or unknown. A line says no when the filter kept the variant for another of its transcripts. Only with --filter.",
    ),
    only("input", Source::AnyReply, "The variant as it was sent."),
    only(
        "status",
        Source::AnyReply,
        "What came of the lookup: ok, error or not_looked_up.",
    ),
    only(
        "assembly",
        Source::AnyReply,
        "The reference assembly of the lookup.",
    ),
    only(
        "canonical_set",
        Source::Reply("names.canonical"),
        "Where the default transcripts come from, such as mane.",
    ),
    only(
        "hgvs_g",
        Source::AnyReply,
        "The genomic name of the change.",
    ),
    only(
        "catalog",
        Source::Reply("names.catalog"),
        "Where the transcript comes from, such as refseq.",
    ),
    only(
        "strand",
        Source::Reply("names.strand"),
        "The strand that the transcript is on, + or -.",
    ),
    only(
        "canonical",
        Source::Reply("names.canonical"),
        "Whether this is the default transcript of its gene.",
    ),
    only(
        "label",
        Source::Reply("names.label"),
        "Why the transcript is preferred, such as mane_select.",
    ),
    only(
        "mane_ensembl",
        Source::Reply("names.mane_ensembl"),
        "The matching Ensembl transcript in MANE.",
    ),
    only(
        "chosen_version",
        Source::Reply("names.canonical"),
        "The version of a default transcript that NCBI chose, if it is another one.",
    ),
    only(
        "hgvs_c",
        Source::Reply("names.hgvs_c"),
        "The name of the change on the transcript, c. or n.",
    ),
    only(
        "protein.prediction",
        Source::Reply("names.protein.prediction"),
        "Whether the change in the protein is known, unknown, absent or refused.",
    ),
    only(
        "location.region",
        Source::Reply("names.location.region"),
        "Whether the change is in an exon or an intron.",
    ),
    only(
        "location.number",
        Source::Reply("names.location.number"),
        "Which exon or intron it is.",
    ),
    only(
        "location.total",
        Source::Reply("names.location.total"),
        "How many exons or introns the transcript has.",
    ),
    only(
        "name.error_code",
        Source::Reply("names.transcript"),
        "Why the change has no name on this transcript, as a code.",
    ),
    only(
        "name.error_message",
        Source::Reply("names.transcript"),
        "The same in words.",
    ),
    only(
        "names_available",
        Source::Reply("names.transcript"),
        "How many transcripts the variant lies on, shown or not.",
    ),
    only(
        "genes_without_canonical",
        Source::Reply("names.transcript"),
        "The genes here that have no default transcript.",
    ),
    only(
        "so_terms",
        Source::Reply("names.so_terms"),
        "The consequence as Sequence Ontology codes.",
    ),
    only(
        "clinvar.status",
        Source::Reply("clinvar.records.variant_id"),
        "Says no_match when ClinVar has no record, and where ClinVar has the variant instead if it lists it only together with others or as a haplotype.",
    ),
    only(
        "clinvar.records.classifications",
        Source::Reply("clinvar.records.classifications.text"),
        "Every ClinVar classification with its kind, as in germline:Benign&oncogenicity:Oncogenic. The column clinvar holds only the inherited one, without its kind, and clinvar_tumor the others.",
    ),
    only(
        "clinvar.records.classifications.review_status",
        Source::Reply("clinvar.records.classifications.review_status"),
        "ClinVar's review status for each of those, in words.",
    ),
    only(
        "clinvar.records.classifications.statements",
        Source::Reply("clinvar.records.classifications"),
        "What a tumor tier is about, with the number of submissions, and every other tier that a submission gives. It is empty if the service doesn't say.",
    ),
    only(
        "releases",
        Source::AnyReply,
        "The releases of the data that the answer comes from.",
    ),
    only(
        super::NOTE_COLUMN,
        Source::File,
        "A person's own note on this variant, from the INFO field HGVS_my_note.",
    ),
    only(
        "error_code",
        Source::AnyReply,
        "Why the lookup failed, as a code.",
    ),
    only(
        WARNINGS,
        Source::AnyReply,
        "The service's warnings about this allele, once each. Empty after a lookup with no warnings.",
    ),
    only(
        "error_message",
        Source::AnyReply,
        "The same in words, or why there was no lookup.",
    ),
];

impl TableColumn {
    /// Every column: the filter's fields first.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::listed().filter(|c| !matches!(c, Self::Field(field) if field.id.two_hits()))
    }

    fn listed() -> impl Iterator<Item = Self> {
        let fields = COLUMNS.iter().map(Self::Field);
        fields.chain(ONLY_COLUMNS.iter().map(Self::Only))
    }

    /// The header in a table that nobody chose columns for.
    pub fn header(self) -> &'static str {
        match self {
            Self::Field(field) | Self::Of(field, _) => field.id.header().unwrap_or(field.name),
            Self::Only(column) => column.name,
        }
    }

    /// The field's name, which works as well as the header does.
    pub fn name(self) -> &'static str {
        match self {
            Self::Field(field) | Self::Of(field, _) => field.name,
            Self::Only(column) => column.name,
        }
    }

    /// Numeric filters also accept identifiers. Keep those as text on export.
    pub(super) fn numeric(self) -> bool {
        match self {
            Self::Field(field) | Self::Of(field, _) => {
                matches!(field.kind, super::super::filter::Kind::Number)
                    && field.id != Column::ClinVarId
            }
            Self::Only(column) => matches!(
                column.name,
                "row" | "location.number" | "location.total" | "names_available"
            ),
        }
    }

    /// The usual annotation table also has counts without a corresponding filter field.
    pub(super) fn usual_number(header: &str) -> bool {
        matches!(
            header,
            "gnomad.allele_count"
                | "gnomad.allele_number"
                | "gnomad.frequency"
                | "gnomad.homozygotes"
                | "gnomad.hemizygotes"
        )
    }

    /// Where the value comes from.
    pub fn source(self) -> Source {
        match self {
            Self::Field(field) => field.id.reply_field().map_or(Source::File, Source::Reply),
            Self::Of(..) => Source::File,
            Self::Only(column) => column.source,
        }
    }

    /// The person's value, if a name stands in front.
    fn owner(self) -> Option<Column> {
        match self {
            Self::Of(_, id) => Some(id),
            _ => None,
        }
    }

    fn named(self, word: &str) -> bool {
        let same = |name: &str| name.eq_ignore_ascii_case(word);
        same(self.name()) || same(self.header())
    }
}

/// A column as `hgvs filter-fields --json` lists it.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(untagged)]
pub enum ListedColumn {
    /// A field that a filter can name.
    Field {
        /// What it is called and what it holds.
        #[serde(flatten)]
        field: &'static Field<Column>,
        /// Whether results can be sorted by it.
        sorts: bool,
        /// Its header in a table.
        column: &'static str,
    },
    /// A column that is no field.
    Only {
        /// Its name.
        name: &'static str,
        /// Always `column`.
        r#type: &'static str,
        /// What it means.
        meaning: &'static str,
        /// Always false.
        sorts: bool,
        /// Its header in a table.
        column: &'static str,
    },
}

/// Every filter field and column with what a person has to know to use it.
pub fn listed_columns() -> impl Iterator<Item = ListedColumn> {
    TableColumn::listed().map(ListedColumn::from)
}

impl From<TableColumn> for ListedColumn {
    fn from(column: TableColumn) -> Self {
        match column {
            TableColumn::Field(field) | TableColumn::Of(field, _) => ListedColumn::Field {
                field,
                sorts: field.id.sorts(),
                column: column.header(),
            },
            TableColumn::Only(only) => ListedColumn::Only {
                name: only.name,
                r#type: "column",
                meaning: only.meaning,
                sorts: false,
                column: only.name,
            },
        }
    }
}

/// The columns that a person chose, in order.
#[derive(Clone, Debug)]
pub struct TableColumns {
    chosen: Vec<(String, TableColumn)>,
}

impl TableColumns {
    /// The first column that reads a service reply, as typed.
    pub fn lookup_field(&self) -> Option<&str> {
        self.iter()
            .find(|(_, column)| column.source() != Source::File)
            .map(|(typed, _)| typed)
    }

    /// Read a list such as `gene,protein,quality`.
    pub fn parse(line: &str) -> Result<Self, FilterError> {
        if line.trim().is_empty() {
            let message = "No columns. Name some, such as gene,protein,quality.".to_owned();
            return Err(fault(line, (0, ""), message));
        }
        let mut chosen: Vec<(Word<'_>, TableColumn)> = Vec::new();
        for words in comma_list(line, "column", "list")? {
            let mut words = words.into_iter();
            let Some(word) = words.next() else { continue };
            if let Some(word) = words.next() {
                return Err(expected(line, "a comma", word));
            }
            let column = known(line, word)?;
            let twice = |(_, other): &&(Word<'_>, TableColumn)| {
                other.header() == column.header() && other.owner() == column.owner()
            };
            if let Some(((_, typed), _)) = chosen.iter().find(twice) {
                let at = character(line, word.0);
                let what = if typed.eq_ignore_ascii_case(word.1) {
                    "there twice".to_owned()
                } else {
                    format!("the same as '{typed}'")
                };
                let message = format!("Column '{}' at character {at} is {what}.", word.1);
                return Err(fault(line, word, message));
            }
            chosen.push((word, column));
        }
        let word = |wanted| {
            let is_it = |column: &TableColumn| matches!(column, TableColumn::Field(field) if field.id == wanted);
            let found = chosen.iter().find(|(_, column)| is_it(column));
            found.map(|(word, _)| *word)
        };
        stars_fit(line, "table", &word)?;
        let chosen = chosen
            .into_iter()
            .map(|((_, typed), column)| (typed.to_owned(), column));
        Ok(Self {
            chosen: chosen.collect(),
        })
    }

    /// Each column with its name as it was typed.
    pub fn iter(&self) -> impl Iterator<Item = (&str, TableColumn)> {
        self.chosen
            .iter()
            .map(|(typed, column)| (typed.as_str(), *column))
    }

    /// The same columns, where a person's value has the ID that `new` gives for its old one.
    pub(super) fn map(mut self, new: &impl Fn(Column) -> Column) -> Self {
        for (_, column) in &mut self.chosen {
            match column {
                TableColumn::Of(_, id) => *id = new(*id),
                TableColumn::Field(field)
                    if matches!(field.id, Column::Family(_) | Column::CallerSomatic) =>
                {
                    *column = TableColumn::Of(field, new(field.id));
                }
                _ => {}
            }
        }
        self
    }

    /// Whether a column holds the filter's answer.
    pub fn needs_filter(&self) -> bool {
        self.iter().any(|(_, column)| column.header() == "matched")
    }

    /// The parts of an annotation reply that the columns need.
    pub fn reply_fields(&self) -> Vec<&'static str> {
        let mut fields = Vec::new();
        let sources = || self.iter().map(|(_, column)| column.source());
        for source in sources() {
            if let Source::Reply(field) = source
                && !fields.contains(&field)
            {
                fields.push(field);
            }
        }
        // These established fields bring the warnings on newer services too.
        if self.iter().any(|(_, column)| column.name() == WARNINGS) {
            for field in ["names.consequence", "clinvar.records.classifications.text"] {
                if !fields.contains(&field) {
                    fields.push(field);
                }
            }
        }
        if fields.is_empty() && sources().any(|source| source == Source::AnyReply) {
            fields.push(SMALLEST);
        }
        fields
    }
}

fn known(line: &str, word: Word<'_>) -> Result<TableColumn, FilterError> {
    if let Some(column) = TableColumn::all().find(|column| column.named(word.1)) {
        return Ok(column);
    }
    if let Some(found) = owned(word.1, COLUMNS, character(line, word.0)) {
        return found.map(|(field, owner)| TableColumn::Of(field, owner.id));
    }
    let names: Vec<_> = TableColumn::all()
        .flat_map(|c| [c.name(), c.header()])
        .collect();
    let meant = COLUMNS.iter().find(|field| {
        field
            .also
            .iter()
            .any(|name| name.eq_ignore_ascii_case(word.1))
    });
    let suggestion = meant
        .map(|field| field.name)
        .or_else(|| nearest_match(word.1, &names));
    let fix = match suggestion {
        Some(name) => format!("Did you mean '{name}'?"),
        None => "Run hgvs filter-fields to see them all.".to_owned(),
    };
    let (at, shown) = (
        character(line, word.0),
        super::super::words::excerpt(word.1),
    );
    let message = format!("Unknown column '{shown}' at character {at}. {fix}");
    Err(FilterError {
        suggestion,
        ..fault(line, word, message)
    })
}

/// The value of a filter's field as text, for the alternate allele in this place, counting from 0.
/// `sample` is the place of the sample to read. A missing value is empty.
pub fn field_text(
    column: Column,
    row: &Row<'_>,
    place: usize,
    sample: Option<usize>,
    reply: Option<&AnnotationResult>,
) -> String {
    let records = match reply.and_then(|reply| reply.clinvar.as_ref()) {
        Some(ClinVar::Records { records, .. }) => records.as_slice(),
        _ => &[],
    };
    let shows_stars = match column {
        Column::ClinVarTumorUse => {
            let tier = |record| {
                classifications(record, TIER).map(|entry| {
                    let unsaid = || vec!["the service doesn't say".into()];
                    entry.own_uses().unwrap_or_else(unsaid)
                })
            };
            let uses = records.iter().map(|record| {
                let uses: Vec<_> = tier(record).flatten().collect();
                uses.join(", ")
            });
            return joined(uses, "|");
        }
        Column::ClinVar | Column::ClinVarTumor => false,
        Column::ClinVarStars | Column::ClinVarTumorStars => true,
        _ => {
            return frequency_text(reply, column)
                .unwrap_or_else(|| Allele::at(row, place, sample).text(column));
        }
    };
    // Every classification has its place, so that the stars stand where their text does.
    let records = records.iter().map(|record| {
        let entries = classifications(record, kinds_of(column)).map(|entry| {
            if shows_stars {
                stars(entry).map(|stars| stars.to_string())
            } else {
                entry.text.clone()
            }
        });
        joined(entries.map(Option::unwrap_or_default), "&")
    });
    joined(records, "|")
}

pub(super) fn frequency_text(reply: Option<&AnnotationResult>, column: Column) -> Option<String> {
    Some(match frequency(reply, column)? {
        Value::Flag(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Text(text) => text.to_owned(),
        _ => String::new(),
    })
}

/// Nothing at all if every part is empty.
fn joined(parts: impl Iterator<Item = String>, sign: &str) -> String {
    let parts: Vec<_> = parts.collect();
    if parts.iter().all(String::is_empty) {
        return String::new();
    }
    parts.join(sign)
}
