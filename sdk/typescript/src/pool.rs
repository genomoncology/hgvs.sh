//! Small bounded worker thread pool independent of Node's shared libuv pool.

use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

const MAX_POOL_THREADS: usize = 8;

pub(crate) struct QueuedJob {
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) run: Box<dyn FnOnce(bool) + Send + 'static>,
}

struct PoolState {
    queue: VecDeque<QueuedJob>,
    workers: usize,
    idle: usize,
    starting: usize,
}

struct WorkPool {
    inner: Arc<(Mutex<PoolState>, Condvar)>,
}

static POOL: OnceLock<WorkPool> = OnceLock::new();

impl WorkPool {
    fn new() -> Self {
        Self {
            inner: Arc::new((
                Mutex::new(PoolState {
                    queue: VecDeque::new(),
                    workers: 0,
                    idle: 0,
                    starting: 0,
                }),
                Condvar::new(),
            )),
        }
    }

    fn spawn_worker(inner: Arc<(Mutex<PoolState>, Condvar)>, index: usize) -> Result<(), String> {
        thread::Builder::new()
            .name(format!("hgvs-node-{index}"))
            .spawn(move || worker_loop(&inner))
            .map(|_| ())
            .map_err(|err| format!("Failed to start request worker thread: {err}"))
    }

    fn submit(&self, job: QueuedJob) -> Result<(), String> {
        let mut state = self.inner.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.queue.push_back(job);
        let available = state.idle.saturating_add(state.starting);
        if state.queue.len() > available && state.workers < MAX_POOL_THREADS {
            let worker_index = state.workers;
            state.workers = state.workers.saturating_add(1);
            state.starting = state.starting.saturating_add(1);
            let inner = Arc::clone(&self.inner);
            drop(state);
            if let Err(err) = Self::spawn_worker(inner, worker_index) {
                let mut state = self.inner.0.lock().unwrap_or_else(PoisonError::into_inner);
                state.workers = state.workers.saturating_sub(1);
                state.starting = state.starting.saturating_sub(1);
                if state.workers == 0 {
                    drop(state.queue.pop_back());
                    return Err(err);
                }
            }
            self.inner.1.notify_one();
            return Ok(());
        }
        drop(state);
        self.inner.1.notify_one();
        Ok(())
    }
}

fn worker_loop(inner: &(Mutex<PoolState>, Condvar)) {
    let mut just_started = true;
    loop {
        let job = {
            let mut state = inner.0.lock().unwrap_or_else(PoisonError::into_inner);
            if just_started {
                state.starting = state.starting.saturating_sub(1);
                just_started = false;
            }
            while state.queue.is_empty() {
                state.idle = state.idle.saturating_add(1);
                state = inner.1.wait(state).unwrap_or_else(PoisonError::into_inner);
                state.idle = state.idle.saturating_sub(1);
            }
            state.queue.pop_front()
        };
        let Some(job) = job else {
            continue;
        };
        let cancelled = job.cancel.load(Ordering::Acquire);
        drop(catch_unwind(AssertUnwindSafe(move || (job.run)(cancelled))));
    }
}

pub(crate) fn submit(job: QueuedJob) -> Result<(), String> {
    POOL.get_or_init(WorkPool::new).submit(job)
}
