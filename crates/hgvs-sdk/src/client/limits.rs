//! How many variants one request carries, and how many requests are open at once.
//! The rules are in docs/decisions/how-does-a-batch-keep-several-requests-going.md.
use super::{Client, Failure, INFO_RESPONSE_LIMIT, selection};
use crate::limits;
pub(super) use crate::limits::{FIRST_BATCH, after_refusals, had_no_room};
use serde::Deserialize;
use std::{sync::PoisonError, time::Duration};

/// The most in one request, however many the service takes. Decoded replies wait in memory
/// for their turn. At 10,000 a job used about 70 MiB instead of 10, and was no faster.
pub(super) const LARGEST_BATCH: u64 = 1_000;

/// A service that doesn't say its limit in this time costs a job no more than this.
const LONGEST_QUESTION: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    batch: usize,
    body: Option<usize>,
}

// Only what sizes a request. Any reply without it, from any service, means "not reported".
#[derive(Deserialize)]
struct Reported {
    limits: Option<ReportedLimits>,
}
#[derive(Deserialize)]
struct ReportedLimits {
    max_batch_size: Option<u64>,
    max_body_bytes: Option<u64>,
}

impl Client {
    pub(super) fn limits(&self) -> Option<Limits> {
        *self.limits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep the smallest batch size heard so far, from the service or from a request that was too large.
    pub(super) fn note_limits(&self, batch: usize, body: Option<usize>) {
        let mut known = self.limits.lock().unwrap_or_else(PoisonError::into_inner);
        *known = Some(Limits {
            batch: known.map_or(batch, |old| old.batch.min(batch)),
            body: body.or(known.and_then(|old| old.body)),
        });
    }

    /// Ask the service once. Without an answer, batches stay at the first size.
    pub(super) fn learn_limits(mut self) {
        self.retry.max_retries = 0;
        self.retry.timeout = self.retry.timeout.min(LONGEST_QUESTION);
        let reply = self.exchange(
            &self.info_endpoint,
            None,
            INFO_RESPONSE_LIMIT,
            |_: &Reported| true,
        );
        if self.is_cancelled() {
            return;
        }
        let limits = reply.ok().and_then(|reply| reply.limits);
        let batch = limits.as_ref().and_then(|limits| limits.max_batch_size);
        let batch = batch.map(|most| most.clamp(1, LARGEST_BATCH));
        let body = limits.and_then(|limits| limits.max_body_bytes);
        self.note_limits(
            batch
                .and_then(|most| most.try_into().ok())
                .unwrap_or(FIRST_BATCH),
            body.and_then(|most| most.try_into().ok()),
        );
    }

    /// Inputs in one full request: the caller's own setting, or what the service takes.
    pub(super) fn request_size(&self) -> usize {
        self.batch_size
            .or_else(|| self.limits().map(|known| known.batch))
            .unwrap_or(FIRST_BATCH)
    }

    /// Requests one batch call may have open. Fuller requests need fewer at once,
    /// and more would crowd out the service's other callers.
    pub(super) fn open_requests(&self) -> usize {
        self.parallel
            .unwrap_or_else(|| match (self.batch_size, self.request_size()) {
                (Some(_), _) | (None, ..=100) => selection::DEFAULT_PARALLEL,
                (None, ..500) => 3,
                (None, _) => 2,
            })
    }

    /// A client that sends `count` variants as one request.
    pub(super) fn for_one_request(&self, count: usize) -> Self {
        let mut client = self.clone();
        client.batch_size = Some(count);
        // One variant can't be split, so the service judges it.
        client.max_body = self
            .limits()
            .and_then(|known| known.body)
            .filter(|_| count > 1);
        client
    }
}

/// The size to try next, when a request failed because it held too much.
pub(super) fn smaller(failure: &Failure, sent: usize) -> Option<usize> {
    limits::smaller(failure.status(), &failure.body.error, sent)
}

#[cfg(test)]
#[test]
fn a_slow_request_steps_down_to_the_first_size_and_no_further() {
    let slow = Failure::local("timeout", "Too slow");
    assert_eq!(smaller(&slow, 500), Some(FIRST_BATCH));
    assert_eq!(smaller(&slow, FIRST_BATCH), None);
}
