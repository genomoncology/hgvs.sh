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

/// Each by its heading, its number or its letter, or by its place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct OfColumns {
    gene: Option<OfColumn>,
    transcript: Option<OfColumn>,
    dna: Option<OfColumn>,
    protein: Option<OfColumn>,
    class: Option<OfColumn>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
enum OfColumn {
    /// Its number, counted from 1. No heading is taken for one.
    Place(usize),
    Name(String),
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
            let mut places = BTreeMap::new();
            let mut name = |of: Use, column: Option<OfColumn>| match column? {
                OfColumn::Name(name) => Some(name),
                OfColumn::Place(number) => {
                    places.insert(of, number);
                    None
                }
            };
            let columns = Choice {
                gene: name(Use::Gene, of.columns.gene),
                transcript: name(Use::Transcript, of.columns.transcript),
                dna: name(Use::Dna, of.columns.dna),
                protein: name(Use::Protein, of.columns.protein),
                class: name(Use::Class, of.columns.class),
                header_row: of.header_row,
                places,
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
    /// How many of its cells hold a DNA change or place, or protein changes, star names or rs numbers if it has none. A hidden sheet is read only if somebody takes it.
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
    /// Whether something of it is sent. The table's own classification is only compared, and what is `checked` is only checked.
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
#[serde(rename_all = "camelCase")]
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
    /// Texts with a star name such as `CYP2C9*3`.
    pub star_names: usize,
    /// Different rs numbers, alone or beside a change.
    pub numbers: usize,
    pub later: Later,
    /// Whether the table or a person names the genome build, so that it goes too.
    #[serde(skip)]
    pub(super) has_build: bool,
}

/// What can follow.
#[derive(Clone, Copy, Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Later {
    /// The most texts that can follow.
    pub at_most: usize,
    pub frequencies: usize,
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

/// One of the texts counted by the question, on the build where it will be asked.
#[derive(Debug, Serialize)]
pub struct Pending<'a> {
    pub assembly: &'a str,
    pub text: &'a str,
}

/// What to say to a person before anything is sent, and whether anything is left to ask.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// Whether nothing at all is left to ask.
    pub is_done: bool,
    /// How many variants go out first. What failed goes again.
    pub texts: usize,
    /// What goes to the service, and what can follow.
    pub says: Vec<String>,
    /// A name that is in the first sentence, as an example.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub such_as: Option<String>,
    pub tables: Vec<AboutColumns>,
}

/// What a person has to know about the columns of one table.
#[derive(Debug, Serialize)]
pub struct AboutColumns {
    /// What each column is called, by its number.
    pub called: BTreeMap<usize, String>,
    /// Some columns, and what becomes of them.
    pub stays: Vec<(String, String)>,
}

impl Question {
    pub(super) fn new(plan: &Plan<'_>, is_done: bool, to: &str) -> Self {
        let sent = &plan.to_send;
        let is_asked = !is_done && plan.fault.is_none();
        let example = sent.names.first();
        let example = example.or(sent.next.as_ref().map(|(_, name)| name));
        let tables = plan.tables.iter().map(|table| AboutColumns {
            called: table.names(),
            stays: table.stays(),
        });
        Self {
            is_done,
            texts: sent.texts,
            says: if is_asked { plan.says(to) } else { Vec::new() },
            such_as: example.filter(|_| is_asked).cloned(),
            tables: tables.collect(),
        }
    }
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
    let is_known = !taken.columns.is_empty()
        || matches!(
            taken.refusal.as_ref().and_then(|r| r.missing),
            Some(table::Missing::Star { .. })
        );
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
                is_sent: !matches!(of, Use::Class | Use::Checked),
            })
            .collect(),
    }
}

impl From<ToSend> for Sent {
    fn from(all: ToSend) -> Self {
        let later = all.later;
        Self {
            names: Vec::new(),
            has_build: false,
            next: None,
            texts: all.texts,
            genes: all.genes,
            transcripts: all.transcripts,
            changes: all.changes,
            places: all.places,
            star_names: all.star_names,
            numbers: all.numbers,
            later: Later {
                at_most: later.at_most(),
                frequencies: later.frequencies,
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
        let to_send = fault.as_ref().map_or(to_send, |_| ToSend::default());
        let mut to_send = Sent::from(to_send);
        to_send.has_build = questions.about_tables().any(|(_, _, is_said)| is_said);
        Self {
            tables: tables
                .map(|taken| one_table(sheet, taken, is_book))
                .collect(),
            sheets,
            hidden_rows,
            to_send,
            fault,
            no_room,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Choice, Choices, Questions, Sheet, Sheets, Tab, Use, Wish};

    fn tsv(text: &[u8]) -> Sheet {
        let mut sheet = Sheet::read(text.to_vec(), b'\t').unwrap();
        sheet.look(usize::MAX);
        sheet
    }

    #[test]
    fn rs_only_columns_report_rs_use_and_dna_column_follows_content() {
        let rs_sheet = tsv(b"Marker\tNote\nrs113488022\ta\nRS334\tb\n");
        let rs_q = Questions::read(&rs_sheet, &Choices::Whole(Wish::default()), "GRCh38");
        let cols: Vec<_> = rs_q.tables(&rs_sheet).next().unwrap().columns;
        assert_eq!(cols, vec![(Use::Rs, "Marker", 1)]);
        assert_eq!(serde_json::to_value(Use::Rs).unwrap(), "rs");

        // Explicit dna choice on a sparse rs column still labels it rs.
        let sparse = tsv(b"Col1\tNote\nrs113488022\ta\nsee text\tb\n");
        let wish = Wish {
            columns: Choice {
                dna: Some("Col1".into()),
                ..Choice::default()
            },
            ..Wish::default()
        };
        let sparse_q = Questions::read(&sparse, &Choices::Whole(wish.clone()), "GRCh38");
        assert_eq!(
            sparse_q.tables(&sparse).next().unwrap().columns,
            vec![(Use::Rs, "Col1", 1)]
        );

        // Explicit dna choice on a mixed DNA + rs column keeps dna.
        let mixed = tsv(b"Gene\tCol1\nBRAF\tNM_004333.6:c.1799T>A\nBRAF\trs334\n");
        let mixed_q = Questions::read(&mixed, &Choices::Whole(wish), "GRCh38");
        assert_eq!(
            mixed_q.tables(&mixed).next().unwrap().columns,
            vec![(Use::Gene, "Gene", 1), (Use::Dna, "Col1", 2)]
        );
    }

    #[test]
    fn sheet_tabs_count_rs_only_sheets_without_changing_dna_sheet_counts() {
        let readme = tsv(b"About\nStudy summary\n");
        let snps = tsv(b"Marker\nrs113488022\nRS334\n");
        let changes =
            tsv(b"Gene\tcDNA\tProtein\nKRAS\tc.34G>A\tp.Gly12Ser\nKRAS\tc.35G>A\tp.Gly12Asp\n");
        let tabs = vec![
            Tab::new("README", false),
            Tab::new("SNPs", false),
            Tab::new("Variants", false),
            Tab::new("Hidden", true),
        ];
        let mut sheets = Sheets::new(tabs, None, "GRCh38").unwrap();
        sheets.take(0, readme, ());
        sheets.take(1, snps, ());
        sheets.take(2, changes, ());
        let (chosen, tabs) = sheets.finish().unwrap();
        assert_eq!(chosen.at, 2);
        assert_eq!(tabs[0].changes, Some(0));
        assert_eq!(tabs[1].changes, Some(2));
        assert_eq!(tabs[2].changes, Some(2));
        assert_eq!(tabs[3].changes, None);
    }

    #[test]
    fn star_name_columns_report_star_use_and_sheet_counts() {
        let star_sheet = tsv(b"Gene\tAllele\nCYP2C9\t*3\nTPMT\t*3A\n");
        let mut wish = Wish::default();
        wish.columns.dna = Some("Allele".into());
        let star_q = Questions::read(&star_sheet, &Choices::Whole(wish), "GRCh38");
        let cols: Vec<_> = star_q.tables(&star_sheet).next().unwrap().columns;
        assert_eq!(cols, vec![(Use::Gene, "Gene", 1), (Use::Star, "Allele", 2)]);
        assert_eq!(serde_json::to_value(Use::Star).unwrap(), "star");

        let replies = super::super::super::Replies::default();
        let to_send = star_q.to_send(&replies);
        assert_eq!(to_send.star_names, 2);
        assert_eq!(to_send.changes, 0);
        assert_eq!(to_send.genes, 0);
        let sent = super::Sent::from(to_send);
        let encoded = serde_json::to_value(&sent).unwrap();
        assert_eq!(encoded["starNames"], 2);
        assert_eq!(
            sent.says("hgvs.sh"),
            "2 variants go to hgvs.sh: 2 star names. Nothing else of your table is sent."
        );

        let readme = tsv(b"About\nStudy summary\n");
        let tabs = vec![Tab::new("README", false), Tab::new("PGx", false)];
        let mut sheets = Sheets::new(tabs, None, "GRCh38").unwrap();
        sheets.take(0, readme, ());
        sheets.take(1, star_sheet, ());
        let (chosen, tabs) = sheets.finish().unwrap();
        assert_eq!(chosen.at, 1);
        assert_eq!(tabs[0].changes, Some(0));
        assert_eq!(tabs[1].changes, Some(2));
    }
}
