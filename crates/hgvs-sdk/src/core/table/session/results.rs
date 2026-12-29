//! The answers for a page: by row, by reason and in numbers.

use super::super::{
    Answer, Asker, Compared, HEADINGS, Note, Questions, Reason, Replies, Settles, Sheet, Status,
    Tally, Use,
};
use super::{Fault, plan::place, words};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How many rows a page gets if it doesn't say.
const USUAL: usize = 50;
/// How many rows stand for a reason.
const EXAMPLES: usize = 2;

/// Which rows a page wants.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Which {
    /// One word for what came of a row.
    pub status: Option<String>,
    /// The code of a doubt.
    pub reason: Option<String>,
    /// A table, counted from 0.
    pub table: Option<usize>,
    /// A row of the file, counted from 1.
    pub row: Option<usize>,
    pub from: usize,
    pub count: Option<usize>,
}

impl Which {
    /// Refuse a word that no row can have, so that a typing error isn't taken for no rows.
    pub(super) fn check(&self) -> Result<(), Fault> {
        let known = [
            Status::NoVariant,
            Status::Ok,
            Status::Check,
            Status::NotRead,
        ];
        let status = self.status.as_deref();
        let bad = status.filter(|word| known.iter().all(|known| known.code() != *word));
        let bad = bad.or(self
            .reason
            .as_deref()
            .filter(|code| Reason::of(code).is_none()));
        bad.map_or(Ok(()), |word| {
            let message = format!("'{word}' is no status and no reason of a row.");
            Err(Fault::new("bad_choice", &message))
        })
    }
}

/// What came of one row, in short.
#[derive(Clone, Copy, Debug)]
struct Seen {
    row: usize,
    table: usize,
    status: Status,
    called: &'static str,
    /// A bit for each reason to doubt, by its place among all reasons.
    doubts: Reasons,
    differs: bool,
}

/// What came of all rows. It is made in steps, and again when an answer or a choice changes it.
#[derive(Debug)]
pub(super) struct Judged {
    compared: Compared,
    at: usize,
    seen: Vec<Seen>,
    /// For each table.
    tallies: Vec<Tally>,
}

/// A row with its answer.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OneRow<'a> {
    /// Its number in the file, counted from 1.
    pub row: usize,
    pub table: usize,
    pub status: &'static str,
    pub note: String,
    pub notes: Vec<OneNote>,
    /// The texts that were read from it, as they are sent.
    pub names: Vec<&'a str>,
    /// The person's own cells.
    pub own: &'a [String],
    /// Our answer fields use their standard keys. If a heading already exists in the input,
    /// the saved file adds a suffix such as _2 to our headings. These keys stay the same.
    pub ours: BTreeMap<&'static str, String>,
    /// Whether something about it wasn't asked yet.
    pub is_open: bool,
    /// What came of it in a word or two. A row without an answer says how far it is.
    #[serde(skip)]
    #[doc(hidden)]
    pub called: &'static str,
    /// The text that a person wrote for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrected: Option<&'a str>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OneNote {
    pub reason: &'static str,
    pub text: String,
    pub is_doubt: bool,
}

impl From<Note> for OneNote {
    fn from(note: Note) -> Self {
        Self {
            reason: note.reason.code(),
            text: note.text,
            is_doubt: note.is_doubt,
        }
    }
}

/// The rows that a page asked for, and how many there are.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Rows<'a> {
    pub count: usize,
    pub rows: Vec<OneRow<'a>>,
}

/// The rows with one reason to doubt.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OneReason {
    pub reason: &'static str,
    pub count: usize,
    /// The choice for a whole table that can settle it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_by: Option<&'static str>,
    /// How many of them each table has.
    pub tables: Vec<InTable>,
    pub examples: Vec<Example>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct InTable {
    pub table: usize,
    pub count: usize,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Example {
    pub row: usize,
    pub names: Vec<String>,
    pub text: String,
}

/// A row that ClinVar puts into another group than the table does.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Difference {
    pub row: usize,
    pub table: usize,
    pub names: Vec<String>,
    /// The table's word.
    pub own: String,
    pub clinvar: String,
    pub stars: String,
}

/// The numbers for all rows.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub rows: usize,
    pub ok: usize,
    pub check: usize,
    pub not_read: usize,
    pub no_variant: usize,
    /// Rows that ClinVar puts into another group.
    pub differ: usize,
    /// Rows about which not everything was asked.
    pub open: usize,
    /// Changes that the service failed on.
    pub failed: usize,
    pub remarks: Vec<OneRemark>,
}

/// A sentence about a whole table.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OneRemark {
    pub table: usize,
    pub text: String,
    pub is_warning: bool,
    /// The choice that helps, and its value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_by: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<&'static str>,
}

type Reasons = u64;
const _: () = assert!(
    Reason::ALL.len() <= Reasons::BITS as usize,
    "Each table reason needs its own bit"
);

fn bit(reason: Reason) -> Reasons {
    let at = Reason::ALL.iter().position(|one| *one == reason);
    at.map_or(0, |at| 1 << at)
}

/// A table with what was read from it.
#[derive(Clone, Copy, Debug)]
pub(super) struct View<'a> {
    pub(super) sheet: &'a Sheet,
    pub(super) questions: &'a Questions,
    pub(super) replies: &'a Replies,
    pub(super) is_book: bool,
}

impl<'a> View<'a> {
    fn names(self, row: usize) -> Vec<&'a str> {
        let asked = self.questions.asked(row).iter();
        asked.filter_map(|one| one.name.as_deref()).collect()
    }

    fn owned_names(self, row: usize) -> Vec<String> {
        self.names(row).into_iter().map(str::to_owned).collect()
    }
}

fn called(answer: &Answer) -> &'static str {
    match (answer.is_open, answer.has_answer) {
        (true, false) => words::NOT_LOOKED_UP,
        (true, true) => words::NOT_FINISHED,
        (false, _) => answer.status.name(),
    }
}

impl Judged {
    native_only! {
        /// How many rows came to what. The first three also say that there is none.
        pub(super) fn counts(&self) -> Vec<(usize, &'static str)> {
            let always = [Status::Ok, Status::Check, Status::NotRead].map(Status::name);
            let more = [
                words::NOT_FINISHED,
                words::NOT_LOOKED_UP,
                Status::NoVariant.name(),
            ];
            let count = |name| {
                (
                    self.seen.iter().filter(|seen| seen.called == name).count(),
                    name,
                )
            };
            let more = more.into_iter().map(count).filter(|(count, _)| *count > 0);
            let failed = self.tallies.iter().map(|tally| tally.faults).sum::<usize>();
            let label = if failed == 1 { "lookup failed" } else { "lookups failed" };
            always.into_iter().map(count).chain(more).chain((failed > 0).then_some((failed, label))).collect()
        }
    }

    pub(super) fn new(of: View<'_>) -> Self {
        let tables = 0..of.questions.ends().len();
        let compared = of.questions.compare(of.replies);
        let tallies = tables.map(|table| Tally {
            columns: of
                .questions
                .about_columns(table, of.sheet, of.replies, &compared),
            ..Tally::default()
        });
        Self {
            tallies: tallies.collect(),
            compared,
            at: 0,
            seen: Vec::new(),
        }
    }

    /// Judge the next rows. Returns whether there are more.
    pub(super) fn step(&mut self, of: View<'_>, rows: usize) -> bool {
        let ends = of.questions.ends();
        let end = ends.last().copied().unwrap_or_default();
        let to = end.min(self.at.saturating_add(rows));
        for row in self.at..to {
            let table = ends.partition_point(|end| *end <= row);
            let Some(tally) = self.tallies.get_mut(table) else {
                continue;
            };
            let answer = of.questions.answer(row, of.replies, &self.compared, tally);
            let Some(answer) = answer else {
                continue;
            };
            let doubts = answer.notes.iter().filter(|note| note.is_doubt);
            self.seen.push(Seen {
                row,
                table,
                status: answer.status,
                called: called(&answer),
                doubts: doubts.fold(0, |all, note| all | bit(note.reason)),
                differs: answer.differs,
            });
        }
        self.at = to;
        to < end
    }

    fn answer(&self, of: View<'_>, row: usize) -> Answer {
        let mut tally = Tally::default();
        let answer = of
            .questions
            .answer(row, of.replies, &self.compared, &mut tally);
        answer.unwrap_or_default()
    }

    pub(super) fn rows<'a>(&self, of: View<'a>, which: &Which) -> Rows<'a> {
        // A reader taking the whole table in pages should visit each row only once.
        if which.reason.is_none()
            && which.status.is_none()
            && which.table.is_none()
            && which.row.is_none()
        {
            let rows = self
                .seen
                .iter()
                .skip(which.from)
                .take(which.count.unwrap_or(USUAL));
            return Rows {
                count: self.seen.len(),
                rows: rows.map(|seen| self.row(of, *seen)).collect(),
            };
        }
        let reason = which.reason.as_deref();
        let reason = reason.map(|code| Reason::of(code).map_or(0, bit));
        let status = which.status.as_deref();
        let is_wanted = |seen: &&Seen| {
            status.is_none_or(|status| status == seen.status.code())
                && reason.is_none_or(|reason| seen.doubts & reason != 0)
                && which.table.is_none_or(|table| table == seen.table)
                && which.row.is_none_or(|row| row == seen.row + 1)
        };
        let found = || self.seen.iter().filter(is_wanted);
        let rows = found().skip(which.from);
        let rows = rows.take(which.count.unwrap_or(USUAL));
        Rows {
            count: found().count(),
            rows: rows.map(|seen| self.row(of, *seen)).collect(),
        }
    }

    /// One row, counted from 1, whether or not the others are judged.
    pub(super) fn one<'a>(&self, of: View<'a>, row: usize) -> Option<OneRow<'a>> {
        let row = row.checked_sub(1)?;
        let ends = of.questions.ends();
        let answer = self.answer(of, row);
        let seen = Seen {
            row,
            table: ends.partition_point(|end| *end <= row),
            status: answer.status,
            called: called(&answer),
            doubts: 0,
            differs: answer.differs,
        };
        Some(self.row(of, seen))
    }

    fn row<'a>(&self, of: View<'a>, seen: Seen) -> OneRow<'a> {
        let answer = self.answer(of, seen.row);
        let notes: Vec<_> = answer.notes.into_iter().map(OneNote::from).collect();
        let mut ours: BTreeMap<_, _> =
            super::super::answer::result_headings(of.questions.with_address)
                .zip(answer.cells)
                .collect();
        ours.remove("hgvs_status");
        OneRow {
            row: seen.row + 1,
            table: seen.table,
            status: seen.status.code(),
            note: ours.remove("hgvs_note").unwrap_or_default(),
            notes,
            names: of.names(seen.row),
            own: of.sheet.row(seen.row),
            ours,
            is_open: answer.is_open,
            called: seen.called,
            corrected: of.questions.correction(seen.row),
        }
    }

    /// The reasons to doubt, first those that one choice for a table can settle, and then by how
    /// many rows have them.
    pub(super) fn reasons(&self, of: View<'_>) -> Vec<OneReason> {
        let reasons = Reason::ALL.into_iter().filter_map(|reason| {
            let has = |seen: &&Seen| seen.doubts & bit(reason) != 0;
            let mut tables = BTreeMap::<_, usize>::new();
            for seen in self.seen.iter().filter(has) {
                *tables.entry(seen.table).or_default() += 1;
            }
            let count = tables.values().sum::<usize>();
            let mut of_tables = tables.keys();
            let helps = of_tables.any(|table| of.questions.is_settled_at_once(*table, reason));
            let examples = self.seen.iter().filter(has).take(EXAMPLES);
            (count > 0).then(|| OneReason {
                reason: reason.code(),
                count,
                settled_by: reason.settled_by().filter(|_| helps).map(Settles::name),
                tables: tables
                    .into_iter()
                    .map(|(table, count)| InTable { table, count })
                    .collect(),
                examples: examples
                    .map(|seen| self.example(of, seen.row, reason))
                    .collect(),
            })
        });
        let mut reasons: Vec<_> = reasons.collect();
        reasons.sort_by_key(|one| (one.settled_by.is_none(), std::cmp::Reverse(one.count)));
        reasons
    }

    fn example(&self, of: View<'_>, row: usize, reason: Reason) -> Example {
        let notes = self.answer(of, row).notes.into_iter();
        let mut notes = notes.filter(|note| note.is_doubt && note.reason == reason);
        Example {
            row: row + 1,
            names: of.owned_names(row),
            text: notes.next().map(|note| note.text).unwrap_or_default(),
        }
    }

    pub(super) fn differences<'a>(&'a self, of: View<'a>) -> impl Iterator<Item = Difference> + 'a {
        let tables = of.questions.tables(of.sheet);
        let columns: Vec<_> = tables
            .map(|table| {
                let mut columns = table.columns.into_iter();
                let class = columns.find(|(of, _, _)| *of == Use::Class);
                class.map(|(_, _, number)| number - 1)
            })
            .collect();
        let differ = self.seen.iter().filter(|seen| seen.differs);
        differ.map(move |seen| {
            let cells = self.answer(of, seen.row).cells;
            let cell = |heading: &str| {
                let at = HEADINGS.iter().position(|one| *one == heading);
                at.and_then(|at| cells.get(at)).cloned().unwrap_or_default()
            };
            let column = columns.get(seen.table).copied().flatten();
            let own = column.and_then(|column| of.sheet.row(seen.row).get(column));
            Difference {
                row: seen.row + 1,
                table: seen.table,
                names: of.owned_names(seen.row),
                own: own.cloned().unwrap_or_default(),
                clinvar: cell("clinvar_class"),
                stars: cell("clinvar_stars"),
            }
        })
    }

    pub(super) fn summary(&self, of: View<'_>) -> Summary {
        let sum = |count: fn(&Tally) -> usize| self.tallies.iter().map(count).sum::<usize>();
        let mut remarks: Vec<OneRemark> = Vec::new();
        let tables = of.questions.tables(of.sheet);
        for (table, (taken, tally)) in tables.zip(&self.tallies).enumerate() {
            // As long as nobody asked, nobody knows.
            let has_frequencies = of.replies.has_frequencies(taken.build) != Some(false);
            let place = |number| place(number, of.is_book);
            for remark in tally.remarks(taken.build, has_frequencies, Asker::Page, place) {
                // The same can hold for several tables on one build.
                if remarks.iter().all(|other| other.text != remark.text) {
                    remarks.push(OneRemark {
                        table,
                        text: remark.text,
                        is_warning: remark.is_warning,
                        settled_by: remark.choice.map(|(choice, _)| choice.name()),
                        value: remark.choice.map(|(_, value)| value),
                    });
                }
            }
        }
        let rows = of.questions.rows_in();
        let (ok, check) = (sum(|tally| tally.ok), sum(|tally| tally.check));
        let not_read = sum(|tally| tally.not_read);
        Summary {
            rows,
            ok,
            check,
            not_read,
            no_variant: rows - ok - check - not_read,
            differ: sum(|tally| tally.differ),
            open: sum(|tally| tally.open),
            failed: sum(|tally| tally.faults),
            remarks,
        }
    }
}
