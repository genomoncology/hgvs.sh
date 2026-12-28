//! Cooperative Ctrl-C handling and interruptible execution of blocking HTTP and stdin work.

use hgvs_sh::Client;
#[cfg(unix)]
use rustix::event::{PollFd, PollFlags, Timespec, poll};
#[cfg(unix)]
use signal_hook::consts::{SIGCONT, SIGHUP, SIGTERM, SIGTSTP};
#[cfg(unix)]
use std::sync::Arc;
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
static INSTALL_ONCE: Once = Once::new();
static SHELL_MODE: AtomicBool = AtomicBool::new(false);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static COMMAND_HITS: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

pub(super) struct Active;

pub(super) fn watch(client: &Client) -> Active {
    let client = client.clone();
    on_interrupt(move || client.close())
}

pub(super) fn on_interrupt(stop: impl Fn() + Send + 'static) -> Active {
    let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
    if is_interrupted() {
        stop();
    }
    *active = Some(Box::new(stop));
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
            if let Some(stop) = ACTIVE
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
            {
                stop();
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

pub(super) fn interruptible_stdin() -> impl Read {
    hgvs_sh::vcf_stream::interruptible(io::stdin(), is_interrupted)
        .unwrap_or_else(|_| Box::new(io::stdin().lock()))
}

/// What the system says to a program that has the whole terminal, beside Ctrl-C.
pub(super) struct Told {
    #[cfg(unix)]
    ends: Vec<(u8, Arc<AtomicBool>)>,
    #[cfg(unix)]
    pauses: Arc<AtomicBool>,
    #[cfg(unix)]
    is_back: Arc<AtomicBool>,
}

#[cfg(unix)]
impl Told {
    pub(super) const CAN_PAUSE: bool = true;

    pub(super) fn listen() -> io::Result<Self> {
        let heard = |signal| {
            let flag = Arc::new(AtomicBool::new(false));
            signal_hook::flag::register(signal, flag.clone()).map(|_| flag)
        };
        // Crossterm reads a closed connection over and over and never comes back to say so.
        thread::Builder::new().spawn(|| {
            let (stdin, at_once) = (io::stdin(), Timespec::default());
            // The last one is a terminal that macOS took away when its shell ended.
            let gone = PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL;
            loop {
                thread::park_timeout(TICK_INTERVAL * 5);
                // macOS says it only to somebody who asks for input.
                let mut terminal = [PollFd::new(&stdin, PollFlags::IN)];
                let is_told = poll(&mut terminal, Some(&at_once)).is_ok();
                let is_gone = |one: &PollFd<'_>| one.revents().intersects(gone);
                if is_told && terminal.iter().any(is_gone) {
                    hgvs_sh::vcf_stream::exit_without_files(129);
                }
            }
        })?;
        Ok(Self {
            // The code is what a shell gives for a program that the signal ended.
            ends: vec![(129, heard(SIGHUP)?), (143, heard(SIGTERM)?)],
            pauses: heard(SIGTSTP)?,
            is_back: heard(SIGCONT)?,
        })
    }

    /// The code to end with, if somebody asked for the end.
    pub(super) fn to_end(&self) -> Option<u8> {
        let mut asked = self
            .ends
            .iter()
            .filter(|(_, flag)| flag.load(Ordering::Acquire));
        asked.next().map(|(code, _)| *code)
    }

    /// Whether somebody asked for a stop, once for each time.
    pub(super) fn to_pause(&self) -> bool {
        self.pauses.swap(false, Ordering::AcqRel)
    }

    /// Whether the program was stopped and goes on, once for each time.
    pub(super) fn is_back(&self) -> bool {
        self.is_back.swap(false, Ordering::AcqRel)
    }

    /// Stop here until somebody brings the program back.
    pub(super) fn pause() -> io::Result<()> {
        signal_hook::low_level::emulate_default_handler(SIGTSTP)
    }
}

#[cfg(not(unix))]
impl Told {
    pub(super) const CAN_PAUSE: bool = false;

    pub(super) fn listen() -> io::Result<Self> {
        Ok(Self {})
    }
    pub(super) fn to_end(&self) -> Option<u8> {
        None
    }
    pub(super) fn to_pause(&self) -> bool {
        false
    }
    pub(super) fn is_back(&self) -> bool {
        false
    }
    pub(super) fn pause() -> io::Result<()> {
        Ok(())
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
