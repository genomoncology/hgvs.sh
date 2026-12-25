//! One file: its sheets, what a person chose, what the service said and what comes back.

use crate::calls::Fault;
use crate::lookups::{Answered, Lookups, Next, Progress};
use crate::plan::{Choices, OneSheet, Plan, check_build, sheets};
use crate::results::{Difference, Judged, OneReason, OneRow, Rows, Summary, View, Which};
use hgvs_excel::{Grid, Making, Workbook};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use table_core::table::{
    Filled, Filling, Finished, HEADINGS, NUMBERS, Questions, Reading, Replies, Sheet, Sheets, Tab,
};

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
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Saved {
    /// How many bytes it has.
    length: usize,
    /// How its name ends. A text keeps the ending that it had.
    #[serde(skip_serializing_if = "Option::is_none")]
    ending: Option<String>,
    rows_in: usize,
    rows_out: usize,
    /// Rows about which not everything was asked. The file says so.
    open: usize,
    /// The numbers in one line.
    summary: String,
}

#[derive(Debug)]
pub(crate) struct Session {
    workbook: Option<Workbook>,
    tabs: Vec<Tab>,
    /// The build of a table for which nobody chose one.
    build: String,
    table: Option<Table>,
    choices: Choices,
    /// Whether anybody wants to know what the table asks.
    is_planned: bool,
    questions: Option<Questions>,
    /// The texts that a person wrote, by the sheet and the row.
    corrected: BTreeMap<(usize, usize), String>,
    lookups: Lookups,
    work: Work,
    /// Why the last work ended.
    fault: Option<Fault>,
    judged: Option<Judged>,
    is_judged: bool,
    saving: Option<(Saving, Option<u8>)>,
    saved: Option<(Vec<u8>, Saved)>,
}

fn damaged(message: &str) -> Fault {
    Fault::new("not_a_table", message)
}

impl Session {
    /// Open a file. Nothing but the list of its sheets is read before the first step.
    pub(crate) fn open(
        file: Vec<u8>,
        is_csv: bool,
        assembly: Option<&str>,
        today: String,
    ) -> Result<Self, Fault> {
        let build = assembly.unwrap_or(USUAL_BUILD);
        check_build(build)?;
        let mut session = Self {
            workbook: None,
            tabs: Vec::new(),
            build: build.to_owned(),
            table: None,
            choices: Choices::default(),
            is_planned: false,
            questions: None,
            corrected: BTreeMap::new(),
            lookups: Lookups::new(Replies::for_page(today)),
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
            let sheet = Sheet::read(file, if is_csv { b',' } else { b'\t' }).map_err(damaged)?;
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
    pub(crate) fn opened(&mut self) -> Result<Option<Vec<OneSheet<'_>>>, Fault> {
        Ok(self.worked()?.map(|()| self.sheets()))
    }

    fn sheets(&self) -> Vec<OneSheet<'_>> {
        let book = self.table.as_ref().and_then(|table| table.book.as_ref());
        book.map_or_else(Vec::new, |(at, _)| sheets(&self.tabs, *at))
    }

    /// Read the table again with these choices. What was answered stays.
    pub(crate) fn plan(&mut self, choices: Choices) -> Result<(), Fault> {
        choices.wishes()?;
        self.fault = None;
        // Another sheet has to be read first. The first one was taken when the file was opened.
        if self.workbook.is_some() && choices.sheet != self.choices.sheet {
            self.choose(choices.sheet.as_deref())?;
        } else if matches!(self.work, Work::Read(_)) {
            self.work = Work::Rest;
        }
        self.choices = choices;
        self.is_planned = true;
        self.questions = None;
        self.change();
        if matches!(self.work, Work::Rest) {
            self.read()?;
        }
        Ok(())
    }

    fn read(&mut self) -> Result<(), Fault> {
        let wishes = self.choices.wishes()?;
        if let Some(table) = &self.table {
            self.work = Work::Read(Box::new(Reading::new(&table.sheet, &wishes, &self.build)));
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
    pub(crate) fn step(&mut self) -> bool {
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
                let at = table.book.as_ref().map_or(0, |(at, _)| *at);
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
                let grid = grid.map_err(|fault| damaged(&fault.to_string()))?;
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
        let room = workbook.check_room(*at, grid, &rows, HEADINGS.len());
        room.map_err(|fault| Fault::new("no_room", &format!("{fault}{AS_TEXT}")))
    }

    /// What would be sent, once the table is read.
    pub(crate) fn planned(&mut self) -> Result<Option<Plan<'_>>, Fault> {
        if self.worked()?.is_none() {
            return Ok(None);
        }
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
        let to_send = questions.to_send(replies);
        Ok(Some(Plan::new(
            self.sheets(),
            sheet,
            questions,
            hidden,
            to_send,
            fault,
            room,
        )))
    }

    pub(crate) fn lookups(&mut self) -> &mut Lookups {
        &mut self.lookups
    }

    /// The next request, or none as long as the table is read.
    pub(crate) fn next_request(
        &mut self,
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
        self.lookups.next_request(questions, most, now).map(Some)
    }

    /// Ask again where the service failed.
    pub(crate) fn retry(&mut self) {
        self.lookups.retry();
        self.change();
    }

    pub(crate) fn receive(&mut self, id: u32, answered: &Answered<'_>) {
        if self.lookups.receive(id, answered) {
            self.change();
        } else {
            self.judge_anew();
        }
    }

    pub(crate) fn progress(&mut self) -> Result<Option<Progress>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let questions = self.questions.as_ref().ok_or_else(not_planned)?;
        Ok(Some(self.lookups.progress(questions)))
    }

    /// Read another text for a row, or without one what the table says.
    pub(crate) fn correct(
        &mut self,
        row: usize,
        text: Option<&str>,
    ) -> Result<Option<OneRow<'_>>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        let (Some(table), Some(questions)) = (&self.table, &mut self.questions) else {
            return Err(not_planned());
        };
        let key = (table.book.as_ref().map_or(0, |(at, _)| *at), row);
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

    pub(crate) fn rows(&mut self, which: &Which) -> Result<Option<Rows<'_>>, Fault> {
        which.check()?;
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.rows(view, which)))
    }

    pub(crate) fn reasons(&mut self) -> Result<Option<Vec<OneReason>>, Fault> {
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.reasons(view)))
    }

    pub(crate) fn differences(&mut self) -> Result<Option<Vec<Difference>>, Fault> {
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.differences(view)))
    }

    pub(crate) fn summary(&mut self) -> Result<Option<Summary>, Fault> {
        let judged = self.judged()?;
        Ok(judged.map(|(judged, view)| judged.summary(view)))
    }

    /// Begin with the finished file, if the table is read. `form` is `csv` or `tsv` for an Excel file as text.
    pub(crate) fn save(&mut self, form: Option<&str>) -> Result<Option<bool>, Fault> {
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
                    (None, _) => (filled.as_text(view.sheet), None),
                    (Some(((_, grid), _)), Some(delimiter)) => {
                        let sheet = Sheet::from_cells("", &grid.rows, &grid.raised, delimiter);
                        let sheet = sheet.map_err(damaged)?;
                        let ending = if delimiter == b',' { "csv" } else { "tsv" };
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
                let made =
                    made.map_err(|fault| Fault::new("not_saved", &format!("{fault}{AS_TEXT}")))?;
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
        let Finished { bytes, tally } = finished;
        let saved = Saved {
            length: bytes.len(),
            ending,
            rows_in: tally.rows_in,
            rows_out: tally.rows_out,
            open: tally.open,
            summary: tally.line(),
        };
        self.saved = Some((bytes, saved));
    }

    /// The finished file, once it is made.
    pub(crate) fn saved(&mut self) -> Result<Option<Saved>, Fault> {
        if let Some(fault) = self.fault.take() {
            return Err(fault);
        }
        if self.saving.is_none() && self.saved.is_none() {
            let message = "The answers changed while the file was made. Save it again.";
            return Err(Fault::new("replaced", message));
        }
        Ok(self.saved.as_ref().map(|(_, saved)| saved.clone()))
    }

    pub(crate) fn saved_bytes(&self) -> &[u8] {
        self.saved.as_ref().map_or(&[], |(bytes, _)| bytes)
    }
}

fn not_planned() -> Fault {
    Fault::new("not_planned", "Plan the table first.")
}
