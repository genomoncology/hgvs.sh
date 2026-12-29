//! What the header of a column offers: its values, and how many alleles have each.

use super::super::super::filter::{Field, Kind};
use super::super::present::{NO_RECORD, NONE_FOUND};
use super::super::{COLUMNS, Column, Held, Lookup, NO_COPY, Outcome, RowFilter};
use super::ask::Fault;
use super::kept::RowPlace;
use super::replies::{Replies, Wanted};
use super::run::{Place, Plan, Run, Watch};
use super::scan::Contents;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// How many values to list when nobody says.
const USUAL: usize = 200;
/// More different values than this aren't counted, as with the IDs of a whole genome.
const MOST_COUNTED: usize = 100_000;

/// What a page asks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Wish {
    /// Native callers can wait for all values. The page offers cached choices immediately.
    #[serde(skip)]
    pub complete: bool,
    pub field: String,
    /// Only values that hold this text.
    pub search: Option<String>,
    pub most: Option<usize>,
}

impl Wish {
    pub(super) fn pair_choices(self, run: Option<&Run>) -> Choices {
        let mut values = Vec::new();
        let wanted = self.search.unwrap_or_default().to_lowercase();
        if let Some(r) = run {
            let yes = r.matches();
            let no = r.seen() - yes - r.undecided();
            for (value, count) in [("no", no), ("yes", yes)] {
                if count > 0 && value.contains(&wanted) {
                    values.push(Choice {
                        value: value.into(),
                        count: Some(count),
                        terms: None,
                    });
                }
            }
            values.sort_by_key(|v| Reverse(v.count));
        }
        let more = values.len().saturating_sub(self.most.unwrap_or(USUAL));
        values.truncate(values.len() - more);
        Choices {
            failed: run.map_or(0, |r| r.lookups().failed),
            scope: "file",
            values,
            more,
            missing: run.map(Run::undecided),
            omitted: run.is_none().then_some(super::NEED_GENES),
            unavailable: None,
            range: None,
        }
    }

    pub fn field(&self) -> Result<(&'static Field<Column>, Column), Fault> {
        if let Some(found) = crate::filter::owned::owned(&self.field, COLUMNS, 1) {
            return found
                .map(|(field, owner)| (field, owner.id))
                .map_err(|e| Fault::new("usage", &e.message));
        }
        let same = |field: &&Field<Column>| field.name.eq_ignore_ascii_case(&self.field);
        let field = COLUMNS.iter().find(same);
        let message = || format!("A filter has no field '{}'.", self.field);
        field
            .map(|f| (f, f.id))
            .ok_or_else(|| Fault::new("usage", &message()))
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Choice {
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// Those that `has` finds in it, for a field that combines terms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms: Option<Vec<&'static str>>,
}

#[derive(Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Range {
    pub from: f64,
    pub to: f64,
}

/// The answer.
#[derive(Debug, Default, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Choices {
    /// Failed lookups of this field.
    #[serde(skip_serializing_if = "super::is_zero")]
    pub failed: usize,
    /// Why no counts are available for this question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omitted: Option<&'static str>,
    pub scope: &'static str,
    pub values: Vec<Choice>,
    pub more: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
}

/// Counts the values, a little at a time.
#[derive(Debug)]
pub(super) struct Count {
    pub(super) wish: Wish,
    field: &'static Field<Column>,
    /// The field with the places of the people it reads.
    column: Column,
    /// The filter without the conditions on this field.
    pub(super) watch: Watch,
    /// Each text with its count. ClinVar can have a classification with the letters of a word for
    /// none, so the place of that word in its list comes first, and a text has none.
    texts: BTreeMap<(Option<usize>, String), usize>,
    has_too_many: bool,
    range: Option<(f64, f64)>,
    missing: usize,
    unavailable: usize,
    waiting: usize,
}

impl Count {
    pub(super) fn new(
        wish: Wish,
        field: &'static Field<Column>,
        column: Column,
        plan: Plan,
    ) -> Self {
        Self {
            wish,
            field,
            column,
            watch: Watch::new(plan),
            texts: BTreeMap::new(),
            has_too_many: false,
            range: None,
            missing: 0,
            unavailable: 0,
            waiting: 0,
        }
    }

    /// Whether every row that was read has been counted.
    pub(super) fn is_done(&self, contents: &Contents) -> bool {
        self.watch.run.counted(contents)
    }

    /// Count some more rows.
    pub(super) fn go_on(&mut self, contents: &Contents, replies: &Replies, rows: usize) {
        let mut ready = Vec::new();
        self.watch.go_on(contents, replies, rows, |run, row| {
            if row.alleles.clone().any(|i| run.has((row.block, i))) {
                ready.push(row);
            }
        });
        for row in ready {
            self.record(contents, replies, row);
        }
    }

    fn record(&mut self, contents: &Contents, replies: &Replies, row: RowPlace) {
        for index in row.alleles {
            let place = (row.block, index);
            if self.watch.run.has(place) {
                self.add(contents, replies, place);
            }
        }
    }

    pub(super) fn find_lookup(
        &mut self,
        c: &Contents,
        r: &Replies,
        most: usize,
    ) -> (Option<Wanted>, Vec<String>) {
        let mut ready = Vec::new();
        let found = self.watch.find_lookup(c, r, most, |_, row| ready.push(row));
        for row in ready {
            self.record(c, r, row);
        }
        found
    }

    pub(super) fn settle(&mut self, c: &Contents, r: &Replies, decided: &[Place]) {
        let mut ready = Vec::new();
        self.watch.settle(c, r, decided, |_, row| ready.push(row));
        for row in ready {
            self.record(c, r, row);
        }
    }

    fn add(&mut self, contents: &Contents, replies: &Replies, place: Place) {
        let Some(held) = self.held(contents, replies, place) else {
            self.waiting += 1;
            return;
        };
        self.missing += usize::from(held.is_missing());
        // A tumor classification without a text beside one that has one is no value, and the cell
        // shows the other. A filter can't judge it.
        let is_open = held.is_missing() && held.without.is_none() && !self.field.without.is_empty();
        self.unavailable += usize::from(held.is_unknown || is_open);
        for number in held.numbers {
            let (low, high) = self.range.unwrap_or((number, number));
            self.range = Some((low.min(number), high.max(number)));
        }
        let words = self.field.without;
        let without = held.without.into_iter();
        let without = without.map(|own| (words.iter().position(|word| *word == own), own));
        let texts = held.texts.into_iter().map(|text| (None, text));
        for value in texts.chain(without) {
            if let Some(count) = self.texts.get_mut(&value) {
                *count += 1;
            } else if self.texts.len() < MOST_COUNTED {
                self.texts.insert(value, 1);
            } else {
                self.has_too_many = true;
            }
        }
    }

    /// What the field holds for this allele. None if it is yet to come.
    fn held(&self, contents: &Contents, replies: &Replies, place: Place) -> Option<Held> {
        let column = self.column;
        if column.reply_field().is_none() {
            let allele = contents.columns.allele(place.0, place.1)?;
            return Some(Held::in_file(super::super::AlleleValues::value(
                &&allele, column,
            )));
        }
        let unknown = Held {
            is_unknown: true,
            ..Held::default()
        };
        let Lookup::Send(name) = self.watch.run.lookup(contents, place)? else {
            return Some(unknown);
        };
        Some(match replies.get(&self.watch.run.plan.read(), &name)? {
            Outcome::Ok { result } => Held::in_reply(column, &result, self.has_names()),
            Outcome::Error { .. } | Outcome::NotLookedUp { .. } => unknown,
        })
    }

    fn has_names(&self) -> bool {
        let rows = self.watch.run.plan.selection.as_ref();
        rows.is_some_and(|rows| rows.filter.has_names())
    }

    /// The answer. `is_whole` says that the file is read to its end.
    pub(super) fn choices(self, is_whole: bool) -> Choices {
        let waits = self.waiting > 0 || self.watch.run.lookups().waiting > 0;
        let is_counted = is_whole && !waits && !self.has_too_many;
        let listed: &[&str] = match self.field.kind {
            Kind::Choice(words) | Kind::Terms(words) => words,
            Kind::Flag => &["yes", "no"],
            Kind::Text | Kind::Number => &[],
        };
        let column = self.column;
        // The service has only one of these two.
        let other = if self.has_names() {
            NONE_FOUND
        } else {
            NO_RECORD
        };
        let seen = self.texts.into_iter();
        let values: Vec<_> = if is_counted {
            let mut counted: Vec<_> = seen.collect();
            counted.sort_by_cached_key(|((word, value), count)| {
                (*word, column.place_in_list(value), Reverse(*count))
            });
            let counted = counted.into_iter();
            counted.map(|(value, count)| (value, Some(count))).collect()
        } else if listed.is_empty() {
            seen.map(|(value, _)| (value, None)).collect()
        } else {
            let mut listed = listed.to_vec();
            listed.sort_by_cached_key(|value| column.place_in_list(value));
            let words = self.field.without.iter().copied().enumerate();
            let words = words.filter(|(_, word)| *word != other);
            let words = words.map(|(place, word)| (Some(place), word));
            let listed = listed.into_iter().map(|term| (None, term)).chain(words);
            let listed = listed.map(|(word, value)| (word, value.to_owned()));
            listed.map(|value| (value, None)).collect()
        };
        // Beside a condition that needs a lookup only the alleles that the sample carries count, so
        // nobody knows how many of the others there are.
        let plan = &self.watch.run.plan;
        let filter = plan.selection.as_ref().map(|rows| &rows.filter);
        let is_narrow = column == Column::Genotype && filter.is_some_and(RowFilter::only_carried);
        let others = (is_counted && is_narrow).then(|| ((None, NO_COPY.to_owned()), None));
        let values = values.into_iter().chain(others);
        let wanted = self.wish.search.unwrap_or_default().to_lowercase();
        let found = values.filter(|((_, value), _)| value.to_lowercase().contains(&wanted));
        let kind = self.field.kind;
        let has_terms = matches!(kind, Kind::Terms(_));
        let words = self.field.without;
        let terms = |word: Option<usize>, value: &str| match word {
            Some(place) => words.get(place).copied().into_iter().collect(),
            None => kind.terms_in(value),
        };
        let found = found.map(|((word, value), count)| Choice {
            terms: has_terms.then(|| terms(word, &value)),
            value,
            count,
        });
        let mut values: Vec<_> = found.collect();
        let more = values.len().saturating_sub(self.wish.most.unwrap_or(USUAL));
        values.truncate(values.len() - more);
        Choices {
            // A file column needs no service reply, even beside a filter that does.
            failed: if column.reply_field().is_some() {
                self.watch.run.lookups().failed
            } else {
                0
            },
            omitted: None,
            scope: if self.watch.run.is_filtered() {
                "filter"
            } else {
                "file"
            },
            values,
            more,
            missing: (is_counted && !is_narrow).then_some(self.missing),
            unavailable: Some(self.unavailable).filter(|count| is_counted && *count > 0),
            range: self
                .range
                .filter(|_| is_counted)
                .map(|(from, to)| Range { from, to }),
        }
    }
}
