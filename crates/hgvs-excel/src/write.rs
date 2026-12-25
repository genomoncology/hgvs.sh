//! Adding cells to the XML of a sheet, with every other byte left as it is.

use super::{
    Fault, MAX_COLUMNS,
    date::Shown,
    letters,
    sheet::{Counter, place, style},
    workbook::code,
    xml::{attribute, escaped, is_name, rewritten, walk},
};
use quick_xml::events::{BytesStart, Event};
use std::ops::Range;

/// The longest text that Excel takes in a cell.
const MAX_CELL: usize = 32_767;

/// Whether a sheet can have this many columns.
pub(super) fn check_columns(count: usize) -> Result<(), Fault> {
    if count > MAX_COLUMNS {
        return Err(Fault::new(
            "The sheet has no free columns to the right of its table. Copy the table into a sheet of its own.",
        ));
    }
    Ok(())
}

/// The new cells, and where they go.
pub(super) struct Ours<'a> {
    pub(super) first: usize,
    pub(super) header: usize,
    pub(super) cells: &'a [Vec<String>],
    pub(super) numbers: &'a [usize],
    /// What the format of each cell style shows.
    pub(super) formats: &'a [Shown],
}

fn is_number(text: &str) -> bool {
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|sign| sign.is_ascii_digit());
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    text.len() <= 24
        && whole.len() <= 15
        && is_digits(whole)
        && is_digits(part)
        && (whole == "0" || !whole.starts_with('0'))
}

/// A text that fits into a cell, with a sign at its end if some of it is missing.
pub(super) fn shortened(text: &str) -> String {
    if text.encode_utf16().count() <= MAX_CELL {
        return text.to_owned();
    }
    let mut left = MAX_CELL - 1;
    let fits = |sign: &char| {
        let rest = left.checked_sub(sign.len_utf16());
        left = rest.unwrap_or_default();
        rest.is_some()
    };
    let mut short: String = text.chars().take_while(fits).collect();
    short.push('…');
    short
}

/// A text as Excel takes it. A code such as `_x000D_` that is meant as it stands gets one itself.
fn cell_text(text: &str) -> String {
    let mut out = String::new();
    for (at, sign) in text.char_indices() {
        let rest = text.get(at..).unwrap_or_default();
        if sign == '_' && code(rest).is_some() {
            out.push_str("_x005F");
        }
        out.push(sign);
    }
    escaped(&out)
}

/// What stands in front of the names of a sheet's elements, such as `x:`.
fn prefix(element: &BytesStart<'_>, part: &str) -> Result<String, Fault> {
    let name = element.name();
    let name = name.as_ref();
    let Some((prefix, _)) = name.rsplit_once(':') else {
        return Ok(String::new());
    };
    if !is_name(prefix, false) {
        return Err(Fault::damaged(part));
    }
    Ok(format!("{prefix}:"))
}

/// Pieces of the text to replace, in their order.
struct Edit<'x> {
    text: &'x str,
    out: String,
    done: usize,
}

impl Edit<'_> {
    fn replace(&mut self, place: Range<usize>, with: &str) {
        self.out
            .push_str(self.text.get(self.done..place.start).unwrap_or_default());
        self.out.push_str(with);
        self.done = place.end;
    }

    fn insert(&mut self, at: usize, what: &str) {
        self.replace(at..at, what);
    }
}

/// A row while its cells go by.
struct Row {
    number: usize,
    /// How many of our cells are written.
    written: usize,
    /// The style of the last cell with something in it.
    style: Option<usize>,
}

struct Writing<'a, 'x> {
    ours: &'a Ours<'a>,
    edit: Edit<'x>,
    counter: Counter,
    row: Option<Row>,
    /// The rows of ours that are done.
    rows: usize,
    prefix: String,
    /// An empty cell where one of ours goes, up to its end.
    replaced: Option<usize>,
    /// The style of the cell that goes by.
    passing: Option<usize>,
}

impl Writing<'_, '_> {
    fn count(&self, row: usize) -> usize {
        self.ours.cells.get(row).map_or(0, Vec::len)
    }

    fn cell(&self, row: usize, at: usize, style: Option<usize>) -> String {
        let text = self.ours.cells.get(row).and_then(|row| row.get(at));
        let text = text.map_or("", String::as_str);
        let place = format!("{}{}", letters(self.ours.first + at), row + 1);
        let format = style.and_then(|style| self.ours.formats.get(style));
        // In a cell with the format of a date, a number would show as one.
        let is_general = matches!(format, None | Some(Shown::General));
        let style = style
            .map(|style| format!(" s=\"{style}\""))
            .unwrap_or_default();
        let x = &self.prefix;
        if text.is_empty() {
            // Only a cell that was there already is written without a text.
            return if style.is_empty() {
                String::new()
            } else {
                format!("<{x}c r=\"{place}\"{style}/>")
            };
        }
        if is_general && self.ours.numbers.contains(&at) && is_number(text) {
            return format!("<{x}c r=\"{place}\"{style}><{x}v>{text}</{x}v></{x}c>");
        }
        let text = shortened(text);
        let is_trimmed = text.trim() == text && !text.contains('\n');
        let space = if is_trimmed {
            ""
        } else {
            " xml:space=\"preserve\""
        };
        format!(
            "<{x}c r=\"{place}\"{style} t=\"inlineStr\"><{x}is><{x}t{space}>{}</{x}t></{x}is></{x}c>",
            cell_text(&text)
        )
    }

    /// Our cells of the row that goes by, up to one of them.
    fn cells_to(&mut self, stop: usize) -> String {
        let Some(mut row) = self.row.take() else {
            return String::new();
        };
        let stop = stop.min(self.count(row.number));
        let style = row.style.filter(|_| row.number == self.ours.header);
        let cells: String = (row.written..stop)
            .map(|at| self.cell(row.number, at, style))
            .collect();
        row.written = row.written.max(stop);
        self.row = Some(row);
        cells
    }

    /// Rows of ours that the file doesn't have, up to one that it has.
    fn rows_to(&mut self, stop: usize) -> String {
        let x = self.prefix.clone();
        let mut all = String::new();
        for row in self.rows..stop.min(self.ours.cells.len()) {
            let count = self.count(row);
            let cells: String = (0..count).map(|at| self.cell(row, at, None)).collect();
            if !cells.is_empty() {
                all += &format!("<{x}row r=\"{}\">{cells}</{x}row>", row + 1);
            }
        }
        self.rows = self.rows.max(stop);
        all
    }

    fn begin_row(
        &mut self,
        element: &BytesStart<'_>,
        is_empty: bool,
        place: Range<usize>,
        part: &str,
    ) -> Result<(), Fault> {
        self.prefix = prefix(element, part)?;
        let number = self.counter.row(element, part)?;
        let before = self.rows_to(number);
        self.edit.insert(place.start, &before);
        self.rows = number + 1;
        self.row = Some(Row {
            number,
            written: 0,
            style: None,
        });
        if self.count(number) > 0 {
            // `spans` only helps a program to read faster, and it wouldn't be true any more.
            let mut text = rewritten(element, false, &[("spans", None)], part)?;
            if is_empty {
                text += &self.cells_to(usize::MAX);
                text += &format!("</{}row>", self.prefix);
            }
            self.edit.replace(place, &text);
        }
        if is_empty {
            self.row = None;
        }
        Ok(())
    }

    fn begin_cell(
        &mut self,
        element: &BytesStart<'_>,
        place: &Range<usize>,
        part: &str,
    ) -> Result<(), Fault> {
        let (column, _) = self.counter.cell(element, part)?;
        let style = style(element);
        self.passing = style;
        let Some(row) = self.row.as_ref().map(|row| row.number) else {
            return Ok(());
        };
        let Some(at) = column
            .checked_sub(self.ours.first)
            .filter(|_| self.count(row) > 0)
        else {
            return Ok(());
        };
        let before = self.cells_to(at);
        self.edit.insert(place.start, &before);
        if at < self.count(row) {
            let cell = self.cell(row, at, style);
            if let Some(row) = &mut self.row {
                row.written = at + 1;
            }
            self.edit.insert(place.start, &cell);
            self.replaced = Some(place.start);
        }
        Ok(())
    }

    fn end_cell(&mut self, place: &Range<usize>) {
        if let Some(start) = self.replaced.take() {
            self.edit.done = self.edit.done.max(start).max(place.end);
        }
        self.passing = None;
    }

    fn end_row(&mut self, at: usize) {
        let cells = self.cells_to(usize::MAX);
        self.edit.insert(at, &cells);
        self.row = None;
    }
}

impl Ours<'_> {
    fn count(&self) -> usize {
        self.cells.iter().map(Vec::len).max().unwrap_or_default()
    }

    /// The range of a sheet, made wide enough for our cells.
    fn wider(&self, range: &str) -> Option<String> {
        let (from, to) = range.split_once(':').unwrap_or((range, range));
        let ((left, top), (right, bottom)) = (place(from)?, place(to)?);
        let filled = |row: &Vec<String>| !row.is_empty();
        let first = self.cells.iter().position(filled)?;
        let last = self.cells.iter().rposition(filled)?;
        let right = right.max(self.first + self.count() - 1);
        Some(format!(
            "{}{}:{}{}",
            letters(left.min(self.first)),
            top.min(first) + 1,
            letters(right),
            bottom.max(last) + 1
        ))
    }

    /// A hidden range of columns with ours taken out of it, so that ours show.
    fn shown(&self, element: &BytesStart<'_>, part: &str) -> Result<Option<String>, Fault> {
        if !matches!(attribute(element, "hidden").as_deref(), Some("1" | "true")) {
            return Ok(None);
        }
        let read = |name| attribute(element, name)?.parse::<usize>().ok();
        let (Some(min), Some(max)) = (read("min"), read("max")) else {
            return Ok(None);
        };
        let (first, last) = (self.first + 1, self.first + self.count());
        if min > last || max < first {
            return Ok(None);
        }
        let piece = |from: usize, to: usize, hidden: Option<String>| -> Result<String, Fault> {
            if from > to {
                return Ok(String::new());
            }
            let changes = [
                ("min", Some(from.to_string())),
                ("max", Some(to.to_string())),
                ("hidden", hidden),
            ];
            rewritten(element, true, &changes, part)
        };
        let yes = || Some("1".to_owned());
        Ok(Some(format!(
            "{}{}{}",
            piece(min, max.min(first - 1), yes())?,
            piece(min.max(first), max.min(last), None)?,
            piece(min.max(last + 1), max, yes())?
        )))
    }

    /// The XML of the sheet with our cells in it.
    pub(super) fn put_into(&self, text: &str, part: &str) -> Result<String, Fault> {
        check_columns(self.first + self.count())?;
        let mut writing = Writing {
            ours: self,
            edit: Edit {
                text,
                out: String::with_capacity(text.len() * 2),
                done: 0,
            },
            counter: Counter::default(),
            row: None,
            rows: 0,
            prefix: String::new(),
            replaced: None,
            passing: None,
        };
        let mut in_data = false;
        walk(text, part, |event, place| {
            match event {
                Event::Start(element) | Event::Empty(element) => {
                    let is_empty = matches!(event, Event::Empty(_));
                    match element.local_name().as_ref() {
                        "sheetData" => in_data = !is_empty,
                        "dimension" => {
                            let range = attribute(element, "ref");
                            if let Some(range) = range.and_then(|range| self.wider(&range)) {
                                let piece =
                                    rewritten(element, is_empty, &[("ref", Some(range))], part)?;
                                writing.edit.replace(place, &piece);
                            }
                        }
                        "col" => {
                            if let Some(columns) = self.shown(element, part)? {
                                writing.edit.replace(place, &columns);
                            }
                        }
                        "row" if in_data => {
                            writing.begin_row(element, is_empty, place, part)?;
                        }
                        "c" if in_data => {
                            writing.begin_cell(element, &place, part)?;
                            if is_empty {
                                writing.end_cell(&place);
                            }
                        }
                        "v" | "is" if in_data => {
                            if let Some(row) = &mut writing.row {
                                row.style = writing.passing;
                            }
                        }
                        _ => {}
                    }
                }
                Event::End(element) if in_data => match element.local_name().as_ref() {
                    "c" => writing.end_cell(&place),
                    "row" => writing.end_row(place.start),
                    "sheetData" => {
                        in_data = false;
                        let rows = writing.rows_to(usize::MAX);
                        writing.edit.insert(place.start, &rows);
                    }
                    _ => {}
                },
                _ => {}
            }
            Ok(())
        })?;
        let end = text.len();
        writing.edit.insert(end, "");
        Ok(writing.edit.out)
    }
}
