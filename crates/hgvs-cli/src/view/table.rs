//! A table that somebody has open. What it holds, what goes out and what came of it says the
//! package; here is only where one is, and what each key does.

mod saving;
mod screen;
mod work;

pub(super) use screen::{draw, help};

use super::app::{Cursor, Move};
use super::draw::{Line as Drawn, Room};
use super::line::Line;
use super::service::BUILDS;
use hgvs_sh::{
    Client, TableError, TableView, shown_path,
    table::{Correction, OneRow, Use, Which, Wish},
};
use ratatui::crossterm::event::KeyCode;
use saving::Saving;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use work::{Back, Choices, Found, Job, News, Planned, Task};

/// How long a screen waits for something short before it is drawn without.
const PATIENCE: Duration = Duration::from_millis(40);

/// No row is laid out for a window with fewer columns. Nothing of it is drawn there anyway.
const NARROW: usize = 40;

/// What can be changed before a look-up, a line each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    /// Which of the tables of a sheet the lines are about.
    Table,
    Build,
    Column(Use),
    /// The gene or transcript if no row names one.
    On,
    Headings,
}

const LINES: [Of; 9] = [
    Of::Table,
    Of::Build,
    Of::Column(Use::Gene),
    Of::Column(Use::Transcript),
    Of::Column(Use::Dna),
    Of::Column(Use::Protein),
    Of::Column(Use::Class),
    Of::On,
    Of::Headings,
];

/// A line of the result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    /// Something about the whole table, by its place.
    Remark(usize),
    Rows(Group),
}

/// Rows that belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Reason(&'static str),
    Differ,
    Corrected,
    All,
}

/// Where one is. Esc leads to the one before.
#[derive(Clone, Debug)]
enum At {
    /// The sheets and the tables, if there are several.
    Held(Cursor),
    Plan {
        part: usize,
        cursor: Cursor,
        on: Line,
    },
    Result(Cursor),
    Rows(Group, Cursor),
    /// One row by its number, and how far it is scrolled.
    Row(usize, usize),
}

/// A row in a list.
#[derive(Debug)]
struct Short {
    row: usize,
    status: &'static str,
    /// What the file says, or a person.
    says: String,
    finds: String,
}

/// A row that is open.
#[derive(Debug)]
struct Whole {
    row: usize,
    lines: Vec<Drawn>,
    /// What one line to type in starts with.
    text: String,
}

/// The text for a row while somebody writes it.
#[derive(Debug)]
struct Writing {
    row: usize,
    was: String,
    line: Line,
}

/// A file that this window wrote, as long as it wrote no other one in its place.
#[derive(Debug)]
struct SavedFile {
    path: PathBuf,
    sheet: Option<String>,
    has: Vec<Correction>,
}

impl SavedFile {
    fn has(&self, one: &Correction) -> bool {
        let mut all = self.has.iter();
        all.any(|own| (&own.sheet, own.row, &own.text) == (&one.sheet, one.row, &one.text))
    }
}

/// A text that goes if the table goes now, or nothing if one was taken back.
#[derive(Debug)]
struct Lost {
    sheet: Option<String>,
    row: usize,
    text: String,
    end: &'static str,
}

/// Where a row is, with this word for it.
fn place(sheet: Option<&str>, row: usize, word: &str) -> String {
    match sheet {
        None => format!("{word} {row}"),
        Some(sheet) => format!("{}, row {row}", shown_path(Path::new(sheet))),
    }
}

#[derive(Debug)]
pub(super) struct Table {
    pub(super) path: PathBuf,
    name: String,
    /// None while the worker has it.
    view: Option<Box<TableView>>,
    job: Option<Job>,
    /// Or why there is none.
    client: Result<Client, String>,
    /// What is chosen now, and what the plan is about.
    choices: Choices,
    /// The last choices that could be read.
    good: Choices,
    /// Something is chosen that nobody read yet.
    is_new: bool,
    /// Once the plan is there, somebody wants it looked up.
    starts: bool,
    /// Once the table is back, somebody wants to save it.
    saves: bool,
    plan: Option<Planned>,
    found: Option<Found>,
    at: Vec<At>,
    rows: Vec<Short>,
    /// How many rows the open group has.
    total: usize,
    whole: Option<Whole>,
    writing: Option<Writing>,
    saving: Option<Saving>,
    /// Whether what the plan says may go to the service, until somebody answers.
    asks: bool,
    pending: Option<Cursor>,
    across: usize,
    /// What a person wrote for rows, as the package has it.
    corrections: Vec<Correction>,
    /// The files that were saved, the last one at the end.
    files: Vec<SavedFile>,
    /// There is nothing to show.
    pub(super) is_over: bool,
}

/// The endings of files that can hold a table.
pub(super) fn is_table(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".csv", ".tsv", ".xlsx", ".xlsm", ".jsonl", ".ndjson"]
        .iter()
        .any(|ending| name.ends_with(ending))
}

impl Table {
    pub(super) fn new(path: PathBuf, client: Result<Client, String>, always: bool) -> Self {
        let name = path.file_name().map(Path::new).unwrap_or(&path);
        let mut table = Self {
            name: shown_path(name),
            view: None,
            job: None,
            client,
            choices: Choices::default(),
            good: Choices::default(),
            is_new: false,
            starts: false,
            saves: false,
            plan: None,
            found: None,
            at: Vec::new(),
            rows: Vec::new(),
            total: 0,
            whole: None,
            writing: None,
            saving: None,
            asks: false,
            pending: None,
            across: 0,
            corrections: Vec::new(),
            files: Vec::new(),
            is_over: false,
            path: path.clone(),
        };
        table.give(Task::Open(path, always), &mut None);
        table
    }

    /// Hand the table to the worker.
    fn give(&mut self, task: Task, notice: &mut Option<String>) {
        let client = self.client.as_ref().ok().cloned();
        match Job::new(task, self.view.take(), client) {
            Ok(job) => self.job = Some(job),
            Err(error) => {
                self.is_over = self.plan.is_none();
                *notice = Some(error.to_string());
            }
        }
    }

    /// Whether the worker has something to do.
    pub(super) fn is_waiting(&self) -> bool {
        self.job.is_some()
    }

    /// Whether letters go into a text now.
    pub(super) fn is_typing(&self) -> bool {
        let is_naming = self.saving.as_ref().is_some_and(Saving::is_typing);
        self.writing.is_some()
            || is_naming && !self.is_saving()
            || self.saving.is_none()
                && !self.asks
                && !self.is_looking_up()
                && self.line() == Some(Of::On)
    }

    fn is_saving(&self) -> bool {
        matches!(self.job.as_ref().map(|job| &job.task), Some(Task::Save(..)))
    }

    /// Whether everything waits for the answers.
    fn is_looking_up(&self) -> bool {
        matches!(
            self.job.as_ref().map(|job| &job.task),
            Some(Task::LookUp(_))
        )
    }

    /// Whether one row is looked up.
    fn asks_for_row(&self) -> bool {
        matches!(self.job.as_ref().map(|job| &job.task), Some(Task::Row(..)))
    }

    /// Texts for rows that are in no file, and the one that is on its way.
    fn lost(&self) -> Vec<Lost> {
        let of = |sheet: Option<&str>, row, text: &str, end| Lost {
            sheet: sheet.map(str::to_owned),
            row,
            text: text.to_owned(),
            end,
        };
        let is_saved = |one: &&Correction| self.files.iter().any(|file| file.has(one));
        let mut lost: Vec<_> = (self.corrections.iter())
            .filter(|one| !is_saved(one))
            .map(|one| of(one.sheet.as_deref(), one.row, &one.text, ""))
            .collect();
        // One that was taken back is still in the last file of its sheet.
        for (at, file) in self.files.iter().enumerate() {
            let is_last = !(self.files.iter().skip(at + 1)).any(|later| later.sheet == file.sheet);
            let is_there = |old: &&Correction| {
                let mut now = self.corrections.iter();
                now.any(|one| one.sheet == old.sheet && one.row == old.row)
            };
            let gone = file.has.iter().filter(|old| is_last && !is_there(old));
            lost.extend(gone.map(|old| of(old.sheet.as_deref(), old.row, "", "")));
        }
        let writing = self.writing.as_ref();
        let writing = writing.filter(|one| one.line.text != one.was);
        let draft = match self.job.as_ref().map(|job| &job.task) {
            Some(Task::Row(row, text, _)) => Some((*row, text, "")),
            _ => writing.map(|one| (one.row, &one.line.text, " (was still being written)")),
        };
        if let Some((row, text, end)) = draft {
            let sheet = self.sheet();
            lost.retain(|one| (one.sheet.as_deref(), one.row) != (sheet, row));
            lost.push(of(sheet, row, text, end));
        }
        lost
    }

    /// The corrections that a save would leave out and that no other file has. The file at `path` is
    /// the one that would go.
    fn left_out(&self, path: Option<&Path>) -> Option<String> {
        let stays = |one: &Correction| {
            let mut files = self.files.iter();
            files.any(|file| Some(file.path.as_path()) != path && file.has(one))
        };
        let left = self.corrections.iter();
        let left = left.filter(|one| !one.is_saved && !stays(one));
        let left: Vec<_> = left
            .map(|one| place(one.sheet.as_deref(), one.row, "row"))
            .collect();
        let more = match left.len() {
            0 => return None,
            1..=3 => String::new(),
            count => format!("; and {} more", count - 3),
        };
        let named = left.iter().take(3).cloned().collect::<Vec<_>>().join("; ");
        Some(format!(
            "Corrections that no file has then: {named}{more}. This file holds only those of the sheet and the rows that are read now."
        ))
    }

    /// How many corrections go if the table goes now.
    pub(super) fn unsaved(&self) -> usize {
        self.lost().len()
    }

    /// The same, a line each.
    pub(super) fn left_behind(&self) -> Vec<String> {
        let line = |one: Lost| {
            let text = match one.text.as_str() {
                "" => "(taken back)",
                text => text,
            };
            format!(
                "{}: {text}{}",
                place(one.sheet.as_deref(), one.row, "Row"),
                one.end
            )
        };
        self.lost().into_iter().map(line).collect()
    }

    /// The sheet that is read. A text has none.
    fn sheet(&self) -> Option<&str> {
        let mut sheets = self.plan.iter().flat_map(|plan| &plan.sheets);
        Some(sheets.find(|sheet| sheet.is_taken)?.name.as_str())
    }

    /// Take what the worker has. True as long as an answer is due at once.
    pub(super) fn work(&mut self, room: Room, notice: &mut Option<String>) -> bool {
        if let Some(job) = &self.job {
            let is_young = job.since.elapsed() < PATIENCE;
            let wait = if is_young {
                Duration::from_millis(2)
            } else {
                Duration::ZERO
            };
            let Some(back) = job.take(wait) else {
                return is_young;
            };
            let job = self.job.take();
            if let Some(job) = &job {
                self.take(&job.task, job.is_stopped, back, notice);
            }
        }
        if self.job.is_none() && self.view.is_some() {
            if self.is_new {
                self.is_new = false;
                self.give(Task::Plan(self.choices.clone()), notice);
                return true;
            }
            if std::mem::take(&mut self.starts) {
                self.start(notice);
                if self.job.is_some() {
                    return true;
                }
            }
            if std::mem::take(&mut self.saves) {
                if self.found.is_some() {
                    self.save();
                } else {
                    *notice = Some("l looks the table up first, and then s saves it.".to_owned());
                }
            }
            self.fetch(room, notice);
        }
        false
    }

    fn take(&mut self, task: &Task, is_stopped: bool, back: Back, notice: &mut Option<String>) {
        self.view = back.view;
        if let Some(view) = &self.view {
            self.corrections = view.corrections();
        }
        match (back.news, task) {
            (Ok(News::Plan(plan)), _) => {
                if self.at.is_empty() {
                    let is_one = plan.sheets.len() < 2 && plan.parts.len() < 2;
                    let mark = plan.sheets.iter().position(|sheet| sheet.is_taken);
                    self.at.push(if is_one {
                        self.of_part(0)
                    } else {
                        At::Held(Cursor {
                            mark: mark.unwrap_or(0),
                            top: 0,
                        })
                    });
                }
                self.good = match task {
                    Task::Plan(choices) => choices.clone(),
                    _ => Choices::default(),
                };
                self.plan = Some(plan);
            }
            (Ok(News::Found(found, plan)), _) => {
                self.arrive(task, is_stopped, *found, plan, notice);
            }
            (Ok(News::Saved(path, saved)), _) => {
                self.saving = None;
                let name = shown_path(path.file_name().map_or(&path, Path::new));
                let rows = super::draw::counted(self.rows(), "row");
                self.files.retain(|file| file.path != path);
                let has = self.corrections.iter().filter(|one| one.is_saved);
                self.files.push(SavedFile {
                    path,
                    sheet: self.sheet().map(str::to_owned),
                    has: has.cloned().collect(),
                });
                let open = match saved.open {
                    0 => "",
                    _ => " Not all of them are finished.",
                };
                *notice = Some(format!("Saved {name} with {rows}.{open}"));
            }
            (Err(error), task) => self.fail(task, is_stopped, &error, notice),
        }
    }

    fn arrive(
        &mut self,
        task: &Task,
        is_stopped: bool,
        found: Found,
        plan: Planned,
        notice: &mut Option<String>,
    ) {
        if is_stopped {
            *notice = Some("Stopped. l goes on.".to_owned());
        } else if let Some(fault) = &found.fault {
            *notice = Some(fault.clone());
        }
        self.asks = found.asks;
        (self.plan, self.found) = (Some(plan), Some(found));
        // Whoever goes on from a row stays there.
        let has_result = self.at.iter().any(|at| matches!(at, At::Result(_)));
        if matches!(task, Task::LookUp(_)) && !has_result {
            self.at.push(At::Result(Cursor::default()));
        }
    }

    fn fail(
        &mut self,
        task: &Task,
        is_stopped: bool,
        error: &TableError,
        notice: &mut Option<String>,
    ) {
        let says = if is_stopped {
            "Stopped.".to_owned()
        } else {
            error.to_string()
        };
        match task {
            Task::Open(..) => self.is_over = true,
            // What can't be read stays as it was.
            Task::Plan(_) if self.view.is_some() && !self.is_new => {
                self.choices = self.good.clone();
                self.is_new = true;
            }
            Task::Save(path, _) => {
                let path = path.canonicalize();
                let gone = self.left_out(path.as_deref().ok());
                if let Some(saving) = &mut self.saving {
                    saving.refuse(error.code(), says, gone);
                    return;
                }
            }
            _ => {}
        }
        *notice = Some(says);
    }

    /* ---------- What stands on the screen ---------- */

    fn which(&self, group: Group, from: usize, count: usize) -> Vec<Which> {
        let one = |row| Which {
            row: Some(row),
            ..Which::default()
        };
        match group {
            Group::All | Group::Reason(_) => vec![Which {
                reason: match group {
                    Group::Reason(reason) => Some(reason.to_owned()),
                    _ => None,
                },
                from,
                count: Some(count),
                ..Which::default()
            }],
            Group::Differ | Group::Corrected => {
                let rows = self.listed(group);
                rows.into_iter().skip(from).take(count).map(one).collect()
            }
        }
    }

    /// The rows of a group that the package doesn't count.
    fn listed(&self, group: Group) -> Vec<usize> {
        if group == Group::Differ {
            let differ = self.found.iter().flat_map(|found| &found.differences);
            return differ.map(|one| one.row).collect();
        }
        let corrected = self.corrections.iter().filter(|one| one.is_saved);
        corrected.map(|one| one.row).collect()
    }

    /// How many rows the tables have that can be listed. An empty one between them can't.
    fn rows(&self) -> usize {
        let parts = self.plan.iter().flat_map(|plan| &plan.parts);
        parts.map(|part| part.about.rows).sum()
    }

    /// Keep the mark on a line that is there, for the keys as for the screen.
    fn fit(&mut self, room: Room) {
        let total = match self.at.last() {
            Some(At::Held(_)) => self.plan.as_ref().map_or(0, |plan| held(plan).len()),
            Some(At::Plan { .. }) => self.lines().len(),
            Some(At::Result(_)) => self.items().len(),
            _ => return,
        };
        if let Some(At::Held(cursor) | At::Plan { cursor, .. } | At::Result(cursor)) =
            self.at.last_mut()
        {
            cursor.fit(total, screen::listed(room.height));
        }
    }

    fn fetch(&mut self, room: Room, notice: &mut Option<String>) {
        self.fit(room);
        if self.found.is_none() {
            return;
        }
        let done = match self.at.last().cloned() {
            Some(At::Rows(group, cursor)) => self.fetch_rows(group, cursor, room),
            Some(At::Row(row, _)) => self.fetch_row(row, room),
            _ => Ok(()),
        };
        if let Err(error) = done {
            *notice = Some(error.to_string());
        }
    }

    fn fetch_rows(
        &mut self,
        group: Group,
        mut cursor: Cursor,
        room: Room,
    ) -> Result<(), TableError> {
        self.total = self.count(group);
        let shown = cursor.fit(self.total, screen::listed(room.height));
        self.rows.clear();
        for which in self.which(group, shown.start, shown.len()) {
            let Some(view) = &mut self.view else { break };
            for row in view.page(&which)?.rows {
                let short = self.plan.as_ref().map(|plan| short(&row, plan, group));
                self.rows.extend(short);
            }
        }
        if let Some(At::Rows(_, now)) = self.at.last_mut() {
            *now = cursor;
        }
        Ok(())
    }

    fn count(&self, group: Group) -> usize {
        let Some(found) = &self.found else { return 0 };
        match group {
            Group::All => self.rows(),
            Group::Reason(code) => {
                let mut reasons = found.reasons.iter();
                let one = reasons.find(|one| one.reason == code);
                one.map_or(0, |one| one.count)
            }
            Group::Differ | Group::Corrected => self.listed(group).len(),
        }
    }

    fn fetch_row(&mut self, row: usize, room: Room) -> Result<(), TableError> {
        let (Some(view), Some(plan)) = (&mut self.view, &self.plan) else {
            return Ok(());
        };
        let which = Which {
            row: Some(row),
            ..Which::default()
        };
        let page = view.page(&which)?;
        self.whole = page.rows.first().map(|one| Whole {
            row,
            lines: screen::whole(one, plan, room.width.max(NARROW) - 1),
            text: one
                .corrected
                .map_or_else(|| own_change(one, plan), str::to_owned),
        });
        let lines = self.whole.as_ref().map_or(0, |whole| whole.lines.len());
        if let Some(At::Row(_, scroll)) = self.at.last_mut() {
            *scroll = (*scroll).min(lines.saturating_sub(room.text()));
        }
        Ok(())
    }

    /// The lines of the result.
    fn items(&self) -> Vec<Item> {
        let Some(found) = &self.found else {
            return Vec::new();
        };
        let remarks = (0..found.summary.remarks.len()).map(Item::Remark);
        let reasons = found.reasons.iter().map(|one| Group::Reason(one.reason));
        let more = [Group::Differ, Group::Corrected, Group::All];
        let more = more.into_iter().filter(|group| self.count(*group) > 0);
        remarks.chain(reasons.chain(more).map(Item::Rows)).collect()
    }

    /* ---------- What somebody chooses ---------- */

    fn of_part(&self, part: usize) -> At {
        let wish = self.choices.tables.get(&part);
        let on = wish.and_then(|wish| wish.on.clone()).unwrap_or_default();
        At::Plan {
            part,
            cursor: Cursor::default(),
            on: Line::new(on),
        }
    }

    fn lines(&self) -> Vec<Of> {
        let parts = self.plan.as_ref().map_or(0, |plan| plan.parts.len());
        let name = self.name.to_ascii_lowercase();
        let is_json = name.ends_with(".jsonl") || name.ends_with(".ndjson");
        let lines = LINES.into_iter();
        lines
            .filter(|line| *line != Of::Table || parts > 1)
            // In JSON Lines each row names its own.
            .filter(|line| *line != Of::Headings || !is_json)
            .collect()
    }

    /// The line that is marked before a look-up.
    fn line(&self) -> Option<Of> {
        match self.at.last() {
            Some(At::Plan { cursor, .. }) => self.lines().get(cursor.mark).copied(),
            _ => None,
        }
    }

    fn wish(&mut self, part: usize) -> &mut Wish {
        self.choices.tables.entry(part).or_default()
    }

    /// Something else is chosen, so what was found isn't about it.
    fn change(&mut self) {
        self.is_new = true;
        self.starts = false;
        self.found = None;
        self.at
            .retain(|at| matches!(at, At::Held(_) | At::Plan { .. }));
    }

    /// The next answer of the marked line, or the one before.
    fn turn(&mut self, to_right: bool) {
        let (Some(line), Some(plan)) = (self.line(), &self.plan) else {
            return;
        };
        let Some(At::Plan { part, .. }) = self.at.last() else {
            return;
        };
        let (part, parts) = (*part, plan.parts.len());
        let Some(of) = plan.parts.get(part) else {
            return;
        };
        let next = |at: usize, count: usize| (at + if to_right { 1 } else { count - 1 }) % count;
        match line {
            Of::Table => {
                let mut to = self.of_part(next(part, parts.max(1)));
                if let (Some(now), At::Plan { cursor, .. }) = (self.at.last_mut(), &mut to) {
                    if let At::Plan { cursor: old, .. } = now {
                        *cursor = *old;
                    }
                    *now = to;
                }
                return;
            }
            Of::Build => {
                let wish = self.wish(part);
                let at = BUILDS
                    .iter()
                    .position(|one| wish.assembly.as_deref() == Some(one));
                let at = next(at.map_or(0, |at| at + 1), BUILDS.len() + 1);
                let build = at.checked_sub(1).and_then(|at| BUILDS.get(at));
                wish.assembly = build.map(|build| (*build).to_owned());
            }
            Of::Column(of_use) => {
                let count = of.names.len();
                let own = self
                    .choices
                    .tables
                    .get(&part)
                    .and_then(|wish| wish.columns.places.get(&of_use).copied());
                let taken = taken_column(&of.columns, of_use, own).map(|(_, number)| number);
                let places = &mut self.wish(part).columns.places;
                let Some(at) = own.or(taken).or(Some(if to_right { count } else { 1 })) else {
                    return;
                };
                if count == 0 {
                    return;
                }
                let number = next(at - 1, count) + 1;
                // One column can't be two things.
                places.retain(|_, other| *other != number);
                places.insert(of_use, number);
            }
            Of::Headings => {
                let (now, last) = (of.header_row, of.to);
                let row = &mut self.wish(part).columns.header_row;
                let at = row.unwrap_or(now);
                *row = Some(if to_right {
                    last.min(at + 1)
                } else {
                    at.saturating_sub(1).max(1)
                });
            }
            Of::On => return,
        }
        self.change();
    }

    /// Take a choice back, so that the table itself counts.
    fn clear(&mut self) {
        let (Some(line), Some(At::Plan { part, .. })) = (self.line(), self.at.last()) else {
            return;
        };
        let wish = self.wish(*part);
        match line {
            Of::Build => wish.assembly = None,
            Of::Column(of) => drop(wish.columns.places.remove(&of)),
            Of::Headings => wish.columns.header_row = None,
            Of::Table | Of::On => return,
        }
        self.change();
    }

    /// Take the gene that is written. True if it is another one.
    fn take_gene(&mut self) -> bool {
        let Some(At::Plan { part, on, .. }) = self.at.last() else {
            return false;
        };
        let (part, text) = (*part, on.text.trim());
        let on = (!text.is_empty()).then(|| text.to_owned());
        if self.wish(part).on == on {
            return false;
        }
        self.wish(part).on = on;
        self.change();
        true
    }

    /* ---------- Looking up ---------- */

    /// Look up what is still open. If somebody hasn't said yes to all of it, ask first.
    pub(super) fn start(&mut self, notice: &mut Option<String>) {
        let is_other = |job: &Job| !matches!(job.task, Task::Plan(_));
        if self.asks || self.saving.is_some() || self.job.as_ref().is_some_and(is_other) {
            return;
        }
        if self.is_new || self.job.is_some() {
            // What goes out isn't known yet.
            return self.starts = true;
        }
        let (Some(plan), Some(at)) = (&self.plan, self.at.last()) else {
            return;
        };
        let fault = plan.fault.as_ref().or(self.client.as_ref().err());
        match (at, fault) {
            (At::Held(_), _) => {}
            (At::Plan { .. }, _) if plan.is_done && self.found.is_some() => {
                self.at.push(At::Result(Cursor::default()));
            }
            (_, _) if plan.is_done && self.found.is_some() => {
                *notice = Some("Everything was looked up.".to_owned());
            }
            (_, Some(fault)) => *notice = Some(fault.clone()),
            _ if plan.is_done || plan.is_agreed => self.give(Task::LookUp(false), notice),
            _ => self.asks = true,
        }
    }

    /// Read another text for a row, and look up what that needs if somebody wants that.
    fn correct(&mut self, row: usize, text: String, looks_up: bool, notice: &mut Option<String>) {
        if self.view.is_none() {
            // The text stays in its line.
            let (was, line) = (String::new(), Line::new(text));
            self.writing = Some(Writing { row, was, line });
            return *notice = Some("The table is still being read.".to_owned());
        }
        self.give(Task::Row(row, text, looks_up), notice);
    }

    /// Take the answer that the package names for the whole table.
    fn settle(&mut self, at: usize) -> bool {
        let remark = self
            .found
            .as_ref()
            .and_then(|one| one.summary.remarks.get(at));
        let settles = remark.and_then(|one| Some((one.table, one.settled_by?, one.value?)));
        let Some((part, "assembly", value)) = settles else {
            return false;
        };
        self.wish(part).assembly = Some(value.to_owned());
        self.change();
        self.starts = true;
        true
    }

    /* ---------- The keys ---------- */

    /// A key. False once somebody leaves the table.
    pub(super) fn press(&mut self, code: KeyCode, room: Room, notice: &mut Option<String>) -> bool {
        if self.asks {
            if matches!(code, KeyCode::Char('y') | KeyCode::Char('n') | KeyCode::Esc) {
                self.asks = false;
                self.pending = None;
                self.across = 0;
                if code == KeyCode::Char('y') {
                    self.give(Task::LookUp(true), notice);
                }
            } else if let Some(plan) = &self.plan {
                if let Some(way) = Move::of(code, false) {
                    let (page, separate) = screen::question_room(plan, room);
                    let mut cursor = self.pending.unwrap_or_default();
                    if !separate || self.pending.is_some() || matches!(way, Move::End) {
                        cursor.go(way, page);
                    }
                    cursor.fit(plan.texts, page);
                    self.pending = Some(cursor);
                    self.across = 0;
                } else if code == KeyCode::Right {
                    self.across = self.across.saturating_add(room.width / 2);
                } else if code == KeyCode::Left {
                    self.across = self.across.saturating_sub(room.width / 2);
                }
            }
            return true;
        }
        if self.is_looking_up() || self.asks_for_row() || self.is_saving() {
            // Everything else waits for the answers.
            if code == KeyCode::Esc {
                let job = self.job.as_mut();
                if let Some(job) = job.filter(|job| !matches!(job.task, Task::Plan(_))) {
                    job.stop();
                }
            }
            return true;
        }
        if let Some(writing) = &mut self.writing {
            match code {
                KeyCode::Esc => self.writing = None,
                KeyCode::Enter => {
                    let (row, text) = (writing.row, writing.line.text.clone());
                    let is_other = text != writing.was;
                    self.writing = None;
                    if is_other {
                        self.correct(row, text, true, notice);
                    }
                }
                _ => {
                    writing.line.press(code);
                }
            }
            return true;
        }
        if let Some(saving) = &mut self.saving {
            match saving.press(code, &self.path) {
                saving::After::Here => {}
                saving::After::Back => self.saving = None,
                saving::After::Save(path, replace) => self.give(Task::Save(path, replace), notice),
            }
            return true;
        }
        match self.at.last() {
            Some(At::Held(_)) => self.in_list(code, room),
            Some(At::Plan { .. }) => self.in_plan(code, notice),
            Some(At::Result(_)) => self.in_result(code, room, notice),
            Some(At::Rows(..)) => self.in_rows(code, room, notice),
            Some(At::Row(..)) => self.in_row(code, room, notice),
            None => code != KeyCode::Esc,
        }
    }

    fn back(&mut self) -> bool {
        // Whoever stays after all is where they were.
        let has_more = self.at.len() > 1;
        if has_more {
            self.starts = false;
            self.at.pop();
        }
        has_more
    }

    fn in_list(&mut self, code: KeyCode, room: Room) -> bool {
        let Some(plan) = &self.plan else { return true };
        let entries = held(plan);
        let Some(At::Held(cursor)) = self.at.last_mut() else {
            return true;
        };
        if let Some(way) = Move::of(code, false) {
            let page = screen::listed(room.height);
            cursor.go(way, page);
            cursor.fit(entries.len(), page);
            return true;
        }
        let marked = entries.get(cursor.mark).copied();
        match code {
            KeyCode::Esc => return self.back(),
            KeyCode::Enter | KeyCode::Right => match marked {
                Some(Held::Part(part)) => self.at.push(self.of_part(part)),
                Some(Held::Sheet(at)) => {
                    let sheet = plan.sheets.get(at);
                    if let Some(sheet) = sheet.filter(|sheet| !sheet.is_taken) {
                        self.choices = Choices {
                            sheet: Some(sheet.name.clone()),
                            tables: BTreeMap::new(),
                        };
                        self.change();
                    }
                    self.at.push(self.of_part(0));
                }
                None => {}
            },
            _ => {}
        }
        true
    }

    fn in_plan(&mut self, code: KeyCode, notice: &mut Option<String>) -> bool {
        let lines = self.lines().len();
        let is_writing = self.line() == Some(Of::On);
        if is_writing
            && matches!(
                code,
                KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::Tab
                    | KeyCode::BackTab
                    | KeyCode::Esc
                    | KeyCode::Enter
            )
            && self.take_gene()
            && code == KeyCode::Enter
        {
            return true;
        }
        let Some(At::Plan { cursor, on, .. }) = self.at.last_mut() else {
            return true;
        };
        match code {
            KeyCode::Up | KeyCode::Down | KeyCode::Tab | KeyCode::BackTab => {
                let way = match code {
                    KeyCode::Up | KeyCode::BackTab => Move::Up,
                    _ => Move::Down,
                };
                cursor.go(way, lines);
                cursor.mark = cursor.mark.min(lines.saturating_sub(1));
            }
            KeyCode::Esc => return self.back(),
            KeyCode::Enter => self.start(notice),
            _ if is_writing => {
                on.press(code);
            }
            KeyCode::Left | KeyCode::Right => self.turn(code == KeyCode::Right),
            KeyCode::Char('x') => self.clear(),
            KeyCode::Char('s') => {
                *notice = Some("l looks the table up first, and then s saves it.".to_owned());
            }
            _ => {}
        }
        true
    }

    /// Back to the choices, at the line that can settle a reason.
    fn show_choices(&mut self, part: usize, line: Of) {
        self.at.retain(|at| matches!(at, At::Held(_)));
        let mut at = self.of_part(part);
        if let At::Plan { cursor, .. } = &mut at {
            let mut lines = self.lines().into_iter();
            cursor.mark = lines.position(|one| one == line).unwrap_or(0);
        }
        self.at.push(at);
    }

    fn in_result(&mut self, code: KeyCode, room: Room, notice: &mut Option<String>) -> bool {
        let items = self.items();
        let Some(At::Result(cursor)) = self.at.last_mut() else {
            return true;
        };
        if let Some(way) = Move::of(code, false) {
            cursor.go(way, screen::listed(room.height));
            cursor.fit(items.len(), screen::listed(room.height));
            return true;
        }
        let marked = items.get(cursor.mark).copied();
        match (code, marked) {
            (KeyCode::Esc, _) => return self.back(),
            (KeyCode::Enter | KeyCode::Right, Some(Item::Rows(group))) => {
                self.at.push(At::Rows(group, Cursor::default()));
            }
            (KeyCode::Enter, Some(Item::Remark(at))) => {
                let is_settled = self.settle(at);
                if !is_settled {
                    let says = "This is about the whole table, and no key settles it.";
                    *notice = Some(says.to_owned());
                }
            }
            (KeyCode::Char('c'), marked) => {
                let (part, line) = self.settled_by(marked);
                self.show_choices(part, line);
            }
            (KeyCode::Char('s'), _) => self.save(),
            _ => {}
        }
        true
    }

    /// The table and the choice that can settle what is marked.
    fn settled_by(&self, marked: Option<Item>) -> (usize, Of) {
        let usual = (0, Of::Build);
        let (Some(found), Some(Item::Rows(Group::Reason(code)))) = (&self.found, marked) else {
            return usual;
        };
        let Some(reason) = found.reasons.iter().find(|one| one.reason == code) else {
            return usual;
        };
        let part = reason.tables.first().map_or(0, |one| one.table);
        let line = match reason.settled_by {
            Some("on") => Of::On,
            Some("columns") => Of::Column(Use::Dna),
            Some("headerRow") => Of::Headings,
            _ => Of::Build,
        };
        (part, line)
    }

    fn save(&mut self) {
        let is_text = self
            .plan
            .as_ref()
            .is_some_and(|plan| plan.no_room.is_some());
        let has_changed = self.view.as_ref().is_some_and(|view| view.has_changed());
        self.saving = Some(Saving::new(&self.path, is_text, has_changed));
    }

    /// Keep what is being written, and save it with the rest. That is no yes to look it up.
    pub(super) fn keep(&mut self, notice: &mut Option<String>) {
        if let Some(writing) = self.writing.take() {
            self.correct(writing.row, writing.line.text, false, notice);
        }
        self.saves = true;
    }

    fn begin(&mut self, row: usize, text: String) {
        self.writing = Some(Writing {
            row,
            was: text.clone(),
            line: Line::new(text),
        });
    }

    fn in_rows(&mut self, code: KeyCode, room: Room, notice: &mut Option<String>) -> bool {
        let Some(At::Rows(_, cursor)) = self.at.last_mut() else {
            return true;
        };
        if let Some(way) = Move::of(code, false) {
            cursor.go(way, screen::listed(room.height));
            return true;
        }
        let row = self.rows.get(cursor.mark.saturating_sub(cursor.top));
        let row = row.map(|short| short.row);
        match (code, row) {
            (KeyCode::Esc, _) => return self.back(),
            (KeyCode::Enter | KeyCode::Right, Some(row)) => self.at.push(At::Row(row, 0)),
            (KeyCode::Char('n'), Some(row)) => {
                self.at.push(At::Row(row, 0));
                self.fetch(room, notice);
                self.write_on_row();
            }
            (KeyCode::Char('x'), Some(row)) => self.take_back(row, notice),
            (KeyCode::Char('s'), _) => self.save(),
            _ => {}
        }
        true
    }

    fn write_on_row(&mut self) {
        if let Some(whole) = &self.whole {
            let (row, text) = (whole.row, whole.text.clone());
            self.begin(row, text);
        }
    }

    /// Let the row say again what the file says.
    fn take_back(&mut self, row: usize, notice: &mut Option<String>) {
        if self.listed(Group::Corrected).contains(&row) {
            self.correct(row, String::new(), true, notice);
        } else {
            *notice = Some("The row says what the file says. n writes another text.".to_owned());
        }
    }

    fn in_row(&mut self, code: KeyCode, room: Room, notice: &mut Option<String>) -> bool {
        let Some(At::Row(row, scroll)) = self.at.last_mut() else {
            return true;
        };
        let row = *row;
        let page = room.text();
        match code {
            KeyCode::Esc => return self.back(),
            KeyCode::Up => *scroll = scroll.saturating_sub(1),
            KeyCode::Down => *scroll += 1,
            KeyCode::PageUp => *scroll = scroll.saturating_sub(page),
            KeyCode::PageDown => *scroll += page,
            KeyCode::Home => *scroll = 0,
            KeyCode::End => *scroll = usize::MAX,
            KeyCode::Left | KeyCode::Right => self.step(row, code == KeyCode::Right, room, notice),
            KeyCode::Char('n') => self.write_on_row(),
            KeyCode::Char('x') => self.take_back(row, notice),
            KeyCode::Char('s') => self.save(),
            _ => {}
        }
        true
    }

    /// Open the row before or after this one in its list.
    fn step(&mut self, row: usize, to_right: bool, room: Room, notice: &mut Option<String>) {
        self.at.pop();
        // The answer may have taken the row out of its list, and then the next one is there.
        self.fetch(room, notice);
        if let Some(At::Rows(_, cursor)) = self.at.last_mut() {
            let now = self.rows.get(cursor.mark.saturating_sub(cursor.top));
            let is_there = now.is_some_and(|now| now.row == row);
            if !to_right {
                cursor.go(Move::Up, 1);
            } else if is_there {
                cursor.go(Move::Down, 1);
            }
        }
        self.fetch(room, notice);
        if let Some(At::Rows(_, cursor)) = self.at.last() {
            let now = self.rows.get(cursor.mark.saturating_sub(cursor.top));
            let to = now.map_or(row, |now| now.row);
            self.at.push(At::Row(to, 0));
        }
    }
}

/// Which column stands on a plan line, mapping an rs-only or star-name primary column onto the
/// `Use::Dna` slot.
fn taken_column(
    columns: &[(Use, usize, bool)],
    of: Use,
    chosen: Option<usize>,
) -> Option<(Use, usize)> {
    if let Some(&(used, number, _)) = columns.iter().find(|(one, _, _)| *one == of) {
        return Some((used, number));
    }
    if of == Use::Dna {
        if let Some(&(_, number, _)) = columns.iter().find(|(one, _, _)| *one == Use::Star) {
            return Some((Use::Star, number));
        }
        if let Some(&(_, number, _)) = columns.iter().find(|(one, _, _)| *one == Use::Rs)
            && (chosen == Some(number) || columns.iter().all(|(one, _, _)| *one != Use::Protein))
        {
            return Some((Use::Rs, number));
        }
    }
    None
}

/// An entry of the list of what a file holds.
#[derive(Clone, Copy, Debug)]
enum Held {
    Sheet(usize),
    Part(usize),
}

/// The sheets, and under the one that is read its tables, if it has several.
fn held(plan: &Planned) -> Vec<Held> {
    let parts = (0..plan.parts.len()).filter(|_| plan.parts.len() > 1);
    let parts = || parts.clone().map(Held::Part);
    if plan.sheets.is_empty() {
        return parts().collect();
    }
    let sheets = plan.sheets.iter().enumerate();
    sheets
        .flat_map(|(at, sheet)| {
            let under = sheet.is_taken.then(parts).into_iter().flatten();
            std::iter::once(Held::Sheet(at)).chain(under)
        })
        .collect()
}

/// The cells of a row that something is sent from.
fn cells(row: &OneRow<'_>, plan: &Planned) -> String {
    let part = plan.parts.get(row.table);
    let columns = part.into_iter().flat_map(|part| &part.columns);
    let sent = columns.filter(|(_, _, is_sent)| *is_sent);
    let cells = sent.filter_map(|(_, number, _)| row.own.get(number - 1));
    let cells = cells
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty());
    cells.collect::<Vec<_>>().join(" ")
}

/// The change that the file has in this row.
fn own_change(row: &OneRow<'_>, plan: &Planned) -> String {
    let part = plan.parts.get(row.table);
    let columns = part.map_or(&[][..], |part| &part.columns);
    let of = |of: Use| columns.iter().find(|(one, _, _)| *one == of);
    [Use::Dna, Use::Star, Use::Protein, Use::Rs]
        .into_iter()
        .filter_map(of)
        .filter_map(|(_, number, _)| row.own.get(number - 1))
        .map(|cell| cell.trim())
        .find(|cell| !cell.is_empty())
        .unwrap_or_default()
        .to_owned()
}

fn short(row: &OneRow<'_>, plan: &Planned, group: Group) -> Short {
    let ours = |name: &str| row.ours.get(name).map_or("", String::as_str);
    let doubts = || row.notes.iter().filter(|note| note.is_doubt);
    let finds = match group {
        Group::Reason(code) => doubts().find(|note| note.reason == code),
        _ => doubts().next(),
    };
    let finds = finds.map_or_else(|| ours("hgvs_c").to_owned(), |note| note.text.clone());
    Short {
        row: row.row,
        status: row.called,
        says: match row.corrected {
            Some(text) => format!("{text} (yours)"),
            None => cells(row, plan),
        },
        finds,
    }
}
