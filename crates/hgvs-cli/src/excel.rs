//! An Excel file as the table of `hgvs table`: which sheet is taken, and what comes back.

use hgvs_excel::{Grid, Workbook, letters};
use hgvs_sh::table::{Filled, Finished, HEADINGS, NUMBERS, Questions, Sheet, Sheets, Tab};
use std::{collections::BTreeSet, path::Path};

/// What helps if a sheet can't take our columns.
const AS_TEXT: &str = " Or write the table as text, with -o and a name that ends in .tsv.";

/// Endings of files that only a spreadsheet program can write.
const ENDINGS: [&str; 7] = ["xlsx", "xlsm", "xltx", "xltm", "xls", "xlsb", "ods"];

fn ending(path: &Path) -> String {
    let ending = path.extension().unwrap_or_default();
    ending.to_string_lossy().to_lowercase()
}

/// Whether a file of this name would be a workbook.
pub(super) fn is_named_so(path: &Path) -> bool {
    ENDINGS.contains(&ending(path).as_str())
}

/// A sheet of a workbook, read as a table.
pub(super) struct Book {
    workbook: Workbook,
    taken: usize,
    grid: Grid,
    /// The other sheets.
    others: Vec<Tab>,
    /// Whether the table goes back into the workbook and not into a text.
    stays: bool,
}

/// What to say about a workbook before anything is asked.
pub(super) struct BookNote {
    pub(super) text: String,
    /// Whether it is about variants that aren't looked up.
    pub(super) is_missing: bool,
}

impl Book {
    /// Open a workbook and take a sheet. The file must be able to go where it is meant to.
    pub(super) fn open(
        bytes: Vec<u8>,
        wanted: Option<&str>,
        to: Option<&Path>,
        build: &str,
    ) -> Result<(Self, Sheet), String> {
        let workbook = Workbook::open(bytes).map_err(|fault| fault.to_string())?;
        let to_ending = to.map(ending).unwrap_or_default();
        let stays = to.is_some_and(is_named_so);
        if stays && to_ending != workbook.ending() {
            return Err(format!(
                "The new file is of the same kind as the one that was read, so name it .{}.",
                workbook.ending()
            ));
        }
        let delimiter = if to_ending == "csv" { b',' } else { b'\t' };
        let tabs = workbook.sheets().iter();
        let tabs = tabs.map(|sheet| Tab::new(&sheet.name, sheet.hidden));
        let mut sheets = Sheets::new(tabs.collect(), wanted, build)?;
        while let Some(at) = sheets.next_sheet() {
            let grid = workbook.read(at).map_err(|fault| {
                let help = if sheets.is_open() {
                    " Or name the sheet with the table with --sheet."
                } else {
                    ""
                };
                format!("{fault}{help}")
            })?;
            let name = workbook.sheets().get(at).map_or("", |sheet| &sheet.name);
            let sheet = Sheet::from_cells(name, &grid.rows, &grid.raised, delimiter);
            if let Ok(mut sheet) = sheet {
                while sheet.look(usize::MAX) {}
                sheets.take(at, sheet, grid);
            }
        }
        let (chosen, mut tabs) = sheets.finish()?;
        if let Some(own) = tabs.get(chosen.at).map(|tab| tab.name.clone()) {
            tabs.retain(|tab| tab.name != own);
        }
        let book = Self {
            workbook,
            taken: chosen.at,
            grid: chosen.kept,
            others: tabs,
            stays,
        };
        Ok((book, chosen.sheet))
    }

    /// The name of the sheet that was taken.
    pub(super) fn name(&self) -> &str {
        let sheet = self.workbook.sheets().get(self.taken);
        sheet.map_or("", |sheet| &sheet.name)
    }

    /// What a person may not have seen: other sheets with variants, and hidden rows.
    pub(super) fn notes(&self, questions: &Questions) -> Vec<BookNote> {
        let mut notes = Vec::new();
        let mut says = |text, is_missing| notes.push(BookNote { text, is_missing });
        let sheet = self.workbook.sheets().get(self.taken);
        if let Some(sheet) = sheet.filter(|sheet| sheet.hidden) {
            says(
                format!("Sheet '{}' is hidden in the file.", sheet.name),
                false,
            );
        }
        for tab in &self.others {
            let (name, count) = (&tab.name, tab.changes.unwrap_or_default());
            if count == 0 {
                continue;
            }
            let cells = if count == 1 { "cell" } else { "cells" };
            let is_word = name.chars().all(char::is_alphanumeric);
            let quote = if is_word { "" } else { "'" };
            says(
                format!(
                    "Sheet '{name}' also holds DNA changes, in {count} {cells}. Take it with --sheet {quote}{name}{quote}."
                ),
                true,
            );
        }
        match questions.count_with_variant(&self.grid.hidden) {
            0 => {}
            1 => says(
                "1 row with a variant is hidden, and it was looked up too.".to_owned(),
                false,
            ),
            count => says(
                format!("{count} rows with a variant are hidden, and they were looked up too."),
                false,
            ),
        }
        notes
    }

    /// Whether our columns fit into the sheet, so that nobody looks up a table in vain.
    pub(super) fn check_room(&self, questions: &Questions) -> Result<(), String> {
        if !self.stays {
            return Ok(());
        }
        let mut rows: BTreeSet<_> = questions.rows().map(|(row, _)| row - 1).collect();
        rows.insert(questions.header_row() - 1);
        let room = self
            .workbook
            .check_room(self.taken, &self.grid, &rows, HEADINGS.len());
        room.map_err(|fault| format!("{fault}{AS_TEXT}"))
    }

    /// The finished table: the same workbook, or a text if it goes into one.
    pub(super) fn finish(
        &self,
        filled: Filled,
        questions: &Questions,
        sheet: &Sheet,
    ) -> Result<Finished, String> {
        if !self.stays {
            return Ok(filled.as_text(sheet));
        }
        let header = questions.header_row() - 1;
        let made =
            self.workbook
                .with_columns(self.taken, &self.grid, header, &filled.cells, &NUMBERS);
        let (bytes, rows) = made.map_err(|fault| format!("{fault}{AS_TEXT}"))?;
        Ok(filled.as_book(bytes, rows))
    }
}

/// How a person finds a column: by its number, or in a workbook by its letters.
pub(super) fn column(number: usize, book: Option<&Book>) -> String {
    match book {
        Some(_) => letters(number - 1),
        None => number.to_string(),
    }
}
