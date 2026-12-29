//! What to ask the service for a filter, a sort and the output, and what of the reply to show.

use super::super::{AnnotationResult, Transcripts, wants_path};
use super::{RowFilter, SortOrder};

/// What to ask the service about each variant.
#[derive(Clone, Debug)]
pub struct Question {
    /// What the output shows.
    pub transcripts: Transcripts,
    /// The parts of a reply that the output shows.
    pub fields: Vec<String>,
    /// The same with what must stand beside them.
    kept: Vec<String>,
    /// Those that the sort reads too, and those that the filter reads about each line of a table.
    pub sorted: Vec<String>,
    /// Those that the filter reads too.
    pub asked: Vec<String>,
    /// The filter names a transcript, so it needs a reply with all of them.
    pub every_transcript: bool,
}

impl Question {
    /// `fields` and `transcripts` are what the output shows. `is_table` says that it has a line for
    /// each transcript, and `has_columns` that a person chose its columns.
    pub fn new(
        fields: Vec<String>,
        transcripts: Transcripts,
        filter: Option<&RowFilter>,
        order: Option<&SortOrder>,
        (is_table, has_columns): (bool, bool),
    ) -> Self {
        let sorted = order.iter().flat_map(|order| order.reply_fields());
        let kept = with_doubts(fields.clone(), !has_columns);
        let mut sorted = with_fields(kept.clone(), sorted);
        let read = || filter.iter().flat_map(|filter| filter.reply_fields());
        if filter.is_some_and(|f| f.pairs.is_some() && f.needs_every_transcript())
            && matches!(transcripts, Transcripts::List(_))
        {
            sorted = with_fields(sorted, ["names.gene"].into_iter());
        }
        let asked = with_fields(sorted.clone(), read());
        if is_table && wants_path(&fields, "names") {
            // The filter answers for each line.
            sorted = with_fields(sorted, read().filter(|field| field.starts_with("names")));
        }
        Self {
            transcripts,
            fields,
            kept,
            sorted,
            asked,
            every_transcript: filter.is_some_and(RowFilter::needs_every_transcript),
        }
    }

    /// The transcripts to ask for when the filter needs the reply.
    pub fn scope(&self) -> &Transcripts {
        if self.every_transcript {
            &Transcripts::All
        } else {
            &self.transcripts
        }
    }

    /// Whether the replies hold only the transcripts that a person listed.
    pub fn is_only_listed(&self) -> bool {
        self.is_list() && !self.every_transcript
    }

    /// Whether the output needs a reply of its own. A list also shows the transcripts that the
    /// variant doesn't reach. Only the service can say what those are.
    pub fn shows_another(&self) -> bool {
        self.is_list() && self.every_transcript
    }

    fn is_list(&self) -> bool {
        matches!(self.transcripts, Transcripts::List(_))
    }

    /// Cut the filter's reply to the transcripts that the output shows.
    pub fn cut_transcripts(&self, result: &mut AnnotationResult) {
        if self.every_transcript && self.transcripts == Transcripts::Canonical {
            result.keep_canonical();
        }
    }

    /// Cut a reply to the parts that the output shows.
    pub fn cut_fields(&self, result: &mut AnnotationResult) {
        if self.asked.len() > self.kept.len() {
            result.keep_only(&self.kept);
        }
    }
}

/// `fields`, gnomAD's own doubts if they have any of its numbers, and what a tumor tier is about if they
/// have its text. No service sends the latter beside the text alone. Among the columns that a person
/// chooses it's one of its own.
fn with_doubts(fields: Vec<String>, has_room: bool) -> Vec<String> {
    const DOUBTS: &str = "gnomad.warnings";
    const TEXT: &str = "clinvar.records.classifications.text";
    const CLASSES: &str = "clinvar.records.classifications";
    let is_shown = fields.iter().any(|field| field.starts_with("gnomad."));
    let doubts = is_shown && !wants_path(&fields, DOUBTS);
    let is_text = has_room && fields.iter().any(|field| field == TEXT);
    let more = [(doubts, DOUBTS), (is_text, CLASSES)].into_iter();
    with_fields(
        fields,
        more.filter_map(|(is_wanted, field)| is_wanted.then_some(field)),
    )
}

/// `fields`, and those of `more` that they don't name yet. A parent isn't enough: a service that
/// doesn't know a value leaves it out of the parent, and that would read as a variant without one.
/// Asked by name, the service refuses.
fn with_fields(mut fields: Vec<String>, more: impl Iterator<Item = &'static str>) -> Vec<String> {
    for field in more {
        if !fields.iter().any(|asked| asked == field) {
            fields.push(field.to_owned());
        }
    }
    fields
}
