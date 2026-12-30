//! What came of each allele: the filter's answer and the lookup.

use super::super::filter::{Answer, Filter, Outlook};
use super::super::{AnnotationResult, Problem};
use super::samples::sample_note;
use super::{
    AlleleValues, Column, Header, Lookup, NearMiss, OtherRecord, Row, RowFilter, Screened, Sought,
    Summary,
};
use serde::Serialize;
use serde_json::{Map, Value};

const RULED_OUT: &str = "ruled out by the filter";
const UNDECIDED: &str = "the filter can't decide";
const NOT_CARRIED: &str = "the sample doesn't carry it";
/// Why nobody can say whether an allele matches, when nothing kept it from a lookup.
const MISSING: &str = "a value is missing";
const REFUSED: &str = "refused by the service";
const FAILED: &str = "the service failed";
/// Why an allele wasn't looked up, when nothing is.
pub const LOOKUP_OFF: &str = "lookup is off";

/// What came of looking up one alternate allele.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// The service's answer.
    Ok {
        /// The answer.
        result: Box<AnnotationResult>,
    },
    /// The service refused it, or failed.
    Error {
        /// The allele as it was sent.
        #[serde(skip)]
        input: String,
        /// Why.
        error: Problem,
        /// Fields that this version doesn't know. They stood beside the error, and not beside what the
        /// output says itself.
        #[serde(skip_serializing_if = "Map::is_empty")]
        more: Map<String, Value>,
    },
    /// Nothing was sent.
    NotLookedUp {
        /// Why.
        reason: &'static str,
    },
}

impl Outcome {
    /// The answer, if there is one.
    pub fn reply(&self) -> Option<&AnnotationResult> {
        match self {
            Self::Ok { result } => Some(result),
            Self::Error { .. } | Self::NotLookedUp { .. } => None,
        }
    }

    /// Why there is no answer, if the service refused it or failed.
    pub fn problem(&self) -> Option<&Problem> {
        match self {
            Self::Error { error, .. } => Some(error),
            Self::Ok { .. } | Self::NotLookedUp { .. } => None,
        }
    }

    /// The word for it: `ok`, `error` or `not_looked_up`.
    pub fn status(&self) -> &'static str {
        match self {
            Self::Ok { .. } => "ok",
            Self::Error { .. } => "error",
            Self::NotLookedUp { .. } => "not_looked_up",
        }
    }
}

/// Which rows of a file a person wants.
#[derive(Clone, Debug)]
pub struct Selection {
    /// What they must meet.
    pub filter: RowFilter,
    /// The genes and transcripts that the filter names and that no reply has held yet.
    pub sought: Sought,
    /// Whether a row that the filter can't decide about is kept.
    pub keep_unknown: bool,
    /// What to say when a match could belong to any of several samples.
    pub(super) sample_note: Option<String>,
}

impl Selection {
    /// `samples` holds the places of the samples to read.
    pub fn new(filter: Filter<Column>, samples: Vec<usize>, keep_unknown: bool) -> Self {
        Self {
            sought: Sought::new(&filter),
            filter: RowFilter::new(filter, samples),
            keep_unknown,
            sample_note: None,
        }
    }

    /// Keep instead the passed alleles that this filter leaves out only because nobody counted
    /// their share.
    #[must_use]
    pub fn left_out_by_share(mut self) -> Self {
        self.filter = self.filter.left_out_by_share();
        self.sought = Sought::default();
        self
    }

    /// Nobody named a sample. Say so in the summary if the file has several and the filter looks
    /// something up.
    pub fn note_samples(&mut self, header: &Header) {
        self.sample_note = self
            .filter
            .looks_up()
            .then(|| sample_note(header))
            .flatten();
    }

    /// Whether an allele or a row with this outlook is returned, or may still be. JSON and VCF
    /// output return the other alleles of the row too.
    pub fn lets_through(&self, outlook: Outlook) -> bool {
        outlook.can_be(Answer::Yes) || (self.keep_unknown && outlook.can_be(Answer::Unknown))
    }

    /// A possible partner can affect another result even when unknowns are hidden.
    pub(crate) fn considers(&self, outlook: Outlook) -> bool {
        self.lets_through(outlook)
            || (self.filter.pairs.is_some() && outlook.can_be(Answer::Unknown))
    }

    /// The answer for an allele, once it has its reply if it needed one, and how many of the
    /// filter's [steps](Filter::steps), from the first, hold. `screened` learns what decided.
    pub fn answer<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        screened: &mut Screened,
        reply: Option<&AnnotationResult>,
    ) -> (Answer, usize) {
        let outlook = screened.outlook;
        match outlook.settled() {
            Some(answer) => (answer, screened.steps),
            None if self.considers(outlook) => {
                let (answer, steps, doubts) = self.filter.decide_reply(allele, reply, true);
                screened.doubts = doubts;
                (answer, steps)
            }
            None => (Answer::Unknown, screened.steps),
        }
    }

    /// Why nobody can say whether this allele matches. `outcome` is none if nobody tried to look
    /// it up.
    pub(super) fn why_unknown(
        &self,
        screened: Screened,
        outcome: Option<&Outcome>,
    ) -> &'static str {
        if self.filter.pairs.is_some() {
            return "a second hit in the gene could not be ruled out";
        }
        let outlook = screened.outlook;
        if outlook.settled().is_some() || !self.lets_through(outlook) {
            return MISSING;
        }
        match outcome {
            Some(Outcome::Error { error, .. }) if error.is_row_fault() => FAILED,
            Some(Outcome::Error { .. }) => REFUSED,
            Some(Outcome::NotLookedUp { reason }) => reason,
            Some(Outcome::Ok { .. }) | None => MISSING,
        }
    }

    /// The answer for each allele of a row, once every one that needed a lookup has its reply.
    pub fn answers(
        &self,
        row: &Row<'_>,
        screened: &mut [Screened],
        replies: &[Option<&AnnotationResult>],
    ) -> Vec<Answer> {
        let alleles = row.with_sample(self.filter.sample()).zip(screened);
        alleles
            .zip(replies)
            .map(|((allele, screened), reply)| self.answer(&allele, screened, *reply).0)
            .collect()
    }

    /// The answer for each line that a table has for an allele: one for each transcript in `shown`,
    /// or one if it has none. `answer` is the allele's own, and `read` is the reply that it comes
    /// from. `had_names` says whether that held a transcript before anything was cut from it.
    pub fn line_answers<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        answer: Answer,
        read: &AnnotationResult,
        had_names: bool,
        shown: &AnnotationResult,
    ) -> Vec<Answer> {
        let of_line = |name| match self.filter.decide_line(allele, read, name) {
            // No line says more than the allele's own answer.
            _ if answer == Answer::No => Answer::No,
            Answer::Yes if answer == Answer::Unknown => Answer::Unknown,
            answer => answer,
        };
        let names = shown.names.as_deref().unwrap_or_default();
        if had_names && names.is_empty() {
            // The output hides every transcript, so one line stands without any.
            return vec![of_line(None)];
        }
        names.iter().map(|name| of_line(Some(name))).collect()
    }

    /// A classification that is all that keeps this row out.
    pub fn near_miss<'r>(
        &self,
        row: &Row<'_>,
        replies: &[Option<&'r AnnotationResult>],
    ) -> Option<NearMiss<'r>> {
        let mut alleles = row.with_sample(self.filter.sample()).zip(replies);
        alleles.find_map(|(allele, reply)| self.filter.near_miss_allele(&allele, (*reply)?))
    }

    /// Where ClinVar has an allele of this row that has no record of its own, if that is all that
    /// keeps the row out.
    pub fn other_record(
        &self,
        row: &Row<'_>,
        replies: &[Option<&AnnotationResult>],
    ) -> Option<OtherRecord> {
        let mut alleles = row.with_sample(self.filter.sample()).zip(replies);
        alleles.find_map(|(allele, reply)| self.filter.other_record(&allele, (*reply)?))
    }

    /// Count the alleles of a row that gnomAD can't tell the frequency of.
    pub fn count_unsaid(
        &self,
        row: &Row<'_>,
        answers: &[Answer],
        replies: &[Option<&AnnotationResult>],
        summary: &mut Summary,
    ) {
        let alleles = row.with_sample(self.filter.sample());
        let mut counted = false;
        for ((allele, answer), reply) in alleles.zip(answers).zip(replies) {
            if let Some(reason) = reply.and_then(|reply| self.filter.unsaid(&allele, reply)) {
                summary.unsaid_on(reason, *answer, row.chrom, &mut counted);
            }
        }
    }

    /// Why the filter makes a lookup of this allele pointless, if it does.
    pub fn holds_back(&self, screened: Screened) -> Option<Lookup> {
        let reason = if screened.not_carried {
            NOT_CARRIED
        } else if self.considers(screened.outlook) {
            return None;
        } else if screened.outlook.can_be(Answer::Unknown) {
            UNDECIDED
        } else {
            RULED_OUT
        };
        Some(Lookup::Skip(reason))
    }
}

/// Whether the filter was the reason not to look an allele up.
pub(super) fn is_filtered(reason: &str) -> bool {
    matches!(reason, RULED_OUT | UNDECIDED)
}

pub(super) fn is_not_carried(reason: &str) -> bool {
    reason == NOT_CARRIED
}
