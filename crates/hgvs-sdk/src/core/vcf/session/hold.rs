//! When to ask the service again after it gave no answer.

use super::super::super::limits::pause;
use serde::Serialize;
use std::collections::BTreeSet;

/// An allele, with the number of the kind of request.
pub(super) type Asked = (usize, Box<str>);

/// Lookups that got no answer, and when they are tried again. Times are in milliseconds, as the
/// page's script counts them, because the module has no clock.
#[derive(Debug, Default)]
pub(super) struct Hold {
    message: String,
    again: u64,
    /// How many tries failed, one after the other.
    tries: u32,
    /// The last batch that was sent when it began.
    since: u32,
    /// The service answers nothing, so nothing else is sent either.
    stops_all: bool,
    /// The wait is over, and nobody knows yet what came of the next try.
    is_over: bool,
    alleles: BTreeSet<Asked>,
}

/// What a page is told about lookups that got no answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Held {
    pub variants: usize,
    pub message: String,
    /// None while they are being tried again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub again: Option<u64>,
}

/// Why a batch got no answer.
#[derive(Debug)]
pub(super) struct Silence {
    pub(super) message: String,
    /// How long the service asks to wait.
    pub(super) wait: Option<u64>,
    /// Whether it answered nothing at all.
    pub(super) stops_all: bool,
}

impl Hold {
    /// These alleles of a batch got no answer.
    pub(super) fn add(
        &mut self,
        batch: u32,
        last: u32,
        alleles: Vec<Asked>,
        silence: Silence,
        now: u64,
    ) {
        let wait = silence.wait.unwrap_or_default();
        // Batches that were on their way together fail together, and count as one try.
        if self.tries == 0 || batch > self.since {
            self.tries += 1;
            self.since = last;
            self.stops_all = silence.stops_all;
            self.message = silence.message;
            self.again = now.saturating_add(wait.max(pause(self.tries, now)));
            self.is_over = false;
        } else {
            self.stops_all |= silence.stops_all;
            self.again = self.again.max(now.saturating_add(wait));
            self.is_over &= wait == 0;
        }
        self.alleles.extend(alleles);
    }

    /// These alleles of a batch got their answer. Says whether nothing is held any more.
    pub(super) fn answered(&mut self, batch: u32, alleles: &[Asked]) -> bool {
        for allele in alleles {
            self.alleles.remove(allele);
        }
        // One answer after the pause shows that the service is back.
        let is_back = self.stops_all && batch > self.since && !alleles.is_empty();
        is_back || self.alleles.is_empty()
    }

    /// The wait ends if its time has come, or if the page doesn't want to wait. Returns the alleles
    /// to ask for again.
    pub(super) fn end(&mut self, now: Option<u64>) -> Option<&BTreeSet<Asked>> {
        if self.is_over || now.is_some_and(|now| now < self.again) {
            return None;
        }
        self.is_over = true;
        Some(&self.alleles)
    }

    pub(super) fn alleles(&self) -> &BTreeSet<Asked> {
        &self.alleles
    }

    pub(super) fn is_over(&self) -> bool {
        self.is_over
    }

    /// Whether nothing at all may be sent now.
    pub(super) fn stops_all(&self) -> bool {
        self.stops_all && !self.is_over
    }

    /// `waiting` is how many alleles the filter and the sort still need.
    pub(super) fn told(&self, waiting: usize) -> Held {
        let all = if self.stops_all { waiting } else { 0 };
        Held {
            variants: self.alleles.len().max(all),
            message: self.message.clone(),
            again: (!self.is_over).then_some(self.again),
        }
    }
}
