//! Reads a table of variants, asks for them by name and gives the same table back with new columns.
//!
//! Two promises hold it together. Whatever we chose ourselves stands in the row, so that no wrong
//! variant is silent. And every row that came in goes out, in its place and with its own bytes.
//! The caller opens the file, asks the service and knows the day, so the command and a web page
//! run the same code.

mod alleles;
mod answer;
mod beside;
mod builds;
mod columns;
mod correct;
mod cut;
mod facts;
mod genes;
mod grammar;
mod hidden;
mod lookup;
mod note;
mod place;
#[doc(hidden)]
pub use place::{Address, address};
mod questions;
mod reading;
mod remarks;
mod same_protein;
#[cfg(feature = "excel")]
#[doc(hidden)]
pub mod session;
#[cfg(feature = "excel")]
pub use session::{
    Correction, Saved,
    plan::Plan,
    results::{Difference, OneReason, OneRow, Rows, Summary, Which},
};
mod sheet;
mod sheets;
mod short;
mod verdict;
mod whose;

pub use answer::{Answer, Compared, Filled, Filling, Finished, Status, Tally};
pub use beside::{AboutColumn, Holds, LeftOut, Marks};
pub use columns::Choice;
pub(super) use grammar::typed_protein;
pub use lookup::{Asker, Later, Need, Replies, Stage, ToSend};
pub use note::{Note, Reason, Settles};
pub use questions::{Asked, Questions, Taken, Use};
pub use reading::{Choices, Reading, Wish, is_read};
pub use remarks::Remark;
pub use sheet::Sheet;
pub use sheets::{Chosen, Sheets, Tab};

/// The headings of the new columns.
pub const HEADINGS: [&str; 13] = [
    "hgvs_status",
    "hgvs_note",
    "hgvs_read_as",
    "hgvs_gene",
    "hgvs_c",
    "hgvs_p",
    "hgvs_g",
    "clinvar_id",
    "clinvar_class",
    "clinvar_stars",
    "clinvar_differs",
    "gnomad_frequency",
    "hgvs_data",
];

/// The new columns that hold numbers, counted from 0: ClinVar's ID, its stars and the frequency.
pub const NUMBERS: [usize; 3] = [7, 9, 11];

/// What a person has to add before a table can be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The gene or the transcript, which no row names.
    Gene,
    /// The column with the changes.
    Changes,
    /// The column number with star names and the row index of its heading.
    Star {
        /// Column number, starting at one.
        number: usize,
        /// Index of the heading row, starting at zero.
        header: usize,
    },
    /// The genome build, because a title or another column names this one and another would be read.
    Assembly(&'static str),
    /// This genome build, because the column that would be read is on it.
    ColumnAssembly(&'static str),
}

/// Why a table can't be read. Nothing was sent then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The reason as a sentence.
    pub message: String,
    /// What would help, if it is one of these.
    pub missing: Option<Missing>,
}

impl Refusal {
    /// What stands at each row of a table that can't be read.
    fn reason(&self) -> Reason {
        match self.missing {
            Some(Missing::Gene) => Reason::NoGene,
            Some(Missing::Assembly(_) | Missing::ColumnAssembly(_)) => Reason::Build,
            Some(Missing::Changes | Missing::Star { .. }) | None => Reason::Columns,
        }
    }
}

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self {
            message,
            missing: None,
        }
    }
}

/// Whether a cell says in one of the usual ways that there is nothing.
fn is_nothing(cell: &str) -> bool {
    const WORDS: [&str; 15] = [
        "",
        "-",
        "--",
        "–",
        "—",
        ".",
        "/",
        "na",
        "n/a",
        "nd",
        "none",
        "wt",
        "wild type",
        "wild-type",
        "negative",
    ];
    WORDS.contains(&hidden::plain(cell).trim().to_lowercase().as_str())
}
