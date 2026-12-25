//! What the header of a column offers: its values, and how many alleles have each.

use super::super::super::filter::{Field, Kind};
use super::super::{COLUMNS, Column, Held, Lookup, NO_COPY, Outcome, RowFilter};
use super::ask::Fault;
use super::replies::Replies;
use super::run::{Place, Plan, Run};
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
    field: String,
    /// Only values that hold this text.
    search: Option<String>,
    most: Option<usize>,
}

impl Wish {
    pub(super) fn field(&self) -> Result<&'static Field<Column>, Fault> {
        let same = |field: &&Field<Column>| field.name.eq_ignore_ascii_case(&self.field);
        let field = COLUMNS.iter().find(same);
        let message = || format!("A filter has no field '{}'.", self.field);
        field.ok_or_else(|| Fault::new("usage", &message()))
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Choice {
    value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<usize>,
    /// Those that `has` finds in it, for a field that combines terms.
    #[serde(skip_serializing_if = "Option::is_none")]
    terms: Option<Vec<&'static str>>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Range {
    from: f64,
    to: f64,
}

/// The answer.
#[derive(Debug, PartialEq, Serialize)]
pub struct Choices {
    scope: &'static str,
    values: Vec<Choice>,
    more: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    missing: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unavailable: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    range: Option<Range>,
}

/// Counts the values, a little at a time.
#[derive(Debug)]
pub(super) struct Count {
    pub(super) wish: Wish,
    field: &'static Field<Column>,
    /// The filter without the conditions on this field.
    run: Run,
    texts: BTreeMap<String, usize>,
    has_too_many: bool,
    range: Option<(f64, f64)>,
    missing: usize,
    unavailable: usize,
    waiting: usize,
}

impl Count {
    pub(super) fn new(wish: Wish, field: &'static Field<Column>, plan: Plan) -> Self {
        Self {
            wish,
            field,
            run: Run::new(plan),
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
        self.run.has_seen(contents)
    }

    /// Count some more rows.
    pub(super) fn go_on(&mut self, contents: &Contents, replies: &Replies, rows: usize) {
        for _ in 0..rows {
            let Some((row, is_kept)) = self.run.advance(contents, replies) else {
                return;
            };
            if !is_kept {
                continue;
            }
            for index in row.alleles {
                let place = (row.block, index);
                if self.run.has(place) {
                    self.add(contents, replies, place);
                }
            }
        }
    }

    fn add(&mut self, contents: &Contents, replies: &Replies, place: Place) {
        let Some(held) = self.held(contents, replies, place) else {
            self.waiting += 1;
            return;
        };
        self.missing += usize::from(held.is_missing());
        self.unavailable += usize::from(held.is_unknown);
        for number in held.numbers {
            let (low, high) = self.range.unwrap_or((number, number));
            self.range = Some((low.min(number), high.max(number)));
        }
        for text in held.texts {
            if let Some(count) = self.texts.get_mut(&text) {
                *count += 1;
            } else if self.texts.len() < MOST_COUNTED {
                self.texts.insert(text, 1);
            } else {
                self.has_too_many = true;
            }
        }
    }

    /// What the field holds for this allele. None if it is yet to come.
    fn held(&self, contents: &Contents, replies: &Replies, place: Place) -> Option<Held> {
        let column = self.field.id;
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
        let Lookup::Send(name) = self.run.lookup(contents, place)? else {
            return Some(unknown);
        };
        Some(match replies.get(&self.run.plan.read(), &name)? {
            Outcome::Ok { result } => Held::in_reply(column, &result),
            Outcome::Error { .. } | Outcome::NotLookedUp { .. } => unknown,
        })
    }

    /// The answer. `is_whole` says that the file is read to its end.
    pub(super) fn choices(self, is_whole: bool) -> Choices {
        let waits = self.waiting > 0 || self.run.lookups().waiting > 0;
        let is_counted = is_whole && !waits && !self.has_too_many;
        let listed: &[&str] = match self.field.kind {
            Kind::Choice(words) | Kind::Terms(words) => words,
            Kind::Flag => &["yes", "no"],
            Kind::Text | Kind::Number => &[],
        };
        let column = self.field.id;
        let seen = self.texts.into_iter();
        let values: Vec<_> = if is_counted {
            let mut counted: Vec<_> = seen.collect();
            counted.sort_by_cached_key(|(value, count)| {
                (column.place_in_list(value), Reverse(*count))
            });
            let counted = counted.into_iter();
            counted.map(|(value, count)| (value, Some(count))).collect()
        } else if listed.is_empty() {
            seen.map(|(value, _)| (value, None)).collect()
        } else {
            let mut listed = listed.to_vec();
            listed.sort_by_cached_key(|value| column.place_in_list(value));
            let listed = listed.into_iter().map(str::to_owned);
            listed.map(|value| (value, None)).collect()
        };
        // Beside a condition that needs a lookup only the alleles that the sample carries count, so
        // nobody knows how many of the others there are.
        let filter = self.run.plan.selection.as_ref().map(|rows| &rows.filter);
        let is_narrow = column == Column::Genotype && filter.is_some_and(RowFilter::only_carried);
        let others = (is_counted && is_narrow).then(|| (NO_COPY.to_owned(), None));
        let values = values.into_iter().chain(others);
        let wanted = self.wish.search.unwrap_or_default().to_lowercase();
        let found = values.filter(|(value, _)| value.to_lowercase().contains(&wanted));
        let kind = self.field.kind;
        let has_terms = matches!(kind, Kind::Terms(_));
        let found = found.map(|(value, count)| Choice {
            terms: has_terms.then(|| kind.terms_in(&value)),
            value,
            count,
        });
        let mut values: Vec<_> = found.collect();
        let more = values.len().saturating_sub(self.wish.most.unwrap_or(USUAL));
        values.truncate(values.len() - more);
        Choices {
            scope: if self.run.is_filtered() {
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
