//! How many variants one request carries, and how many requests are open at once.
//! The rules are in docs/decisions/how-does-a-batch-keep-several-requests-going.md.
use super::{Client, Failure, INFO_RESPONSE_LIMIT, selection};
use crate::limits;
pub(super) use crate::limits::{FIRST_BATCH, after_refusals, had_no_room};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, PoisonError},
    time::Duration,
};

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

// A service can advertise fields and sizes independently.
#[derive(Deserialize)]
struct Reported {
    limits: Option<serde_json::Value>,
    fields: Option<serde_json::Value>,
}
#[derive(Deserialize)]
struct ReportedLimits {
    max_batch_size: Option<u64>,
    max_body_bytes: Option<u64>,
}

fn paths(fields: Option<&BTreeMap<String, String>>) -> Vec<String> {
    fields
        .into_iter()
        .flat_map(|map| map.keys())
        .filter(|path| crate::core::annotate::field_path(path))
        .cloned()
        .collect()
}

/// Keep the two parts together. An explicit info call doesn't change request sizes
/// until a call needs discovery.
#[derive(Default)]
pub(super) struct Discovery {
    pub(super) fields: Vec<String>,
    limits: Option<ReportedLimits>,
}

impl Discovery {
    pub(super) fn from_info(info: &crate::ServiceInfo) -> Self {
        Self {
            fields: paths(info.fields.as_ref()),
            limits: Some(ReportedLimits {
                max_batch_size: Some(info.limits.max_batch_size.get()),
                max_body_bytes: Some(info.limits.max_body_bytes.get()),
            }),
        }
    }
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

    /// Sizing is optional. A failed question can't rule out a field on a later call.
    pub(super) fn learn_limits(self) {
        if self.discovery(&[]).is_err() && !self.is_cancelled() {
            self.note_limits(FIRST_BATCH, None);
        }
    }

    pub(super) fn remember_info(&self, info: &crate::ServiceInfo) {
        let mut known = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        *known = Some(Arc::new(Discovery::from_info(info)));
    }

    /// Refresh once for the whole selection if any requested path is absent.
    pub(super) fn discovery(&self, wanted: &[&str]) -> Result<Arc<Discovery>, Failure> {
        let mut known = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        let reply = match &*known {
            Some(reply)
                if wanted
                    .iter()
                    .all(|path| reply.fields.iter().any(|field| field == path)) =>
            {
                Arc::clone(reply)
            }
            _ => {
                let reply = Arc::new(self.clone().discover()?);
                *known = Some(Arc::clone(&reply));
                reply
            }
        };
        drop(known);
        if self.limits().is_none() && !self.is_cancelled() {
            let batch = reply
                .limits
                .as_ref()
                .and_then(|limits| limits.max_batch_size);
            let body = reply
                .limits
                .as_ref()
                .and_then(|limits| limits.max_body_bytes);
            self.note_limits(
                batch
                    .and_then(|most| most.clamp(1, LARGEST_BATCH).try_into().ok())
                    .unwrap_or(FIRST_BATCH),
                body.and_then(|most| most.try_into().ok()),
            );
        }
        Ok(reply)
    }

    fn discover(mut self) -> Result<Discovery, Failure> {
        self.retry.max_retries = 0;
        self.retry.timeout = self.retry.timeout.min(LONGEST_QUESTION);
        let reply = self.exchange(
            &self.info_endpoint,
            None,
            INFO_RESPONSE_LIMIT,
            |_: &mut Reported| true,
        )?;
        let fields = reply.fields.and_then(|v| serde_json::from_value(v).ok());
        Ok(Discovery {
            fields: paths(fields.as_ref()),
            limits: reply.limits.and_then(|v| serde_json::from_value(v).ok()),
        })
    }

    /// Inputs in one full request: the caller's own setting, or what the service takes.
    pub(super) fn request_size(&self) -> usize {
        self.batch_size
            .or_else(|| self.limits().map(|known| known.batch))
            .unwrap_or(FIRST_BATCH)
    }

    /// Requests one batch call may have open.
    pub(super) fn open_requests(&self) -> usize {
        self.parallel.unwrap_or_else(|| match self.batch_size {
            Some(_) => selection::DEFAULT_PARALLEL,
            None => limits::open_requests(self.request_size()),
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
