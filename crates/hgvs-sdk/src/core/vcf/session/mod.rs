//! One open file, and everything that a page can ask about it.

mod ask;
mod choices;
mod counts;
mod diagram;
mod gunzip;
mod hold;
mod kept;
mod lines;
mod notes;
mod numbers;
mod replies;
mod run;
mod scan;
mod text;
pub mod view;
mod why;
pub use why::{Condition as Unmet, Explanation, Location, Reason, Search, Variant, Verdict};

#[cfg(test)]
mod tests;

pub use ask::{Ask, Capabilities, Fault, Named, Who, conditions, write};
pub use choices::{Choice, Choices, Range as ChoiceRange, Wish as ChoicesWish};
pub use counts::{Count as FilterCount, Found, Wish as CountsWish};
pub use diagram::{DiagramData, DiagramKind, DiagramResult, DiagramWho, QuestionCounts, Slice};
pub use hold::Held;
pub use notes::{Confirmed, Counts, Note, Told};
pub use replies::Answered;
pub use scan::{Unreadable, Unreadables};

use super::super::{BatchRequest, cells, filter::Answer, xlsx};
use super::{AnnotatedVcf, Cast, Header, Lookup, NoteField, Outcome, Row, Source, Summary, Table};
use ask::{Crew, Plans};
use choices::{Count, Wish};
use counts::Counting;
use diagram::Diagrams;
use kept::{Keep, RowPlace};
use notes::Notes;
use replies::{Received, Replies, Wanted};
use run::{Entry, Marks as Alleles, Place, Plan, Related, Run};
use scan::{Contents, Reader, Scan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;
use text::Passage;

const NEED_GENES: &str =
    "two_hits needs gene names from the service, so ask for the two_hits filter first.";

/// The bytes of the file to ask for at first, so that the first rows show soon, and later.
const FIRST_PIECE: u64 = 1 << 17;
const PIECE: u64 = 1 << 18;
/// The most text of rows to keep, so that a page that was shown comes back at once.
const TEXT_ROOM: usize = 16 << 20;
/// How many of the first results keep their text while the file is read.
const FIRST_RESULTS: usize = 200;
/// How many rows to look at before anything else may happen.
const ROWS_AT_ONCE: usize = 1 << 13;
/// The same for the diagrams while somebody presses keys. Each row of them takes longer.
const ROWS_BESIDE_KEYS: usize = 1 << 10;
/// How many results to write at once.
const SAVED_AT_ONCE: usize = 1_000;
/// The most results in one part of a saved file, when each part may read the file from its start.
const LARGEST_PART: usize = 50_000;
/// How much text of a saved file the page gets at once, and how much may wait for it.
const READY: usize = 1 << 18;
const READY_ROOM: usize = 4 << 20;

const DATA_CHANGED: &str =
    "The data on the service changed while this file was open, so everything was looked up again.";

/// Only the header says whose values these are, and the question didn't read them.
const OTHER_ROWS: &str = "These columns hold one person's values, and then only the variants that this person carries count. Ask the question with these columns first, and save it then.";

/// What to do next.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Hand over the bytes of the file from here to there.
    Read { from: u64, to: u64, why: Asker },
    /// Ask again. There is more to do.
    Busy,
    /// Nothing, until something is asked.
    Idle,
}

/// Who asked for the bytes that come next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Asker {
    Scan,
    View,
    Saving,
}

/// Rows whose text is read from the file again.
#[derive(Debug, Default)]
struct Texts {
    known: BTreeMap<usize, String>,
    room: usize,
    passage: Option<Passage>,
    /// How many bytes to ask for. It grows, because a passage may be short or the whole file.
    piece: u64,
}

impl Texts {
    fn clear(&mut self) {
        self.known.clear();
        self.room = 0;
    }

    fn keep(&mut self, row: usize, text: &str) {
        self.room += text.len();
        if let Some(old) = self.known.insert(row, text.to_owned()) {
            self.room -= old.len();
        }
    }

    /// Whether the text of each of these rows is there. If not, start to read.
    fn have(&mut self, contents: &Contents, rows: &BTreeSet<usize>) -> bool {
        let missing = self.missing(rows);
        if missing.is_empty() {
            return true;
        }
        if self
            .passage
            .as_ref()
            .is_some_and(|passage| passage.finds(&missing))
        {
            return false;
        }
        if self.room > TEXT_ROOM {
            self.known.retain(|row, _| rows.contains(row));
            self.room = self.known.values().map(String::len).sum();
        }
        let mut found = Vec::new();
        let keep = |row, text: &str| found.push((row, text.to_owned()));
        let earlier = self.passage.take();
        let going_on = earlier.and_then(|passage| passage.go_on(&contents.places, missing, keep));
        for (row, text) in found {
            self.keep(row, &text);
        }
        self.passage = going_on.or_else(|| {
            self.piece = FIRST_PIECE / 2;
            Passage::new(&contents.places, self.missing(rows))
        });
        self.missing(rows).is_empty()
    }

    fn missing(&self, rows: &BTreeSet<usize>) -> VecDeque<usize> {
        let missing = rows.iter().filter(|row| !self.known.contains_key(row));
        missing.copied().collect()
    }

    fn is_at(&self, at: u64) -> bool {
        self.passage.as_ref().and_then(Passage::at) == Some(at)
    }

    /// The next byte of the file that it needs, and how many.
    fn wants(&mut self) -> Option<(u64, u64)> {
        let at = self.passage.as_ref()?.at()?;
        let piece = self.piece;
        self.piece = (piece * 2).min(PIECE);
        Some((at, piece))
    }

    fn feed(&mut self, contents: &Contents, bytes: Option<&[u8]>) -> Result<(), Fault> {
        let Some(mut passage) = self.passage.take() else {
            return Ok(());
        };
        let mut found = Vec::new();
        let keep = |row, text: &str| found.push((row, text.to_owned()));
        let read = passage.feed(&contents.places, bytes, keep);
        for (row, text) in found {
            self.keep(row, &text);
        }
        read.map_err(|message| Fault::new("io_error", &message))?;
        self.passage = Some(passage);
        Ok(())
    }
}

/// Which columns a table has, and what a saved VCF adds.
#[derive(Debug)]
struct Output {
    table: Table,
    annotated: AnnotatedVcf,
    /// Whether a line needs replies.
    looks_up: bool,
    /// The parts of a reply that it shows.
    fields: Vec<String>,
}

impl Output {
    /// What to ask for. If it says for each line whether that matches, it also needs the reply that
    /// the filter read.
    fn scopes(&self, run: &Run) -> Vec<Wanted> {
        let (shown, read) = (run.plan.shown(&self.fields), run.plan.read());
        if !self.table.marks_lines() || read.is_in(&shown) {
            return vec![shown];
        }
        let shown = (!shown.is_in(&read)).then_some(shown);
        shown.into_iter().chain([read]).collect()
    }
}

/// How to save the results.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Form {
    #[serde(skip)]
    offline: bool,
    format: Format,
    /// The columns of a table. None are the command's usual ones, whatever the page shows.
    columns: Option<Vec<String>>,
    /// Also the variants that the filter hides and that have a note.
    #[serde(default, rename = "withHiddenNotes")]
    with_hidden_notes: bool,
    /// Of the results, only the variants that have a note.
    #[serde(skip)]
    only_notes: bool,
    /// A variant that the filter hides has no note in the file, also if its row is there for
    /// another one. What goes along is told by name.
    #[serde(skip)]
    is_exact: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Format {
    Tsv,
    Xlsx,
    Vcf,
}

/// Counts the lookups that a saved file still needs, a little at a time.
#[derive(Debug)]
struct Tally {
    form: Form,
    /// Count known transcript lines when reporting the size of a workbook.
    workbook_fields: Option<Vec<String>>,
    /// What to ask for. None if nothing is looked up.
    scopes: Vec<Wanted>,
    /// What the file has, once that is known.
    listed: Option<Alleles>,
    /// The next result.
    next: usize,
    /// The first allele of the last row of a VCF that was counted.
    last: Option<Place>,
    waiting: usize,
    refused: usize,
    failed: usize,
    /// What the file has though the table hasn't, by name, and how many more there are.
    along: (Vec<String>, usize),
    is_done: bool,
}

/// So many variants are named.
const NAMED: usize = 3;

native_only! {
    impl Form {
        /// A VCF with annotations only when a client was attached.
        pub(crate) fn native(offline: bool, format: Format) -> Self {
            Self {
                offline,
                format,
                columns: None,
                with_hidden_notes: false,
                only_notes: false,
                is_exact: false,
            }
        }

        /// Which of the variants with a note it has.
        pub(crate) fn with_notes(self, only_notes: bool, with_hidden_notes: bool) -> Self {
            Self {
                only_notes,
                with_hidden_notes,
                is_exact: true,
                ..self
            }
        }
    }
}

impl Tally {
    fn told(&self, hidden_notes: usize) -> ToSave {
        let has_all = self.waiting == 0;
        ToSave {
            to_look_up: self.waiting,
            hidden_notes,
            along: self.along.clone(),
            refused: has_all.then_some(self.refused),
            failed: has_all.then_some(self.failed),
        }
    }
}

/// What a page is told before it saves.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToSave {
    pub(crate) to_look_up: usize,
    /// How many variants with a note the file won't have, because the filter hides them.
    hidden_notes: usize,
    /// What the file has though the table hasn't, by name, and how many more there are. A page
    /// doesn't ask for it.
    #[serde(skip)]
    pub along: (Vec<String>, usize),
    /// How many the service refused, once every reply is there.
    #[serde(skip_serializing_if = "Option::is_none")]
    refused: Option<usize>,
    /// How many it could never answer for.
    #[serde(skip_serializing_if = "Option::is_none")]
    failed: Option<usize>,
}

#[derive(Debug)]
struct Saving {
    is_vcf: bool,
    book: Option<xlsx::Book>,
    output: Output,
    /// Whether somebody chose the columns.
    has_columns: bool,
    with_hidden_notes: bool,
    only_notes: bool,
    is_exact: bool,
    /// The notes as they were when somebody saved.
    notes: BTreeMap<Place, String>,
    /// What the file has: the results, and the hidden variants with a note if those were asked
    /// for. None until the results are known.
    listed: Option<Alleles>,
    /// The results in their order, if the page has them in another one: a table that shows
    /// transcripts can have the lines of one allele in several places.
    sorted: Option<Vec<Entry>>,
    /// The results of the part that is being written, and how many of them are written.
    part: Vec<Entry>,
    written: usize,
    /// The results of the part before this one have been asked for, unless a reply went away or
    /// never came since. The other number is how many were gone by then.
    asked: (usize, u64),
    /// Whether the text of all rows of that part is there.
    has_text: bool,
    /// The first result after that part, and whether there may be one.
    next: usize,
    has_more: bool,
    has_header: bool,
    /// The last row that was written, to write each row of a VCF once.
    last: Option<Place>,
    texts: Texts,
    /// What the page can take.
    ready: String,
    is_done: bool,
}

impl Saving {
    fn new(form: &Form, output: Output, notes: &Notes) -> Result<Self, Fault> {
        let book = (form.format == Format::Xlsx)
            .then(xlsx::Book::new)
            .transpose()
            .map_err(book_error)?;
        Ok(Self {
            book,
            is_vcf: form.format == Format::Vcf,
            output,
            has_columns: form.columns.is_some(),
            with_hidden_notes: form.with_hidden_notes,
            only_notes: form.only_notes,
            is_exact: form.is_exact,
            notes: notes.texts(),
            listed: None,
            sorted: None,
            part: Vec::new(),
            written: 0,
            asked: (0, 0),
            has_text: false,
            next: 0,
            has_more: true,
            has_header: false,
            last: None,
            texts: Texts::default(),
            ready: String::new(),
            is_done: false,
        })
    }

    /// Go on with the next part once this one is written.
    fn turn(&mut self, run: &Run, size: usize) {
        if self.written < self.part.len() || !self.has_more {
            return;
        }
        let listed = self.listed.as_ref().filter(|_| self.is_vcf);
        self.part = match (listed, &self.sorted) {
            (Some(listed), _) => listed.entries(self.next, size),
            (None, Some(sorted)) => sorted.iter().skip(self.next).take(size).copied().collect(),
            (None, None) => run.entries(self.next, size),
        };
        self.next += self.part.len();
        self.has_more = self.part.len() == size;
        self.written = 0;
        self.asked.0 = 0;
        self.has_text = false;
        self.texts.clear();
    }

    /// The results that are still to be written in this part.
    fn rest(&self) -> &[Entry] {
        self.part.get(self.written..).unwrap_or_default()
    }

    /// What to ask for.
    fn scopes(&self, run: &Run) -> Vec<Wanted> {
        if self.is_vcf {
            vec![run.plan.shown(&self.output.fields)]
        } else {
            self.output.scopes(run)
        }
    }
}

/// What a page is told about the work so far. Every count is of alleles.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress<'a> {
    pub(crate) bytes_read: u64,
    pub(crate) bytes_total: u64,
    /// Whether the file is read, every allele is decided, and the results have their order.
    pub(crate) done: bool,
    pub(crate) variants: usize,
    /// Those that match.
    pub(crate) results: usize,
    /// Those that a page can show: the ones that match, and the unknown ones if they were asked
    /// for.
    listed: usize,
    pub(crate) unknown: usize,
    pub(crate) to_look_up: usize,
    pub(crate) looked_up: usize,
    pub(crate) failed: usize,
    /// Whether the count of results is the last one.
    decided: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) held: Option<Held>,
    #[serde(skip_serializing_if = "is_false")]
    save_needs_lookups: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub(crate) counts_to_look_up: usize,
    conditions: Vec<Condition<'a>>,
    related: Vec<Related<'a>>,
    #[serde(flatten)]
    who: Who<'a>,
    unreadable: &'a Unreadables,
    notes: Vec<String>,
    my_notes: Counts,
    summary: Summary,
}

#[derive(Debug, Serialize)]
struct Condition<'a> {
    text: &'a str,
    variants: usize,
    #[serde(rename = "atMost", skip_serializing_if = "is_false")]
    at_most: bool,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !value
}

/// A cell of a page.
#[derive(Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Cell {
    /// The value. Empty if the file or the service has none.
    Text(String),
    /// Why there is no value.
    Without {
        state: State,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It isn't looked up yet.
    Waiting,
    /// The service has no record of the allele. The reason says where else ClinVar has it, if it does.
    None,
    /// The requested value could not be determined.
    Unknown,
    /// The service refused the allele.
    Refused,
    /// The lookup failed.
    Failed,
    /// The allele is of a kind that can't be looked up.
    Skipped,
}

/// One allele of a page.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Shown {
    /// Partners in the current two_hits question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partners: Option<Vec<super::Partner>>,
    pub row: usize,
    pub alt: String,
    /// As the service names it. None if it can't be looked up.
    pub name: Option<String>,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub note: String,
    pub saved: bool,
    pub lines: Vec<Vec<Cell>>,
    /// What the filter says about each line, if they may differ.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<&'static str>>,
    /// The transcripts that match and have no line.
    #[serde(rename = "matchedElsewhere", skip_serializing_if = "Vec::is_empty")]
    pub elsewhere: Vec<Elsewhere>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Elsewhere {
    pub gene: String,
    /// None if only the gene is known, because it has no canonical transcript.
    pub transcript: Option<String>,
}

/// What the filter says about the transcripts of one result.
#[derive(Debug, Default)]
struct Marks {
    lines: Vec<Answer>,
    elsewhere: Vec<Elsewhere>,
}

/// Which part of the results a page shows.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct View {
    pub from: usize,
    pub count: usize,
    /// Only those that have a note.
    #[serde(default)]
    pub noted: bool,
}

/// A page of results.
#[derive(Debug, Serialize)]
pub struct Page<'a> {
    header: &'a [String],
    pub(crate) entries: Vec<Shown>,
    pub(crate) total: usize,
}

fn book_error(e: std::io::Error) -> Fault {
    Fault::new("xlsx", &e.to_string())
}

/// A part of the file to save.
#[derive(Debug, Serialize)]
pub struct Saved {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Vec<u8>>,
    pub done: bool,
}

/// Alleles for the page to send.
#[derive(Debug, Serialize)]
pub struct ToSend {
    pub id: u32,
    pub alleles: usize,
    pub body: String,
}

#[derive(Debug)]
pub struct Session {
    size: u64,
    plans: Plans,
    contents: Contents,
    /// The header from the read before, until the file is read again as far as that.
    header: Option<Header>,
    scan: Option<Scan>,
    /// Whose values the question reads.
    crew: Crew,
    run: Option<Run>,
    output: Option<Output>,
    replies: Replies,
    texts: Texts,
    /// The page that was asked for last.
    view: View,
    pub(crate) notes: Notes,
    /// The results that have a note, if a viewer shows only those.
    noted: Option<Vec<Place>>,
    saving: Option<Saving>,
    /// The caller numbers its streams so a late stop or confirmation cannot affect another.
    save_id: Option<u64>,
    /// Only the notes actually covered by the finished stream, until the caller confirms it.
    pending: Option<notes::Written>,
    /// Rows that wait for alleles that were sent.
    asked: BTreeSet<Place>,
    /// It asked for the bytes from here on.
    asker: Option<(Asker, u64)>,
    /// Why the file could be read no further.
    broken: Option<Fault>,
    /// The file is read again for another sample, and nothing is worth showing before its end.
    reads_again: bool,
    /// The column whose values are being counted.
    count: Option<Count>,
    tally: Option<Tally>,
    /// Other filters that are counted beside the question.
    counting: Option<Counting>,
    /// Circle and chart counts beside the question, one slot per kind.
    diagrams: Diagrams,
    /// Whether the diagrams are counted while the file is still read.
    counts_along: bool,
    /// Why the file that was being saved can't be finished.
    broke_saving: Option<Fault>,
    /// Whether that file needs lookups that nobody has fetched. The page is told, because it may
    /// have heard before that there are none.
    save_needs_lookups: bool,
}

native_only! {
    impl Session {
        /// Keep the file index and edits, but no answers or outstanding requests.
        pub(crate) fn forget_answers(&mut self) {
            self.replies = Replies::default();
            self.run = None;
            self.output = None;
            self.asked.clear();
            self.finish_question();
        }

        pub(crate) fn pairs_pending(&self) -> bool {
            self.run.as_ref().is_some_and(Run::pairs_pending) || self.diagrams.pairs_pending()
        }

        /// First unresolved data row of the current question or save.
        pub(crate) fn first_pending(&self) -> Option<usize> {
            let run = self.run.as_ref()?;
            let choices = self
                .count
                .as_ref()
                .and_then(|c| c.watch.run.first_pending());
            let page = self.viewed(run).0.into_iter().find_map(|place| {
                let output = self.output.as_ref()?;
                (output.looks_up && self.outcome(run, output, place).is_none())
                    .then(|| self.row_of(place))
                    .flatten()
            });
            let saving = self
                .saving
                .as_ref()
                .and_then(|s| self.row_of(s.rest().first()?.place));
            run.first_pending()
                .into_iter()
                .chain(choices)
                .chain(self.diagrams.first_pending())
                .chain(saving)
                .chain(page)
                .min()
                .map(|row| self.contents.unreadable.number(row))
        }

        /// The first requested row of a reread, or the next row in a scan.
        pub(crate) fn next_row(&self) -> usize {
            let passage = match self.asker {
                Some((Asker::Saving, _)) => self.saving.as_ref().and_then(|s| s.texts.passage.as_ref()),
                Some((Asker::View, _)) => self.texts.passage.as_ref(),
                _ => None,
            };
            if let Some(row) = passage.and_then(|p| p.wanted.front()) {
                return self.contents.unreadable.number(*row);
            }
            self.contents.columns.rows() + self.contents.unreadable.count + 1
        }
    }
}

impl Session {
    /// `size` is the length of the file in bytes.
    pub fn new(size: u64, named: Named, ask: Ask) -> Result<Self, Fault> {
        Ok(Self {
            size,
            plans: Plans::new(named, ask)?,
            contents: Contents::default(),
            header: None,
            scan: Some(Scan::new()),
            crew: Crew::default(),
            run: None,
            output: None,
            replies: Replies::default(),
            texts: Texts::default(),
            view: View::default(),
            notes: Notes::default(),
            noted: None,
            saving: None,
            save_id: None,
            pending: None,
            asked: BTreeSet::new(),
            asker: None,
            broken: None,
            reads_again: false,
            count: None,
            tally: None,
            counting: None,
            diagrams: Diagrams::default(),
            counts_along: false,
            broke_saving: None,
            save_needs_lookups: false,
        })
    }

    pub fn header(&self) -> Option<(&Header, Option<&str>)> {
        let run = self.run.as_ref()?;
        Some((self.known_header()?, run.plan.assembly.as_deref()))
    }

    /// Everybody whose role is known, whether the question reads their values or not.
    pub fn who(&self) -> Who<'_> {
        self.crew.who()
    }

    pub(crate) fn known_header(&self) -> Option<&Header> {
        let is_read = self.contents.has_header;
        let read = is_read.then_some(&self.contents.header);
        read.or(self.header.as_ref())
    }

    /// What to do for these, once the header is there.
    fn plan(&self, plans: &Plans) -> Result<Option<(Plan, Crew)>, Fault> {
        let Some(header) = self.known_header() else {
            return Ok(None);
        };
        let crew = plans.crew(header)?;
        Ok(Some((plans.plan(header, &crew.cast)?, crew)))
    }

    /// Ask something else. The kept columns answer it, unless it is about somebody else.
    pub fn ask(&mut self, ask: Ask) -> Result<(), Fault> {
        self.ask_on(self.plans.named.clone(), ask)
    }

    /// Change the file's build before looking anything up.
    pub(crate) fn ask_on(&mut self, named: Named, ask: Ask) -> Result<(), Fault> {
        let mut plans = Plans::new(named, ask)?;
        let is_gone = self.gone().is_some();
        if let Some(header) = self.known_header() {
            let (plan, crew) = plans.resolve(header)?;
            self.output = Some(output(&plans, &plan, &crew.cast));
            let had_failures = self.replies.forget_failures();
            // Before the header is read again, whose values to keep is still open.
            let is_kept =
                !self.contents.has_header || self.contents.columns.keeps().has(&crew.keep());
            let keeps_run = !had_failures
                && plans.has_same_rows(&self.plans)
                && crew.cast.samples() == self.crew.cast.samples()
                && crew.cast.family() == self.crew.cast.family()
                && crew.cast.shares() == self.crew.cast.shares();
            let mut run = self.run.take().filter(|_| keeps_run);
            if run.as_mut().is_none_or(|run| !run.take(&plan)) {
                self.asked.clear();
                run = Some(Run::new(plan));
            }
            self.run = run;
            if !is_kept || is_gone {
                self.read_again();
            }
            self.crew = crew;
        } else if is_gone {
            self.read_again();
        }
        self.plans = plans;
        self.finish_question();
        Ok(())
    }

    fn finish_question(&mut self) {
        self.count = None;
        self.tally = None;
        self.counting = None;
        self.diagrams = Diagrams::default();
        self.saving = None;
        self.save_id = None;
        self.pending = None;
        self.broke_saving = None;
        self.view = View::default();
        self.texts.passage = None;
        self.save_needs_lookups = false;
    }

    /// Read the file from its start, for the values of somebody else.
    fn read_again(&mut self) {
        let before = std::mem::take(&mut self.contents);
        self.contents.focus = before.focus.map(|mut focus| {
            focus.near.clear();
            focus
        });
        if before.has_header {
            self.header = Some(before.header);
        }
        self.scan = Some(Scan::new());
        self.texts = Texts::default();
        self.asker = None;
        self.broken = None;
        self.reads_again = true;
    }

    /// Why there are no rows any more: the file couldn't be read again.
    pub fn gone(&self) -> Option<&Fault> {
        self.broken.as_ref().filter(|_| self.reads_again)
    }

    pub fn limit_replies(&mut self, room: usize) {
        self.replies.limit(room);
    }

    /// The service has other data now, so everything that it said before is gone.
    fn start_again(&mut self) -> Result<(), Fault> {
        self.run = self.plan(&self.plans)?.map(|(plan, _)| Run::new(plan));
        self.asked.clear();
        if let Some(count) = self.count.take().filter(|c| c.wish.complete) {
            self.choices(count.wish)?;
        }
        self.tally = None;
        if let Some(counting) = self.counting.take() {
            self.counting = self.counting_of(counting.wish)?;
        }
        self.diagrams
            .restart(&self.plans, &self.contents, self.header.as_ref())?;
        if self.saving.take().is_some() {
            let message =
                "The data on the service changed while the file was being saved. Save it again.";
            self.broke_saving = Some(Fault::new("data_changed", message));
        }
        Ok(())
    }

    /// Do a little work, or say which bytes are needed for more.
    pub fn step(&mut self) -> Step {
        if let Some((at, piece)) = self.texts.wants() {
            return self.read(Asker::View, at, piece);
        }
        if let Some(run) = &mut self.run {
            for _ in 0..ROWS_AT_ONCE {
                if run.advance(&self.contents, &self.replies).is_none() {
                    break;
                }
            }
            if !run.has_seen(&self.contents) {
                return Step::Busy;
            }
        }
        if let Some(count) = &mut self.count
            && !count.is_done(&self.contents)
            && (self.scan.is_none() || count.watch.run.phase().is_none())
        {
            count.go_on(&self.contents, &self.replies, ROWS_AT_ONCE);
            return Step::Busy;
        }
        if self.tally_some_more() {
            return Step::Busy;
        }
        if self.write_on() {
            return Step::Busy;
        }
        let saving = self.saving.as_mut();
        if let Some((at, piece)) = saving.and_then(|saving| saving.texts.wants()) {
            return self.read(Asker::Saving, at, piece);
        }
        // Two hits are known only at the end of the file.
        if self.counts_along
            && self.scan.is_some()
            && !self.diagrams.pairs_pending()
            && self.count_diagrams()
        {
            return Step::Busy;
        }
        if let Some(scan) = &self.scan {
            let at = scan.at();
            let piece = at.clamp(FIRST_PIECE, PIECE);
            return self.read(Asker::Scan, at, piece);
        }
        if let Some(run) = &mut self.run {
            run.finish_pairs(&self.contents);
        }
        if let Some(run) = &mut self.run
            && !run.is_sorted()
            && run.is_decided(&self.contents)
        {
            run.sort(&self.contents);
            return Step::Busy;
        }
        // Whoever opened the file sees its first rows before anything is counted beside them.
        if let Some(counting) = &mut self.counting
            && counting.go_on(&self.contents, &self.replies, ROWS_AT_ONCE)
        {
            return Step::Busy;
        }
        if self.count_diagrams() {
            return Step::Busy;
        }
        self.look_what_to_save_needs();
        Step::Idle
    }

    /// Count some more rows for the diagrams. False if there are none left.
    fn count_diagrams(&mut self) -> bool {
        let rows = if self.counts_along {
            ROWS_BESIDE_KEYS
        } else {
            ROWS_AT_ONCE
        };
        self.diagrams.go_on(&self.contents, &self.replies, rows)
    }

    /// Note whether the saved file needs lookups. After a batch, that is so until none is left.
    fn look_what_to_save_needs(&mut self) {
        let saving = self.saving.take_if(|saving| saving.output.looks_up);
        let (Some(run), Some(mut saving)) = (&self.run, saving) else {
            self.save_needs_lookups = false;
            return;
        };
        self.save_needs_lookups =
            !self.replies.is_stopped() && !self.new_for_saving(run, &mut saving, 1).1.is_empty();
        self.saving = Some(saving);
    }

    fn read(&mut self, why: Asker, at: u64, piece: u64) -> Step {
        self.asker = Some((why, at));
        Step::Read {
            from: at.min(self.size),
            to: (at + piece).min(self.size),
            why,
        }
    }

    /// The bytes that [`step`](Self::step) asked for. None are the end of the file.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        let bytes = (!bytes.is_empty()).then_some(bytes);
        // Something else may have been asked while the bytes were on their way.
        match (self.asker.take(), &mut self.saving) {
            (Some((Asker::View, at)), _) if self.texts.is_at(at) => {
                self.texts.feed(&self.contents, bytes)
            }
            (Some((Asker::Saving, at)), Some(saving)) if saving.texts.is_at(at) => {
                let read = saving.texts.feed(&self.contents, bytes);
                if let Err(fault) = &read {
                    self.saving = None;
                    self.broke_saving = Some(fault.clone());
                }
                read
            }
            (Some((Asker::Scan, _)), _) => {
                let read = self.feed_scan(bytes);
                self.broken = read.as_ref().err().cloned();
                read
            }
            _ => Ok(()),
        }
    }

    /// The browser couldn't read those bytes.
    pub fn lose_file(&mut self, message: &str) -> Fault {
        let fault = Fault::new("io_error", message);
        self.asker = None;
        self.texts.passage = None;
        if self.scan.take().is_some() {
            self.broken = Some(fault.clone());
        }
        if self.saving.take().is_some() {
            self.broke_saving = Some(fault.clone());
        }
        fault
    }

    fn feed_scan(&mut self, bytes: Option<&[u8]>) -> Result<(), Fault> {
        let Some(mut scan) = self.scan.take() else {
            return Ok(());
        };
        let mut watcher = Watcher {
            plans: &mut self.plans,
            count_phase: self
                .counting
                .as_ref()
                .and_then(Counting::phase)
                .or_else(|| self.diagrams.phase()),
            replies: &self.replies,
            run: &mut self.run,
            output: &mut self.output,
            crew: &mut self.crew,
            texts: &mut self.texts,
            notes: &mut self.notes,
            fault: None,
        };
        let read = scan.feed(bytes, &mut self.contents, &mut watcher);
        let fault = watcher.fault;
        read.map_err(|message| fault.unwrap_or_else(|| Fault::new("invalid_vcf", &message)))?;
        if bytes.is_some() {
            self.scan = Some(scan);
        } else {
            self.reads_again = false;
            if self.notes.place(&self.contents) {
                self.find_noted();
                self.tally = None;
            }
        }
        Ok(())
    }

    /// Compare all replies, including those needed only for a diagram or a gene search.
    #[doc(hidden)]
    pub fn report_build(&self) -> Summary {
        self.report_after(&BTreeSet::new())
    }

    native_only! {
        /// Distinct failed alleles for the current question, including its charts.
        pub(crate) fn failed_lookups(&self) -> &BTreeSet<Box<str>> {
            &self.replies.failures
        }
    }

    pub(crate) fn report_after(&self, failed: &BTreeSet<Box<str>>) -> Summary {
        let mut summary = Summary::default();
        summary.faults = failed.union(&self.replies.failures).count();
        summary.count_misfits(self.replies.misfits());
        if let Some(header) = self.known_header() {
            summary.read_as(header);
            summary.compare_builds(header);
        }
        summary
    }

    pub fn progress(&self) -> Option<Progress<'_>> {
        let run = self.run.as_ref()?;
        let mut summary = run.summary();
        summary.read_from(&self.crew.cast);
        if !run.looks_up() {
            // Nothing is looked up for the results, only for the rows on the screen.
            summary.count_misfits(self.replies.misfits());
        }
        if let Some(header) = self.known_header() {
            summary.read_as(header);
            summary.compare_builds(header);
        }
        let hides_unknown = run
            .plan
            .selection
            .as_ref()
            .is_some_and(|rows| !rows.keep_unknown);
        let conditions = run.steps().map(|(text, variants, at_most)| Condition {
            text,
            variants,
            at_most,
        });
        let lookups = run.lookups();
        let mut notes = summary.lines(run.looks_up(), hides_unknown);
        if self.replies.has_changed() {
            notes.push(DATA_CHANGED.to_owned());
        }
        Some(Progress {
            bytes_read: self
                .scan
                .as_ref()
                .map_or(self.size, Scan::at)
                .min(self.size),
            bytes_total: self.size,
            done: self.is_read() && run.is_decided(&self.contents) && run.is_sorted(),
            variants: run.seen(),
            results: run.matches(),
            listed: run.listed(),
            unknown: run.undecided(),
            to_look_up: lookups.waiting,
            looked_up: lookups.done,
            failed: lookups.failed,
            decided: self.is_read() && run.has_results(&self.contents),
            held: self.replies.held(lookups.waiting),
            save_needs_lookups: self.save_needs_lookups,
            counts_to_look_up: self.counting.as_ref().map_or(0, Counting::to_look_up)
                + self.diagrams.to_look_up(),
            conditions: conditions.collect(),
            related: run.related(),
            who: self.who(),
            unreadable: &self.contents.unreadable,
            notes,
            my_notes: self.notes.counts(),
            summary,
        })
    }

    /// Lines skipped while reading this file.
    pub fn unreadable(&self) -> &Unreadables {
        &self.contents.unreadable
    }

    /// Counts of current notes and changes since the last successful write.
    pub fn note_counts(&self) -> Counts {
        self.notes.counts()
    }

    /// Whether the file was read to its end.
    pub fn is_read(&self) -> bool {
        self.scan.is_none() && self.broken.is_none()
    }

    /// Whether everything is done with the rows read so far that needs no reply.
    pub fn has_caught_up(&self) -> bool {
        let has_seen = |run: &Run| {
            let sorts = self.is_read() && !run.is_sorted() && run.is_decided(&self.contents);
            run.has_seen(&self.contents) && !sorts
        };
        !self.reads_again && self.run.as_ref().is_some_and(has_seen)
    }

    /// What came of an allele's lookup, as the output shows it. None if it is yet to come.
    fn outcome(&self, run: &Run, output: &Output, place: Place) -> Option<Outcome> {
        let allele = match run.lookup(&self.contents, place)? {
            Lookup::Skip(reason) => return Some(Outcome::NotLookedUp { reason }),
            Lookup::Send(allele) => allele,
        };
        let wanted = run.plan.shown(&output.fields);
        let mut outcome = self.replies.get(&wanted, &allele)?;
        if let Outcome::Ok { result } = &mut outcome {
            result.keep_only(&output.fields);
        }
        Some(outcome)
    }

    /// The alleles of the page that was asked for last, and how many there are in all.
    fn viewed(&self, run: &Run) -> (Vec<Place>, usize) {
        let View { from, count, noted } = self.view;
        if !noted {
            let all = self.noted.as_ref().map(Vec::len);
            let shown = self.on_screen(run, from, count);
            return (shown, all.unwrap_or(run.listed()));
        }
        let all = run.among(self.notes.places());
        let shown = all.iter().skip(from).take(count).copied();
        (shown.collect(), all.len())
    }

    /// The results from one on, or those of them with a note if a viewer shows only those.
    fn on_screen(&self, run: &Run, from: usize, count: usize) -> Vec<Place> {
        match &self.noted {
            Some(all) => all.iter().skip(from).take(count).copied().collect(),
            None => run.alleles(from, count),
        }
    }

    /// The part of the results that a page shows. None if its text must be read first.
    pub fn page(&mut self, view: View) -> Option<Page<'_>> {
        self.page_for(view, false)
    }

    // Text pages render the status alongside a blank frequency. Only frames
    // need its cause in the frequency cell itself.
    pub(crate) fn page_for(&mut self, view: View, frame: bool) -> Option<Page<'_>> {
        self.view = view;
        if self.reads_again {
            return None;
        }
        let (places, total) = self.viewed(self.run.as_ref()?);
        let rows = places.iter().filter_map(|place| self.row_of(*place));
        let rows: BTreeSet<_> = rows.collect();
        if !self.texts.have(&self.contents, &rows) {
            return None;
        }
        let (run, output) = (self.run.as_ref()?, self.output.as_ref()?);
        let shown = places
            .into_iter()
            .filter_map(|place| self.shown(run, output, place, frame));
        Some(Page {
            header: output.table.header(),
            entries: shown.collect(),
            total,
        })
    }

    fn shown(&self, run: &Run, output: &Output, place: Place, frame: bool) -> Option<Shown> {
        let allele = self.contents.columns.allele(place.0, place.1)?;
        let outcome = output
            .looks_up
            .then(|| self.outcome(run, output, place))
            .flatten();
        // Both come from replies, and wait together if one of those isn't there.
        let (outcome, marks) = outcome.zip(self.marks(run, output, place)).map_or_else(
            || (None, Marks::default()),
            |(one, other)| (Some(one), other),
        );
        let own = &marks.lines;
        let word = |answer: &Answer| match answer {
            Answer::Yes => "yes",
            Answer::No => "no",
            Answer::Unknown => "unknown",
        };
        let (note, saved) = self.notes.get(place);
        let lines = self.lines(output, &self.texts, place, own, outcome.as_ref(), note)?;
        let cells = |(index, line): (usize, Vec<String>)| {
            let refusal = outcome
                .as_ref()
                .and_then(Outcome::reply)
                .and_then(|r| Table::refusal(r, index));
            let cells = line.into_iter().zip(output.table.sources());
            cells
                .map(|(text, source)| {
                    if frame
                        && text.is_empty()
                        && let Some((prefix, _)) = refusal
                        && matches!(source, Source::Reply(field) if field.starts_with(prefix))
                    {
                        return Cell::Without {
                            state: State::Refused,
                            reason: None,
                        };
                    }
                    cell(text, *source, outcome.as_ref(), frame)
                })
                .collect()
        };
        Some(Shown {
            partners: run.partners(place),
            row: self.contents.unreadable.number(self.row_of(place)?),
            alt: allele.alt.to_owned(),
            name: match run.wire(&self.contents, &allele) {
                Lookup::Send(name) => Some(name),
                Lookup::Skip(_) => None,
            },
            note: note.to_owned(),
            saved,
            lines: lines.into_iter().enumerate().map(cells).collect(),
            answers: (!own.is_empty()).then(|| own.iter().map(word).collect()),
            elsewhere: marks.elsewhere,
        })
    }

    /// What the header of a column offers. None if it is still being counted.
    pub fn choices(&mut self, wish: Wish) -> Result<Option<Choices>, Fault> {
        let (field, id) = wish.field()?;
        if id.two_hits() {
            // Only a completed whole-file question can supply yes, no and unknown.
            // A narrower filter may have removed a partner.
            let run = self
                .run
                .as_ref()
                .filter(|run| {
                    run.plan.selection.as_ref().is_some_and(|s| {
                        s.filter.pairs.is_some() && !s.filter.filter().names(&|_| true)
                    })
                })
                .or_else(|| self.diagrams.whole_file_pairs())
                .filter(|run| self.is_read() && run.has_results(&self.contents));
            return Ok(Some(wish.pair_choices(run)));
        }
        if self.run.is_none() || self.reads_again {
            return Ok(None);
        }
        let is_whole = self.is_read();
        let is_same = |count: &Count| count.wish == wish;
        let is_ready = |count: &mut Count| {
            is_same(count)
                && count.is_done(&self.contents)
                && (is_whole || count.watch.run.phase().is_none())
        };
        if let Some(count) = self.count.take_if(is_ready) {
            return Ok(Some(count.choices(is_whole)));
        }
        if !self.count.as_ref().is_some_and(is_same) {
            let cast = &self.crew.cast;
            let (plan, column) = self
                .plans
                .beside(&self.contents.header, cast, id, &wish.field)?;
            self.count = Some(Count::new(wish, field, column, plan));
        }
        Ok(None)
    }

    /// Start to count these. None before the header is read.
    fn counting_of(&self, wish: counts::Wish) -> Result<Option<Counting>, Fault> {
        let within = wish.within.as_deref().unwrap_or_default();
        conditions(within)?;
        let Some(header) = self.known_header() else {
            return Ok(None);
        };
        let plan = |filter: &String| {
            let plans = self.plans.counting(filter, within)?;
            let crew = plans.crew(header)?;
            plans.plan(header, &crew.cast)
        };
        let plans = wish.filters.iter().map(plan).collect();
        Ok(Some(Counting::new(wish, plans)))
    }

    /// What each of these filters would find among the variants of the file, for the same people as
    /// the question. None while they are being counted.
    pub fn counts(&mut self, wish: counts::Wish) -> Result<Option<Vec<counts::Count>>, Fault> {
        if let Some(fault) = &self.broken {
            return Err(fault.clone());
        }
        if !self.counting.as_ref().is_some_and(|one| one.wish == wish) {
            self.counting = self.counting_of(wish)?;
            if let Some(phase) = self.counting.as_ref().and_then(Counting::phase)
                && self.contents.has_header
                && self.contents.columns.keeps().phase != Some(phase)
            {
                self.read_again();
            }
        }
        let counting = self.counting.as_ref().filter(|_| self.is_read());
        Ok(counting.and_then(|counting| counting.told(&self.contents)))
    }

    /// Count circle parts or chart bars beside the question on screen. None while still counting.
    pub fn diagram(
        &mut self,
        kind: DiagramKind,
        within: Option<String>,
        who: Option<DiagramWho>,
    ) -> Result<Option<DiagramResult>, Fault> {
        if let Some(fault) = &self.broken {
            return Err(fault.clone());
        }
        let ready = self.is_read();
        let result = self.diagrams.ask(
            kind,
            within,
            who,
            &self.plans,
            &self.contents,
            self.header.as_ref(),
            ready,
        )?;
        if let Some(phase) = self.diagrams.phase()
            && self.contents.has_header
            && self.contents.columns.keeps().phase != Some(phase)
        {
            self.read_again();
            return Ok(None);
        }
        Ok(result)
    }

    fn row_of(&self, (block, index): Place) -> Option<usize> {
        Some(self.contents.columns.row_of(block, index)?.row)
    }

    /// The lines of the command's table for one result, with an empty cell where there is no value.
    fn lines(
        &self,
        output: &Output,
        texts: &Texts,
        (block, index): Place,
        own: &[Answer],
        outcome: Option<&Outcome>,
        note: &str,
    ) -> Option<Vec<Vec<String>>> {
        let place = self.contents.columns.row_of(block, index)?;
        let number = self.contents.unreadable.number(place.row);
        let row = Row::parse(texts.known.get(&place.row)?, number).ok()?;
        let allele = index - place.alleles.start;
        let answer = self.run.as_ref()?.answer((block, index));
        Some(output.table.lines(&row, allele, answer, own, outcome, note))
    }

    /// What the filter says about each line of a result and the transcripts without one, if they
    /// may differ. None if a reply that says it isn't there.
    fn marks(&self, run: &Run, output: &Output, place: Place) -> Option<Marks> {
        if !output.table.marks_lines() {
            return Some(Marks::default());
        }
        let Lookup::Send(name) = run.lookup(&self.contents, place)? else {
            return Some(Marks::default());
        };
        let read = self.replies.get(&run.plan.read(), &name)?;
        let shown = run.plan.shown(&output.fields);
        let shown = self.replies.get(&shown, &name)?;
        let answers = || {
            let rows = run.plan.selection.as_ref()?;
            let allele = self.contents.columns.allele(place.0, place.1)?;
            let (read, shown) = (read.reply()?, shown.reply()?);
            let had_names = read.names.as_ref().is_some_and(|names| !names.is_empty());
            let answer = run.answer(place)?;
            let names = shown.names.as_deref().unwrap_or_default();
            let is_shown = |name: &str| names.iter().any(|row| row.transcript == name);
            let matching = match answer {
                Answer::Yes => rows.filter.matching_transcripts(&&allele, read),
                Answer::No | Answer::Unknown => Vec::new(),
            };
            let elsewhere = matching
                .into_iter()
                .filter(|(_, name)| !name.is_some_and(is_shown))
                .map(|(gene, name)| Elsewhere {
                    gene: gene.to_owned(),
                    transcript: name.map(str::to_owned),
                });
            Some(Marks {
                lines: rows.line_answers(&&allele, answer, read, had_names, shown),
                elsewhere: elsewhere.collect(),
            })
        };
        Some(answers().unwrap_or_default())
    }

    fn has_passed(&self, number: usize) -> bool {
        let last = self.contents.columns.rows().checked_sub(1);
        number == 0 || last.is_some_and(|last| number <= self.contents.unreadable.number(last))
    }

    /// Whether it is certain what the file has as this row, because the reading, the first or a
    /// later one, has come to it or is over.
    pub fn knows_row(&self, number: usize) -> bool {
        self.scan.is_none() || self.has_passed(number)
    }

    /// The place of a row, by its number.
    fn find(&self, number: usize, refusal: &str) -> Result<usize, Fault> {
        let rows = self.contents.columns.rows();
        let broken = || self.broken.clone().filter(|_| !self.has_passed(number));
        let found = self.contents.unreadable.place(number, rows);
        found.ok_or_else(|| broken().unwrap_or_else(|| Fault::new("usage", refusal)))
    }

    /// A row as the file has it, by its number. None if it must be read first.
    pub fn line(&mut self, number: usize) -> Result<Option<&str>, Fault> {
        if !self.knows_row(number) {
            return Ok(None);
        }
        let refusal = format!("Row {number} can't be read, or the file has no such row.");
        let row = self.find(number, &refusal)?;
        if !self.texts.have(&self.contents, &BTreeSet::from([row])) {
            return Ok(None);
        }
        Ok(self.texts.known.get(&row).map(String::as_str))
    }

    /// Have the text of the results from one on read, and of those around them, so that the next
    /// page is there. It is asked for in whole pages, because a new wish starts the reading anew.
    pub fn look(&mut self, from: usize, count: usize) {
        let page = from / count.max(1);
        self.find_noted();
        self.view = View {
            from: page.saturating_sub(1).saturating_mul(count),
            count: count.saturating_mul(4),
            noted: false,
        };
        let Some(run) = self.run.as_ref().filter(|_| !self.reads_again) else {
            return;
        };
        let places = self.viewed(run).0;
        let rows = places.iter().filter_map(|place| self.row_of(*place));
        self.texts.have(&self.contents, &rows.collect());
    }

    /// See which results have a note, if only those are shown.
    fn find_noted(&mut self) {
        if let (Some(noted), Some(run)) = (&mut self.noted, &self.run) {
            *noted = run.among(self.notes.places());
        }
    }

    /// The rows of the results from one on, which of its alleles each is, and the note on that, as
    /// far as their text is there: see [`look`](Self::look).
    pub fn rows_of(&self, from: usize, count: usize) -> Vec<(Row<'_>, usize, &str)> {
        let run = self.run.iter();
        let places = run.flat_map(|run| self.on_screen(run, from, count));
        let row = |place: Place| {
            let found = self.contents.columns.row_of(place.0, place.1)?;
            let number = self.contents.unreadable.number(found.row);
            let row = Row::parse(self.texts.known.get(&found.row)?, number).ok()?;
            let note = self.notes.get(place).0;
            Some((row, place.1 - found.alleles.start, note))
        };
        places.map_while(row).collect()
    }

    /// How many results come before the row with this number. None if the reading hasn't come to it.
    pub fn results_before(&self, number: usize) -> Result<Option<usize>, Fault> {
        if !self.knows_row(number) {
            return Ok(None);
        }
        let refusal = format!("Row {number} can't be read, or the file has no such row.");
        let row = self.find(number, &refusal)?;
        let place = self.contents.columns.row_at(row);
        let Some(place) = place.filter(|_| self.run.is_some()) else {
            return Ok(None);
        };
        let hidden = || format!("Row {number} isn't among those that are shown.");
        let before = self.line_before(&place);
        before
            .map(Some)
            .ok_or_else(|| Fault::new("usage", &hidden()))
    }

    fn line_before(&self, place: &RowPlace) -> Option<usize> {
        let is_it = |one: &Place| one.0 == place.block && place.alleles.contains(&one.1);
        match &self.noted {
            Some(all) => all.iter().position(is_it),
            None => self.run.as_ref()?.before(place),
        }
    }

    /// The filter with brackets that show how it was read, if it mixes `and` and `or` without them.
    pub fn filter_reading(&self) -> Option<&str> {
        let selection = self.run.as_ref()?.plan.selection.as_ref()?;
        selection.filter.filter().reading()
    }

    /// What the header says about a name in FILTER.
    pub fn filter_meaning(&self, name: &str) -> Option<String> {
        let lines = self.contents.header_lines.iter();
        lines
            .filter_map(|line| line.strip_prefix("##FILTER=<")?.strip_suffix('>'))
            .map(super::meta_fields)
            .find(|fields| fields.contains(&("ID", name)))
            .and_then(|fields| fields.into_iter().find(|(key, _)| *key == "Description"))
            .map(|(_, text)| text.replace("\\\"", "\"").replace("\\\\", "\\"))
    }

    /// The next alleles to send: first those of the page that is shown, then those that the
    /// filter and the sort need, then those of the file that is being saved.
    pub fn next_lookup(&mut self, most: Option<usize>, now: u64) -> Option<ToSend> {
        let (id, request) = self.next_batch(most, now)?;
        Some(ToSend {
            id,
            alleles: request.variants.len(),
            body: serde_json::to_string(&request).unwrap_or_default(),
        })
    }

    pub(crate) fn next_batch(
        &mut self,
        most: Option<usize>,
        now: u64,
    ) -> Option<(u32, BatchRequest)> {
        self.replies.try_again(Some(now));
        if self.replies.is_stopped() {
            return None;
        }
        let found = self.find_lookup(most);
        if found.is_none() {
            self.replies.rest();
            self.save_needs_lookups = false;
        }
        found
    }

    /// Ask again for what got no answer: at this time if it has come, or else at once.
    pub fn try_again(&mut self, now: Option<u64>) {
        self.replies.try_again(now);
    }

    fn find_lookup(&mut self, most: Option<usize>) -> Option<(u32, BatchRequest)> {
        if let Some(found) = self.find_on_page(most) {
            return Some(found);
        }
        let most = self.replies.size(most);
        let run = self.run.as_mut()?;
        let (scope, alleles, _) =
            run.decide_or_find(&mut self.asked, &self.contents, &self.replies, most);
        let mut found = (scope, alleles);
        if found.1.is_empty() && self.scan.is_none() {
            if let Some(count) = self.count.as_mut().filter(|c| c.wish.complete) {
                found = count.find_lookup(&self.contents, &self.replies, most);
            }
            if found.1.is_empty()
                && let Some(counting) = &mut self.counting
            {
                found = counting.find_lookup(&self.contents, &self.replies, most);
            }
            if found.1.is_empty() {
                found = self
                    .diagrams
                    .find_lookup(&self.contents, &self.replies, most);
            }
        }
        let run = self.run.as_ref()?;
        if found.1.is_empty()
            && let Some(mut saving) = self.saving.take_if(|saving| saving.output.looks_up)
        {
            found = self.new_for_saving(run, &mut saving, most);
            self.saving = Some(saving);
        }
        self.send(found)
    }

    /// The next alleles of the page that is shown.
    fn find_on_page(&mut self, most: Option<usize>) -> Option<(u32, BatchRequest)> {
        let run = self.run.as_ref()?;
        let output = self.output.as_ref().filter(|output| output.looks_up)?;
        let places = self.viewed(run).0;
        let most = self.replies.size(most);
        let found = self.new_alleles(run, &output.scopes(run), &places, most);
        self.send(found)
    }

    fn send(&mut self, found: (Option<Wanted>, Vec<String>)) -> Option<(u32, BatchRequest)> {
        let (Some(scope), alleles) = found else {
            return None;
        };
        let assembly = self.run.as_ref()?.plan.assembly.as_deref()?;
        if alleles.is_empty() {
            return None;
        }
        Some(self.replies.send(assembly, scope, alleles))
    }

    /// The alleles of these results that nobody has asked about, for the first of these scopes that
    /// lacks any.
    fn new_alleles(
        &self,
        run: &Run,
        scopes: &[Wanted],
        places: &[Place],
        most: usize,
    ) -> (Option<Wanted>, Vec<String>) {
        for scope in scopes {
            let mut alleles = Vec::new();
            for place in places {
                if let Some(Lookup::Send(allele)) = run.lookup(&self.contents, *place)
                    && self.replies.is_new(scope, &allele)
                    && !alleles.contains(&allele)
                {
                    alleles.push(allele);
                    if alleles.len() == most {
                        break;
                    }
                }
            }
            if !alleles.is_empty() {
                return (Some(scope.clone()), alleles);
            }
        }
        (None, Vec::new())
    }

    /// The alleles that a saved file needs next, and that nobody has asked about.
    fn new_for_saving(
        &self,
        run: &Run,
        saving: &mut Saving,
        most: usize,
    ) -> (Option<Wanted>, Vec<String>) {
        if !self.can_save() || saving.ready.len() >= READY_ROOM {
            return (None, Vec::new());
        }
        self.prepare(run, saving);
        let scopes = saving.scopes(run);
        let dropped = self.replies.dropped();
        if saving.asked.1 != dropped {
            saving.asked = (saving.written, dropped);
        }
        for from in [saving.asked.0.max(saving.written), saving.written] {
            let rest = saving.part.get(from..).unwrap_or_default();
            for (at, some) in rest.chunks(most).enumerate() {
                let places = some.iter();
                let places: Vec<_> = places
                    .flat_map(|entry| self.needed(saving.is_vcf, entry.place))
                    .collect();
                let found = self.new_alleles(run, &scopes, &places, most);
                if !found.1.is_empty() {
                    saving.asked.0 = from + at * most;
                    return found;
                }
            }
        }
        saving.asked.0 = saving.part.len();
        (None, Vec::new())
    }

    /// The alleles that a result needs in a saved file.
    fn needed(&self, is_vcf: bool, (block, index): Place) -> Vec<Place> {
        if !is_vcf {
            return vec![(block, index)];
        }
        // A row has all its alleles in it, also those that the filter ruled out.
        let row = self.contents.columns.row_of(block, index);
        let row = row.into_iter();
        row.flat_map(|row| row.alleles.map(move |index| (row.block, index)))
            .collect()
    }

    /// Take the reply to a batch.
    pub fn receive(&mut self, id: u32, answered: &Answered<'_>, now: u64) -> Result<(), Fault> {
        let run = self.run.as_ref();
        let assembly = run.and_then(|run| run.plan.assembly.clone());
        let assembly = assembly.unwrap_or_default();
        let received = self.replies.receive(id, &assembly, answered, now);
        self.settle_reply(received).map(|_| ())
    }

    native_only! {
        /// A native queue checks each reply against what was sent.
        pub(crate) fn receive_items(
            &mut self,
            items: Vec<super::super::BatchItem<super::super::AnnotationResult>>,
            now: u64,
        ) -> Result<bool, Fault> {
            let mut items = items.into_iter();
            let mut changed = false;
            while items.len() > 0 {
                let received = self.replies.receive_next(&mut items, now)
                    .ok_or_else(|| Fault::new("invalid_response", "Unexpected extra lookup result."))?;
                changed |= self.settle_reply(received)?;
            }
            Ok(changed)
        }

        pub(crate) fn lose_pending(&mut self, message: &str, now: u64) {
            self.replies.lose_pending(message, now);
        }

        /// The same for one batch, because the replies to a viewer overtake each other. Says
        /// whether the service has other data now.
        pub(crate) fn receive_batch(
            &mut self,
            id: u32,
            items: Vec<super::super::BatchItem<super::super::AnnotationResult>>,
        ) -> Result<bool, Fault> {
            let received = self.replies.receive_items(id, items);
            self.settle_reply(received)
        }

        /// What a viewer asks for next: the rows on its screen, then what the filter and the sort
        /// need if that may start, and then the rows around those on the screen. What got no answer
        /// is asked for again only after [`try_again`](Self::try_again).
        pub(crate) fn next_for_screen(
            &mut self,
            screen: Range<usize>,
            may_start: bool,
            most: usize,
        ) -> Option<(u32, BatchRequest)> {
            if self.replies.is_stopped() {
                return None;
            }
            let rows = View {
                from: screen.start,
                count: screen.len(),
                noted: false,
            };
            let around = std::mem::replace(&mut self.view, rows);
            let found = if may_start {
                self.find_lookup(Some(most))
            } else {
                self.find_on_page(Some(most))
            };
            self.view = around;
            let found = found.or_else(|| self.find_on_page(Some(most)));
            if found.is_none() {
                self.replies.rest();
            }
            found
        }

        /// Count the diagrams from the first rows on.
        pub(crate) fn count_along(&mut self) {
            self.counts_along = true;
        }

        /// What a diagram counted up to now. Ask with [`diagram`](Self::diagram) first.
        pub(crate) fn diagram_so_far(&self, kind: DiagramKind) -> Option<&DiagramData> {
            self.diagrams.so_far(kind)
        }

        /// Whether a diagram hasn't seen every row that was read.
        pub(crate) fn is_counting_diagrams(&self) -> bool {
            self.diagrams.is_behind(&self.contents)
        }

        /// Nobody looks at this diagram any more, so it needs nothing.
        pub(crate) fn forget_diagram(&mut self, kind: DiagramKind) {
            self.diagrams.forget(kind);
        }

        /// How many variants the question or a diagram beside it still waits for. Most often they
        /// are the same ones.
        pub(crate) fn to_look_up(&self) -> usize {
            self.rows_to_look_up().max(self.diagrams.most_to_look_up())
        }

        /// How many variants the question waits for.
        pub(crate) fn rows_to_look_up(&self) -> usize {
            self.run.as_ref().map_or(0, |run| run.lookups().waiting)
        }

        /// Whether some lookups got no answer and aren't being tried again.
        pub(crate) fn is_silent(&self) -> bool {
            self.replies.held(0).is_some_and(|held| held.again.is_some())
        }

        /// Whether the service gave no answer at all, so that nothing more is sent.
        pub(crate) fn is_stopped(&self) -> bool {
            self.replies.is_stopped()
        }

        /// One line of the results with its lookup, if its text is there.
        pub(crate) fn shown_at(&self, line: usize) -> Option<Shown> {
            let (run, output) = (self.run.as_ref()?, self.output.as_ref()?);
            let place = self.on_screen(run, line, 1).pop()?;
            self.shown(run, output, place, false)
        }

        /// List only the results that have a note, or all again.
        pub(crate) fn list_only_notes(&mut self, is_on: bool) {
            self.noted = is_on.then(Vec::new);
            self.find_noted();
        }

        /// How many results have a note. None if all are listed.
        pub(crate) fn noted(&self) -> Option<usize> {
            self.noted.as_ref().map(Vec::len)
        }

        /// How many variants such a file has.
        pub(crate) fn count_in(&self, form: &Form) -> usize {
            let which = (form.only_notes, form.with_hidden_notes);
            let run = self.run.as_ref();
            run.map_or(0, |run| self.listed(run, which, self.notes.places()).count())
        }

        /// How many variants with a note the filter hides.
        pub(crate) fn hidden_noted(&self) -> usize {
            let Some(run) = &self.run else { return 0 };
            self.notes.places().filter(|place| !run.has(*place)).count()
        }

        /// Replies came, so a file will have something else.
        pub(crate) fn forget_size(&mut self) {
            self.tally = None;
        }

        /// The line of the table that this alternate has, if it is in it.
        pub(crate) fn line_of(&self, number: usize, alt: &str) -> Option<usize> {
            let (block, index) = self.allele_of(number, alt).ok()?;
            let alleles = index..index + 1;
            let is_there = self.run.as_ref()?.has((block, index));
            is_there.then(|| self.line_before(&RowPlace { block, alleles, row: number }))?
        }

        /// How many variants of the file that is saved are written, and how many it will have.
        pub(crate) fn saved_so_far(&self) -> Option<(usize, usize)> {
            let saving = self.saving.as_ref()?;
            let all = saving.listed.as_ref()?.count();
            let done = saving.next - saving.part.len() + saving.written;
            Some((done.min(all), all))
        }

        /// The names of the cells in [`Shown::lines`].
        pub(crate) fn shown_header(&self) -> &[String] {
            self.output.as_ref().map_or(&[], |output| output.table.header())
        }
    }

    fn settle_reply(&mut self, received: Received) -> Result<bool, Fault> {
        if received == Received::Changed {
            self.start_again()?;
        }
        self.settle();
        Ok(received != Received::Kept)
    }

    /// No reply came to a batch.
    pub fn lose(&mut self, id: u32, message: Option<String>, now: u64) {
        self.replies.lose(id, message, now);
    }

    fn settle(&mut self) {
        let (contents, replies) = (&self.contents, &self.replies);
        let mut decided = Vec::new();
        if let Some(run) = &mut self.run {
            self.asked.retain(|row| {
                let is_decided = run.settle(contents, replies, *row);
                decided.extend(is_decided.then_some(*row));
                !is_decided
            });
        }
        if let Some(counting) = &mut self.counting {
            counting.settle(contents, replies, &decided);
        }
        if let Some(count) = self.count.as_mut().filter(|c| c.wish.complete) {
            count.settle(contents, replies, &decided);
        }
        self.diagrams.settle(contents, replies, &decided);
    }

    /// Start to save the results. None while the file is read, because its later rows can have notes.
    /// Give each attempt a fresh number, also when saving to the same destination.
    pub fn save(&mut self, id: u64, form: Form) -> Result<Option<bool>, Fault> {
        let output = self.output_of(form.clone())?;
        if self.scan.is_some() {
            return Ok(None);
        }
        if form.format == Format::Xlsx
            && let Some(run) = &self.run
        {
            let which = (form.only_notes, form.with_hidden_notes);
            let listed = self.listed(run, which, self.notes.places());
            self.check_sheet(&output.fields, &listed)?;
        }
        self.broke_saving = None;
        self.save_id = Some(id);
        self.pending = None;
        self.saving = Some(Saving::new(&form, output, &self.notes)?);
        Ok(Some(true))
    }

    /// What `hgvs vcf` writes for the same question with these columns.
    fn output_of(&self, form: Form) -> Result<Output, Fault> {
        if form.format == Format::Vcf && form.columns.is_some() {
            let message = "Columns are for a table. A VCF has every part of the reply.";
            return Err(Fault::new("usage", message));
        }
        let columns = if form.offline {
            Some(vec!["position".into()])
        } else {
            form.columns
        };
        let plans = self.plans.with_columns(columns)?;
        let Some((plan, crew)) = self.plan(&plans)? else {
            return Err(Fault::new("usage", "The file isn't open yet."));
        };
        let only_carried = |plan: &Plan| {
            let rows = plan.selection.as_ref();
            rows.is_some_and(|rows| rows.filter.only_carried())
        };
        if let Some(run) = &self.run
            && only_carried(&plan) != only_carried(&run.plan)
        {
            return Err(Fault::new("usage", OTHER_ROWS));
        }
        let mut saved = output(&plans, &plan, &crew.cast);
        if form.offline {
            // The single file column above suppressed all requests. Save the usual local table.
            let filter = plan.selection.as_ref().map(|rows| rows.filter.filter());
            let sample = crew.cast.samples().first().copied();
            saved.table = Table::new(None, None, filter, plan.order.as_ref(), sample);
        }
        Ok(saved)
    }

    fn check_sheet(&self, fields: &[String], listed: &Alleles) -> Result<(), Fault> {
        if let Some(run) = &self.run {
            let count = run.known_rows(&self.contents, &self.replies, fields, listed);
            xlsx::check_rows(count).map_err(book_error)?;
        }
        Ok(())
    }

    /// How many lookups a saved file still needs. None if they are still being counted.
    pub fn count_to_save(&mut self, form: Form) -> Result<Option<ToSave>, Fault> {
        if let Some(fault) = &self.broken {
            return Err(fault.clone());
        }
        match &self.tally {
            Some(tally) if tally.form == form => {
                let told = tally.is_done.then(|| tally.told(self.hidden_notes(tally)));
                if told.is_some() {
                    let sheet = self
                        .tally
                        .take()
                        .and_then(|t| t.workbook_fields.zip(t.listed));
                    if let Some((fields, listed)) = sheet {
                        self.check_sheet(&fields, &listed)?;
                    }
                }
                return Ok(told);
            }
            _ => {}
        }
        if self.known_header().is_none() {
            return Ok(None);
        }
        let output = self.output_of(form.clone())?;
        let Some(run) = &self.run else {
            return Ok(None);
        };
        let scopes = match form.format {
            _ if !output.looks_up => Vec::new(),
            Format::Tsv | Format::Xlsx => output.scopes(run),
            Format::Vcf => vec![run.plan.shown(&output.fields)],
        };
        self.tally = Some(Tally {
            workbook_fields: (form.format == Format::Xlsx).then_some(output.fields),
            form,
            scopes,
            listed: None,
            next: 0,
            last: None,
            waiting: 0,
            refused: 0,
            failed: 0,
            along: Default::default(),
            is_done: false,
        });
        Ok(None)
    }

    /// Whether there was something to count.
    fn tally_some_more(&mut self) -> bool {
        let Some(run) = &self.run else { return false };
        let is_ready = self.is_read() && run.is_decided(&self.contents);
        let Some(mut tally) = self.tally.take_if(|tally| is_ready && !tally.is_done) else {
            return false;
        };
        let which = (tally.form.only_notes, tally.form.with_hidden_notes);
        let listed = tally
            .listed
            .get_or_insert_with(|| self.listed(run, which, self.notes.places()));
        // Nothing goes along if the table has every row.
        let has_all = run.plan.selection.is_none() && !tally.form.only_notes;
        let entries = if tally.scopes.is_empty() && (has_all || !tally.form.is_exact) {
            Vec::new()
        } else {
            listed.entries(tally.next, ROWS_AT_ONCE)
        };
        for entry in &entries {
            let is_vcf = tally.form.format == Format::Vcf;
            if is_vcf {
                let row = self.contents.columns.row_of(entry.place.0, entry.place.1);
                let Some(row) = row else { continue };
                let start = (row.block, row.alleles.start);
                if tally.last.replace(start) == Some(start) {
                    continue;
                }
            }
            for place in self.needed(is_vcf, entry.place) {
                if tally.form.is_exact && !(listed.has(place) && run.has(place)) {
                    if tally.along.0.len() < NAMED {
                        tally.along.0.extend(self.name_of(place, listed.has(place)));
                    } else {
                        tally.along.1 += 1;
                    }
                }
                if tally.scopes.is_empty() {
                    continue;
                }
                let Some(Lookup::Send(name)) = run.lookup(&self.contents, place) else {
                    continue;
                };
                let mut scopes = tally.scopes.iter();
                if !scopes.clone().all(|scope| self.replies.has(scope, &name)) {
                    tally.waiting += 1;
                    continue;
                }
                match scopes.find_map(|scope| self.replies.error(scope, &name)) {
                    Some(error) if error.is_row_fault() => tally.failed += 1,
                    Some(_) => tally.refused += 1,
                    None => {}
                }
            }
        }
        tally.next += entries.len();
        tally.is_done = entries.len() < ROWS_AT_ONCE;
        self.tally = Some(tally);
        true
    }

    /// Nobody wants the saved file any more.
    pub fn stop_saving(&mut self, id: u64) {
        if self.save_id == Some(id) {
            self.saving = None;
            self.save_id = None;
            self.pending = None;
        }
    }

    /// The caller has committed this file after receiving the final bytes.
    /// Use zero for the opened file and a stable positive number for each other
    /// destination. None means this write could have replaced any previous file.
    pub fn confirm_saved(&mut self, id: u64, target: Option<u32>) -> Result<Confirmed<'_>, Fault> {
        let Some(saved) = self.pending.take_if(|_| self.save_id == Some(id)) else {
            return Err(Fault::new(
                "replaced",
                "This save is not awaiting confirmation.",
            ));
        };
        self.save_id = None;
        Ok(self.notes.hold(target, saved))
    }

    /// How many results belong in the next part of a saved file.
    fn part_size(&self, run: &Run) -> usize {
        // In another order than the file's, each part may read the file from its start.
        if run.plan.order.is_none() {
            return SAVED_AT_ONCE;
        }
        let most = TEXT_ROOM / self.contents.places.row_length();
        most.clamp(SAVED_AT_ONCE, LARGEST_PART)
    }

    /// A native writer can drain a complete piece before reading any more input.
    pub(crate) fn has_saved_chunk(&self) -> bool {
        self.saving
            .as_ref()
            .is_some_and(|s| s.is_done || s.ready.len() >= READY)
    }

    /// The next piece of the saved file. None if something must be read or looked up first.
    pub fn next_saved(&mut self, id: u64) -> Result<Option<Saved>, Fault> {
        if self.save_id != Some(id) || self.pending.is_some() {
            return Err(Fault::new(
                "replaced",
                "Something else was asked meanwhile.",
            ));
        }
        if let Some(fault) = self.broke_saving.as_ref().or(self.broken.as_ref()) {
            return Err(fault.clone());
        }
        while self.saving.is_some() && !self.has_saved_chunk() {
            if !self.write_on() {
                return Ok(None);
            }
        }
        let Some(mut saving) = self.saving.take() else {
            return Ok(None);
        };
        let mut text = std::mem::take(&mut saving.ready);
        let bytes = if let Some(mut book) = saving.book.take() {
            // The filter and more replies may have settled since save was requested.
            if book.is_empty()
                && let Some(listed) = &saving.listed
            {
                self.check_sheet(&saving.output.fields, listed)?;
            }
            book.write(&text, &saving.output.table.numeric)
                .map_err(book_error)?;
            text.clear();
            Some(if saving.is_done {
                book.finish().map_err(book_error)?
            } else {
                let chunk = std::mem::take(book.ready());
                saving.book = Some(book);
                chunk
            })
        } else {
            None
        };
        let saved = Saved {
            text,
            bytes,
            done: saving.is_done,
        };
        if saved.done {
            let mut notes = std::mem::take(&mut saving.notes);
            let has_notes = saving.is_vcf || saving.output.table.has_notes();
            notes.retain(|place, _| has_notes && self.is_in(&saving, *place));
            if !saving.is_vcf {
                for text in notes.values_mut() {
                    *text = cells::unquoted(text);
                }
            }
            self.pending = Some(notes::Written {
                notes,
                is_table: !saving.is_vcf,
            });
        } else {
            self.saving = Some(saving);
        }
        Ok(Some(saved))
    }

    /// The results, or only those among these places. With them the hidden ones among these places
    /// if they are wanted.
    fn listed(
        &self,
        run: &Run,
        (only_noted, with_hidden): (bool, bool),
        noted: impl Iterator<Item = Place>,
    ) -> Alleles {
        let mut listed = if only_noted {
            Alleles::default()
        } else {
            run.shown().clone()
        };
        for place in noted.filter(|place| with_hidden || only_noted && run.has(*place)) {
            listed.set(place);
        }
        listed
    }

    /// How many variants with a note such a file won't have.
    fn hidden_notes(&self, tally: &Tally) -> usize {
        let is_vcf = tally.form.format == Format::Vcf;
        let listed = tally.listed.iter();
        let hidden = listed.flat_map(|listed| {
            let places = self.notes.places();
            places.filter(|place| !self.has_place(listed, is_vcf, *place))
        });
        hidden.count()
    }

    /// Whether a file with these variants has the note of this one. A VCF has whole rows.
    fn has_place(&self, listed: &Alleles, is_vcf: bool, place: Place) -> bool {
        let mut places = self.needed(is_vcf, place).into_iter();
        places.any(|place| listed.has(place))
    }

    fn is_in(&self, saving: &Saving, place: Place) -> bool {
        let listed = saving.listed.as_ref();
        let has_rows = saving.is_vcf && !saving.is_exact;
        listed.is_some_and(|listed| self.has_place(listed, has_rows, place))
    }

    /// A variant in a few signs, for a sentence.
    fn name_of(&self, place: Place, has_note: bool) -> Option<String> {
        let allele = self.contents.columns.allele(place.0, place.1)?;
        let short = |bases: &str| match bases.char_indices().nth(12) {
            Some((end, _)) => format!("{}…", bases.get(..end).unwrap_or_default()),
            None => bases.to_owned(),
        };
        let (row, alt) = (allele.row(), short(allele.alt));
        let has_note = has_note && !self.notes.get(place).0.is_empty();
        let note = if has_note { " with your note" } else { "" };
        let bases = short(row.ref_allele);
        Some(format!("{}:{} {bases}>{alt}{note}", row.chrom, row.pos))
    }

    /// The INFO column of a row, if a note in it was written, changed or removed.
    fn with_notes(
        &self,
        row: &Row<'_>,
        saving: &Saving,
        block: usize,
        alleles: &Range<usize>,
    ) -> Option<String> {
        let field = &self.notes.field;
        let places = (block, alleles.start)..(block, alleles.end);
        let has_none = saving.notes.range(places).next().is_none();
        if has_none && !NoteField::may_be_in(row.info) {
            return None;
        }
        let was = field.read(row.info, alleles.len());
        let now = alleles.clone().map(|index| {
            let place = (block, index);
            let note = saving.notes.get(&place);
            let note = note.filter(|_| !saving.is_exact || self.is_in(saving, place));
            note.map_or("", String::as_str)
        });
        let new: Vec<_> = was
            .iter()
            .zip(now)
            .map(|(was, now)| (was != now).then_some(now))
            .collect();
        let is_new = new.iter().any(Option::is_some);
        is_new.then(|| field.write(row.info, &new))
    }

    /// Write a note on a variant, or remove it with an empty text.
    pub fn set_note(&mut self, number: usize, alt: &str, text: &str) -> Result<(), Fault> {
        let place = self.allele_of(number, alt)?;
        self.write_note(place, text);
        Ok(())
    }

    fn write_note(&mut self, place: Place, text: &str) {
        let line = self
            .row_of(place)
            .and_then(|row| self.texts.known.get(&row));
        let line = line.map_or("", String::as_str);
        self.notes
            .set(&self.contents, place, text, notes::mark(line));
        self.find_noted();
        // What a saved file will have is counted again.
        self.tally = None;
    }

    fn allele_of(&self, number: usize, alt: &str) -> Result<Place, Fault> {
        let refusal = format!("Row {number} has no alternate allele {alt}.");
        let row = self.find(number, &refusal)?;
        let columns = &self.contents.columns;
        let place = columns.row_at(row).and_then(|row| {
            let mut places = row.alleles.map(|index| (row.block, index));
            places.find(|(block, index)| {
                let allele = columns.allele(*block, *index);
                allele.is_some_and(|allele| allele.alt == alt)
            })
        });
        place.ok_or_else(|| Fault::new("usage", &refusal))
    }

    /// Every note, also when the file can't be read any more.
    pub fn my_notes(&self) -> Vec<Told<'_>> {
        self.notes.all()
    }

    /// Whether it is known which results there are, and in which order.
    fn can_save(&self) -> bool {
        let is_known = |run: &Run| run.is_decided(&self.contents) && run.is_sorted();
        self.is_read() && self.run.as_ref().is_some_and(is_known)
    }

    /// Write some more results that have their text and their replies, as soon as they do, because
    /// a reply may be gone later. False if there are none, or if enough waits for the page.
    fn write_on(&mut self) -> bool {
        if !self.can_save() {
            return false;
        }
        let Some(run) = &self.run else { return false };
        let has_room = |saving: &mut Saving| !saving.is_done && saving.ready.len() < READY_ROOM;
        let Some(mut saving) = self.saving.take_if(has_room) else {
            return false;
        };
        let part = saving.next;
        self.prepare(run, &mut saving);
        let is_new = saving.next > part;
        let has_written = self.write_part(run, &mut saving);
        self.saving = Some(saving);
        if is_new {
            // The page can look up while the file is read.
            self.look_what_to_save_needs();
        }
        has_written
    }

    /// See to it that a saved file has a part to write.
    fn prepare(&self, run: &Run, saving: &mut Saving) {
        if saving.listed.is_none() {
            let noted = saving
                .notes
                .iter()
                .filter_map(|(&place, text)| (!text.is_empty()).then_some(place));
            let which = (saving.only_notes, saving.with_hidden_notes);
            let listed = self.listed(run, which, noted);
            let fields = &saving.output.fields;
            if !saving.is_vcf
                && (saving.with_hidden_notes
                    || saving.only_notes
                    || run.splits(fields) != run.splits(&run.plan.question.fields))
            {
                saving.sorted = Some(run.in_order(&self.contents, fields, &listed));
            }
            saving.listed = Some(listed);
        }
        saving.turn(run, self.part_size(run));
    }

    fn write_part(&self, run: &Run, saving: &mut Saving) -> bool {
        let had_header = saving.has_header;
        let release = self.replies.clinvar_release();
        if !had_header && release.is_none() && self.may_get_release(run, saving) {
            return false;
        }
        if !had_header {
            // A VCF can record a removal by dropping the field. A table needs its note column.
            let has_notes = self.notes.field.is_declared()
                || saving.notes.iter().any(|(&place, text)| {
                    (!saving.is_vcf || !text.is_empty()) && self.is_in(saving, place)
                });
            if saving.is_vcf {
                let mut lines = self.contents.header_lines.clone();
                if has_notes && !self.notes.field.is_declared() {
                    // The names of the columns are the last line.
                    let last = lines.len().saturating_sub(1);
                    lines.insert(last, self.notes.field.header_line());
                }
                let annotated = &saving.output.annotated;
                saving.ready = annotated.header(&self.contents.header, &lines, release);
            } else {
                if has_notes && !saving.has_columns {
                    saving.output.table.show_notes();
                }
                add_line(&mut saving.ready, saving.output.table.header());
            }
            saving.has_header = true;
        }
        if !saving.has_text {
            // The file is read while the page looks up what is missing.
            let places = saving.rest().iter().map(|entry| entry.place);
            let rows = places.filter_map(|place| self.row_of(place)).collect();
            saving.has_text = saving.texts.have(&self.contents, &rows);
            if !saving.has_text {
                return !had_header;
            }
        }
        let before = saving.written;
        while saving.written - before < SAVED_AT_ONCE
            && let Some(entry) = saving.rest().first().copied()
            && self.write(run, saving, &entry).is_some()
        {
            saving.written += 1;
        }
        saving.is_done = saving.rest().is_empty() && !saving.has_more;
        saving.is_done || !had_header || saving.written > before
    }

    /// Whether the header has to name ClinVar's release, and an answer that tells it may still come.
    fn may_get_release(&self, run: &Run, saving: &Saving) -> bool {
        let output = &saving.output;
        let is_named = saving.is_vcf && output.looks_up && output.annotated.has_clinvar();
        let mut rest = saving.rest().iter();
        is_named && rest.any(|entry| self.outcome(run, output, entry.place).is_none())
    }

    /// Write one result. None if it waits for a reply.
    fn write(&self, run: &Run, saving: &mut Saving, entry: &Entry) -> Option<()> {
        let mut text = String::new();
        if saving.is_vcf {
            let (block, index) = entry.place;
            let place = self.contents.columns.row_of(block, index)?;
            let start = (block, place.alleles.start);
            if saving.last != Some(start) {
                self.write_row(run, saving, start, &mut text)?;
                saving.last = Some(start);
            }
        } else {
            let output = &saving.output;
            let mut outcome = None;
            if output.looks_up {
                outcome = Some(self.outcome(run, output, entry.place)?);
            }
            let own = self.marks(run, output, entry.place)?.lines;
            let texts = &saving.texts;
            let note = saving.notes.get(&entry.place).map_or("", String::as_str);
            let outcome = outcome.as_ref();
            let lines = self.lines(output, texts, entry.place, &own, outcome, note)?;
            let lines = output.table.to_save(lines, outcome).into_iter();
            for (index, line) in lines.enumerate() {
                if entry.line.is_none_or(|only| only == index) {
                    add_line(&mut text, &line);
                }
            }
        }
        saving.ready.push_str(&text);
        Some(())
    }

    /// A whole row of a VCF, with what is known about each of its alleles.
    fn write_row(
        &self,
        run: &Run,
        saving: &mut Saving,
        (block, start): Place,
        text: &mut String,
    ) -> Option<()> {
        let output = &saving.output;
        let place = self.contents.columns.row_of(block, start)?;
        let number = self.contents.unreadable.number(place.row);
        let mut row = Row::parse(saving.texts.known.get(&place.row)?, number).ok()?;
        let info = self.with_notes(&row, saving, block, &place.alleles);
        if let Some(info) = &info {
            row.info = info;
        }
        let (mut answers, mut outcomes) = (Vec::new(), Vec::new());
        for index in place.alleles.clone() {
            answers.extend(run.answer((block, index)));
            outcomes.push(match self.outcome(run, output, (block, index)) {
                Some(outcome) => outcome,
                None if output.looks_up => return None,
                None => Outcome::NotLookedUp { reason: "" },
            });
        }
        let answers = run.plan.selection.is_some().then_some(answers.as_slice());
        let outcomes: Vec<_> = outcomes.iter().collect();
        let header = &self.contents.header;
        output
            .annotated
            .line(header, &row, answers, &outcomes, text);
        // Unchanged fields already came from NoteField::read. For a rewritten
        // field, take the text from the INFO values we just wrote.
        if info.is_some() {
            let written = self.notes.field.read(row.info, place.alleles.len());
            for (index, value) in place.alleles.zip(written) {
                if let Some(note) = saving.notes.get_mut(&(block, index)) {
                    *note = value;
                }
            }
        }
        Some(())
    }
}

/// Follows the first read of a file.
struct Watcher<'a> {
    count_phase: Option<usize>,
    plans: &'a mut Plans,
    replies: &'a Replies,
    run: &'a mut Option<Run>,
    output: &'a mut Option<Output>,
    crew: &'a mut Crew,
    texts: &'a mut Texts,
    notes: &'a mut Notes,
    fault: Option<Fault>,
}

impl Watcher<'_> {
    fn start(&mut self, header: &Header) -> Result<Keep, Fault> {
        let (plan, crew) = self.plans.resolve(header)?;
        *self.output = Some(output(self.plans, &plan, &crew.cast));
        *self.run = Some(Run::new(plan));
        let mut keep = crew.keep();
        keep.phase = keep.phase.or(self.count_phase);
        *self.crew = crew;
        Ok(keep)
    }
}

impl Reader for Watcher<'_> {
    fn header(&mut self, header: &mut Header) -> Result<Keep, String> {
        self.plans.overrule(header);
        self.notes.begin(header.notes());
        self.start(header).map_err(|fault| {
            let message = fault.message.clone();
            self.fault = Some(fault);
            message
        })
    }

    fn row(&mut self, contents: &Contents, text: &str) {
        self.notes.read(contents, text);
        let Some(run) = &mut self.run else { return };
        // A new question has rows to catch up with. They come in their turn.
        if !run.has_seen_all_but_one(contents) {
            return;
        }
        if let Some((place, is_kept)) = run.advance(contents, self.replies)
            && is_kept
            && self.texts.known.len() < FIRST_RESULTS
        {
            self.texts.keep(place.row, text);
        }
    }
}

fn output(plans: &Plans, plan: &Plan, cast: &Cast) -> Output {
    let fields = &plan.question.fields;
    let looked_up = (!plan.question.asked.is_empty()).then_some(fields.as_slice());
    let filter = plan.selection.as_ref().map(|rows| rows.filter.filter());
    let order = plan.order.as_ref();
    let columns = plans.columns(cast);
    let sample = cast.samples().first().copied();
    Output {
        table: Table::new(looked_up, columns.as_ref(), filter, order, sample),
        annotated: AnnotatedVcf::new(filter.is_some(), looked_up),
        looks_up: !fields.is_empty(),
        fields: fields.clone(),
    }
}

fn add_line(text: &mut String, cells: &[String]) {
    text.push_str(&cells.join("\t"));
    text.push('\n');
}

fn cell(text: String, source: Source, outcome: Option<&Outcome>, frame: bool) -> Cell {
    if source == Source::File || !text.is_empty() {
        return Cell::Text(text);
    }
    let (state, reason) = match outcome {
        None => (State::Waiting, None),
        Some(Outcome::Error { error, .. }) => {
            let state = if error.is_row_fault() {
                State::Failed
            } else {
                State::Refused
            };
            (state, Some(error.message.clone()))
        }
        Some(Outcome::NotLookedUp { reason }) => (State::Skipped, Some((*reason).to_owned())),
        Some(Outcome::Ok { result })
            if frame
                && matches!(source, Source::Reply(key) if key.starts_with("gnomad."))
                && result
                    .gnomad
                    .as_ref()
                    .is_none_or(|g| g.status == crate::GnomadStatus::NotCovered) =>
        {
            (
                State::Unknown,
                result.gnomad.as_ref().and_then(|g| g.reason.clone()),
            )
        }
        Some(Outcome::Ok { result }) if Table::has_no_record(source, result) => {
            (State::None, Table::elsewhere(source, result))
        }
        Some(Outcome::Ok { .. }) => return Cell::Text(text),
    };
    Cell::Without { state, reason }
}
