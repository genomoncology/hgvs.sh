//! What a person chooses for each table, and what would be sent then.

use super::super::super::excel::letters;
use super::super::super::table::{
    self, Asker, Choice, Questions, Sheet, Tab, Taken, ToSend, Use, Wish, is_read,
};
use super::{Fault, missing};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How many rows of each table a plan shows.
const SHOWN: usize = 5;

/// What a person chose. Whatever is left out is read from the table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Choices {
    /// A sheet by its name or its number, for an Excel file.
    pub(super) sheet: Option<String>,
    /// For each table in the sheet, in their order.
    tables: Vec<Option<OfTable>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct OfTable {
    columns: OfColumns,
    header_row: Option<usize>,
    on: Option<String>,
    assembly: Option<String>,
}

/// Each by its heading, its number or its letter.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct OfColumns {
    gene: Option<String>,
    transcript: Option<String>,
    dna: Option<String>,
    protein: Option<String>,
    class: Option<String>,
}

pub(super) fn check_build(build: &str) -> Result<(), Fault> {
    if is_read(build) {
        return Ok(());
    }
    let message = format!("'{build}' is no genome build here. Choose GRCh37 or GRCh38.");
    Err(Fault::new("bad_choice", &message))
}

impl Choices {
    /// The same in the words of the shared rules.
    pub(super) fn wishes(&self) -> Result<table::Choices, Fault> {
        let mut wishes = BTreeMap::new();
        for (at, of) in self.tables.iter().enumerate() {
            let Some(of) = of.clone() else {
                continue;
            };
            if let Some(build) = &of.assembly {
                check_build(build)?;
            }
            let columns = of.columns;
            let columns = Choice {
                gene: columns.gene,
                transcript: columns.transcript,
                dna: columns.dna,
                protein: columns.protein,
                class: columns.class,
                header_row: of.header_row,
                ..Choice::default()
            };
            let wish = Wish {
                columns,
                on: of.on,
                assembly: of.assembly,
                configured: false,
            };
            wishes.insert(at, wish);
        }
        Ok(table::Choices::Each(wishes))
    }
}

/// A sheet of an Excel file.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OneSheet<'a> {
    pub name: &'a str,
    pub is_hidden: bool,
    /// Whether it is the one that is read.
    pub is_taken: bool,
    /// How many of its cells hold a DNA change. A hidden sheet is read only if somebody takes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes: Option<usize>,
}

pub(super) fn sheets(tabs: &[Tab], taken: usize) -> Vec<OneSheet<'_>> {
    let tabs = tabs.iter().enumerate();
    tabs.map(|(at, tab)| OneSheet {
        name: &tab.name,
        is_hidden: tab.is_hidden,
        is_taken: at == taken,
        changes: tab.changes,
    })
    .collect()
}

/// A column by its heading, and as a person finds it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Column<'a> {
    pub heading: &'a str,
    /// Its letters in Excel, and its number in a text.
    pub column: String,
    pub number: usize,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsedColumn<'a> {
    #[serde(rename = "use")]
    pub of: Use,
    #[serde(flatten)]
    pub column: Column<'a>,
    /// Whether something of it is sent. The table's own classification is only compared.
    pub is_sent: bool,
}

/// A column with variants that isn't looked up.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct LeftOutColumn<'a> {
    pub holds: table::Holds,
    #[serde(flatten)]
    pub column: Column<'a>,
}

/// What would be read from one table.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OneTable<'a> {
    /// Its first and its last row in the file, with what stands above its headings.
    pub from: usize,
    pub to: usize,
    pub header_row: usize,
    pub assembly: &'a str,
    pub columns: Vec<UsedColumn<'a>>,
    /// Columns that nothing is sent from.
    pub not_sent: Vec<Column<'a>>,
    /// Those of them that hold variants too.
    pub left_out: Vec<LeftOutColumn<'a>>,
    /// The first rows below the headings.
    pub rows: Vec<&'a [String]>,
    /// What a person has to choose before anything of it can be looked up, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// What would be sent.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Sent {
    /// Pending input texts, once per genome build. Later questions depend on service replies.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Something that can follow, with its genome build.
    #[serde(skip)]
    #[doc(hidden)]
    pub next: Option<(String, String)>,
    pub texts: usize,
    pub genes: usize,
    pub transcripts: usize,
    pub changes: usize,
    pub places: usize,
    pub later: Later,
}

/// What can follow.
#[derive(Clone, Copy, Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Later {
    /// The most texts that can follow. It is null if only the answers can tell.
    pub at_most: Option<usize>,
    pub frequencies: usize,
    pub other_transcripts: usize,
    pub other_build: usize,
}

/// Everything that is known before the first request.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Plan<'a> {
    pub sheets: Vec<OneSheet<'a>>,
    pub tables: Vec<OneTable<'a>>,
    /// Rows with a variant that the file hides. They are looked up too.
    pub hidden_rows: usize,
    pub to_send: Sent,
    /// Why nothing can be looked up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fault: Option<Fault>,
    /// Why our columns have no room in the sheet. The table can still be saved as text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_room: Option<Fault>,
}

/// How a person finds a column: by its number, or in a workbook by its letters.
pub(crate) fn place(number: usize, is_book: bool) -> String {
    if is_book {
        letters(number - 1)
    } else {
        number.to_string()
    }
}

fn one_table<'a>(sheet: &'a Sheet, taken: Taken<'a>, is_book: bool) -> OneTable<'a> {
    let column = |heading: &'a str, number: usize| Column {
        heading,
        number,
        column: place(number, is_book),
    };
    let headings = sheet.row(taken.header_row - 1);
    // A table that can't be read has no headings that we know of.
    let is_known = !taken.columns.is_empty();
    let others = headings.iter().enumerate().filter(|(at, _)| {
        let used = |(_, _, number): &(Use, &str, usize)| *number == at + 1;
        is_known && !taken.columns.iter().any(used)
    });
    let below = taken.header_row..taken.rows.end - 1;
    let refusal = taken.refusal.as_ref();
    OneTable {
        from: taken.rows.start,
        to: taken.rows.end - 1,
        header_row: taken.header_row,
        assembly: taken.build,
        not_sent: others
            .map(|(at, heading)| column(heading, at + 1))
            .collect(),
        left_out: taken
            .left_out
            .iter()
            .map(|one| LeftOutColumn {
                holds: one.holds,
                column: column(one.heading, one.number),
            })
            .collect(),
        rows: below.take(SHOWN).map(|row| sheet.row(row)).collect(),
        missing: refusal.and_then(missing),
        message: refusal.map(|refusal| refusal.advice(Asker::Page)),
        columns: taken
            .columns
            .into_iter()
            .map(|(of, heading, number)| UsedColumn {
                of,
                column: column(heading, number),
                is_sent: of != Use::Class,
            })
            .collect(),
    }
}

impl From<ToSend> for Sent {
    fn from(all: ToSend) -> Self {
        let later = all.later;
        let is_known = later.other_transcripts == 0;
        Self {
            names: Vec::new(),
            next: None,
            texts: all.texts,
            genes: all.genes,
            transcripts: all.transcripts,
            changes: all.changes,
            places: all.places,
            later: Later {
                at_most: is_known.then_some(later.frequencies + later.other_build),
                frequencies: later.frequencies,
                other_transcripts: later.other_transcripts,
                other_build: later.other_build,
            },
        }
    }
}

impl<'a> Plan<'a> {
    pub(super) fn new(
        sheets: Vec<OneSheet<'a>>,
        sheet: &'a Sheet,
        questions: &'a Questions,
        hidden_rows: usize,
        to_send: ToSend,
        fault: Option<Fault>,
        no_room: Option<Fault>,
    ) -> Self {
        let is_book = !sheets.is_empty();
        let tables = questions.tables(sheet);
        Self {
            tables: tables
                .map(|taken| one_table(sheet, taken, is_book))
                .collect(),
            sheets,
            hidden_rows,
            to_send: if fault.is_some() {
                ToSend::default().into()
            } else {
                to_send.into()
            },
            fault,
            no_room,
        }
    }
}
