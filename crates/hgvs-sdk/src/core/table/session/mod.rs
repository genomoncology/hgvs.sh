//! One file: its sheets, what a person chose, what the service said and what comes back.

mod agreed;
mod lookups;
pub mod plan;
pub mod results;
pub mod words;

pub use agreed::{Correction, Written, not_agreed};
pub use lookups::Answered;
pub use plan::Choices;
pub use results::Which;

use super::super::excel::{Grid, Making, Workbook};
use super::super::xlsx::MAX_CELL;
use super::answer::corrected;
use super::{
    Asker, Filled, Filling, Finished, HEADINGS, Missing, NUMBERS, Questions, Reading, Refusal,
    Replies, Sheet, Sheets, Tab,
};
use agreed::{Files, Sends};
use lookups::{Lookups, Next, Progress};
use plan::{OneSheet, Plan, Question, check_build, sheets};
use results::{Difference, Judged, OneReason, OneRow, Rows, Summary, View};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Why something can't be done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Fault {
    pub code: &'static str,
    pub message: String,
    /// What a person has to choose.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<&'static str>,
}

impl Fault {
    pub fn new(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
            missing: None,
        }
    }
}

/// The name of what a person has to choose.
fn missing(refusal: &Refusal) -> Option<&'static str> {
    refusal.missing.map(|missing| match missing {
        Missing::Gene => "gene",
        Missing::Changes | Missing::Star { .. } => "changes",
        Missing::Assembly(_) | Missing::ColumnAssembly(_) => "assembly",
    })
}

impl From<&Refusal> for Fault {
    fn from(refusal: &Refusal) -> Self {
        Self {
            missing: missing(refusal),
            ..Self::new("nothing_to_ask", &refusal.advice(Asker::Page))
        }
    }
}

/// How many rows one step reads, judges or writes.
const ROWS: usize = 500;
/// The build of a table that says nothing about it.
const USUAL_BUILD: &str = "GRCh38";
/// What helps if a sheet can't take our columns.
const AS_TEXT: &str = " Or save the table as text.";

/// The sheet that is read.
#[derive(Debug)]
struct Table {
    sheet: Sheet,
    /// Its number and its cells, for an Excel file.
    book: Option<(usize, Grid)>,
}

impl Table {
    /// The number of its sheet. A text has only one.
    fn at(&self) -> usize {
        self.book.as_ref().map_or(0, |(at, _)| *at)
    }
}

/// A sheet on its way into the comparison with the others.
#[derive(Debug)]
struct Candidate {
    at: usize,
    grid: Grid,
    sheet: Option<Sheet>,
}

/// What the next step does.
#[derive(Debug)]
enum Work {
    Rest,
    /// Look at the sheets and take one.
    Choose(Box<Sheets<Grid>>, Option<Box<Candidate>>),
    /// Look at what the cells of the taken sheet hold.
    Look,
    Read(Box<Reading>),
}

/// How far the finished file is.
#[derive(Debug)]
enum Saving {
    Fill(Filling),
    Make(Filled, Making),
}

/// What a finished file is.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    /// How many bytes it has.
    pub length: usize,
    /// How its name ends. A text keeps the ending that it had.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ending: Option<String>,
    pub rows_in: usize,
    pub rows_out: usize,
    /// Rows about which not everything was asked. The file says so.
    pub open: usize,
    /// The numbers in one line.
    pub summary: String,
}

#[derive(Debug)]
pub struct Session {
    workbook: Option<Workbook>,
    tabs: Vec<Tab>,
    /// The build of a table for which nobody chose one.
    build: String,
    /// Whether that is a saved setting, which confirms no table.
    is_configured: bool,
    table: Option<Table>,
    wanted: Option<String>,
    choices: super::Choices,
    address: bool,
    display: bool,
    /// Whether anybody wants to know what the table asks.
    is_planned: bool,
    questions: Option<Questions>,
    /// The texts that a person wrote, by the sheet and the row.
    corrected: BTreeMap<(usize, usize), String>,
    /// What may go to the service.
    agreed: Sends,
    files: Files,
    /// The only row that is asked about, or none for all.
    asked: Option<usize>,
    lookups: Lookups,
    work: Work,
    /// Why the last work ended.
    fault: Option<Fault>,
    judged: Option<Judged>,
    is_judged: bool,
    saving: Option<(Saving, Option<u8>)>,
    saved: Option<(Finished, Saved)>,
}

fn damaged(message: &str) -> Fault {
    Fault::new("not_a_table", message)
}

impl Session {
    /// Open a file. Nothing but the list of its sheets is read before the first step.
    pub fn open(
        file: Vec<u8>,
        is_csv: bool,
        assembly: Option<&str>,
        today: String,
    ) -> Result<Self, Fault> {
        Self::open_as(file, is_csv, assembly, Replies::for_page(today), false)
    }

    pub(crate) fn open_as(
        file: Vec<u8>,
        is_csv: bool,
        assembly: Option<&str>,
        replies: Replies,
        json: bool,
    ) -> Result<Self, Fault> {
        let build = assembly.unwrap_or(USUAL_BUILD);
        check_build(build)?;
        let mut session = Self {
            workbook: None,
            tabs: Vec::new(),
            build: build.to_owned(),
            is_configured: false,
            table: None,
            wanted: None,
            choices: super::Choices::Each(BTreeMap::new()),
            address: false,
            display: false,
            is_planned: false,
            questions: None,
            corrected: BTreeMap::new(),
            agreed: Sends::default(),
            files: Files::default(),
            asked: None,
            lookups: Lookups::new(replies),
            work: Work::Look,
            fault: None,
            judged: None,
            is_judged: false,
            saving: None,
            saved: None,
        };
        if Workbook::is_one(&file) {
            let workbook = Workbook::open(file).map_err(|fault| damaged(&fault.to_string()))?;
            let tabs = workbook.sheets().iter();
            session.tabs = tabs
                .map(|sheet| Tab::new(&sheet.name, sheet.hidden))
                .collect();
            session.workbook = Some(workbook);
            session.choose(None)?;
        } else {
            let sheet = Sheet::read_text(file, if is_csv { b',' } else { b'\t' }, json)
                .map_err(|message| damaged(&message))?;
            session.table = Some(Table { sheet, book: None });
        }
        Ok(session)
    }

    fn choose(&mut self, wanted: Option<&str>) -> Result<(), Fault> {
        let sheets = Sheets::new(self.tabs.clone(), wanted, &self.build);
        let sheets = sheets.map_err(|message| Fault::new("no_sheet", &message))?;
        self.work = Work::Choose(Box::new(sheets), None);
        Ok(())
    }

    /// Why the last work ended, or none as long as it goes on.
    fn worked(&mut self) -> Result<Option<()>, Fault> {
        match self.fault.take() {
            Some(fault) => Err(fault),
            None => Ok(matches!(self.work, Work::Rest).then_some(())),
        }
    }

    /// The sheets of an Excel file, once one of them was taken. A text has none.
    pub fn opened(&mut self) -> Result<Option<Vec<OneSheet<'_>>>, Fault> {
        Ok(self.worked()?.map(|()| self.sheets()))
    }

    fn sheets(&self) -> Vec<OneSheet<'_>> {
        let book = self.table.as_ref().and_then(|table| table.book.as_ref());
        book.map_or_else(Vec::new, |(at, _)| sheets(&self.tabs, *at))
    }

    /// Read the table again with these choices. What was answered stays.
    pub fn plan(&mut self, choices: Choices) -> Result<(), Fault> {
        self.plan_as(choices.wishes()?, choices.sheet)
    }

    fn plan_as(&mut self, choices: super::Choices, wanted: Option<String>) -> Result<(), Fault> {
        self.fault = None;
        // Another sheet has to be read first. The first one was taken when the file was opened.
        if self.workbook.is_some() && wanted != self.wanted {
            self.choose(wanted.as_deref())?;
        } else if matches!(self.work, Work::Read(_)) {
            self.work = Work::Rest;
        }
        self.wanted = wanted;
        self.choices = choices;
        self.is_planned = true;
        self.questions = None;
        self.agreed.forget_later();
        self.change();
        if matches!(self.work, Work::Rest) {
            self.read()?;
        }
        Ok(())
    }

    fn read(&mut self) -> Result<(), Fault> {
        if let Some(table) = &self.table {
            let reading = Reading::new(&table.sheet, &self.choices, &self.build);
            self.work = Work::Read(Box::new(if self.is_configured {
                reading.configured()
            } else {
                reading
            }));
        }
        Ok(())
    }

    /// The questions changed, so what was made from them is old.
    fn change(&mut self) {
        self.judge_anew();
        self.saving = None;
        self.saved = None;
    }

    /// An answer came. A file that is being made goes on: each of its rows says what was known.
    fn judge_anew(&mut self) {
        self.judged = None;
        self.is_judged = false;
    }

    /// Do the next piece of work. Returns whether there was any.
    pub fn step(&mut self) -> bool {
        if !matches!(self.work, Work::Rest) {
            if let Err(fault) = self.work() {
                self.work = Work::Rest;
                self.fault = Some(fault);
            }
            return true;
        }
        if let Some((saving, form)) = self.saving.take() {
            match self.save_step(saving, form) {
                Ok(Some(saving)) => self.saving = Some((saving, form)),
                Ok(None) => {}
                Err(fault) => self.fault = Some(fault),
            }
            return true;
        }
        self.judge()
    }

    fn work(&mut self) -> Result<(), Fault> {
        match std::mem::replace(&mut self.work, Work::Rest) {
            Work::Rest => {}
            Work::Choose(sheets, candidate) => self.compare(sheets, candidate)?,
            Work::Look => {
                if let Some(table) = &mut self.table
                    && table.sheet.look(ROWS)
                {
                    self.work = Work::Look;
                    return Ok(());
                }
                return self.after_choice();
            }
            Work::Read(mut reading) => {
                let Some(table) = &self.table else {
                    return Ok(());
                };
                if reading.step(&table.sheet, ROWS) {
                    self.work = Work::Read(reading);
                    return Ok(());
                }
                let mut questions = reading.finish();
                questions.with_address = self.address;
                let at = table.at();
                for ((sheet, row), text) in &self.corrected {
                    if *sheet == at {
                        // A row that isn't in a table any more has nothing to correct.
                        let _ = questions.correct(&table.sheet, *row, text);
                    }
                }
                self.questions = Some(questions);
                self.lookups.ask_anew();
            }
        }
        Ok(())
    }

    fn compare(
        &mut self,
        mut sheets: Box<Sheets<Grid>>,
        candidate: Option<Box<Candidate>>,
    ) -> Result<(), Fault> {
        let Some(workbook) = &self.workbook else {
            return Ok(());
        };
        let candidate = match candidate {
            None => {
                let Some(at) = sheets.next_sheet() else {
                    let (chosen, tabs) = sheets.finish().map_err(|message| damaged(&message))?;
                    for (known, tab) in self.tabs.iter_mut().zip(tabs) {
                        known.changes = tab.changes.or(known.changes);
                    }
                    self.table = Some(Table {
                        sheet: chosen.sheet,
                        book: Some((chosen.at, chosen.kept)),
                    });
                    return self.after_choice();
                };
                let grid = workbook.read(at);
                let grid = grid.map_err(|fault| {
                    if sheets.is_open() && self.lookups.replies.asker == Asker::Command {
                        damaged(&format!(
                            "{fault} Or name the sheet with the table with --sheet."
                        ))
                    } else {
                        damaged(&fault.to_string())
                    }
                })?;
                Some(Box::new(Candidate {
                    at,
                    grid,
                    sheet: None,
                }))
            }
            Some(mut one) => match &mut one.sheet {
                None => {
                    let name = workbook.sheets().get(one.at);
                    let name = name.map_or("", |sheet| &sheet.name);
                    let sheet = Sheet::from_cells(name, &one.grid.rows, &one.grid.raised, b'\t');
                    // An empty one is no candidate.
                    sheet.ok().map(|sheet| {
                        one.sheet = Some(sheet);
                        one
                    })
                }
                Some(sheet) => {
                    if sheet.look(ROWS) {
                        Some(one)
                    } else {
                        if let Some(sheet) = one.sheet {
                            sheets.take(one.at, sheet, one.grid);
                        }
                        None
                    }
                }
            },
        };
        self.work = Work::Choose(sheets, candidate);
        Ok(())
    }

    /// The sheet is there. It is read at once if somebody waits for that.
    fn after_choice(&mut self) -> Result<(), Fault> {
        if self.is_planned {
            return self.read();
        }
        Ok(())
    }

    /// The table with its questions, once they are read.
    fn view(&self) -> Option<View<'_>> {
        let questions = self.questions.as_ref()?;
        let table = self.table.as_ref()?;
        matches!(self.work, Work::Rest).then_some(View {
            sheet: &table.sheet,
            questions,
            replies: &self.lookups.replies,
            is_book: table.book.is_some(),
        })
    }

    /// Why nothing can be looked up: nothing tells what to ask, or the answers would have no room.
    fn refusal(&self) -> Option<Fault> {
        let questions = self.questions.as_ref()?;
        questions.refusal().as_ref().map(Fault::from)
    }

    fn as_text(&self) -> &'static str {
        match self.lookups.replies.asker {
            Asker::Command => " Or write the table as text, with -o and a name that ends in .tsv.",
            Asker::Page => AS_TEXT,
        }
    }

    /// Whether our columns fit into the sheet.
    fn check_room(&self) -> Result<(), Fault> {
        let (Some(workbook), Some(questions)) = (&self.workbook, &self.questions) else {
            return Ok(());
        };
        let Some((at, grid)) = self.table.as_ref().and_then(|table| table.book.as_ref()) else {
            return Ok(());
        };
        let mut rows: BTreeSet<_> = questions.rows().map(|(row, _)| row - 1).collect();
        rows.insert(questions.header_row() - 1);
        let room = workbook.check_room(
            *at,
            grid,
            &rows,
            HEADINGS.len() + usize::from(questions.with_address),
        );
        room.map_err(|fault| Fault::new("no_room", &format!("{fault}{}", self.as_text())))
    }

    /// Whether each text that a person wrote fits into a cell. A shorter one would lose their words.
    fn check_corrections(&self) -> Result<(), Fault> {
        let written = self.questions.iter().flat_map(|of| &of.corrected);
        let is_long = |text: &str| corrected(text).encode_utf16().count() > MAX_CELL;
        let Some((at, _)) = written
            .filter(|_| self.workbook.is_some())
            .find(|(_, (text, _))| is_long(text))
        else {
            return Ok(());
        };
        let message = format!(
            "The correction of row {} is longer than a cell in Excel can be.{}",
            at + 1,
            self.as_text()
        );
        Err(Fault::new("no_room", &message))
    }

    /// What would be sent, once the table is read.
    pub fn planned(&mut self) -> Result<Option<Plan<'_>>, Fault> {
        if self.worked()?.is_none() {
            return Ok(None);
        }
        self.preview(false).map(Some)
    }

    /// What to say to a person before anything goes to the service at this address, once the table
    /// is read.
    pub fn question(&self, to: &str) -> Result<Option<Question>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let is_done = self.is_done(None)?;
        Ok(Some(Question::new(&self.brief()?, is_done, to)))
    }

    /// Up to count pending texts from start (counted from zero), including failed lookups.
    pub fn pending(
        &self,
        start: usize,
        count: usize,
    ) -> Result<Option<Vec<plan::Pending<'_>>>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let view = self.view().ok_or_else(not_planned)?;
        if count == 0 || self.refusal().is_some() {
            return Ok(Some(Vec::new()));
        }
        Ok(Some(view.questions.pending(view.replies, start, count)))
    }

    pub(crate) fn brief(&self) -> Result<Plan<'_>, Fault> {
        self.describe(true, false)
    }

    pub(crate) fn preview(&self, with_names: bool) -> Result<Plan<'_>, Fault> {
        self.describe(with_names, with_names)
    }

    fn describe(&self, with_names: bool, all: bool) -> Result<Plan<'_>, Fault> {
        let Some(View {
            sheet,
            questions,
            replies,
            ..
        }) = self.view()
        else {
            return Err(not_planned());
        };
        let book = self.table.as_ref().and_then(|table| table.book.as_ref());
        let hidden = book.map_or(0, |(_, grid)| questions.count_with_variant(&grid.hidden));
        let fault = self.refusal();
        let room = self.check_room().err();
        let (mut names, mut next, mut new) = (Vec::new(), None, None);
        let to_send = questions.preview(replies, with_names, |build, name, is_later| {
            if is_later {
                next.get_or_insert_with(|| (build.to_owned(), name.to_owned()));
            } else if with_names {
                if new.is_none() && !self.agreed.has(build, name) {
                    new = Some(names.len());
                }
                if all || names.is_empty() || new == Some(names.len()) {
                    names.push(name.to_owned());
                }
            }
        });
        // The example is one that nobody said yes to yet.
        if let Some(at) = new {
            names.swap(0, at);
        }
        if !all {
            names.truncate(1);
        }
        let mut plan = Plan::new(
            self.sheets(),
            sheet,
            questions,
            hidden,
            to_send,
            fault,
            room,
        );
        if plan.fault.is_none() {
            (plan.to_send.names, plan.to_send.next) = (names, next);
        }
        Ok(plan)
    }

    pub fn lookups(&mut self) -> &mut Lookups {
        &mut self.lookups
    }

    /// The next request, for all rows or for one, or none as long as the table is read. It fails with
    /// `not_agreed` in place of a request that nobody said yes to.
    pub fn next_request(
        &mut self,
        row: Option<usize>,
        most: Option<usize>,
        now: u64,
    ) -> Result<Option<Next>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let Some(questions) = &self.questions else {
            return Err(not_planned());
        };
        if let Some(refusal) = questions.refusal() {
            return Err(Fault::from(&refusal));
        }
        if self.asked != row {
            self.asked = row;
            self.lookups.ask_anew();
        }
        let only = row.map(|row| questions.only(row));
        let questions = only.as_ref().unwrap_or(questions);
        let next = (self.lookups).next_request(questions, &self.agreed, most, now);
        next.map(Some)
    }

    /// Ask again where the service failed. Until there is an answer, a row says what failed.
    pub fn retry(&mut self) {
        self.lookups.retry(self.questions.as_ref());
        self.change();
    }

    pub fn receive(&mut self, id: u32, answered: &Answered<'_>) {
        if self.lookups.receive(id, answered) {
            self.change();
        } else {
            self.judge_anew();
        }
    }

    pub fn progress(&mut self) -> Result<Option<Progress>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let questions = self.questions.as_ref().ok_or_else(not_planned)?;
        Ok(Some(self.lookups.progress(questions)))
    }

    /// Read another text for a row, or without one what the table says.
    pub fn correct(&mut self, row: usize, text: Option<&str>) -> Result<Option<OneRow<'_>>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let (Some(table), Some(questions)) = (&self.table, &mut self.questions) else {
            return Err(not_planned());
        };
        let key = (table.at(), row);
        let no_row = |message: String| Fault::new("no_row", &message);
        match text.map(str::trim).filter(|text| !text.is_empty()) {
            Some(text) => {
                let done = questions.correct(&table.sheet, row, text);
                done.map_err(no_row)?;
                self.corrected.insert(key, text.to_owned());
            }
            None => {
                questions.restore(row).map_err(no_row)?;
                self.corrected.remove(&key);
            }
        }
        self.lookups.ask_anew();
        self.change();
        let Some(view) = self.view() else {
            return Ok(None);
        };
        Ok(Judged::new(view).one(view, row))
    }

    /// Judge the next rows, if a page wants to see them and not all are judged.
    fn judge(&mut self) -> bool {
        if self.is_judged {
            return false;
        }
        let Some(mut judged) = self.judged.take() else {
            return false;
        };
        let more = self.view().is_some_and(|view| judged.step(view, ROWS));
        self.is_judged = !more;
        self.judged = Some(judged);
        true
    }

    /// What came of the rows, once all are judged.
    fn judged(&mut self) -> Result<Option<(&Judged, View<'_>)>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        if self.judged.is_none() {
            let judged = self.view().map(Judged::new).ok_or_else(not_planned)?;
            self.judged = Some(judged);
            self.is_judged = false;
        }
        let judged = self.judged.as_ref().filter(|_| self.is_judged);
        Ok(judged.zip(self.view()))
    }

    pub fn rows(&mut self, which: &Which) -> Result<Option<Rows<'_>>, Fault> {
        which.check()?;
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.rows(view, which)))
    }

    pub fn reasons(&mut self) -> Result<Option<Vec<OneReason>>, Fault> {
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.reasons(view)))
    }

    pub fn differences(&mut self) -> Result<Option<Vec<Difference>>, Fault> {
        Ok(self.differing_rows()?.map(Iterator::collect))
    }

    pub(crate) fn differing_rows(
        &mut self,
    ) -> Result<Option<impl Iterator<Item = Difference> + '_>, Fault> {
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.differences(view)))
    }

    pub fn summary(&mut self) -> Result<Option<Summary>, Fault> {
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.summary(view)))
    }

    /// Begin with the finished file, if the table is read. `form` is `csv` or `tsv` for an Excel file as text.
    pub fn save(&mut self, form: Option<&str>) -> Result<Option<bool>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let form = match (form, self.workbook.is_some()) {
            (None, _) => None,
            (Some("csv"), true) => Some(b','),
            (Some("tsv"), true) => Some(b'\t'),
            (Some(form), true) => {
                let message = format!("'{form}' isn't csv or tsv.");
                return Err(Fault::new("bad_choice", &message));
            }
            (Some(_), false) => {
                let message = "A text table is saved as it was. Only an Excel file can be saved as another kind.";
                return Err(Fault::new("bad_choice", message));
            }
        };
        if let Some(refusal) = self.refusal() {
            return Err(refusal);
        }
        if form.is_none() {
            self.check_room()?;
            self.check_corrections()?;
        }
        let view = self.view().ok_or_else(not_planned)?;
        let filling = Filling::new(view.questions, view.sheet, view.replies);
        self.saved = None;
        self.fault = None;
        self.saving = Some((Saving::Fill(filling), form));
        Ok(Some(true))
    }

    fn save_step(&mut self, saving: Saving, form: Option<u8>) -> Result<Option<Saving>, Fault> {
        let view = self.view().ok_or_else(not_planned)?;
        let book = self.table.as_ref().and_then(|table| table.book.as_ref());
        let book = book.zip(self.workbook.as_ref());
        let (finished, ending) = match saving {
            Saving::Fill(mut filling) => {
                if filling.step(view.questions, view.sheet, view.replies, ROWS) {
                    return Ok(Some(Saving::Fill(filling)));
                }
                let filled = filling.finish();
                match (book, form) {
                    (None, _) if self.display => {
                        (filled.as_text(&view.sheet.clone().for_display()), None)
                    }
                    (None, _) => (filled.as_text(view.sheet), None),
                    (Some(((_, grid), _)), Some(delimiter)) => {
                        let sheet = Sheet::from_cells("", &grid.rows, &grid.raised, delimiter);
                        let sheet = sheet.map_err(damaged)?;
                        let ending = if delimiter == b',' { "csv" } else { "tsv" };
                        let sheet = if self.display {
                            sheet.for_display()
                        } else {
                            sheet
                        };
                        (filled.as_text(&sheet), Some(ending))
                    }
                    (Some(((at, _), _)), None) => {
                        let making = Making::new(*at, view.questions.header_row() - 1);
                        return Ok(Some(Saving::Make(filled, making)));
                    }
                }
            }
            Saving::Make(filled, mut making) => {
                let Some(((_, grid), workbook)) = book else {
                    return Ok(None);
                };
                let made = making.step(workbook, grid, &filled.cells, &NUMBERS);
                let made = made.map_err(|fault| {
                    Fault::new("not_saved", &format!("{fault}{}", self.as_text()))
                })?;
                let Some((bytes, rows)) = made else {
                    return Ok(Some(Saving::Make(filled, making)));
                };
                (filled.as_book(bytes, rows), Some(workbook.ending()))
            }
        };
        self.finish(finished, ending.map(str::to_owned));
        Ok(None)
    }

    fn finish(&mut self, finished: Finished, ending: Option<String>) {
        let Finished { bytes, tally } = &finished;
        let saved = Saved {
            length: bytes.len(),
            ending,
            rows_in: tally.rows_in,
            rows_out: tally.rows_out,
            open: tally.open,
            summary: tally.line(),
        };
        self.saved = Some((finished, saved));
        self.note_made();
    }

    /// The finished file, once it is made.
    pub fn saved(&mut self) -> Result<Option<Saved>, Fault> {
        if let Some(fault) = self.fault.take() {
            return Err(fault);
        }
        if self.saving.is_none() && self.saved.is_none() {
            let message = "The answers changed while the file was made. Save it again.";
            return Err(Fault::new("replaced", message));
        }
        Ok(self.saved.as_ref().map(|(_, saved)| saved.clone()))
    }

    native_only! {
        pub(crate) fn counts(&mut self) -> Result<Option<Vec<(usize, &'static str)>>, Fault> {
            Ok(self.judged()?.map(|(judged, _)| judged.counts()))
        }

        pub(crate) fn prepare(
            &mut self,
            choices: super::Choices,
            address: bool,
            default_build: Option<&str>,
            sheet: Option<String>,
        ) -> Result<(), Fault> {
            let wished = match &choices {
                super::Choices::Whole(wish) => wish.assembly.as_deref(),
                super::Choices::Each(_) => None,
            };
            let build = wished.or(default_build).unwrap_or(USUAL_BUILD);
            check_build(build)?;
            if build != self.build {
                build.clone_into(&mut self.build);
                if self.workbook.is_some() && sheet.is_none() {
                    self.choose(None)?;
                }
            }
            self.address = address;
            self.plan_as(choices, sheet)
        }

        pub(crate) fn start_judging(&mut self) -> Result<(), Fault> {
            self.judged().map(|_| ())
        }

        pub(crate) fn parts(&self) -> Result<(&Sheet, &Questions, &Replies), Fault> {
            let view = self.view().ok_or_else(not_planned)?;
            Ok((view.sheet, view.questions, view.replies))
        }

        pub(crate) fn ending(&self) -> Option<&str> {
            self.workbook.as_ref().map(Workbook::ending)
        }

        pub(crate) fn answers(&mut self) -> &mut Replies {
            self.change();
            &mut self.lookups.replies
        }

        /// A saved build controls the requests and confirms no table.
        pub(crate) fn configured(&mut self, is_configured: bool) {
            self.is_configured = is_configured;
        }

        /// Whose words the notes use from now on.
        pub(crate) fn speak_as(&mut self, asker: Asker) {
            self.lookups.replies.asker = asker;
        }

        pub(crate) fn display(&mut self, display: bool) {
            self.display = display;
        }

        pub(crate) fn take_finished(&mut self) -> Result<(Finished, Saved), Fault> {
            self.saved()?;
            self.saved.take().ok_or_else(not_planned)
        }
    }

    pub fn saved_bytes(&self) -> &[u8] {
        self.saved
            .as_ref()
            .map_or(&[], |(finished, _)| &finished.bytes)
    }
}

fn not_planned() -> Fault {
    Fault::new("not_planned", "Plan the table first.")
}
