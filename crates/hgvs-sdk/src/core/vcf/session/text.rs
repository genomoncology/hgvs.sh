//! The text of a file, zipped or not, and where each of its rows is.

use super::super::{Row, line};
use super::gunzip::{Gunzip, Mark, is_zipped};
use std::collections::VecDeque;

/// Remember where every row of this many starts.
const STRIDE: usize = 64;

/// Turns the bytes of a file into its text.
#[derive(Debug)]
pub(super) enum Text {
    Plain,
    Zipped(Box<Gunzip>),
}

impl Text {
    /// `start` is the first bytes of the file.
    pub(super) fn of(start: &[u8]) -> Self {
        if is_zipped(start) {
            Self::Zipped(Box::new(Gunzip::new(Mark { zipped: 0, text: 0 })))
        } else {
            Self::Plain
        }
    }

    pub(super) fn feed(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        match self {
            Self::Plain => out.extend_from_slice(bytes),
            Self::Zipped(gunzip) => gunzip.feed(bytes, out)?,
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        match self {
            Self::Plain => Ok(()),
            Self::Zipped(gunzip) => gunzip.finish(out),
        }
    }
}

/// Where the rows are, so that any of them can be read again.
#[derive(Debug, Default)]
pub(super) struct Places {
    /// None when the file isn't zipped.
    marks: Option<Vec<Mark>>,
    /// The byte of the text where every 64th row starts.
    rows: Vec<u64>,
}

impl Places {
    /// Add what this text has passed since the last time.
    pub(super) fn mark(&mut self, text: &mut Text) {
        if let Text::Zipped(gunzip) = text {
            let marks = self.marks.get_or_insert_default();
            marks.append(&mut gunzip.take_marks());
        }
    }

    /// The row in this place, among those that could be read, starts here.
    pub(super) fn add(&mut self, row: usize, text: u64) {
        if row.is_multiple_of(STRIDE) {
            self.rows.push(text);
        }
    }

    #[cfg(test)]
    /// Whether a row is found without the text before it.
    pub(super) fn is_direct(&self) -> bool {
        self.marks.as_ref().is_none_or(|marks| marks.len() > 1)
    }

    /// Where to start reading for a row, and the first row after `text` there.
    fn before(&self, row: usize) -> Option<(Mark, u64)> {
        let text = *self.rows.get(row / STRIDE)?;
        let Some(marks) = &self.marks else {
            return Some((Mark { zipped: text, text }, text));
        };
        let after = marks.partition_point(|mark| mark.text <= text);
        Some((*marks.get(after.checked_sub(1)?)?, text))
    }

    /// How long the text of a row is on average, about.
    pub(super) fn row_length(&self) -> usize {
        let length = match (self.rows.first(), self.rows.last()) {
            (Some(first), Some(last)) => last - first,
            _ => 0,
        };
        let rows = (self.rows.len().max(2) - 1) * STRIDE;
        usize::try_from(length).unwrap_or(usize::MAX) / rows + 1
    }
}

/// Reads the lines of some rows from the file again.
#[derive(Debug)]
pub(super) struct Passage {
    /// The rows still to find, in the order of the file.
    pub(super) wanted: VecDeque<usize>,
    text: Text,
    /// The next byte of the file.
    at: u64,
    /// The next row in the text.
    row: usize,
    /// How much text comes before that row.
    skip: u64,
    /// Text that nobody has looked at, and where it starts.
    pending: Vec<u8>,
    start: usize,
}

impl Passage {
    /// `wanted` is in the order of the file. None if there is nothing to read.
    pub(super) fn new(places: &Places, wanted: VecDeque<usize>) -> Option<Self> {
        let (mark, text) = places.before(*wanted.front()?)?;
        let row = wanted.front()? / STRIDE * STRIDE;
        Some(Self {
            wanted,
            text: match places.marks {
                Some(_) => Text::Zipped(Box::new(Gunzip::new(mark))),
                None => Text::Plain,
            },
            at: mark.zipped,
            row,
            skip: text - mark.text,
            pending: Vec::new(),
            start: 0,
        })
    }

    /// The next byte of the file that it needs. None once every row is found.
    pub(super) fn at(&self) -> Option<u64> {
        (!self.wanted.is_empty()).then_some(self.at)
    }

    /// Whether these are the rows that it looks for.
    pub(super) fn finds(&self, rows: &VecDeque<usize>) -> bool {
        self.wanted == *rows
    }

    /// Look for more rows, once all are found. None if they come before the place it has reached.
    /// Rows that are already there go to `found`.
    pub(super) fn go_on(
        mut self,
        places: &Places,
        wanted: VecDeque<usize>,
        found: impl FnMut(usize, &str),
    ) -> Option<Self> {
        if !self.wanted.is_empty() || *wanted.front()? < self.row {
            return None;
        }
        self.wanted = wanted;
        self.look(found);
        self.jump(places);
        Some(self)
    }

    /// The bytes from [`at`](Self::at) on. None is the end of the file. Each row that they hold
    /// goes to `found` with its place.
    pub(super) fn feed(
        &mut self,
        places: &Places,
        bytes: Option<&[u8]>,
        found: impl FnMut(usize, &str),
    ) -> Result<(), String> {
        self.pending.drain(..self.start);
        self.start = 0;
        match bytes {
            Some(bytes) => {
                self.at += bytes.len() as u64;
                self.text.feed(bytes, &mut self.pending)?;
            }
            None => {
                self.text.finish(&mut self.pending)?;
                self.pending.push(b'\n');
            }
        }
        let skipped = usize::try_from(self.skip)
            .unwrap_or(usize::MAX)
            .min(self.pending.len());
        self.skip -= skipped as u64;
        self.start = skipped;
        self.look(found);
        if bytes.is_none() && !self.wanted.is_empty() {
            return Err("The file changed while it was open. Open it again.".into());
        }
        self.jump(places);
        Ok(())
    }

    fn look(&mut self, mut found: impl FnMut(usize, &str)) {
        while let Some(next) = self.wanted.front() {
            let rest = self.pending.get(self.start..).unwrap_or_default();
            let Some(end) = memchr::memchr(b'\n', rest) else {
                return;
            };
            if let Some(text) = rest.get(..=end).and_then(row_text) {
                if self.row == *next {
                    found(self.row, text);
                    self.wanted.pop_front();
                }
                self.row += 1;
            }
            self.start += end + 1;
        }
    }

    /// Go straight to the next row, if that reads less.
    fn jump(&mut self, places: &Places) {
        let Some(row) = self.wanted.front().filter(|row| **row >= self.row + STRIDE) else {
            return;
        };
        if places
            .before(*row)
            .is_some_and(|(mark, _)| mark.zipped > self.at)
            && let Some(next) = Self::new(places, std::mem::take(&mut self.wanted))
        {
            *self = next;
        }
    }
}

/// The text of a line that holds a row that could be read.
fn row_text(bytes: &[u8]) -> Option<&str> {
    let text = line(bytes).ok()?;
    (!text.trim().is_empty() && Row::parse(text, 0).is_ok()).then_some(text)
}
