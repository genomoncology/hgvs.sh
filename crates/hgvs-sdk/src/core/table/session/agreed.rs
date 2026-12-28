//! What a person said yes to, and what they wrote themselves. A window asks here before it sends or
//! throws away anything.

use super::super::{Need, Questions, Replies, Stage};
use super::{Fault, Session, not_planned};
use std::collections::BTreeSet;

/// A genome build and a name to ask for on it.
type Name = (String, String);

/// Names that go to the service, or that may.
#[derive(Debug, Default)]
pub(super) struct Sends {
    names: BTreeSet<Name>,
    /// What can follow on the other genome build. What else follows is made of the answers.
    later: BTreeSet<Name>,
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

    fn has(&self, one: &Name, is_later: bool) -> bool {
        self.is_all || self.names.contains(one) || is_later && self.later.contains(one)
    }

    fn extend(&mut self, others: Self) {
        self.names.extend(others.names);
        self.later.extend(others.later);
    }

    /// Under other choices, other questions follow.
    pub(super) fn forget_later(&mut self) {
        self.later.clear();
    }
}

/// A text that a person wrote for a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    /// The name of its sheet. A text has none.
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
        Ok(())
    }

    /// Somebody said yes to everything, whatever the file holds.
    pub fn agree_to_all(&mut self) {
        self.agreed.is_all = true;
    }

    /// Somebody wrote a text for this row to have it looked up. That is a yes to this one text, as
    /// long as they said yes to the service before.
    pub fn agree_to_row(&mut self, row: usize) -> Result<(), Fault> {
        if self.agreed.is_some() {
            let sends = self.sends(Some(row))?;
            self.agreed.extend(sends);
        }
        Ok(())
    }

    /// Whether somebody said yes to everything that is still to be asked, or that one row needs. If
    /// not, a window shows the plan and asks.
    pub fn is_agreed(&self, row: Option<usize>) -> Result<bool, Fault> {
        let sends = self.sends(row)?;
        let has =
            |names: &BTreeSet<_>, is_later| names.iter().all(|one| self.agreed.has(one, is_later));
        Ok(has(&sends.names, false) && has(&sends.later, true))
    }

    /// Whether this question may go to the service. Each one has to pass here.
    pub fn may_send(&self, need: &Need) -> bool {
        let has = |is_later| {
            let mut texts = need.texts.iter();
            texts.all(|text| (self.agreed).has(&(need.assembly.clone(), text.clone()), is_later))
        };
        match need.stage {
            Stage::Service => self.agreed.is_some(),
            Stage::Names => has(false),
            Stage::OtherBuild => has(true),
            // They are made of the answers to names that went out before.
            Stage::Frequencies | Stage::Transcripts | Stage::Genes | Stage::OtherTranscripts => {
                true
            }
        }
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
}
