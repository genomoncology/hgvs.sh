//! Cooperative Ctrl-C handling and interruptible execution of blocking HTTP and stdin work.

use hgvs_sh::Client;
use std::{
    io::{self, Read},
    sync::{
        Mutex, Once, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const TICK_INTERVAL: Duration = Duration::from_millis(50);
const STDIN_POLL_INTERVAL: Duration = Duration::from_millis(25);
const STDIN_CHUNK_BYTES: usize = 64 * 1024;
const STDIN_CHANNEL_CAP: usize = 4;
const STDIN_THREAD_STACK_BYTES: usize = 256 * 1024;

static INSTALL_ONCE: Once = Once::new();
static SHELL_MODE: AtomicBool = AtomicBool::new(false);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static COMMAND_HITS: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: Mutex<Option<Client>> = Mutex::new(None);

pub(super) struct Active;

pub(super) fn watch(client: &Client) -> Active {
    *ACTIVE.lock().unwrap_or_else(PoisonError::into_inner) = Some(client.clone());
    if is_interrupted() {
        client.close();
    }
    Active
}
impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap_or_else(PoisonError::into_inner).take();
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Interrupted;

pub(super) fn install() {
    INSTALL_ONCE.call_once(|| {
        let _ = ctrlc::set_handler(|| {
            if !SHELL_MODE.load(Ordering::Acquire) {
                let hits = COMMAND_HITS.fetch_add(1, Ordering::SeqCst) + 1;
                if hits >= 2 {
                    std::process::exit(130);
                }
            }
            INTERRUPTED.store(true, Ordering::Release);
            if let Some(client) = ACTIVE
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
            {
                client.close();
            }
        });
    });
}

pub(super) fn enter_shell_mode() {
    SHELL_MODE.store(true, Ordering::Release);
}

pub(super) fn reset_interrupt() {
    INTERRUPTED.store(false, Ordering::Release);
}

pub(super) fn is_interrupted() -> bool {
    INTERRUPTED.load(Ordering::Acquire)
}

pub(super) fn run_interruptible<T: Send + 'static>(
    client: &Client,
    mut on_tick: impl FnMut(),
    work: impl FnOnce(Client) -> T + Send + 'static,
) -> Result<T, Interrupted> {
    let _active = watch(client);
    if is_interrupted() {
        return Err(Interrupted);
    }
    let (tx, rx) = mpsc::channel();
    let client = client.clone();
    let worker = thread::spawn(move || {
        let _ = tx.send(work(client));
    });
    loop {
        let reply = rx.recv_timeout(TICK_INTERVAL);
        if is_interrupted() {
            return Err(Interrupted);
        }
        match reply {
            Ok(value) => return Ok(value),
            Err(mpsc::RecvTimeoutError::Timeout) => on_tick(),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Err(payload) = worker.join() {
                    std::panic::resume_unwind(payload);
                }
                return Err(Interrupted);
            }
        }
    }
}

enum StdinKind {
    Channel {
        data_rx: mpsc::Receiver<io::Result<(Vec<u8>, usize)>>,
        free_tx: mpsc::SyncSender<Vec<u8>>,
        current: Option<(Vec<u8>, usize, usize)>,
        eof: bool,
    },
    Direct(io::StdinLock<'static>),
}

/// Standard input reader that returns an error promptly after Ctrl-C instead of
/// staying blocked inside an `SA_RESTART` read syscall.
pub(super) struct InterruptibleStdin {
    kind: StdinKind,
}

fn interrupted_io_error() -> io::Error {
    io::Error::other("interrupted by Ctrl-C")
}

pub(super) fn interruptible_stdin() -> InterruptibleStdin {
    let (data_tx, data_rx) = mpsc::sync_channel::<io::Result<(Vec<u8>, usize)>>(STDIN_CHANNEL_CAP);
    let (free_tx, free_rx) = mpsc::sync_channel::<Vec<u8>>(STDIN_CHANNEL_CAP);
    for _ in 0..STDIN_CHANNEL_CAP {
        let _ = free_tx.try_send(vec![0u8; STDIN_CHUNK_BYTES]);
    }
    let spawned = thread::Builder::new()
        .name("hgvs-stdin".into())
        .stack_size(STDIN_THREAD_STACK_BYTES)
        .spawn(move || read_stdin_loop(&free_rx, &data_tx));
    match spawned {
        Ok(_) => InterruptibleStdin {
            kind: StdinKind::Channel {
                data_rx,
                free_tx,
                current: None,
                eof: false,
            },
        },
        Err(_) => InterruptibleStdin {
            kind: StdinKind::Direct(io::stdin().lock()),
        },
    }
}

fn read_stdin_loop(
    free_rx: &mpsc::Receiver<Vec<u8>>,
    data_tx: &mpsc::SyncSender<io::Result<(Vec<u8>, usize)>>,
) {
    let mut stdin = io::stdin().lock();
    while let Ok(mut buf) = free_rx.recv() {
        loop {
            match stdin.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => {
                    if data_tx.send(Ok((buf, n))).is_err() {
                        return;
                    }
                    break;
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {
                    if is_interrupted() {
                        return;
                    }
                }
                Err(err) => {
                    let _ = data_tx.send(Err(err));
                    return;
                }
            }
        }
    }
}

fn copy_from_buf(buf: &[u8], start: usize, len: usize, out: &mut [u8]) -> usize {
    let avail = len.saturating_sub(start);
    let n = avail.min(out.len());
    if let (Some(src), Some(dst)) = (buf.get(start..start + n), out.get_mut(..n)) {
        dst.copy_from_slice(src);
    }
    n
}

impl Read for InterruptibleStdin {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if is_interrupted() {
            return Err(interrupted_io_error());
        }
        if out.is_empty() {
            return Ok(0);
        }
        match &mut self.kind {
            StdinKind::Direct(stdin) => stdin.read(out),
            StdinKind::Channel {
                data_rx,
                free_tx,
                current,
                eof,
            } => {
                if *eof {
                    return Ok(0);
                }
                if let Some((buf, pos, len)) = current.as_mut() {
                    let n = copy_from_buf(buf, *pos, *len, out);
                    *pos += n;
                    if *pos >= *len
                        && let Some((done, _, _)) = current.take()
                    {
                        let _ = free_tx.try_send(done);
                    }
                    return Ok(n);
                }
                // Yield to pending output when the producer stops writing.
                match data_rx.recv_timeout(STDIN_POLL_INTERVAL) {
                    Ok(Ok((buf, len))) => {
                        if len == 0 {
                            *eof = true;
                            let _ = free_tx.try_send(buf);
                            return Ok(0);
                        }
                        let n = copy_from_buf(&buf, 0, len, out);
                        if n < len {
                            *current = Some((buf, n, len));
                        } else {
                            let _ = free_tx.try_send(buf);
                        }
                        Ok(n)
                    }
                    Ok(Err(err)) => Err(err),
                    Err(mpsc::RecvTimeoutError::Timeout) => Err(io::ErrorKind::WouldBlock.into()),
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        *eof = true;
                        Ok(0)
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn helper_thread_panic_resumes_unwind_instead_of_returning_interrupted() {
    reset_interrupt();
    let client = Client::new("http://127.0.0.1:1").expect("loopback client");
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_interruptible(
            &client,
            || {},
            |_worker| -> () {
                panic!("helper crash sentinel");
            },
        )
    }));
    let payload =
        caught.expect_err("panic in helper thread must unwind caller, not return Err(Interrupted)");
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("");
    assert_eq!(
        message, "helper crash sentinel",
        "resumed panic must preserve the helper thread's panic payload"
    );
}
