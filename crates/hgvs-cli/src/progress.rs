//! Self-rewriting stderr progress line for long-running lookups, batches and VCF files.

use super::stderr;
use std::{
    env,
    ffi::OsStr,
    time::{Duration, Instant},
};

const SHOW_AFTER: Duration = Duration::from_millis(500);
const SINGLE_SHOW_AFTER: Duration = Duration::from_secs(1);
const MIN_REDRAW: Duration = Duration::from_millis(80);

pub(super) struct Progress {
    enabled: bool,
    stdout_is_tty: bool,
    unit_singular: &'static str,
    unit_plural: &'static str,
    /// Whether an entry can be refused. A gene's variants can't.
    can_refuse: bool,
    total: Option<usize>,
    wait_target: Option<String>,
    started: Instant,
    last_drawn: Option<Instant>,
    shown_len: usize,
    last_done: usize,
    last_refused: usize,
}

impl Progress {
    pub(super) fn for_single(quiet: bool, target: String) -> Self {
        let mut progress = Self::new(quiet, None, "input", "inputs");
        progress.wait_target = Some(target);
        progress
    }

    pub(super) fn for_batch(quiet: bool, total: Option<usize>) -> Self {
        Self::new(quiet, total, "input", "inputs")
    }

    pub(super) fn for_vcf(quiet: bool, total: Option<usize>) -> Self {
        Self::new(quiet, total, "row", "rows")
    }

    pub(super) fn for_variants(quiet: bool, total: Option<usize>) -> Self {
        let mut progress = Self::new(quiet, total, "variant", "variants");
        progress.can_refuse = false;
        progress
    }

    fn new(
        quiet: bool,
        total: Option<usize>,
        unit_singular: &'static str,
        unit_plural: &'static str,
    ) -> Self {
        let dumb = env::var_os("TERM").as_deref() == Some(OsStr::new("dumb"));
        let enabled = !quiet && !dumb && stderr::is_terminal();
        Self {
            enabled,
            stdout_is_tty: stderr::stdout_is_terminal(),
            unit_singular,
            unit_plural,
            can_refuse: true,
            total,
            wait_target: None,
            started: Instant::now(),
            last_drawn: None,
            shown_len: 0,
            last_done: 0,
            last_refused: 0,
        }
    }

    pub(super) fn tick_waiting(&mut self) {
        if !self.enabled || self.shown_len > 0 || self.started.elapsed() < SINGLE_SHOW_AFTER {
            return;
        }
        let Some(target) = self.wait_target.as_deref() else {
            return;
        };
        let line = format!("Waiting for {target}...");
        stderr::progress(&line, false);
        self.shown_len = line.len();
        self.last_drawn = Some(Instant::now());
    }

    pub(super) fn tick(&mut self, done: usize, refused: usize) {
        if !self.enabled || self.started.elapsed() <= SHOW_AFTER {
            return;
        }
        if self.shown_len > 0
            && ((done == self.last_done && refused == self.last_refused)
                || self.last_drawn.is_some_and(|t| t.elapsed() < MIN_REDRAW))
        {
            return;
        }
        self.draw(done, refused);
    }

    pub(super) fn update(&mut self, done: usize, refused: usize) {
        if !self.enabled || self.started.elapsed() <= SHOW_AFTER {
            return;
        }
        if self.shown_len > 0 && done == self.last_done && refused == self.last_refused {
            return;
        }
        self.draw(done, refused);
    }

    fn draw(&mut self, done: usize, refused: usize) {
        let refusals = if self.can_refuse {
            format!(", {refused} refused")
        } else {
            String::new()
        };
        let line = match self.total {
            Some(total) => {
                let unit = if total == 1 {
                    self.unit_singular
                } else {
                    self.unit_plural
                };
                format!("{done}/{total} {unit}{refusals}")
            }
            None => {
                let unit = if done == 1 {
                    self.unit_singular
                } else {
                    self.unit_plural
                };
                format!("{done} {unit}{refusals}")
            }
        };
        let pad = self.shown_len.saturating_sub(line.len());
        stderr::progress(&format!("{line}{}", " ".repeat(pad)), false);
        self.shown_len = line.len();
        self.last_done = done;
        self.last_refused = refused;
        self.last_drawn = Some(Instant::now());
    }

    pub(super) fn clear_before_stdout(&mut self) {
        if self.stdout_is_tty {
            self.clear();
        }
    }

    pub(super) fn clear(&mut self) {
        if self.shown_len == 0 {
            return;
        }
        let spaces = " ".repeat(self.shown_len);
        stderr::progress(&spaces, true);
        self.shown_len = 0;
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.clear();
    }
}
