//! What a person said yes to, and what they wrote themselves. A window asks here before it sends or
//! throws away anything.

use super::super::{Need, Questions, Replies, Stage, whose::known_genes};
use super::{Fault, Session, Work, not_planned, words::left_out};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// A genome build and a name to ask for on it.
type Name = (String, String);

/// Names that go to the service, or that may.
#[derive(Debug, Default)]
pub(super) struct Sends {
    names: BTreeSet<Name>,
    /// What can follow on the other genome build. What else follows is made of the answers.
    later: BTreeSet<Name>,
    /// The columns that they came from, each with its sheet.
    columns: BTreeSet<(usize, usize)>,
    /// The genes and transcripts that a person gave for whole tables.
    given: BTreeSet<String>,
    is_all: bool,
}

impl Sends {
    fn new(questions: &Questions, replies: &Replies) -> Self {
        let mut all = Self::default();
        questions.preview(replies, true, |build, name, is_later| {
            let to = if is_later {
                &mut all.later
            } else {
                &mut all.names
            };
            to.insert((build.to_owned(), name.to_owned()));
        });
        all
    }

    fn is_some(&self) -> bool {
        self.is_all || !self.names.is_empty() || !self.later.is_empty()
    }

    pub(super) fn has(&self, build: &str, name: &str) -> bool {
        self.is_all || self.names.contains(&(build.to_owned(), name.to_owned()))
    }

    /// Whether these may follow on the other genome build. An answer can have another name for a
    /// variant than the table, and then that one follows.
    fn has_later(&self, names: &BTreeSet<Name>, questions: &Questions, replies: &Replies) -> bool {
        let is_known = |one: &Name| self.has(&one.0, &one.1) || self.later.contains(one);
        let mut left = names.iter().filter(|one| !is_known(one)).peekable();
        let Some((build, _)) = left.peek() else {
            return true;
        };
        let view = replies.on(Questions::other_build(build));
        let made = questions.names_beside(&view).filter_map(|(own, there)| {
            let known = is_known(&(build.clone(), own.to_owned()));
            known.then(|| (build.clone(), there.to_owned()))
        });
        let made: BTreeSet<_> = made.collect();
        left.all(|one| made.contains(one))
    }

    fn extend(&mut self, others: Self) {
        self.names.extend(others.names);
        self.later.extend(others.later);
    }

    /// Whether this question may go to the service.
    pub(super) fn may_send(&self, need: &Need, questions: &Questions, replies: &Replies) -> bool {
        let (build, mut names) = (need.assembly.as_str(), need.texts.iter());
        match need.stage {
            Stage::Service => self.is_some(),
            Stage::Names => names.all(|name| self.has(build, name)),
            Stage::OtherBuild => {
                let names = names.map(|name| (build.to_owned(), name.clone()));
                self.has_later(&names.collect(), questions, replies)
            }
            // They are made of the answers to names that went out before.
            Stage::Frequencies => true,
        }
    }

    /// Under other choices, other questions follow.
    pub(super) fn forget_later(&mut self) {
        self.later.clear();
    }
}

/// Why something stays here.
pub fn not_agreed() -> Fault {
    let message = "Nobody agreed yet that this goes to the service.";
    Fault::new("not_agreed", message)
}

/// The corrections that finished files have, by the sheet and in the order of the files.
#[derive(Debug, Default)]
pub(super) struct Files {
    /// Those in the last file that was made. Nobody has it yet.
    made: Option<(usize, BTreeMap<usize, String>)>,
    taken: BTreeMap<usize, Vec<BTreeMap<usize, String>>>,
}

/// What a person wrote, and whether they have it in a file.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    pub corrections: Vec<Correction>,
    /// What a file that is saved now has of it and what it hasn't, if it hasn't everything.
    pub says: Vec<String>,
    /// Whether something of it is in no file that they took, or was taken back since.
    pub is_unsaved: bool,
}

/// A text that a person wrote for a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    /// The name of its sheet. A text has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The row, counted from 1.
    pub row: usize,
    pub text: String,
    /// Whether a file that is saved now has it. If not, another sheet is read, or the choices leave
    /// the row out.
    pub is_saved: bool,
}

impl Session {
    /// Somebody saw the plan as it is now, and said yes to all that it sends.
    pub fn agree(&mut self) -> Result<(), Fault> {
        let sends = self.sends(None)?;
        self.agreed.extend(sends);
        if let (Some(table), Some(read)) = (&self.table, &self.questions) {
            for one in &read.tables {
                let columns = one.columns.sent().map(|column| (table.at(), column));
                self.agreed.columns.extend(columns);
                let given = [&one.on.gene, &one.on.transcript].into_iter().flatten();
                self.agreed.given.extend(given.cloned());
            }
        }
        Ok(())
    }

    /// Somebody said yes to everything, whatever the file holds.
    pub fn agree_to_all(&mut self) {
        self.agreed.is_all = true;
    }

    /// Somebody wrote a text for this row to have it looked up. If they said yes to the service
    /// before, that is a yes to a name made of this text and of what they see in the row, in the
    /// columns that they said yes to. A name with a gene from somewhere else needs its own yes.
    pub fn agree_to_row(&mut self, row: usize) -> Result<(), Fault> {
        let mut sends = self.sends(Some(row))?;
        if self.agreed.is_some() {
            sends.names.retain(|(_, name)| self.is_seen(row, name));
            sends.later.retain(|(_, name)| self.is_seen(row, name));
            self.agreed.extend(sends);
        }
        Ok(())
    }

    /// Whether the gene or transcript of a name, and its protein change, are in the text that a
    /// person wrote for the row or in the row itself.
    fn is_seen(&self, row: usize, name: &str) -> bool {
        let (Some(table), Some(at)) = (&self.table, row.checked_sub(1)) else {
            return false;
        };
        let Some(text) = self.corrected.get(&(table.at(), row)) else {
            return false;
        };
        let whole = (self.questions.as_ref()).and_then(|read| read.table_of(at));
        let columns = whole.into_iter().flat_map(|whole| whole.columns.sent());
        let columns = columns.filter(|column| self.agreed.columns.contains(&(table.at(), *column)));
        let mut seen = vec![text.as_str()];
        seen.extend(columns.map(|column| table.sheet.cell(at, column)));
        // A gene's cell can have another name than the one that is sent.
        let genes = seen.iter().map(|cell| known_genes(cell, true).join(" "));
        let genes: Vec<_> = genes.collect();
        seen.extend(genes.iter().map(String::as_str));
        seen.extend(self.agreed.given.iter().map(String::as_str));
        let bare = |word: &str| word.replace(['(', ')'], "").to_uppercase();
        let seen: Vec<_> = seen.into_iter().map(bare).collect();
        let is_seen = |word: &str| seen.iter().any(|text| text.contains(&bare(word)));
        let (of, change) = name.split_once([':', ' ', '*']).unwrap_or(("", name));
        let protein = change.split_once(" p.").map_or("", |(_, protein)| protein);
        is_seen(of) && is_seen(protein)
    }

    /// Whether somebody said yes to everything that is still to be asked, or that one row needs. If
    /// not, a window shows the plan and asks.
    pub fn is_agreed(&self, row: Option<usize>) -> Result<bool, Fault> {
        let view = self.view().ok_or_else(not_planned)?;
        let sends = self.sends(row)?;
        Ok(sends
            .names
            .iter()
            .all(|(build, name)| self.agreed.has(build, name))
            && (self.agreed).has_later(&sends.later, view.questions, view.replies))
    }

    /// Whether this question may go to the service. Each one has to pass here.
    pub fn may_send(&self, need: &Need) -> bool {
        self.view()
            .is_some_and(|view| (self.agreed).may_send(need, view.questions, view.replies))
    }

    /// Whether nothing is left to ask, for all rows or for one. What the service failed on is left,
    /// and so is what follows from an answer. If it is true, there is no reason to call the service.
    pub fn is_done(&self, row: Option<usize>) -> Result<bool, Fault> {
        let view = self.view().ok_or_else(not_planned)?;
        Ok(match row {
            Some(row) => view.questions.only(row).is_done(view.replies),
            None => view.questions.is_done(view.replies),
        })
    }

    fn sends(&self, row: Option<usize>) -> Result<Sends, Fault> {
        let view = self.view().ok_or_else(not_planned)?;
        Ok(match row {
            Some(row) => Sends::new(&view.questions.only(row), view.replies),
            None => Sends::new(view.questions, view.replies),
        })
    }

    /// Everything that a person wrote, by the sheet and the row.
    pub fn corrections(&self) -> Vec<Correction> {
        let now = self.table.as_ref().map(|table| table.at());
        let read = self.questions.as_ref();
        let one = |(&(at, row), text): (&(usize, usize), &String)| Correction {
            sheet: (self.workbook.as_ref())
                .and_then(|book| Some(book.sheets().get(at)?.name.clone())),
            row,
            text: text.clone(),
            is_saved: now == Some(at) && read.is_some_and(|read| read.is_corrected(row)),
        };
        self.corrected.iter().map(one).collect()
    }

    /// A file is finished, with these corrections.
    pub(super) fn note_made(&mut self) {
        let (Some(table), Some(read)) = (&self.table, &self.questions) else {
            return;
        };
        let has = self.corrected.iter();
        let has = has.filter(|((at, row), _)| *at == table.at() && read.is_corrected(*row));
        let has = has.map(|((_, row), text)| (*row, text.clone()));
        self.files.made = Some((table.at(), has.collect()));
    }

    /// A person took the file that was made last.
    pub fn take_file(&mut self) {
        if let Some((at, has)) = self.files.made.take() {
            self.files.taken.entry(at).or_default().push(has);
        }
    }

    /// Everything that a person wrote, once the table is read.
    pub fn written(&self) -> Result<Option<Written>, Fault> {
        if !matches!(self.work, Work::Rest) {
            return Ok(None);
        }
        self.view().ok_or_else(not_planned)?;
        let corrections = self.corrections();
        let mut sheets = self.sheets().into_iter();
        let here = sheets.find(|sheet| sheet.is_taken).map(|sheet| sheet.name);
        let has = |at: &usize, row: &usize, text: &String| {
            let mut files = self.files.taken.get(at).into_iter().flatten();
            files.any(|file| file.get(row) == Some(text))
        };
        let mut corrected = self.corrected.iter();
        // One that was taken back is still in the last file of its sheet.
        let mut last = (self.files.taken.iter())
            .filter_map(|(at, files)| Some((at, files.last()?)))
            .flat_map(|(at, file)| file.keys().map(|row| (*at, *row)));
        let is_unsaved = corrected.any(|((at, row), text)| !has(at, row, text))
            || last.any(|one| !self.corrected.contains_key(&one));
        Ok(Some(Written {
            says: left_out(&corrections, here),
            corrections,
            is_unsaved,
        }))
    }
}
