//! A table that somebody has open in a window: they choose, look up, correct and save in any order,
//! and what the service said stays as long as its data do. Everything here blocks, so a window calls
//! it from another thread.

use super::{
    Asker, BTreeMap, Caller, Cancel, Client, OneReason, OneRow, Path, Plan, Result, Rows, Saved,
    Stage, Stamp, Summary, Table, TableError, TableOptions, Which, Wish, atomic, check, incomplete,
    output_format,
};
use crate::client::files::{check_place, publish};
use crate::table::{Correction, Difference, session::plan::Pending};

/// How far a look-up is.
#[derive(Clone, Copy, Debug)]
pub struct Asking {
    /// What is asked now.
    pub stage: Stage,
    /// Variants of the table that have an answer from this look-up.
    pub done: usize,
    /// Those of them that the service refused.
    pub refused: usize,
    /// How many questions of this stage are left.
    pub left: usize,
}

/// What a plan doesn't say about one of its tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AboutTable {
    /// Rows below its headings that aren't empty.
    pub rows: usize,
    /// Changes in them that can be asked for.
    pub changes: usize,
    /// Whether a person or the file itself names its genome build.
    pub is_build_said: bool,
}

/// An open table.
#[derive(Debug)]
pub struct TableView {
    table: Table,
}

impl TableView {
    /// Read a table or a workbook. It is read once and as a whole, so the file can change after that
    /// without any harm to it. [`has_changed`](Self::has_changed) says whether it did. With `is_agreed`
    /// everything may go to the service, and otherwise nothing before [`agree`](Self::agree).
    pub fn open(path: &Path, is_agreed: bool, cancel: Cancel) -> Result<Self> {
        let options = TableOptions {
            cancel,
            ..TableOptions::default()
        };
        let mut table = options
            .open_path(path, Caller::Window)
            .map_err(|error| error.at("read", path))?;
        if let Some(source) = &mut table.source {
            source.regular = false;
        }
        if is_agreed {
            table.session.agree_to_all();
        }
        Ok(Self { table })
    }

    /// Whether the file isn't the one that was read any more.
    pub fn has_changed(&self) -> bool {
        let source = self.table.source.as_ref();
        source.is_some_and(|source| Stamp::at(&source.path).ok().as_ref() != Some(&source.stamp))
    }

    /// Work with another token from now on. What was answered stays.
    pub fn go_on(&mut self, cancel: Cancel) {
        self.table.options.cancel = cancel;
    }

    /// Read a sheet with something of its own for each of its tables, by their numbers from 0. What
    /// was answered and corrected stays.
    pub fn choose(&mut self, sheet: Option<String>, tables: BTreeMap<usize, Wish>) -> Result<()> {
        let table = &mut self.table;
        table.options.sheet = sheet;
        match &mut table.each {
            Some(each) => *each = tables,
            None => {
                let mut wish = tables.into_values().next().unwrap_or_default();
                wish.columns.header_row = Some(1);
                table.options.wish = wish;
            }
        }
        table.complete = false;
        table.previewed = None;
        table.replan()
    }

    /// Apply the service's defaults before reading the plan and its counts.
    pub fn select(&mut self, client: &Client) -> Result<()> {
        self.table.select(client)
    }

    /// The plan with just the example needed for the question.
    pub fn plan(&self) -> Result<Plan<'_>> {
        Ok(self.table.session.brief()?)
    }

    /// A page of the question's texts, counted from zero.
    pub fn pending(&self, start: usize, count: usize) -> Result<Vec<Pending<'_>>> {
        self.table
            .session
            .pending(start, count)?
            .ok_or_else(incomplete)
    }

    /// More about each table of the plan.
    pub fn about_tables(&self) -> Result<Vec<AboutTable>> {
        let (_, questions, _) = self.table.session.parts()?;
        let tables = questions.about_tables();
        let tables = tables.map(|(rows, changes, is_build_said)| AboutTable {
            rows,
            changes,
            is_build_said,
        });
        Ok(tables.collect())
    }

    /// Somebody saw the plan as it is now, and said yes to all that it sends.
    pub fn agree(&mut self) -> Result<()> {
        Ok(self.table.session.agree()?)
    }

    /// Somebody wrote a text for this row to have it looked up. That is a yes to a name made of it and
    /// of what the row itself says, as long as they said yes to the service before.
    pub fn agree_to_row(&mut self, row: usize) -> Result<()> {
        Ok(self.table.session.agree_to_row(row)?)
    }

    /// Whether somebody said yes to everything that is still to be asked.
    pub fn is_agreed(&self) -> Result<bool> {
        Ok(self.table.session.is_agreed(None)?)
    }

    /// Whether everything has an answer.
    pub fn is_done(&self) -> Result<bool> {
        Ok(self.table.session.is_done(None)?)
    }

    /// Everything that a person wrote, by the sheet and the row.
    pub fn corrections(&self) -> Vec<Correction> {
        self.table.session.corrections()
    }

    /// Ask for what is still open, or only for one row, counted from 1. If it ends early, what was
    /// answered stays, and the next call goes on. It fails with `not_agreed` before anything goes out
    /// that nobody said yes to.
    pub fn look_up(
        &mut self,
        client: &Client,
        row: Option<usize>,
        told: impl FnMut(Asking),
    ) -> Result<()> {
        self.table.select(client)?;
        self.table.previewed = None;
        if self.table.session.is_done(row)? {
            return Ok(());
        }
        self.table.look_up(client, row, true, told).map(|_| ())
    }

    /// The numbers, and the reasons to doubt.
    pub fn summary(&mut self) -> Result<(Summary, Vec<OneReason>, Vec<Difference>)> {
        let summary = self.table.summary()?;
        Ok((summary, self.table.reasons()?, self.table.differences()?))
    }

    /// How many rows came to what, in the order of a line about it.
    pub fn counts(&mut self) -> Result<Vec<(usize, &'static str)>> {
        self.table.judge()?;
        self.table.session.counts()?.ok_or_else(incomplete)
    }

    /// Some rows. Once [`summary`](Self::summary) was asked for, that takes no time.
    pub fn page(&mut self, which: &Which) -> Result<Rows<'_>> {
        self.table.page(which)
    }

    /// Read this text for a row, or without one what the file says.
    pub fn correct(&mut self, row: usize, text: &str) -> Result<OneRow<'_>> {
        self.table.correct(row, text)
    }

    /// Write the table as `hgvs table` does, also if rows weren't looked up. The rows say so then.
    /// It fails with `exists` if there is such a file and nobody agreed to replace it.
    pub fn save(&mut self, path: &Path, replace: bool) -> Result<Saved> {
        let table = &mut self.table;
        let source = table.source.as_ref().ok_or_else(incomplete)?;
        let ours = source.path.canonicalize();
        let ours = ours.as_deref().unwrap_or(&source.path);
        check_place(ours, path, true)?;
        // The same file can have two names.
        if source.is_output(path)? {
            let message = "That is the file that is open, and it stays as it is.";
            return Err(TableError::new("usage", message));
        }
        check_place(ours, path, replace)?;
        let form = output_format(table.session.ending(), Some(path), true)?;
        table.session.speak_as(Asker::Command);
        let made = table.make(form, false);
        table.session.speak_as(Asker::Page);
        let (finished, saved) = made?;
        let write = || -> Result<()> {
            let mut out = atomic::file(path)?;
            for part in finished.bytes.chunks(64 * 1024) {
                check(&table.options.cancel)?;
                out.write_all(part)?;
            }
            Ok(publish(out, path, replace)?)
        };
        write().map_err(|error| error.at("write", path))?;
        Ok(saved)
    }
}

impl From<crate::VcfError> for TableError {
    fn from(error: crate::VcfError) -> Self {
        Self::new(error.code(), error.to_string())
    }
}
