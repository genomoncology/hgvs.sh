//! Reads the sheets of an Excel file as text, and adds columns to the same file.
//!
//! Bytes go in and bytes come out. Nothing here opens a file, a link or a connection, so the
//! command and a web page run the same code. Every part of the file but the one sheet stays as it
//! was, byte for byte, and in that sheet only cells are added. A file that asks for too much memory,
//! points outside of itself or defines XML entities is refused.

mod date;
mod package;
mod sheet;
mod workbook;
mod write;
mod xml;

pub use date::civil;
pub use sheet::Grid;
pub use workbook::{Making, SheetName, Workbook};

/// The most columns that a sheet can have.
const MAX_COLUMNS: usize = 16_384;

/// Why a file can't be read, as sentences for the person who gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault(String);

impl Fault {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    fn damaged(part: &str) -> Self {
        Self(format!(
            "The Excel file is damaged: {part} can't be read. Open it in Excel, save it again, and try that file."
        ))
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fault {}

/// The letters of a column that is counted from 0, as Excel shows them.
pub fn letters(column: usize) -> String {
    let mut left = column + 1;
    let mut letters = Vec::new();
    while left > 0 {
        let letter = u8::try_from((left - 1) % 26).unwrap_or_default();
        letters.push(char::from(b'A' + letter));
        left = (left - 1) / 26;
    }
    letters.iter().rev().collect()
}
