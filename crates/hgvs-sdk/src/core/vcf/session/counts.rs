//! What several filters would find, counted beside the results that a page shows.

use super::ask::Fault;
use super::replies::{Replies, Wanted};
use super::run::{Place, Plan, Run};
use super::scan::Contents;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What a page asks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Wish {
    pub(super) filters: Vec<String>,
    /// A filter that holds for each of the others.
    #[serde(default)]
    pub(super) within: Option<String>,
}

/// What one of the filters finds, as the command counts it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// Rows with an allele that matches.
    rows: usize,
    /// Rows that nobody can judge.
    rows_unknown: usize,
    /// Those of `rows` where one of the family was read badly. None if the filter has none of the
    /// words about a family, or asks for good readings itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    rows_not_well_read: Option<usize>,
    /// Those of `rows` where nothing says how well one of them was read. None as above.
    #[serde(skip_serializing_if = "Option::is_none")]
    rows_without_a_reading: Option<usize>,
    /// Alleles that match, and those that nobody can judge.
    results: usize,
    unknown: usize,
}

/// A page finds the numbers in their place only if they are final, so it can't take others for
/// that.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Count {
    Final(Found),
    #[serde(rename_all = "camelCase")]
    Waiting {
        /// Alleles that wait for a lookup, and count nowhere yet.
        to_look_up: usize,
        so_far: Found,
    },
    Refused {
        fault: Fault,
    },
}

/// One filter that is being counted.
#[derive(Debug)]
struct Counted {
    run: Run,
    /// Rows that wait for alleles that were sent for this count.
    asked: BTreeSet<Place>,
}

/// The filters of one call. They stay until the next call or question, so that they can take each
/// reply when it comes.
#[derive(Debug)]
pub(super) struct Counting {
    pub(super) wish: Wish,
    parts: Vec<Result<Counted, Fault>>,
}

impl Counting {
    pub(super) fn new(wish: Wish, plans: Vec<Result<Plan, Fault>>) -> Self {
        let parts = plans.into_iter().map(|plan| {
            Ok(Counted {
                run: Run::new(plan?),
                asked: BTreeSet::new(),
            })
        });
        Self {
            wish,
            parts: parts.collect(),
        }
    }

    fn counted(&self) -> impl Iterator<Item = &Counted> {
        self.parts.iter().filter_map(|part| part.as_ref().ok())
    }

    /// Look at some more rows. False if there are none left.
    pub(super) fn go_on(&mut self, contents: &Contents, replies: &Replies, rows: usize) -> bool {
        let mut parts = self.parts.iter_mut().filter_map(|part| part.as_mut().ok());
        let Some(part) = parts.find(|part| !part.run.has_seen(contents)) else {
            return false;
        };
        for _ in 0..rows {
            if part.run.advance(contents, replies).is_none() {
                break;
            }
        }
        true
    }

    /// How many alleles still wait for a lookup, those for several of the filters once for each.
    pub(super) fn to_look_up(&self) -> usize {
        self.counted().map(|part| part.run.lookups().waiting).sum()
    }

    /// The next alleles to look up.
    pub(super) fn find_lookup(
        &mut self,
        contents: &Contents,
        replies: &Replies,
        most: usize,
    ) -> (Option<Wanted>, Vec<String>) {
        let parts = self.parts.iter_mut().filter_map(|part| part.as_mut().ok());
        for Counted { run, asked } in parts {
            let found = run.decide_or_find(asked, contents, replies, most);
            if !found.1.is_empty() {
                return found;
            }
        }
        (None, Vec::new())
    }

    /// Take the replies that came. `decided` are the rows that the results on screen just got
    /// theirs for, and with a long file they may soon be gone.
    pub(super) fn settle(&mut self, contents: &Contents, replies: &Replies, decided: &[Place]) {
        let parts = self.parts.iter_mut().filter_map(|part| part.as_mut().ok());
        for Counted { run, asked } in parts {
            for row in decided {
                run.settle(contents, replies, *row);
            }
            asked.retain(|row| !run.settle(contents, replies, *row) && run.waits_at(*row));
        }
    }

    /// The counts, in the order of the filters. None while there are rows to look at.
    pub(super) fn told(&self, contents: &Contents) -> Option<Vec<Count>> {
        if !self.counted().all(|part| part.run.has_seen(contents)) {
            return None;
        }
        let told = self.parts.iter().map(|part| match part {
            Err(fault) => Count::Refused {
                fault: fault.clone(),
            },
            Ok(Counted { run, .. }) => {
                let rows = run.row_counts();
                let found = Found {
                    rows: rows.kept,
                    rows_unknown: rows.unknown,
                    rows_not_well_read: rows.not_well_read,
                    rows_without_a_reading: rows.without_a_reading,
                    results: run.matches(),
                    unknown: run.undecided(),
                };
                match run.lookups().waiting {
                    0 => Count::Final(found),
                    to_look_up => Count::Waiting {
                        to_look_up,
                        so_far: found,
                    },
                }
            }
        });
        Some(told.collect())
    }
}
