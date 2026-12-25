//! One monotonic budget for a single replayable request or batch chunk.

use super::{Client, Failure};
use std::{
    hash::{BuildHasher, RandomState},
    io,
    sync::{Condvar, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};
use ureq::{Body, http::Response};

const CANCEL_POLL_SLICE: Duration = Duration::from_millis(50);

/// Limits shared by every attempt of a safe request.
#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
    /// Additional attempts after the first request. Zero disables retries.
    pub max_retries: u32,
    /// Total time for a lookup or one batch chunk, including waits.
    pub timeout: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 2,
            timeout: Duration::from_secs(30),
        }
    }
}

pub(super) fn retry_after(reply: &Response<Body>) -> Option<Duration> {
    let value = reply.headers().get("Retry-After")?.to_str().ok()?.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return Some(Duration::from_secs(value.parse().unwrap_or(u64::MAX)));
    }
    let target = httpdate::parse_http_date(value).ok()?;
    Some(target.duration_since(SystemTime::now()).unwrap_or_default())
}

fn connection_dropped(err: &io::Error) -> bool {
    match err.kind() {
        io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::BrokenPipe => true,
        // macOS refuses a new timeout on a connection that was just reset, as EINVAL.
        io::ErrorKind::InvalidInput => cfg!(target_vendor = "apple"),
        _ => false,
    }
}

fn backoff(retry: u32) -> Duration {
    // Equal jitter keeps clients apart and bounds each wait to two seconds.
    let lower = (50_u64 << retry.min(5)).min(1000);
    Duration::from_millis(lower + RandomState::new().hash_one(retry) % lower)
}

fn wait(delay: Duration, client: &Client) -> bool {
    let is_cancelled = || client.is_cancelled();
    if delay.is_zero() {
        return is_cancelled();
    }
    let started = Instant::now();
    // An isolated timed wait cannot consume the calling thread's unpark token.
    let lock = Mutex::new(());
    let cvar = Condvar::new();
    loop {
        if is_cancelled() {
            return true;
        }
        let remaining = delay.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return false;
        }
        let step = remaining.min(CANCEL_POLL_SLICE);
        let guard = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(cvar.wait_timeout_while(guard, step, |_| true));
    }
}

impl Client {
    /// Set the total deadline and number of retries for subsequent lookups.
    pub fn with_retry_policy(mut self, policy: RetryPolicy) -> Self {
        self.retry = policy;
        self
    }

    pub(super) fn send(
        &self,
        endpoint: &ureq::http::Uri,
        payload: Option<&[u8]>,
        deadline: Instant,
    ) -> Result<Response<Body>, Failure> {
        let mut retry = 0;
        loop {
            if self.is_cancelled() {
                return Err(Failure::local("cancelled", "Request cancelled"));
            }
            if let Some((call, _)) = &self.call {
                let resume = *call.resume.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(until) = resume
                    && until > Instant::now()
                {
                    if until >= deadline {
                        return Err(Failure::timeout(endpoint));
                    }
                    wait(until.saturating_duration_since(Instant::now()), self);
                    continue;
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Failure::timeout(endpoint));
            }
            let attempt = match payload {
                None => self
                    .agent
                    .get(endpoint.clone())
                    .header("Accept", "application/json")
                    .header("Accept-Encoding", "gzip")
                    .config()
                    .timeout_global(Some(remaining))
                    .build()
                    .call(),
                Some(payload) => self
                    .agent
                    .post(endpoint.clone())
                    .header("Content-Type", "application/json")
                    .header("Accept", "application/json")
                    .header("Accept-Encoding", "gzip")
                    .config()
                    .timeout_global(Some(remaining))
                    .build()
                    .send(payload),
            };
            if self.is_cancelled() {
                return Err(Failure::local("cancelled", "Request cancelled"));
            }
            // Once a success response arrives its body belongs to the decoder.
            // No parse failure, short body or accepted chunk can re-enter here.
            let delay = match &attempt {
                Ok(reply) if matches!(reply.status().as_u16(), 429 | 502 | 503 | 504) => {
                    let delay = retry_after(reply);
                    if matches!(reply.status().as_u16(), 429 | 503)
                        && let Some((call, _)) = &self.call
                        && let Some(delay) = delay
                    {
                        let until = Instant::now().checked_add(delay).unwrap_or(deadline);
                        let mut resume = call.resume.lock().unwrap_or_else(PoisonError::into_inner);
                        *resume = (*resume).max(Some(until));
                    }
                    delay
                }
                Err(ureq::Error::Io(err)) if connection_dropped(err) => None,
                _ => return attempt.map_err(|err| Failure::transport(endpoint, err)),
            };
            let delay = delay.unwrap_or_else(|| backoff(retry));
            if retry == self.retry.max_retries
                || delay >= deadline.saturating_duration_since(Instant::now())
            {
                return attempt.map_err(|err| Failure::transport(endpoint, err));
            }
            if wait(delay, self) {
                return Err(Failure::local("cancelled", "Request cancelled"));
            }
            if Instant::now() >= deadline {
                return attempt.map_err(|err| Failure::transport(endpoint, err));
            }
            retry += 1;
        }
    }
}

#[cfg(all(test, target_vendor = "apple"))]
#[test]
fn a_timeout_refused_by_a_dropped_connection_is_retried() {
    let (near, far) = std::os::unix::net::UnixStream::pair().unwrap();
    drop(far);
    let err = near
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap_err();
    assert!(connection_dropped(&err), "{err:?}");
}
