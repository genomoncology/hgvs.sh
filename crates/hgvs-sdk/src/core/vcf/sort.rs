//! Orders the results of a VCF by the fields that a person names, such as `gene, gq desc`.
//!
//! The caller holds the results. Nothing here reads or writes, so a web page can use it too.

use super::super::{
    AnnotationResult, ClinVar, TranscriptName,
    filter::{FilterError, Value},
    words::{excerpt, nearest_match},
};
use super::columns::Allele;
use super::frequency::frequency;
use super::reply::{kinds_of, most_stars, no_overlap};
use super::{AlleleValues, COLUMNS, Column, Row};
use std::cmp::Ordering;

/// The chromosomes with a place of their own. Any other comes after them, by name.
const CHROMOSOMES: [&str; 25] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17",
    "18", "19", "20", "21", "22", "X", "Y", "MT",
];

/// The fields to sort by. The later ones settle ties.
#[derive(Clone, Debug)]
pub struct SortOrder {
    by: Vec<(Column, Direction)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Ascending,
    Descending,
}

/// Where one allele, or one of its transcripts, belongs. [`SortOrder::compare`] compares two.
#[derive(Clone, Debug, PartialEq)]
pub struct SortKey(Vec<Place>);

#[derive(Clone, Debug, PartialEq)]
enum Place {
    Number(f64),
    /// The rank of the name, and the name in lower case to order those of the same rank.
    Name(usize, Box<str>),
    /// After all others, in both directions.
    Missing,
}

/// A word of the line, and the byte where it starts.
pub(super) type Word<'a> = (usize, &'a str);

impl SortOrder {
    /// Read a line such as `gene, gq desc`.
    pub fn parse(line: &str) -> Result<Self, FilterError> {
        if line.trim().is_empty() {
            let message = "Nothing to sort by. Name a field, such as gq desc.".to_owned();
            return Err(fault(line, (0, ""), message));
        }
        let mut by = Vec::new();
        for words in comma_list(line, "field", "sort")? {
            let mut words = words.into_iter();
            let Some(word) = words.next() else { continue };
            let column = sortable(line, word)?;
            let direction = match words.next() {
                None => Direction::Ascending,
                Some((_, word)) if word.eq_ignore_ascii_case("asc") => Direction::Ascending,
                Some((_, word)) if word.eq_ignore_ascii_case("desc") => Direction::Descending,
                Some(word) => return Err(expected(line, "asc, desc or a comma", word)),
            };
            if let Some(word) = words.next() {
                return Err(expected(line, "a comma", word));
            }
            by.push((column, direction));
        }
        Ok(Self { by })
    }

    /// The fields that the line names, in order.
    pub(super) fn fields(&self) -> impl Iterator<Item = Column> {
        self.by.iter().map(|(column, _)| *column)
    }

    /// Whether the line names a field that `wanted` picks.
    pub fn names(&self, wanted: &impl Fn(Column) -> bool) -> bool {
        self.by.iter().any(|(column, _)| wanted(*column))
    }

    /// The parts of an annotation reply that the fields need.
    pub fn reply_fields(&self) -> impl Iterator<Item = &'static str> {
        self.by
            .iter()
            .filter_map(|(column, _)| column.reply_field())
    }

    /// Where the alternate allele in this place, counting from 0, belongs. `sample` is the place
    /// of the sample to read. With a `transcript`, its gene counts and not the allele's best one.
    pub fn key(
        &self,
        row: &Row<'_>,
        place: usize,
        sample: Option<usize>,
        reply: Option<&AnnotationResult>,
        transcript: Option<&TranscriptName>,
    ) -> SortKey {
        self.key_of_allele(&Allele::at(row, place, sample), reply, transcript)
    }

    /// The same for an allele that may be kept in another form than a [`Row`].
    pub fn key_of_allele<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: Option<&AnnotationResult>,
        transcript: Option<&TranscriptName>,
    ) -> SortKey {
        let places = self.by.iter().map(|(column, direction)| match column {
            Column::Gene => {
                let genes = match transcript {
                    Some(row) => std::slice::from_ref(row),
                    None => reply.and_then(|r| r.names.as_deref()).unwrap_or_default(),
                };
                let genes = genes.iter().filter(|row| !no_overlap(row));
                best(genes.map(|row| Place::name(0, &row.gene)), *direction)
            }
            Column::ClinVarStars | Column::ClinVarTumorStars | Column::ClinVarId => {
                let records = match reply.and_then(|reply| reply.clinvar.as_ref()) {
                    Some(ClinVar::Records { records, .. }) => records.as_slice(),
                    _ => &[],
                };
                let numbers = records.iter().map(|record| match column {
                    Column::ClinVarId => Place::Number(record.variant_id.get() as f64),
                    _ => Place::of(&most_stars(record, kinds_of(*column))),
                });
                best(numbers, *direction)
            }
            Column::Chromosome => {
                let value = allele.value(Column::Chromosome);
                let Value::Text(name) = value else {
                    return Place::Missing;
                };
                let rank = CHROMOSOMES
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(name));
                Place::name(rank.unwrap_or(CHROMOSOMES.len()), name)
            }
            _ => match frequency(reply, *column) {
                Some(value) => Place::of(&value),
                None => Place::of(&allele.value(*column)),
            },
        });
        SortKey(places.collect())
    }

    /// The keys of the lines of an allele in a table: one for each transcript if the table shows
    /// names, else a single one.
    pub fn line_keys<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: Option<&AnnotationResult>,
        shows_names: bool,
    ) -> Vec<SortKey> {
        let names = reply.and_then(|reply| reply.names.as_deref());
        match names.filter(|names| shows_names && !names.is_empty()) {
            Some(names) => names
                .iter()
                .map(|name| self.key_of_allele(allele, reply, Some(name)))
                .collect(),
            None => vec![self.key_of_allele(allele, reply, None)],
        }
    }

    /// Whether the lines of one allele may have different places.
    pub fn splits_alleles(&self) -> bool {
        self.names(&|column| column == Column::Gene)
    }

    /// The order of two results. Equal ones stay as they are.
    pub fn compare(&self, one: &SortKey, other: &SortKey) -> Ordering {
        let places = one.0.iter().zip(&other.0).zip(&self.by);
        places
            .map(|((one, other), (_, direction))| one.compare(other, *direction))
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

impl Place {
    fn name(rank: usize, name: &str) -> Self {
        Self::Name(rank, name.to_ascii_lowercase().into())
    }

    fn of(value: &Value<'_>) -> Self {
        match value {
            Value::Number(number) => Self::Number(*number),
            _ => Self::Missing,
        }
    }

    fn compare(&self, other: &Self, direction: Direction) -> Ordering {
        let order = match (self, other) {
            (Self::Missing, Self::Missing) => return Ordering::Equal,
            (Self::Missing, _) => return Ordering::Greater,
            (_, Self::Missing) => return Ordering::Less,
            (Self::Number(one), Self::Number(other)) => {
                one.partial_cmp(other).unwrap_or(Ordering::Equal)
            }
            (Self::Name(rank, name), Self::Name(other_rank, other_name)) => {
                rank.cmp(other_rank).then_with(|| name.cmp(other_name))
            }
            // One field gives one kind.
            _ => Ordering::Equal,
        };
        match direction {
            Direction::Ascending => order,
            Direction::Descending => order.reverse(),
        }
    }
}

/// The one that comes first, which is the highest value in descending order.
fn best(places: impl Iterator<Item = Place>, direction: Direction) -> Place {
    let first = places.min_by(|one, other| one.compare(other, direction));
    first.unwrap_or(Place::Missing)
}

/// The field that a word names, if results can be sorted by it.
fn sortable(line: &str, word: Word<'_>) -> Result<Column, FilterError> {
    let same = |name: &str| name.eq_ignore_ascii_case(word.1);
    let sorts = || COLUMNS.iter().filter(|field| field.id.sorts());
    let names: Vec<_> = sorts().map(|field| field.name).collect();
    let list = match names.split_last() {
        Some((last, rest)) => format!("The fields to sort by are {} and {last}.", rest.join(", ")),
        None => String::new(),
    };
    let (at, shown) = (character(line, word.0), excerpt(word.1));
    if let Some(field) = COLUMNS.iter().find(|field| same(field.name)) {
        if field.id.sorts() {
            return Ok(field.id);
        }
        let message = format!("'{shown}' at character {at} has no order of its own. {list}");
        return Err(fault(line, word, message));
    }
    let meant = sorts().find(|field| field.also.iter().any(|name| same(name)));
    let suggestion = meant
        .map(|field| field.name)
        .or_else(|| nearest_match(word.1, &names));
    let fix = suggestion.map_or(list, |name| format!("Did you mean '{name}'?"));
    Err(FilterError {
        suggestion,
        ..fault(
            line,
            word,
            format!("Unknown field '{shown}' at character {at}. {fix}"),
        )
    })
}

pub(super) fn expected(line: &str, what: &str, word: Word<'_>) -> FilterError {
    let (at, shown) = (character(line, word.0), excerpt(word.1));
    let message = format!("Expected {what} at character {at}, found '{shown}'.");
    fault(line, word, message)
}

pub(super) fn fault(line: &str, (start, word): Word<'_>, message: String) -> FilterError {
    FilterError {
        message,
        position: character(line, start),
        length: word.chars().count(),
        suggestion: None,
    }
}

/// Which character of the line starts at this byte, counting from 1.
pub(super) fn character(line: &str, byte: usize) -> usize {
    line.get(..byte).unwrap_or_default().chars().count() + 1
}

/// The words between the commas of the line. There is at least one in each place.
pub(super) fn comma_list<'a>(
    line: &'a str,
    item: &str,
    whole: &str,
) -> Result<Vec<Vec<Word<'a>>>, FilterError> {
    let mut parts = Vec::new();
    let mut start = 0;
    for part in line.split(',') {
        let end = start + part.len();
        let found: Vec<_> = words(part, start).collect();
        if found.is_empty() {
            let (comma, message) = match line.get(end..end + 1) {
                Some(comma) => {
                    let at = character(line, end);
                    let message = format!("Expected a {item} at character {at}, found ','.");
                    (comma, message)
                }
                None => (
                    "",
                    format!("Expected a {item} after ',', but the {whole} ends."),
                ),
            };
            return Err(fault(line, (end, comma), message));
        }
        parts.push(found);
        start = end + 1;
    }
    Ok(parts)
}

/// The words of a part of the line that starts at `offset`.
fn words(part: &str, offset: usize) -> impl Iterator<Item = Word<'_>> {
    let mut rest = part;
    std::iter::from_fn(move || {
        let trimmed = rest.trim_start();
        let start = offset + part.len() - trimmed.len();
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        let (word, after) = trimmed.split_at_checked(end)?;
        rest = after;
        (!word.is_empty()).then_some((start, word))
    })
}
