//! The cells of a sheet as texts.

use super::{
    Fault, MAX_COLUMNS,
    workbook::add_text,
    xml::{attribute, walk},
};
use quick_xml::events::{BytesStart, Event};
use std::collections::BTreeSet;

/// The most rows that a sheet can have.
const MAX_ROWS: usize = 1_048_576;
/// The most cells that we hold, with the empty ones between them.
pub(super) const MAX_CELLS: usize = 5_000_000;
/// The most text that we hold. A short text that a million cells share counts a million times.
const MAX_TEXT: usize = 256 << 20;

/// A range of merged cells, counted from 0, with both ends in it.
#[derive(Clone, Copy, Debug)]
struct Merged {
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
}

/// The cells of a sheet, from A1 on.
#[derive(Clone, Default)]
pub struct Grid {
    /// The cells of each row up to its last one with a text. A row that isn't in the file is empty.
    /// A merged cell stands in each of its rows.
    pub rows: Vec<Vec<String>>,
    /// The hidden rows, counted from 0.
    pub hidden: Vec<usize>,
    /// The cells with raised or lowered text, each by its row and its column.
    pub raised: BTreeSet<(usize, usize)>,
    /// How many columns are taken.
    used: usize,
    /// How many cells were counted against the limit.
    pub(super) held: usize,
    merged: Vec<Merged>,
}

impl std::fmt::Debug for Grid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grid")
            .field("rows", &self.rows.len())
            .field("hidden", &self.hidden.len())
            .field("raised", &self.raised.len())
            .field("used", &self.used)
            .field("held", &self.held)
            .finish_non_exhaustive()
    }
}

impl Grid {
    /// The first column to the right of everything that stands in the table's rows.
    pub fn free_column(&self, header: usize) -> usize {
        let beside = self.merged.iter().filter(|merged| merged.bottom >= header);
        let right = beside.map(|merged| merged.right + 1).max();
        self.used.max(right.unwrap_or_default())
    }
}

/// The style number of a cell, if written as a whole number.
pub(super) fn style(element: &BytesStart<'_>) -> Option<usize> {
    attribute(element, "s")?.parse().ok()
}

/// The column and the row of a place such as `B12`, counted from 0.
pub(super) fn place(text: &str) -> Option<(usize, usize)> {
    let text = text.replace('$', "");
    let digits = text.find(|sign: char| sign.is_ascii_digit())?;
    let (letters, row) = text.split_at(digits);
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let column = letters.bytes().try_fold(0_usize, |column, letter| {
        let letter = letter.to_ascii_uppercase();
        let is_letter = letter.is_ascii_uppercase();
        is_letter.then(|| column * 26 + usize::from(letter - b'A') + 1)
    })?;
    let row = row.parse::<usize>().ok()?;
    let is_there = (1..=MAX_COLUMNS).contains(&column) && (1..=MAX_ROWS).contains(&row);
    is_there.then(|| (column - 1, row - 1))
}

/// Counts through rows and cells, which may leave out where they are.
#[derive(Default)]
pub(super) struct Counter {
    /// The row that comes next, and the column in it.
    next_row: usize,
    next_column: usize,
}

impl Counter {
    /// The number of a row that begins. Rows and cells have to be in their order.
    pub(super) fn row(&mut self, element: &BytesStart<'_>, part: &str) -> Result<usize, Fault> {
        let row = match attribute(element, "r") {
            Some(row) => row.parse::<usize>().ok().and_then(|row| row.checked_sub(1)),
            None => Some(self.next_row),
        };
        let row = row.filter(|row| (self.next_row..MAX_ROWS).contains(row));
        let row = row.ok_or_else(|| Fault::damaged(part))?;
        (self.next_row, self.next_column) = (row + 1, 0);
        Ok(row)
    }

    /// The column of a cell, and whether the file says it.
    pub(super) fn cell(
        &mut self,
        element: &BytesStart<'_>,
        part: &str,
    ) -> Result<(usize, bool), Fault> {
        let written = attribute(element, "r");
        let column = match &written {
            Some(text) => place(text)
                .filter(|(_, row)| row + 1 == self.next_row)
                .map(|(column, _)| column),
            None => Some(self.next_column),
        };
        let column = column.filter(|column| (self.next_column..MAX_COLUMNS).contains(column));
        let column = column.ok_or_else(|| Fault::damaged(part))?;
        self.next_column = column + 1;
        Ok((column, written.is_some()))
    }
}

/// The parts of a cell while it is read.
#[derive(Default)]
struct Cell {
    column: usize,
    is_placed: bool,
    kind: String,
    style: usize,
    value: String,
    formula: Option<String>,
    /// Whether some of the text is raised or lowered.
    is_raised: bool,
    /// The element whose text is being read.
    inside: Option<Inside>,
    in_sound: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Inside {
    Value,
    Formula,
}

struct Reading<'a, V, R> {
    part: &'a str,
    value: V,
    is_raised: R,
    grid: Grid,
    counter: Counter,
    cell: Option<Cell>,
    in_data: bool,
    held: usize,
    text: usize,
}

impl<V: Fn(&str, usize, &str) -> Option<String>, R: Fn(&str, usize, &str) -> bool>
    Reading<'_, V, R>
{
    fn hold(&mut self, cells: usize, text: usize) -> Result<(), Fault> {
        self.held += cells;
        self.text += text;
        if self.held > MAX_CELLS {
            return Err(Fault::new(
                "The sheet has more than 5,000,000 cells. Copy the table into a sheet of its own.",
            ));
        }
        if self.text > MAX_TEXT {
            return Err(Fault::new(
                "The sheet holds more than 256 MB of text. Copy the table into a sheet of its own.",
            ));
        }
        Ok(())
    }

    fn begin(&mut self, element: &BytesStart<'_>) -> Result<(), Fault> {
        match element.local_name().as_ref() {
            "sheetData" => self.in_data = true,
            "row" if self.in_data => {
                let row = self.counter.row(element, self.part)?;
                self.hold(row + 1 - self.grid.rows.len(), 0)?;
                self.grid.rows.resize_with(row + 1, Vec::new);
                if matches!(attribute(element, "hidden").as_deref(), Some("1" | "true")) {
                    self.grid.hidden.push(row);
                }
            }
            "c" if self.in_data => {
                let (column, is_placed) = self.counter.cell(element, self.part)?;
                self.cell = Some(Cell {
                    column,
                    is_placed,
                    kind: attribute(element, "t").unwrap_or_default(),
                    style: style(element).unwrap_or_default(),
                    ..Cell::default()
                });
            }
            "mergeCell" => {
                let range = attribute(element, "ref").unwrap_or_default();
                let (from, to) = range.split_once(':').unwrap_or((&range, &range));
                if let (Some((left, top)), Some((right, bottom))) = (place(from), place(to)) {
                    self.grid.merged.push(Merged {
                        top,
                        left,
                        bottom,
                        right,
                    });
                }
            }
            name => {
                if let Some(cell) = &mut self.cell {
                    match name {
                        "v" | "t" if !cell.in_sound => cell.inside = Some(Inside::Value),
                        "f" => {
                            cell.inside = Some(Inside::Formula);
                            cell.formula = Some(String::new());
                        }
                        "rPh" => cell.in_sound = true,
                        "vertAlign" => cell.is_raised |= is_off_line(element),
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    fn end(&mut self, name: &str) -> Result<(), Fault> {
        match name {
            "sheetData" => self.in_data = false,
            "c" => {
                if let Some(cell) = self.cell.take() {
                    self.put(&cell)?;
                }
            }
            "v" | "t" | "f" => {
                if let Some(cell) = &mut self.cell {
                    cell.inside = None;
                }
            }
            "rPh" => {
                if let Some(cell) = &mut self.cell {
                    cell.in_sound = false;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn put(&mut self, cell: &Cell) -> Result<(), Fault> {
        let text = match &cell.formula {
            _ if !cell.value.is_empty() => (self.value)(&cell.kind, cell.style, &cell.value),
            // No program has counted it yet. An empty text would read as an empty cell.
            Some(formula) if cell.kind != "str" => Some(format!("={formula}")),
            _ => None,
        };
        let text = text.unwrap_or_default();
        if !text.is_empty() || cell.formula.is_some() || !cell.is_placed {
            self.grid.used = self.grid.used.max(cell.column + 1);
        }
        if text.is_empty() {
            return Ok(());
        }
        let length = self.grid.rows.last().map_or(0, Vec::len);
        self.hold(cell.column + 1 - length, text.len())?;
        if let Some(row) = self.grid.rows.last_mut() {
            row.resize(cell.column, String::new());
            row.push(text);
        }
        if cell.is_raised || (self.is_raised)(&cell.kind, cell.style, &cell.value) {
            let row = self.grid.rows.len().saturating_sub(1);
            self.grid.raised.insert((row, cell.column));
        }
        Ok(())
    }

    /// Write a merged cell into each of its rows.
    fn spread(&mut self) -> Result<(), Fault> {
        for merged in self.grid.merged.clone() {
            let first = self
                .grid
                .rows
                .get(merged.top)
                .and_then(|row| row.get(merged.left));
            let Some(text) = first.filter(|text| !text.is_empty()).cloned() else {
                continue;
            };
            let last = merged.bottom.min(self.grid.rows.len().saturating_sub(1));
            let is_raised = self.grid.raised.contains(&(merged.top, merged.left));
            for row in merged.top + 1..=last {
                if is_raised {
                    self.grid.raised.insert((row, merged.left));
                }
                self.hold(merged.left + 1, text.len())?;
                let Some(row) = self.grid.rows.get_mut(row) else {
                    break;
                };
                if row.len() <= merged.left {
                    row.resize(merged.left + 1, String::new());
                }
                if let Some(cell) = row.get_mut(merged.left) {
                    cell.clone_from(&text);
                }
            }
        }
        Ok(())
    }
}

/// Whether an element raises or lowers the text that it is about.
pub(super) fn is_off_line(element: &BytesStart<'_>) -> bool {
    matches!(
        attribute(element, "val").as_deref(),
        Some("superscript" | "subscript")
    )
}

/// Read a sheet. `value` makes the text of a cell from its kind, its style and what is written, and
/// `is_raised` says of the same whether some of the text is raised or lowered.
pub(super) fn read(
    text: &str,
    part: &str,
    value: impl Fn(&str, usize, &str) -> Option<String>,
    is_raised: impl Fn(&str, usize, &str) -> bool,
) -> Result<Grid, Fault> {
    let mut reading = Reading {
        part,
        value,
        is_raised,
        grid: Grid::default(),
        counter: Counter::default(),
        cell: None,
        in_data: false,
        held: 0,
        text: 0,
    };
    walk(text, part, |event, _| {
        match event {
            Event::Start(element) => reading.begin(element)?,
            Event::Empty(element) => {
                reading.begin(element)?;
                reading.end(element.local_name().as_ref())?;
            }
            Event::End(element) => reading.end(element.local_name().as_ref())?,
            _ => {
                if let Some(cell) = &mut reading.cell {
                    match cell.inside {
                        Some(Inside::Value) => add_text(&mut cell.value, event, part)?,
                        Some(Inside::Formula) => {
                            let formula = cell.formula.get_or_insert_default();
                            add_text(formula, event, part)?;
                        }
                        None => {}
                    }
                }
            }
        }
        Ok(())
    })?;
    reading.spread()?;
    let mut grid = reading.grid;
    grid.held = reading.held;
    while grid.rows.last().is_some_and(Vec::is_empty) {
        grid.rows.pop();
    }
    Ok(grid)
}
