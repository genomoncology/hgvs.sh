//! The rows and cells of a CSV or TSV file. Every byte of the file stays, also in the output.

#[cfg(feature = "excel")]
mod json_lines;

use super::{
    super::cells::sanitize,
    builds::build_of,
    facts::{Fact, Facts},
};
use std::{collections::BTreeSet, ops::Range};

const BOM: &[u8] = b"\xef\xbb\xbf";
const EMPTY: &str = "The table is empty.";
const UTF_16: &str = "This file is UTF-16. Save it as CSV UTF-8.";

/// A table as text, with its cells.
#[derive(Clone)]
pub struct Sheet {
    bytes: Vec<u8>,
    delimiter: u8,
    is_utf8: bool,
    /// What the table is called where it stands, such as the name of a sheet in Excel.
    name: String,
    /// The cells with raised or lowered text, each by its row and its column.
    raised: BTreeSet<(usize, usize)>,
    rows: Vec<Line>,
    /// How many rows somebody has looked at.
    looked: usize,
}

impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sheet")
            .field("rows", &self.rows.len())
            .field("bytes", &self.bytes.len())
            .field("delimiter", &char::from(self.delimiter))
            .field("is_utf8", &self.is_utf8)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
struct Line {
    /// Without the line break.
    body: Range<usize>,
    cells: Vec<String>,
    /// What each cell holds, once somebody has looked. It is none where that differs with and
    /// without the spaces around the text.
    facts: Vec<Option<Facts>>,
}

/// The end of a cell in quotes that begins at `at`, if it is closed where a cell can end. A quote
/// that isn't is part of the text, so that it can't swallow the rows below it.
///
/// Spaces may follow the quote. In a table with tabs, a cell that holds both a tab and a line break
/// is no cell but a stray quote: programs that write such tables leave tabs out of their cells.
fn closing(bytes: &[u8], at: usize, delimiter: u8) -> Option<(usize, usize)> {
    let end = closing_quote(bytes, at, delimiter)?;
    let inside = bytes.get(at..end)?;
    let has = |wanted: u8| inside.contains(&wanted);
    if delimiter == b'\t' && has(b'\t') && (has(b'\n') || has(b'\r')) {
        return None;
    }
    let spaces = bytes.get(end..)?.iter().take_while(|byte| **byte == b' ');
    Some((end, end + spaces.count()))
}

fn closing_quote(bytes: &[u8], at: usize, delimiter: u8) -> Option<usize> {
    let mut next = at + 1;
    loop {
        next += bytes.get(next..)?.iter().position(|byte| *byte == b'"')? + 1;
        let after = bytes.get(next..)?.iter().find(|byte| **byte != b' ');
        match bytes.get(next).filter(|byte| **byte == b'"').or(after) {
            Some(b'"') if bytes.get(next) == Some(&b'"') => next += 1,
            None | Some(b'\r' | b'\n') => return Some(next),
            Some(byte) if *byte == delimiter => return Some(next),
            Some(_) => return None,
        }
    }
}

fn read_rows(bytes: &[u8], delimiter: u8, most: usize) -> Vec<Line> {
    let mut rows = Vec::new();
    let mut at = if bytes.starts_with(BOM) { BOM.len() } else { 0 };
    while at < bytes.len() && rows.len() < most {
        let (start, mut cells) = (at, Vec::new());
        let end = loop {
            let quoted = (bytes.get(at) == Some(&b'"')).then(|| closing(bytes, at, delimiter));
            let quoted = quoted.flatten();
            let end = quoted.map(|(_, end)| end).unwrap_or_else(|| {
                let rest = bytes.get(at..).unwrap_or_default();
                let ends = |byte: &u8| *byte == delimiter || matches!(byte, b'\r' | b'\n');
                rest.iter()
                    .position(ends)
                    .map_or(bytes.len(), |far| at + far)
            });
            let inside = match quoted {
                Some((close, _)) => at + 1..close - 1,
                None => at..end,
            };
            let text = String::from_utf8_lossy(bytes.get(inside).unwrap_or_default());
            cells.push(if quoted.is_some() {
                text.replace("\"\"", "\"")
            } else {
                text.into_owned()
            });
            if bytes.get(end) != Some(&delimiter) {
                break end;
            }
            at = end + 1;
        };
        rows.push(Line {
            body: start..end,
            cells,
            facts: Vec::new(),
        });
        let is_pair = bytes.get(end..end + 2) == Some(b"\r\n");
        at = end + if is_pair { 2 } else { 1 };
    }
    rows
}

/// The sign between the cells: the one that gives the most rows with the same number of cells.
fn find_delimiter(bytes: &[u8], alone: u8) -> u8 {
    let score = |delimiter: u8| {
        let widths: Vec<_> = read_rows(bytes, delimiter, 200)
            .iter()
            .map(|row| row.cells.len())
            .filter(|width| *width > 1)
            .collect();
        let same = |width: &usize| widths.iter().filter(|other| *other == width).count();
        widths.iter().map(same).max()
    };
    // The last of several with the same score wins. Few texts hold a tab.
    let signs = [b',', b';', b'\t'].into_iter();
    let found = signs.filter_map(|sign| Some((score(sign)?, sign)));
    found
        .max_by_key(|(rows, _)| *rows)
        .map_or(alone, |(_, sign)| sign)
}

impl Sheet {
    #[cfg(feature = "excel")]
    pub(super) fn read_text(bytes: Vec<u8>, alone: u8, json: bool) -> Result<Self, String> {
        if json {
            Self::json_lines(bytes)
        } else {
            Self::read(bytes, alone).map_err(str::to_owned)
        }
    }

    /// Read a file. `alone` is the sign to put behind the only column of a table that has one.
    pub fn read(bytes: Vec<u8>, alone: u8) -> Result<Self, &'static str> {
        if bytes.starts_with(b"\xff\xfe") || bytes.starts_with(b"\xfe\xff") {
            return Err(UTF_16);
        }
        let delimiter = find_delimiter(&bytes, alone);
        Self::with_delimiter(bytes, delimiter).filled()
    }

    /// The cells of a sheet that isn't a text, such as Excel's, with `delimiter` between them if
    /// they become one. The name of the sheet counts as a title. `raised` are the cells with
    /// raised or lowered text, each by its row and its column.
    pub fn from_cells(
        name: &str,
        rows: &[Vec<String>],
        raised: &BTreeSet<(usize, usize)>,
        delimiter: u8,
    ) -> Result<Self, &'static str> {
        let sign = char::from(delimiter);
        let mut text = String::new();
        for row in rows {
            for (at, cell) in row.iter().enumerate() {
                if at > 0 {
                    text.push(sign);
                }
                if cell.contains([sign, '"', '\r', '\n']) {
                    text += &format!("\"{}\"", cell.replace('"', "\"\""));
                } else {
                    text += cell;
                }
            }
            text.push('\n');
        }
        let mut sheet = Self::with_delimiter(text.into_bytes(), delimiter);
        name.clone_into(&mut sheet.name);
        sheet.raised.clone_from(raised);
        sheet.filled()
    }

    fn filled(self) -> Result<Self, &'static str> {
        if self.cells().flatten().all(|cell| cell.trim().is_empty()) {
            return Err(EMPTY);
        }
        Ok(self)
    }

    fn with_delimiter(bytes: Vec<u8>, delimiter: u8) -> Self {
        Self {
            delimiter,
            is_utf8: std::str::from_utf8(&bytes).is_ok(),
            name: String::new(),
            raised: BTreeSet::new(),
            rows: read_rows(&bytes, delimiter, usize::MAX),
            bytes,
            looked: 0,
        }
    }

    /// Prepare the copy to display after lookup. A quoted cell can hold tabs and line breaks.
    /// The parsed cells tell which ones belong to the text, even beside an unmatched quote.
    pub fn for_display(mut self) -> Self {
        let layout = |b: u8| matches!(b, b'\t' | b'\n' | b'\r');
        for row in &self.rows {
            let body = self.bytes.get_mut(row.body.clone()).unwrap_or_default();
            let mut signs = body.iter_mut().filter(|b| layout(**b));
            for cell in &row.cells {
                let inside = cell.bytes().filter(|b| layout(*b)).count();
                for sign in signs.by_ref().take(inside) {
                    *sign = b' ';
                }
                if self.delimiter == b'\t' {
                    signs.next();
                }
            }
        }
        self
    }

    /// How many cells hold a DNA change, how many only a place on a chromosome, and how many a
    /// protein change.
    pub fn changes(&self) -> (usize, usize, usize) {
        let (mut changes, mut places, mut proteins) = (0, 0, 0);
        for facts in (0..self.len()).flat_map(|row| self.facts(row)) {
            changes += usize::from(facts.has(Fact::Dna));
            places += usize::from(facts.has(Fact::Change) && !facts.has(Fact::Dna));
            proteins += usize::from(facts.has(Fact::Protein));
        }
        (changes, places, proteins)
    }

    /// How many cells hold a star name in a column that can be read for them.
    pub(super) fn star_names(&self) -> usize {
        super::columns::star_count(self)
    }

    /// How many cells hold an rs number in a column that can be read for them.
    pub(super) fn rs_numbers(&self) -> usize {
        super::columns::rs_count(self)
    }

    /// Look at what the next rows hold, which is most of the work of reading a table. Returns
    /// whether rows are left. Whoever doesn't ask for it waits for all of it later.
    pub fn look(&mut self, rows: usize) -> bool {
        let end = self.len().min(self.looked.saturating_add(rows));
        for line in self.rows.get_mut(self.looked..end).into_iter().flatten() {
            let facts = |cell: &String| {
                let (facts, short) = (Facts::of(cell, false), cell.trim());
                (short == cell || Facts::of(short, false) == facts).then_some(facts)
            };
            line.facts = line.cells.iter().map(facts).collect();
        }
        self.looked = end;
        end < self.len()
    }

    /// What each cell of a row holds, with the spaces around it.
    pub(super) fn facts(&self, row: usize) -> impl Iterator<Item = Facts> {
        let line = self.rows.get(row);
        let cells = line.map_or(&[][..], |line| line.cells.as_slice());
        let known = line.map_or(&[][..], |line| line.facts.as_slice());
        let cells = cells.iter().enumerate();
        cells.map(|(at, cell)| {
            let known = known.get(at).copied().flatten();
            known.unwrap_or_else(|| Facts::of(cell, false))
        })
    }

    /// Whether a cell holds this, without the spaces around its text.
    pub(super) fn has(&self, row: usize, column: usize, fact: Fact) -> bool {
        let known = self.rows.get(row).and_then(|line| line.facts.get(column));
        let facts = known.copied().flatten();
        let facts = facts.unwrap_or_else(|| Facts::of(self.cell(row, column), false));
        facts.has(fact)
    }

    /// The same sheet, where changes without their `g.` count like those with it.
    pub(super) fn with_short(&self) -> Self {
        let mut sheet = self.part(0..self.len());
        for line in &mut sheet.rows {
            let facts = line.cells.iter().map(|cell| Some(Facts::of(cell, true)));
            line.facts = facts.collect();
        }
        sheet
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// Whether the name of the sheet says that it is on another genome build than this one.
    pub fn is_on_other(&self, build: &str) -> bool {
        build_of(&self.name).is_some_and(|said| said != build)
    }

    /// The cells of each row, from the top of the file.
    pub fn cells(&self) -> impl Iterator<Item = &[String]> {
        self.rows.iter().map(|row| row.cells.as_slice())
    }

    /// The cells of a row, counted from 0.
    pub fn row(&self, row: usize) -> &[String] {
        self.rows.get(row).map_or(&[], |row| &row.cells)
    }

    /// Some of the rows, to read them as a table of their own.
    pub(super) fn part(&self, rows: Range<usize>) -> Self {
        let raised = self.raised.iter().filter(|(row, _)| rows.contains(row));
        Self {
            bytes: Vec::new(),
            delimiter: self.delimiter,
            is_utf8: self.is_utf8,
            name: String::new(),
            raised: raised.map(|(row, at)| (row - rows.start, *at)).collect(),
            looked: 0,
            rows: self.rows.get(rows).unwrap_or_default().to_vec(),
        }
    }

    /// Whether some of the text in a cell is raised or lowered.
    pub(super) fn is_raised(&self, row: usize, column: usize) -> bool {
        self.raised.contains(&(row, column))
    }

    /// The text of a cell, or nothing where the row is shorter.
    pub(super) fn cell(&self, row: usize, column: usize) -> &str {
        self.row(row).get(column).map_or("", |cell| cell.trim())
    }

    /// How many rows the file has.
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn width(&self) -> usize {
        self.rows
            .iter()
            .map(|row| row.cells.len())
            .max()
            .unwrap_or_default()
    }

    /// The same bytes with these cells behind each row, and how many rows that gives when it is
    /// read again. A line without any text stays as it is.
    pub(super) fn with_columns(&self, columns: &[Vec<String>], count: usize) -> (Vec<u8>, usize) {
        #[cfg(feature = "excel")]
        if self.delimiter == 0 {
            return self.append_fields(columns);
        }
        let mut out = Vec::with_capacity(self.bytes.len() * 2);
        let (mut at, width) = (0, self.width());
        for (row, ours) in self.rows.iter().zip(columns) {
            out.extend_from_slice(self.bytes.get(at..row.body.end).unwrap_or_default());
            at = row.body.end;
            if row.body.is_empty() {
                continue;
            }
            out.extend((row.cells.len()..width).map(|_| self.delimiter));
            for index in 0..count {
                out.push(self.delimiter);
                let cell = ours.get(index).map_or("", String::as_str);
                out.extend_from_slice(self.written(cell).as_bytes());
            }
        }
        out.extend_from_slice(self.bytes.get(at..).unwrap_or_default());
        for ours in columns.iter().skip(self.rows.len()) {
            if !out.ends_with(b"\n") {
                let is_long = self.bytes.windows(2).any(|end| end == b"\r\n");
                out.extend_from_slice(if is_long { b"\r\n" } else { b"\n" });
            }
            out.extend((0..width).map(|_| self.delimiter));
            for (index, cell) in ours.iter().enumerate() {
                if index > 0 {
                    out.push(self.delimiter);
                }
                out.extend_from_slice(self.written(cell).as_bytes());
            }
        }
        let again = Self::with_delimiter(out, self.delimiter);
        let rows = again.len();
        (again.bytes, rows)
    }

    /// One of our cells. It can't run as a formula or end the cell.
    fn written(&self, cell: &str) -> String {
        let mut cell = sanitize(cell);
        if !self.is_utf8 {
            cell = cell.replace(|sign: char| !sign.is_ascii(), "?");
        }
        if cell.starts_with(['=', '+', '-', '@']) {
            cell.insert(0, '\'');
        }
        let delimiter = char::from(self.delimiter);
        if cell.contains([delimiter, '"']) {
            cell = format!("\"{}\"", cell.replace('"', "\"\""));
        }
        cell
    }
}
