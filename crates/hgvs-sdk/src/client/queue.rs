//! Each slot has one worker. Finished replies occupy their slots until consumed.
//! The rules are in docs/decisions/how-does-a-batch-keep-several-requests-going.md.
use super::{Client, Failure, chunk::Chunk, limits};
use crate::BatchItem;
use std::{
    collections::VecDeque,
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const TICK: Duration = Duration::from_millis(50);
/// Longest that an input's first row waits for others to share its request. People notice a longer
/// pause. At one row every 10 ms it is also as long as the first 25 rows take to arrive.
const LONGEST_WAIT: Duration = Duration::from_millis(250);

/// The time that rows wait by. A test can set its own.
#[derive(Clone, Default)]
pub(super) struct Clock(Option<Arc<dyn Fn() -> Instant + Send + Sync>>);

impl Clock {
    pub(super) fn set(now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(now)))
    }

    fn now(&self) -> Instant {
        self.0.as_ref().map_or_else(Instant::now, |now| now())
    }
}

pub(super) struct Call {
    pub(super) cancelled: AtomicBool,
    pub(super) failed_at: AtomicUsize,
    pub(super) resume: Mutex<Option<Instant>>,
}
pub(super) type Answer<T> = Result<Vec<BatchItem<T>>, Failure>;
pub(super) type Fetch<T> = dyn Fn(&Client, &[String]) -> Answer<T> + Send + Sync;
struct Worker<T> {
    input: SyncSender<(usize, Vec<String>)>,
    /// Each answer, and whether it is the last for its chunk.
    output: Receiver<(Answer<T>, bool)>,
}

/// The question about the service's limit, asked in place of a lookup.
enum Ask {
    /// On the caller's thread, when it next wants a row.
    Here,
    /// On a thread that says when it is done.
    There(Receiver<()>),
}

/// Ordered batch requests for callers retaining per-input metadata.
///
/// Add inputs one at a time while [`has_capacity`](Self::has_capacity) says so. A request goes out
/// when it is full, when its first input has waited a quarter of a second, or at the end.
pub struct BatchQueue<T> {
    client: Client,
    call: Arc<Call>,
    next: usize,
    fetch: Arc<Fetch<T>>,
    busy: VecDeque<Worker<T>>,
    idle: Vec<Worker<T>>,
    /// The chunk being fetched on the caller's thread.
    here: Option<Chunk<T>>,
    /// The next answer, when it came before the caller asked for it.
    early: Option<(Answer<T>, bool)>,
    /// Inputs waiting to share a request, and since when.
    held: Vec<String>,
    held_since: Option<Instant>,
    /// Send what is held as soon as there is room, full or not.
    hurry: bool,
    /// The caller has no more inputs.
    ended: bool,
    /// Inputs arrive more slowly than requests fill.
    slow: bool,
    ask: Option<Ask>,
    /// Fetch on the caller's thread, as a Rust caller with one request at a time expects.
    pub(super) inline: bool,
    failure: Option<Failure>,
    /// A failure was the last answer.
    stopped: bool,
    /// Inputs taken and outcomes given back. A batch may only end when they agree.
    taken: usize,
    given: usize,
}
impl<T> fmt::Debug for BatchQueue<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BatchQueue")
            .field("limit", &self.client.open_requests())
            .finish_non_exhaustive()
    }
}

impl Client {
    /// Schedule pre-grouped inputs. The callback receives a serial client.
    pub fn batch_queue<T: Send + 'static>(
        &self,
        fetch: impl Fn(&Client, &[String]) -> Answer<T> + Send + Sync + 'static,
    ) -> BatchQueue<T> {
        let call = Arc::new(Call {
            cancelled: AtomicBool::new(false),
            failed_at: AtomicUsize::new(usize::MAX),
            resume: Mutex::new(None),
        });
        BatchQueue {
            client: self.clone(),
            call,
            next: 0,
            fetch: Arc::new(fetch),
            busy: VecDeque::new(),
            idle: Vec::new(),
            here: None,
            early: None,
            held: Vec::new(),
            held_since: None,
            hurry: false,
            ended: false,
            slow: false,
            ask: None,
            inline: false,
            failure: None,
            stopped: false,
            taken: 0,
            given: 0,
        }
    }
}

impl<T> BatchQueue<T> {
    // Leave room for scheduling and shutdown inside the 50 ms cancellation budget.
    fn tick(&self) -> Duration {
        if self.client.cancel.is_some() {
            Duration::from_millis(10)
        } else {
            TICK
        }
    }

    fn waits_for_limit(&self) -> bool {
        self.ask.is_some() && self.client.limits().is_none()
    }
}

impl<T: Send + 'static> BatchQueue<T> {
    fn has_free_request(&self) -> bool {
        // The question takes the place of a lookup.
        let open = self.busy.len() + usize::from(self.waits_for_limit());
        self.failure.is_none()
            && self.here.is_none()
            && open < self.client.open_requests()
            && self.call.failed_at.load(Ordering::Acquire) == usize::MAX
            && !self.client.is_cancelled()
    }

    /// Whether the caller may read more inputs. They are never dropped, even when it says no.
    pub fn has_capacity(&self) -> bool {
        self.has_free_request() && self.held.len() < self.client.request_size()
    }

    /// Add one input. It shares a request with those that follow.
    pub fn add(&mut self, input: String) {
        self.held.push(input);
        self.taken += 1;
        self.dispatch(false);
        if self.held_since.is_none() && !self.held.is_empty() {
            self.held_since = Some(self.client.clock.now());
        }
    }

    /// The caller has no more inputs, so what is held needn't wait.
    pub fn finish(&mut self) {
        self.ended = true;
        self.hurry = true;
        self.dispatch(false);
    }

    /// The input went wrong, so send nothing more. Answers under way still come.
    /// Returns how many inputs, the last ones added, get no answer.
    pub fn abandon(&mut self) -> usize {
        self.ended = true;
        let unsent = std::mem::take(&mut self.held).len();
        self.taken -= unsent;
        unsent
    }

    /// Send the inputs that have waited long enough. Call this before a read that may have to wait.
    /// When it returns true, the next answer is here, and shouldn't wait for a slow input.
    pub fn check_time(&mut self) -> bool {
        self.dispatch(true);
        self.slow && self.has_early_answer()
    }

    /// As `check_time`, when the input has nothing to give right now.
    pub fn pause(&mut self) -> bool {
        self.slow = true;
        self.check_time()
    }

    fn has_early_answer(&mut self) -> bool {
        if self.early.is_none()
            && let Some(worker) = self.busy.front()
        {
            self.early = match worker.output.try_recv() {
                Ok(answer) => Some(answer),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some((Err(worker_error()), true)),
            };
        }
        self.early.is_some()
    }

    /// Send every request that is ready to go, and say whether any went.
    fn dispatch(&mut self, by_time: bool) -> bool {
        let mut sent = false;
        while !self.held.is_empty() && self.has_free_request() {
            if self.should_ask() {
                self.start_asking();
                continue;
            }
            // While the limit is on its way, a full request may still grow.
            let full = !self.waits_for_limit() && self.held.len() >= self.client.request_size();
            let waited = by_time
                && self.held_since.is_some_and(|since| {
                    self.client.clock.now().saturating_duration_since(since) >= LONGEST_WAIT
                });
            if !(full || waited || self.hurry) {
                break;
            }
            self.slow = waited && !full;
            self.send_held();
            sent = true;
        }
        if self.held.is_empty() {
            self.held_since = None;
            self.hurry = self.ended;
        }
        sent
    }

    /// Whether to send an input again when a request had no room for it.
    fn resends(&self) -> bool {
        // A client with a call belongs to a callback of another queue.
        self.client.retry.max_retries > 0 && self.client.call.is_none()
    }

    fn spawn(&mut self) -> std::io::Result<Worker<T>> {
        // Give the workers their own sockets, including the serial CLI helper.
        // Inline SDK iteration keeps the caller's pool.
        if self.next == 0 {
            self.client.isolate();
        }
        let (input, jobs) = mpsc::sync_channel::<(usize, Vec<String>)>(1);
        let (answers, output) = mpsc::sync_channel(1);
        let mut client = self.client.clone();
        client.parallel = Some(1);
        let fetch = self.fetch.clone();
        let call = self.call.clone();
        let resends = self.resends();
        thread::Builder::new()
            .name("hgvs-batch".into())
            .spawn(move || {
                for (index, inputs) in jobs {
                    client.call = Some((call.clone(), index));
                    let mut chunk = Chunk::new(inputs, resends);
                    while let Some(answer) = chunk.fetch_next(&client, &*fetch) {
                        if answer.is_err() {
                            call.failed_at.fetch_min(index, Ordering::AcqRel);
                        }
                        if answers.send((answer, chunk.is_empty())).is_err() {
                            return;
                        }
                    }
                }
            })?;
        Ok(Worker { input, output })
    }

    /// A job this long is worth the question: its first requests are out, and the
    /// last of them would be full too. The question goes in that one's place.
    fn should_ask(&self) -> bool {
        self.ask.is_none()
            && !self.hurry
            && self.client.batch_size.is_none()
            && self.client.limits().is_none()
            && self.next + 1 >= self.client.open_requests().max(2)
            && self.held.len() >= limits::FIRST_BATCH
    }

    fn start_asking(&mut self) {
        if self.inline {
            self.ask = Some(Ask::Here);
            return;
        }
        let (done, answered) = mpsc::sync_channel(1);
        let mut client = self.client.clone();
        client.call = Some((self.call.clone(), self.next));
        self.ask = Some(Ask::There(answered));
        let started = thread::Builder::new()
            .name("hgvs-limits".into())
            .spawn(move || {
                client.learn_limits();
                let _ = done.send(());
            });
        if started.is_err() {
            self.client.note_limits(limits::FIRST_BATCH, None);
        }
    }

    /// Wait a moment for the service's limit.
    fn await_limit(&mut self) {
        match &self.ask {
            Some(Ask::Here) => self.client.clone().learn_limits(),
            Some(Ask::There(answered))
                if answered.recv_timeout(self.tick()) == Err(RecvTimeoutError::Timeout) =>
            {
                return;
            }
            Some(Ask::There(_)) | None => {}
        }
        if self.client.limits().is_none() && !self.client.is_cancelled() {
            self.client.note_limits(limits::FIRST_BATCH, None);
        }
    }

    fn send_held(&mut self) {
        let size = self.client.request_size().min(self.held.len());
        let chunk = self.held.drain(..size).collect();
        if self.inline {
            self.here = Some(Chunk::new(chunk, self.resends()));
            self.next += 1;
            return;
        }
        match self.idle.pop().map_or_else(|| self.spawn(), Ok) {
            Ok(worker) => {
                // A worker that is gone shows as a failure when its answer is due.
                let _ = worker.input.send((self.next, chunk));
                self.next += 1;
                self.busy.push_back(worker);
            }
            Err(_) => self.failure = Some(worker_error()),
        }
    }

    /// Wait for the next answer in order, periodically giving the caller a progress tick.
    /// One request's answer may arrive in several parts, when it had to be sent again in smaller ones.
    /// An empty answer means that there is room for more inputs.
    /// After a failure, or once every input has its outcome, there is nothing more.
    pub fn pop(&mut self, mut tick: impl FnMut()) -> Option<Answer<T>> {
        loop {
            if self.stopped {
                return None;
            }
            if self.client.is_cancelled() {
                return Some(Err(cancelled()));
            }
            // Waiting here with room to spare would leave requests unused for a whole round trip.
            if self.dispatch(true) && !self.ended && self.has_capacity() {
                return Some(Ok(Vec::new()));
            }
            if let Some(chunk) = &mut self.here {
                let answer = chunk.fetch_next(&self.client, &*self.fetch);
                if chunk.is_empty() {
                    self.here = None;
                }
                // A chunk always holds a row until it is taken away above.
                return Some(self.settle(answer.unwrap_or_else(|| Err(worker_error()))));
            }
            if let Some(worker) = self.busy.front() {
                let answer = match self.early.take() {
                    Some(answer) => Ok(answer),
                    None => worker.output.recv_timeout(self.tick()),
                };
                let (answer, last) = match answer {
                    Ok(answer) => answer,
                    Err(RecvTimeoutError::Disconnected) => (Err(worker_error()), true),
                    Err(RecvTimeoutError::Timeout) => {
                        tick();
                        // The limit came, so there may be room now.
                        if !self.ended && self.has_capacity() {
                            return Some(Ok(Vec::new()));
                        }
                        continue;
                    }
                };
                if last {
                    self.idle.extend(self.busy.pop_front());
                }
                return Some(self.settle(answer));
            }
            if self.held.is_empty() || self.failure.is_some() {
                return self.end();
            }
            if self.waits_for_limit() {
                self.await_limit();
                tick();
                if !self.ended && !self.waits_for_limit() && self.has_capacity() {
                    return Some(Ok(Vec::new()));
                }
                continue;
            }
            // Nothing else is under way, and a caller with more to add would have done so.
            self.hurry = true;
        }
    }

    fn settle(&mut self, answer: Answer<T>) -> Answer<T> {
        match &answer {
            Ok(items) => self.given += items.len(),
            Err(_) => self.stopped = true,
        }
        answer
    }

    fn end(&mut self) -> Option<Answer<T>> {
        let short = (self.given != self.taken).then(|| {
            Failure::local(
                "invalid_response",
                &format!(
                    "The batch ended with {} outcomes for {} inputs.",
                    self.given, self.taken
                ),
            )
        });
        let failure = self.failure.take().or(short)?;
        self.stopped = true;
        Some(Err(failure))
    }
}

fn cancelled() -> Failure {
    Failure::local("cancelled", "Request cancelled")
}
fn worker_error() -> Failure {
    Failure::local("connection_error", "Batch worker failed")
}

impl<T> Drop for BatchQueue<T> {
    fn drop(&mut self) {
        if !self.busy.is_empty() || self.waits_for_limit() {
            self.call.cancelled.store(true, Ordering::Release);
            self.client.shutdown_pool();
        }
        // Dropping the channels releases idle workers. DNS and connect can
        // outlive us, but shutdown rejects late sockets before the first write.
    }
}
