//! Reads a VCF one line at a time, filters it by its own columns and by what a lookup says, and
//! puts the results in order.
//!
//! The caller opens the file, unzips it and splits it into lines. Nothing here reads a file, a
//! clock or the network, so the command and a web page run the same code.

use super::filter::{Filter, FilterError};
use sort::{Word, character, fault};

mod annotated;
mod caller;
pub use caller::Caller;
mod cast;
native_only! {
    mod circles;
    pub(crate) use circles::{FAMILY, Now, TUMOR, TWO_HITS, name_of};
    pub use circles::{Bars, Circles, Pick};
}
mod columns;
mod family;
pub use family::hits::Partner;
pub(crate) use family::hits::{Calls, Hits};
mod frame;
pub use frame::{FrameColumn, Values};
mod frequency;
mod header;
mod held;
mod in_file;
mod lines;
mod looked_up;
mod note;
mod offers;
mod outcome;
mod people;
mod people_fault;
pub mod present;
mod question;
mod record;
mod reply;
mod row;
mod samples;
mod select;
#[doc(hidden)]
pub mod session;
mod share;
mod sort;
mod sought;
mod summary;
mod table;

pub use annotated::AnnotatedVcf;
pub use cast::{Cast, CastFault, Reads};
pub use columns::{COLUMNS, Column, NO_COPY, Reading};
pub use family::{Build, FamilyTally, FamilyWord, Trio};
pub use header::{Header, Overruled, meta_fields};
pub use held::Held;
#[doc(hidden)]
pub use in_file::Words;
pub use in_file::{InFile, PersonInFile, ViewColumn};
pub use lines::Table;
#[doc(hidden)]
pub use looked_up::{Looked, read_columns};
pub use note::{NOTE_COLUMN, NoteField, as_note};
pub use offers::{Offer, Offers, Typing, read_without_lookups};
pub use outcome::{LOOKUP_OFF, Outcome, Selection};
pub use people::{Ped, People, Person, Role, Roles, Sex, Source as RoleSource, Unclear};
pub use people_fault::{Child, PeopleFault, Statement};
pub use question::Question;
pub use record::{Record, RecordPart};
pub use reply::{NearMiss, OtherRecord};
pub(super) use reply::{inherited, inherited_stars, tumor};
pub(super) use row::changed_bases;
pub use row::{Lookup, Row, Sample, on_build};
use samples::listed;
pub use samples::{sample_note, samples};
pub use select::{AlleleValues, RowFilter, Screened};
pub use session::{
    Cell, Choice, ChoiceRange, Choices, Counts as NoteCounts, DiagramData, Elsewhere,
    Held as LookupHold, Note, QuestionCounts, Shown, Slice, State, Unreadable, Unreadables,
};
pub use sort::{SortKey, SortOrder};
pub use sought::Sought;
pub use summary::{
    ClinVarChanged, ClinVarElsewhere, NotesLeftOut, RowCounts, ShareDoubts, Summary, Unjudged,
};
pub use table::{
    ListedColumn, NOTHING_MATCHED, ONLY_COLUMNS, OnlyColumn, Source, TableColumn, TableColumns,
    field_text, listed_columns,
};

/// A change to a share condition can change which other alleles make a pair.
pub fn check_share_filter(filter: &Filter<Column>) -> Result<(), &'static str> {
    if filter.names(&Column::two_hits) {
        return Err(
            "--left-out-by-share cannot be used with two_hits because both hits must pass the same filter.",
        );
    }
    Ok(())
}

/// Read a filter line that names the fields in [`COLUMNS`].
pub fn read_filter(line: &str) -> Result<Filter<Column>, FilterError> {
    let filter = Filter::with_positive_flags(line, COLUMNS, Column::two_hits)?;
    let word = |column| {
        let is_it = |named| named == column;
        // A plain `clinvar_tumor = missing` asks nothing of the tumor classification.
        if column == Column::ClinVarTumor && !filter.wants_value(&is_it) {
            return None;
        }
        let place = filter.place(&is_it)?;
        Some((place.start, line.get(place)?))
    };
    stars_fit(line, "filter", &word)?;
    if let Some(at) = filter.misplaced(&Column::two_hits)
        && let Some(name) = line.get(at.clone())
    {
        return Err(fault(line, (at.start, name), "Both partners must pass the rest of the filter. Use two_hits alone or with and, as in pass and two_hits.".into()));
    }
    Ok(filter)
}

/// Refuse `clinvar_stars` where only the tumor classification stands beside it. Whoever asks for
/// both most likely means the stars of that one. `word` finds the first word for a column.
fn stars_fit<'a>(
    line: &str,
    what: &str,
    word: &impl Fn(Column) -> Option<Word<'a>>,
) -> Result<(), FilterError> {
    let plain = [Column::ClinVar, Column::ClinVarTumorStars];
    let Some(stars) = word(Column::ClinVarStars) else {
        return Ok(());
    };
    if word(Column::ClinVarTumor).is_none() || plain.iter().any(|column| word(*column).is_some()) {
        return Ok(());
    }
    let message = format!(
        "'{}' at character {} is for the inherited classification, and the {what} asks about clinvar_tumor. Did you mean 'clinvar_tumor_stars'? To use the inherited one, name clinvar too.",
        stars.1,
        character(line, stars.0)
    );
    Err(FilterError {
        suggestion: Some("clinvar_tumor_stars"),
        ..fault(line, stars, message)
    })
}

/// The longest line, without its line ending.
pub const MAX_LINE_BYTES: usize = 64 * 1024 * 1024;

/// Why a line can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineFault {
    /// It has more than [`MAX_LINE_BYTES`].
    TooLong,
    /// It isn't UTF-8.
    InvalidUtf8,
}

impl LineFault {
    /// What to say about a line of the header, by its number.
    pub fn in_header(self, line_number: usize) -> String {
        self.about("Header line", line_number)
    }

    /// What to say about a variant row, by its number.
    pub fn in_row(self, row_number: usize) -> String {
        self.about("Row", row_number)
    }

    fn about(self, what: &str, number: usize) -> String {
        let problem = match self {
            Self::TooLong => "exceeds the 64 MiB line limit",
            Self::InvalidUtf8 => "is not valid UTF-8",
        };
        format!("{what} {number} {problem}.")
    }
}

/// What to say about a file that ends before its header does.
pub const NO_HEADER: &str = "Missing VCF #CHROM header line.";

/// What to say about a blank line before this row.
pub fn blank_line(row_number: usize) -> String {
    format!("Malformed VCF at row {row_number}: unexpected blank line before end of file.")
}

/// A line of the file without the mark that Windows programs put before the first.
pub fn without_mark(line: &str, line_number: usize) -> &str {
    match line_number {
        1 => line.strip_prefix('\u{feff}').unwrap_or(line),
        _ => line,
    }
}

/// The text of a line, without its line ending.
pub fn line(bytes: &[u8]) -> Result<&str, LineFault> {
    let text = match bytes.strip_suffix(b"\n") {
        Some(line) => line.strip_suffix(b"\r").unwrap_or(line),
        None => bytes,
    };
    if text.len() > MAX_LINE_BYTES {
        return Err(LineFault::TooLong);
    }
    std::str::from_utf8(text).map_err(|_| LineFault::InvalidUtf8)
}

/// The name the service uses for a chromosome of the primary assembly.
fn contig(chrom: &str) -> Option<&'static str> {
    let body = chrom.strip_prefix("chr").unwrap_or(chrom);
    match body {
        "1" => Some("chr1"),
        "2" => Some("chr2"),
        "3" => Some("chr3"),
        "4" => Some("chr4"),
        "5" => Some("chr5"),
        "6" => Some("chr6"),
        "7" => Some("chr7"),
        "8" => Some("chr8"),
        "9" => Some("chr9"),
        "10" => Some("chr10"),
        "11" => Some("chr11"),
        "12" => Some("chr12"),
        "13" => Some("chr13"),
        "14" => Some("chr14"),
        "15" => Some("chr15"),
        "16" => Some("chr16"),
        "17" => Some("chr17"),
        "18" => Some("chr18"),
        "19" => Some("chr19"),
        "20" => Some("chr20"),
        "21" => Some("chr21"),
        "22" => Some("chr22"),
        "X" => Some("chrX"),
        "Y" => Some("chrY"),
        "M" | "MT" => Some("chrMT"),
        _ => None,
    }
}

/// First named filter or sort field that needs a service reply.
pub fn lookup_field(names: impl Fn(Column) -> bool) -> Option<&'static str> {
    COLUMNS
        .iter()
        .find(|field| field.id.reply_field().is_some() && names(field.id))
        .map(|field| field.name)
}
