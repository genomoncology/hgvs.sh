//! The first read of a file: its header, and the columns of every row.

use super::super::{Header, NO_HEADER, Row, blank_line, line, without_mark};
use super::kept::{Columns, Keep};
use super::lines::Lines;
use super::text::{Places, Text};
use serde::Serialize;

/// How many of the lines that can't be read are described.
const DESCRIBED: usize = 1_000;

/// A line that can't be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Unreadable {
    /// Its place in the text of the file, counting from 1.
    pub line: usize,
    pub reason: String,
}

/// The lines that can't be read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Unreadables {
    pub count: usize,
    pub first: Vec<Unreadable>,
    /// How many rows could be read before some that couldn't, and how many couldn't by then.
    #[serde(skip)]
    gaps: Vec<(usize, usize)>,
}

impl Unreadables {
    /// Reserve the row numbers of skipped lines, even after we stop describing them.
    fn skip(&mut self, rows: usize, lines: impl ExactSizeIterator<Item = Unreadable>) {
        self.count += lines.len();
        self.first.extend(lines.take(DESCRIBED - self.first.len()));
        self.reserve(rows, self.count);
    }

    fn reserve(&mut self, rows: usize, skipped: usize) {
        match self.gaps.last_mut().filter(|(at, _)| *at == rows) {
            Some((_, count)) => *count = skipped,
            None => self.gaps.push((rows, skipped)),
        }
    }

    /// The place of a row among those that could be read, from its number in the file.
    pub(super) fn place(&self, number: usize, rows: usize) -> Option<usize> {
        let (mut from, mut to) = (0, rows);
        while from < to {
            let middle = from.midpoint(to);
            if self.number(middle) < number {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        (from < rows && self.number(from) == number).then_some(from)
    }

    /// The number of a row in the file, counting from 1, from its place among those that could be
    /// read.
    pub(super) fn number(&self, row: usize) -> usize {
        let after = self.gaps.partition_point(|(at, _)| *at <= row);
        let gap = after.checked_sub(1).and_then(|place| self.gaps.get(place));
        row + 1 + gap.map_or(0, |(_, count)| *count)
    }
}

/// Everything that is kept of a file.
#[derive(Debug, Default)]
pub(super) struct Contents {
    pub(super) focus: Option<super::why::Focus>,
    pub(super) header: Header,
    /// The lines of the header, without their line endings.
    pub(super) header_lines: Vec<String>,
    pub(super) has_header: bool,
    /// Last row before a focused search discards unrelated rows.
    pub(super) file_rows: usize,
    pub(super) columns: Columns,
    pub(super) places: Places,
    pub(super) unreadable: Unreadables,
}

/// Somebody who wants to know about each thing as it is read.
pub(super) trait Reader {
    /// The header is read. Says whose values to keep.
    fn header(&mut self, header: &mut Header) -> Result<Keep, String>;
    /// This is the text of the last row of the contents.
    fn row(&mut self, contents: &Contents, text: &str);
}

/// Reads a file from its start to its end.
#[derive(Debug)]
pub(super) struct Scan {
    text: Option<Text>,
    lines: Lines,
    buffer: Vec<u8>,
    /// The next byte of the file.
    at: u64,
    /// Where the next line starts in the text.
    text_at: u64,
    line_number: usize,
    /// A blank line that would be fine at the end of the file.
    blank: Option<usize>,
}

impl Scan {
    pub(super) fn new() -> Self {
        Self {
            text: None,
            lines: Lines::default(),
            buffer: Vec::new(),
            at: 0,
            text_at: 0,
            line_number: 0,
            blank: None,
        }
    }

    /// The next byte of the file that it needs.
    pub(super) fn at(&self) -> u64 {
        self.at
    }

    /// Read the next bytes. None is the end of the file.
    pub(super) fn feed(
        &mut self,
        bytes: Option<&[u8]>,
        contents: &mut Contents,
        reader: &mut impl Reader,
    ) -> Result<(), String> {
        let mut buffer = std::mem::take(&mut self.buffer);
        buffer.clear();
        let text = self
            .text
            .get_or_insert_with(|| Text::of(bytes.unwrap_or_default()));
        match bytes {
            Some(bytes) => {
                self.at += bytes.len() as u64;
                text.feed(bytes, &mut buffer)?;
            }
            None => text.finish(&mut buffer)?,
        }
        contents.places.mark(text);
        let mut lines = std::mem::take(&mut self.lines);
        let mut fault = None;
        let mut see = |bytes: &[u8], length| {
            if fault.is_none() {
                fault = self.line(bytes, length, contents, reader).err();
            }
        };
        lines.feed(&buffer, &mut see);
        if bytes.is_none() {
            lines.finish(&mut see);
        }
        self.lines = lines;
        self.buffer = buffer;
        match fault {
            Some(fault) => Err(fault),
            None if bytes.is_none() && !contents.has_header => {
                Err(in_header(contents, NO_HEADER.to_owned()))
            }
            None => Ok(()),
        }
    }

    fn line(
        &mut self,
        bytes: &[u8],
        length: u64,
        contents: &mut Contents,
        reader: &mut impl Reader,
    ) -> Result<(), String> {
        self.line_number += 1;
        let start = self.text_at;
        self.text_at += length;
        let text = line(bytes);
        if !contents.has_header {
            let text =
                text.map_err(|fault| in_header(contents, fault.in_header(self.line_number)))?;
            let text = without_mark(text, self.line_number);
            let read = contents.header.read(text, self.line_number);
            contents.has_header = read.map_err(|message| in_header(contents, message))?;
            contents.header_lines.push(text.to_owned());
            if contents.has_header {
                contents.columns.keep(reader.header(&mut contents.header)?);
            }
            return Ok(());
        }
        if text.is_ok_and(|text| text.trim().is_empty()) {
            self.blank.get_or_insert(self.line_number);
            return Ok(());
        }
        let header = contents.header_lines.len();
        let rows = contents.columns.rows();
        let unreadable = &mut contents.unreadable;
        if let Some(blank) = self.blank.take() {
            let blanks = (blank..self.line_number).map(|line| Unreadable {
                line,
                reason: blank_line(line - header),
            });
            unreadable.skip(rows, blanks);
        }
        let number = self.line_number - header;
        contents.file_rows = number;
        let row = text
            .map_err(|fault| fault.in_row(number))
            .and_then(|text| Row::parse(text, number).map(|row| (row, text)));
        match row {
            Ok((row, text)) => {
                if let Some(focus) = &mut contents.focus {
                    if !focus.keep(&row) {
                        return Ok(());
                    }
                    unreadable.reserve(rows, number - rows - 1);
                }
                contents.places.add(rows, start);
                contents.columns.push(&row);
                reader.row(contents, text);
            }
            Err(reason) => {
                let bad = Unreadable {
                    line: self.line_number,
                    reason,
                };
                unreadable.skip(rows, std::iter::once(bad));
            }
        }
        Ok(())
    }
}

/// What is wrong before the rows. A photo or a letter has not even one line of a header.
fn in_header(contents: &Contents, message: String) -> String {
    if contents.header_lines.is_empty() {
        format!("This isn't a VCF. {message}")
    } else {
        message
    }
}
