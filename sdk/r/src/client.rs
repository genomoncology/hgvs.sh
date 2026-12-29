//! Client lifecycle, fork-safe connection pools, and interruptible background execution.

use crate::errors::{is_domain_refusal, na_input_problem};
use hgvs_sh::{
    AnnotationResult, BatchItem, CToGResult, Client, ErrorEnvelope, Failure, GToCResult, Gene,
    GeneRequest, GeneVariant, NormalizeResult, ParseResult, Problem, ProteinProjectionResult,
    ResolvedSettings, SearchResult, ServiceInfo, ValidationResult, cells,
};
use std::{
    fmt, process,
    sync::{Arc, Condvar, Mutex, PoisonError, atomic::AtomicBool},
    thread::{self, JoinHandle},
    time::Duration,
};

pub(crate) const INITIAL_WAIT: Duration = Duration::from_millis(50);

/// One resolved row for a vectorized endpoint.
pub(crate) enum RowOutcome<T> {
    Ok(T),
    Refused {
        input: Option<String>,
        error: Problem,
        /// The fields that this version doesn't know, as JSON, or an empty text.
        unknown: String,
    },
}

/// The row of an input that is NA.
fn not_asked<T>() -> RowOutcome<T> {
    RowOutcome::Refused {
        input: None,
        error: na_input_problem(),
        unknown: String::new(),
    }
}

/// Completed or partially failed vector lookup.
pub(crate) enum VectorOutcome<T> {
    Done(Vec<RowOutcome<T>>),
    Failed {
        completed: Option<Vec<RowOutcome<T>>>,
        first_unfinished: Option<usize>,
        failure: Failure,
    },
}

/// Finished pure-Rust outcome for any of the API's operations.
pub(crate) enum CallOutcome {
    Info(Result<ServiceInfo, Failure>),
    Parse(VectorOutcome<ParseResult>),
    Validate(VectorOutcome<ValidationResult>),
    Normalize(VectorOutcome<NormalizeResult>),
    Search(VectorOutcome<SearchResult>),
    Gene(Result<Box<Gene>, Failure>),
    /// The variants that came, and why there are no more, if the list began; or why it didn't.
    GeneVariants(Result<(Vec<GeneVariant>, Option<Failure>), Failure>),
    GToC(VectorOutcome<GToCResult>),
    CToG(VectorOutcome<CToGResult>),
    CToP(VectorOutcome<ProteinProjectionResult>),
    Transcripts(VectorOutcome<AnnotationResult>),
    Annotate {
        fields: Option<Vec<String>>,
        outcome: VectorOutcome<AnnotationResult>,
    },
}

enum HelperState {
    Running,
    Done(Box<CallOutcome>),
    Panicked,
}

type SharedHelperState = Arc<(Mutex<HelperState>, Condvar)>;

struct PanicGuard {
    state: SharedHelperState,
    completed: bool,
}

impl Drop for PanicGuard {
    fn drop(&mut self) {
        if !self.completed {
            let mut slot = self.state.0.lock().unwrap_or_else(PoisonError::into_inner);
            *slot = HelperState::Panicked;
            self.state.1.notify_one();
        }
    }
}

struct PoolState {
    client: Client,
    pid: u32,
    closed: bool,
}

/// Internal client state shared behind an R external pointer.
pub(crate) struct ClientInner {
    settings: ResolvedSettings,
    pool: Mutex<PoolState>,
}

impl fmt::Debug for ClientInner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientInner")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

/// A client whose messages name this package's own functions.
fn connect(settings: &ResolvedSettings) -> Result<Client, Failure> {
    let client = settings.build_client()?;
    Ok(client.with_call_names(
        "hgvs_search",
        "hgvs_annotate",
        "hgvs_c_to_p",
        "hgvs_gene_variants(\"{}\")",
        "batch_size",
    ))
}

impl ClientInner {
    pub(crate) fn new(settings: ResolvedSettings) -> Result<Self, Failure> {
        let client = connect(&settings)?;
        Ok(Self {
            settings,
            pool: Mutex::new(PoolState {
                client,
                pid: process::id(),
                closed: false,
            }),
        })
    }

    pub(crate) fn settings(&self) -> &ResolvedSettings {
        &self.settings
    }

    pub(crate) fn current_client(&self) -> Result<Client, Failure> {
        let mut guard = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.closed {
            return Err(Failure {
                status: None,
                body: Box::new(hgvs_sh::ErrorEnvelope::new(
                    "client_closed",
                    "Client has been closed.",
                )),
            });
        }
        let pid = process::id();
        if guard.pid != pid {
            // Forked child (e.g. parallel::mclapply): replace the inherited pool
            // without shutting down the parent's sockets.
            guard.client = connect(&self.settings)?;
            guard.pid = pid;
        }
        Ok(guard.client.clone())
    }

    pub(crate) fn close(&self) {
        let mut guard = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        if !guard.closed {
            guard.closed = true;
            if guard.pid == process::id() {
                guard.client.close();
            }
        }
    }
}

/// Result of waiting for a background HTTP worker for a bounded slice.
pub(crate) enum PollResult {
    Running,
    Done(Box<CallOutcome>),
    Panicked,
}

/// Background request handle returned to R when a call exceeds the initial wait slice.
pub(crate) struct PendingInner {
    /// None once the call is over. A finished call that R still remembers would keep its
    /// connections from the next one.
    interrupt: Option<Client>,
    state: SharedHelperState,
    handle: Option<JoinHandle<()>>,
    finished: bool,
}

impl fmt::Debug for PendingInner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingInner")
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl PendingInner {
    pub(crate) fn start(
        client: Client,
        work: impl FnOnce(Client) -> CallOutcome + Send + 'static,
    ) -> Result<Self, Failure> {
        let worker_client = client.with_cancel(Arc::new(AtomicBool::new(false)));
        let interrupt = worker_client.clone();
        let state: SharedHelperState = Arc::new((Mutex::new(HelperState::Running), Condvar::new()));
        let worker_state = Arc::clone(&state);
        let spawned = thread::Builder::new()
            .name("hgvs-http".into())
            .spawn(move || {
                let mut guard = PanicGuard {
                    state: Arc::clone(&worker_state),
                    completed: false,
                };
                let value = work(worker_client);
                let mut slot = worker_state
                    .0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                *slot = HelperState::Done(Box::new(value));
                guard.completed = true;
                worker_state.1.notify_one();
            })
            .map_err(|err| Failure {
                status: None,
                body: Box::new(hgvs_sh::ErrorEnvelope::new(
                    "connection_error",
                    &format!("Failed to start request thread: {err}"),
                )),
            })?;
        Ok(Self {
            interrupt: Some(interrupt),
            state,
            handle: Some(spawned),
            finished: false,
        })
    }

    pub(crate) fn poll(&mut self, timeout: Duration) -> PollResult {
        if self.finished {
            return PollResult::Panicked;
        }
        let slot = self.state.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut slot, _) = self
            .state
            .1
            .wait_timeout_while(slot, timeout, |current| {
                matches!(current, HelperState::Running)
            })
            .unwrap_or_else(PoisonError::into_inner);
        match std::mem::replace(&mut *slot, HelperState::Running) {
            HelperState::Running => PollResult::Running,
            HelperState::Done(outcome) => {
                drop(slot);
                self.finished = true;
                self.interrupt = None;
                if let Some(worker) = self.handle.take() {
                    drop(worker.join());
                }
                PollResult::Done(outcome)
            }
            HelperState::Panicked => {
                drop(slot);
                self.finished = true;
                self.interrupt = None;
                if let Some(worker) = self.handle.take() {
                    drop(worker.join());
                }
                PollResult::Panicked
            }
        }
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(interrupt) = self.interrupt.take() {
            interrupt.cancel();
        }
        self.finished = true;
        drop(self.handle.take());
    }
}

impl Drop for PendingInner {
    fn drop(&mut self) {
        if !self.finished {
            self.cancel();
        }
    }
}

/// Build a completed vector outcome when every input is absent (`character(0)` or all `NA`).
pub(crate) fn empty_or_na_outcome<T>(len: usize) -> VectorOutcome<T> {
    let rows = (0..len).map(|_| not_asked()).collect();
    VectorOutcome::Done(rows)
}

/// Completed items or partial items plus the failing chunk error.
pub(crate) type BatchCollectResult<T> = Result<Vec<BatchItem<T>>, (Vec<BatchItem<T>>, Failure)>;

/// Drain a batch iterator until completion or the first chunk failure.
pub(crate) fn collect_batch<T>(
    outcomes: impl Iterator<Item = Result<BatchItem<T>, Failure>>,
) -> BatchCollectResult<T> {
    let mut completed = Vec::new();
    for outcome in outcomes {
        match outcome {
            Ok(item) => completed.push(item),
            Err(failure) => return Err((completed, failure)),
        }
    }
    Ok(completed)
}

/// Go through a gene's variants until the last one or a failure.
pub(crate) fn collect_gene(client: &Client, request: GeneRequest) -> CallOutcome {
    let mut variants = match client.gene_variants(request) {
        Ok(variants) => variants,
        Err(failure) => return CallOutcome::GeneVariants(Err(failure)),
    };
    let mut rows = Vec::new();
    let failure = loop {
        match variants.next_page() {
            Some(Ok(page)) => rows.extend(page),
            Some(Err(failure)) => break Some(failure),
            None => break None,
        }
    };
    CallOutcome::GeneVariants(Ok((rows, failure)))
}

fn execute_single_vector<T>(
    inputs: Vec<Option<String>>,
    target_idx: usize,
    single_val: String,
    single: impl FnOnce(String) -> Result<T, Failure>,
) -> VectorOutcome<T> {
    match single(single_val) {
        Ok(result) => {
            let mut rows = Vec::with_capacity(inputs.len());
            for idx in 0..inputs.len() {
                if idx == target_idx {
                    break;
                }
                rows.push(not_asked());
            }
            rows.push(RowOutcome::Ok(result));
            while rows.len() < inputs.len() {
                rows.push(not_asked());
            }
            VectorOutcome::Done(rows)
        }
        Err(failure) if is_domain_refusal(&failure) => {
            let rows = inputs
                .into_iter()
                .enumerate()
                .map(|(idx, original)| {
                    if idx == target_idx {
                        RowOutcome::Refused {
                            input: original,
                            error: failure.body.error.clone(),
                            unknown: cells::unknown_text(failure.body.unknown()),
                        }
                    } else {
                        not_asked()
                    }
                })
                .collect();
            VectorOutcome::Done(rows)
        }
        Err(failure) => VectorOutcome::Failed {
            completed: None,
            first_unfinished: None,
            failure,
        },
    }
}

/// Execute a vectorized call: skip NAs, use one POST for a single input, or chunk batches.
pub(crate) fn execute_vector<T>(
    inputs: Vec<Option<String>>,
    single: impl FnOnce(String) -> Result<T, Failure>,
    batch: impl FnOnce(&[String]) -> BatchCollectResult<T>,
) -> VectorOutcome<T> {
    if inputs.is_empty() {
        return VectorOutcome::Done(Vec::new());
    }

    let mut non_na_indices = Vec::new();
    let mut non_na_values = Vec::new();
    for (idx, item) in inputs.iter().enumerate() {
        if let Some(text) = item {
            non_na_indices.push(idx);
            non_na_values.push(text.clone());
        }
    }

    if non_na_values.is_empty() {
        return empty_or_na_outcome(inputs.len());
    }

    if non_na_values.len() == 1 {
        let Some(single_val) = non_na_values.into_iter().next() else {
            return VectorOutcome::Done(Vec::new());
        };
        let Some(&target_idx) = non_na_indices.first() else {
            return VectorOutcome::Done(Vec::new());
        };
        return execute_single_vector(inputs, target_idx, single_val, single);
    }

    let (items, maybe_failure) = match batch(&non_na_values) {
        Ok(all) => (all, None),
        Err((done, failure)) => (done, Some(failure)),
    };

    let mut completed: Vec<RowOutcome<T>> = Vec::with_capacity(inputs.len());
    let mut cursor: usize = 0;

    for (pos, item) in items.into_iter().enumerate() {
        let Some(&orig_idx) = non_na_indices.get(pos) else {
            break;
        };
        while cursor < orig_idx {
            completed.push(not_asked());
            cursor = cursor.saturating_add(1);
        }
        completed.push(match item {
            BatchItem::Ok { result } => RowOutcome::Ok(result),
            BatchItem::Error { input, error, more } => {
                let body = ErrorEnvelope {
                    status: None,
                    error,
                    more,
                };
                RowOutcome::Refused {
                    input: Some(input),
                    unknown: cells::unknown_text(body.unknown()),
                    error: body.error,
                }
            }
        });
        cursor = cursor.saturating_add(1);
    }

    if let Some(failure) = maybe_failure {
        let next_non_na_pos = non_na_indices
            .iter()
            .copied()
            .find(|&idx| idx >= cursor)
            .unwrap_or(cursor);
        while cursor < next_non_na_pos {
            completed.push(not_asked());
            cursor = cursor.saturating_add(1);
        }
        return VectorOutcome::Failed {
            completed: Some(completed),
            first_unfinished: Some(next_non_na_pos.saturating_add(1)),
            failure,
        };
    }

    while cursor < inputs.len() {
        completed.push(not_asked());
        cursor = cursor.saturating_add(1);
    }

    VectorOutcome::Done(completed)
}
