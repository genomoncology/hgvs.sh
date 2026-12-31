//! Tables, with a stand-in service that says what a real one said when the tests of `hgvs table` were
//! recorded. The tables are those of the website's own tests, and the people in them are made up.

use super::stand_in::with;
use super::{App, Desk, KeyCode, Seen, Service};
use hgvs_loopback::{Action, Call};
use hgvs_sh::{
    Client, RetryPolicy, TableCommand, TableOptions,
    table::{Choice, Wish},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{LazyLock, atomic::Ordering},
    time::Duration,
};

static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    let text = include_str!("../../../tests/check_table/replies.json");
    serde_json::from_str(text).unwrap()
});

pub(super) const PEOPLE: &str = "Table S2. Variants of our patients\n\nPatient\tAge\tGene\tTranscript\tcDNA change\tProtein change\tACMG\tPhenotype\nP1 Ada Example\t41\tKRAS\tNM_004985.5\tc.34G>A\tp.(Gly12Ser)\tPathogenic\tfever, rash\nP2 Bob Example\t7\tBRCA2\tNM_000059.4\tc.68-7T>A\t\tVUS\tsaid \"no\"\nP3 Cyd Example\t63\tKRAS\t\tc.34T>A\t\tLikely pathogenic\tnone\nP4 Dan Example\t12\t\t\tunknown\t\t\t\n";

/// What the service said about each name, as it was recorded. It agrees with a change that isn't in
/// there, as if that were a usual one.
pub(super) fn answer(call: &Call) -> Action {
    let kinds = |kind: &str| -> BTreeMap<String, Value> {
        let rows = RECORDED[kind]["results"].as_array().unwrap().iter();
        rows.map(|row| (row["input"].as_str().unwrap().to_owned(), row.clone()))
            .collect()
    };
    let body = if call.path.ends_with("/info") {
        RECORDED["info"].clone()
    } else {
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let is_search = call.path.ends_with("/search");
        let kind = match is_search {
            true if asked["assembly"] == "GRCh37" => "on_grch37",
            true => "search",
            false => "annotate",
        };
        let usual = if is_search {
            "KRAS c.35G>A p.Gly12Asp"
        } else {
            "NC_000012.12:g.25245350C>T"
        };
        let known = kinds(kind);
        let mut reply = RECORDED[kind].clone();
        let names = asked["variants"].as_array().unwrap().iter();
        let row = |name: &Value| {
            let row = known.get(name.as_str().unwrap()).or(known.get(usual));
            let mut row = row.unwrap().clone();
            row["input"] = name.clone();
            row
        };
        reply["results"] = names.map(row).collect();
        if let Some(build) = asked["assembly"].as_str() {
            reply["assembly"] = json!(build);
        }
        reply
    };
    Action::Reply {
        status: 200,
        body: body.to_string(),
    }
}

pub(super) fn client(url: &str) -> Client {
    let policy = RetryPolicy {
        max_retries: 0,
        timeout: Duration::from_secs(20),
    };
    Client::new(url).unwrap().with_retry_policy(policy)
}

impl Desk {
    pub(super) fn table(&self, url: &str, path: &Path, width: u16, height: u16) -> Seen {
        let service = Service::new(Ok(client(url)), String::new(), false);
        let app = App::with_table(self.folder.clone(), path.to_owned(), service);
        Seen::new(app, width, height)
    }
}

const NO_GENE: &str = "Patient\tcDNA\tProtein\nP1\tc.34G>A\tp.Gly12Ser\nP2\tc.35G>A\tp.Gly12Asp\n";
pub(super) const PLACES: &str =
    "Patient\tVariant\nP1\tchr7:g.140453136A>T\nP2\tchr9:g.5073770G>T\n";
const TWO: &str = "Pathogenic variants\nSample\tGene\tCoding\tProtein\tn\nP1\tCFTR\tc.1521_1523delCTT\tp.(Phe508del)\t1\n\nVariants to look at\nSample\tProtein\tCoding\tExon\tGene\nP3\tp.Gly12Asp\tc.35G>A\t2\tKRAS\nP3\tp.Gly12Ser\tc.34G>A\t2\tKRAS\n";
pub(super) const OLD_NAME: &str =
    "Patient\tGene\tcDNA\tOld name\nP1\tKRAS\tc.34G>A\tc.35G>A\nP2\tKRAS\tc.35G>A\tc.34G>A\n";
/// The first line of the choices.
const BUILD: &str = "Genome build";
pub(super) const BOOK: &[u8] = include_bytes!("../../../tests/check_table/everything.xlsx");

pub(super) const SIZES: [(u16, u16); 2] = [(80, 24), (120, 40)];

/// So many rows with different changes.
fn long(rows: usize) -> String {
    let bases = [
        "A>C", "A>G", "A>T", "C>A", "C>G", "C>T", "G>A", "G>C", "G>T", "T>A", "T>C", "T>G",
    ];
    let row = |at: usize| {
        let change = bases[at % 12];
        format!("P{at},KRAS,NM_004985.5,c.{}{change},,\n", 1 + at / 12)
    };
    let head = "Patient,Gene,Transcript,cDNA,Protein,Phenotype\n";
    head.to_owned() + &(1..=rows).map(row).collect::<String>()
}

/// Try it at both sizes. Gives back what came to the service.
pub(super) fn both(
    name: &str,
    text: impl AsRef<[u8]> + Copy + Sync,
    look: impl Fn(&mut Seen, &Desk) + Sync,
) -> Vec<Vec<Call>> {
    let calls = SIZES.map(|(width, height)| {
        let desk = Desk::new();
        let path = desk.put(name, text);
        with(
            |_, call| answer(call),
            |url| look(&mut desk.table(url, &path, width, height), &desk),
        )
    });
    calls.into()
}

/// The variants that were asked for by their names.
pub(super) fn searched(calls: &[Call]) -> Vec<String> {
    let calls = calls.iter().filter(|call| call.path.ends_with("/search"));
    let bodies = calls.map(|call| serde_json::from_str::<Value>(&call.body).unwrap());
    bodies
        .flat_map(|body| body["variants"].as_array().unwrap().clone())
        .map(|name| name.as_str().unwrap().to_owned())
        .collect()
}

/// What `hgvs table` writes, with the same choices.
fn command(url: &str, path: &Path, wish: Wish) -> Vec<u8> {
    let out = path.with_file_name(format!(
        "command.{}",
        path.extension().unwrap().to_string_lossy()
    ));
    let options = TableOptions {
        wish,
        ..TableOptions::default()
    };
    let mut table = TableCommand::open(options, Some(path), Some(out.clone())).unwrap();
    table.annotate_with(&client(url), |_, _| {}).unwrap();
    table.write().unwrap();
    let bytes = fs::read(&out).unwrap();
    fs::remove_file(out).unwrap();
    bytes
}

impl Seen {
    /// Look everything up, from the choices on.
    pub(super) fn look(&mut self) -> &mut Self {
        self.keys(&[KeyCode::Enter, KeyCode::Char('y')])
    }

    /// The lines with any of these texts.
    pub(super) fn having(&self, text: &str) -> Vec<String> {
        let lines = self.lines().into_iter();
        lines
            .filter(|line| line.contains(text))
            .map(|line| line.trim().to_owned())
            .collect()
    }
}

/// The folder lists tables among the files. Enter opens one, and Esc leads back to it.
#[test]
fn a_table_opens_from_its_folder() {
    let desk = Desk::new();
    desk.put("a.vcf", super::vcf(&[], ""));
    for name in ["b.csv", "c.TSV", "d.xlsx", "e.jsonl", "f.xlsm", "g.ndjson"] {
        desk.put(name, "Gene,cDNA\nKRAS,c.34G>A\n");
    }
    desk.put("h.txt", "");
    let mut seen = desk.open(80, 24);
    seen.assert_has(&["0 folders, 1 VCF file, 6 tables", "1 other file"]);
    seen.press(KeyCode::Down);
    assert!(seen.marked().starts_with("b.csv"));
    seen.assert_has(&["A table. Enter reads it"]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["b.csv", "1 row", "DNA change", "cDNA"]);
    // There is no service here, and the table shows all the same what it holds.
    seen.assert_has(&["There is no service here."]);
    seen.press(KeyCode::Enter)
        .assert_lacks(&["Look variants up?"]);
    seen.press(KeyCode::Esc);
    assert!(seen.marked().starts_with("b.csv"));
    seen.press(KeyCode::Char('q'));
    assert_eq!(seen.app.quits, Some(0));
}

/// What isn't a table says why under the folder's list, and the next file opens.
#[test]
fn a_file_that_is_no_table_says_why() {
    let desk = Desk::new();
    let broken = desk.put("broken.xlsx", "PK\u{3}\u{4}nothing");
    desk.put("empty.csv", "");
    desk.put("good.csv", "Gene,cDNA\nKRAS,c.34G>A\n");
    for (width, height) in SIZES {
        let mut seen = desk.table("http://127.0.0.1:9", &broken, width, height);
        assert!(seen.marked().starts_with("broken.xlsx"));
        seen.assert_has(&["The Excel file"]);
        seen.keys(&[KeyCode::Down, KeyCode::Enter]);
        assert!(seen.marked().starts_with("empty.csv"));
        seen.assert_has(&["empty"]);
        seen.keys(&[KeyCode::Down, KeyCode::Enter])
            .assert_has(&["DNA change"]);
    }
}

/// Everything that is guessed says so, and nothing goes out before a yes to exactly that.
#[test]
fn it_says_what_is_which_column_and_what_goes_out_before_anything_does() {
    let calls = both("people.tsv", PEOPLE, |seen, _| {
        seen.assert_has(&["people.tsv", "4 rows"]);
        for (use_of, heading, sample) in [
            ("Gene  ", " Gene ", "KRAS"),
            ("Transcript", "Transcript ", "NM_004985.5"),
            ("DNA change", "cDNA change", "c.34G>A"),
            ("Protein change", "Protein change", "p.(Gly12Ser)"),
            ("Classification", "ACMG", "Pathogenic"),
        ] {
            let line = seen
                .having("guessed")
                .into_iter()
                .find(|line| line.starts_with(use_of));
            let line = line.unwrap_or_else(|| panic!("{use_of} in\n{}", seen.text()));
            assert!(line.contains(heading) && line.contains(sample), "{line}");
        }
        // Only the word has a color, and not the sample beside it.
        let cells = seen.terminal.backend().buffer().content().iter();
        let yellow = cells.filter(|cell| cell.fg == ratatui::style::Color::Yellow);
        let yellow: String = yellow.map(|cell| cell.symbol()).collect();
        assert!(
            yellow.replace("guessed", "").is_empty() && !yellow.is_empty(),
            "{yellow}"
        );
        assert_eq!(
            seen.having(BUILD)[0]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            format!("{BUILD} ‹ GRCh38 › guessed, the usual one")
        );
        assert!(seen.having("Headings in row")[0].contains('3'));
        seen.assert_has(&[
            "3 variants go to 127.0.0.1",
            "Patient, Age and Phenotype aren’t sent",
            "ACMG isn’t sent either",
        ]);
        seen.press(KeyCode::Enter);
        let said = seen
            .lines()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(said.contains("1 gene, 2 transcripts and 3 changes, such as NM_004985.5:c.34G>A p.(Gly12Ser). Nothing else of your table is sent."), "{said}");
        assert!(
            said.contains("up to 3 more questions about the same variants follow."),
            "{said}"
        );
        seen.press(KeyCode::Esc).assert_has(&[BUILD]);
        seen.press(KeyCode::Char('l'))
            .assert_has(&["Look variants up?"]);
        seen.press(KeyCode::Char('n')).assert_has(&[BUILD]);
    });
    assert!(calls.iter().all(Vec::is_empty), "{calls:?}");
}

/// An rs number beside a change goes out with it, so it's counted.
#[test]
fn it_says_that_an_rs_number_goes_out() {
    let desk = Desk::new();
    let file = desk.put(
        "numbers.tsv",
        "Gene\tcDNA\nKRAS\tc.34G>A rs121913530\nKRAS\tc.35G>A\n",
    );
    for (width, height) in SIZES {
        let mut seen = desk.table("http://127.0.0.1:9", &file, width, height);
        seen.press(KeyCode::Enter);
        let said = seen.lines().join(" ");
        let said: Vec<_> = said.split_whitespace().collect();
        let said = said.join(" ");
        assert!(
            said.contains("1 gene, 2 changes and 1 rs number, such as KRAS c.34G>A rs121913530."),
            "{said}"
        );
    }
}

/// The counts, the reasons and what differs are those of the website. Everything that goes out was
/// said before.
#[test]
fn the_result_counts_the_rows_and_groups_them_by_reason() {
    let calls = both("people.tsv", PEOPLE, |seen, _| {
        seen.look();
        seen.assert_has(&["2 OK   0 To check   2 Not read"]);
        assert_eq!(
            seen.having("The cell holds no change").len(),
            2,
            "the line, and what it says below"
        );
        seen.assert_has(&["Row 7, for example"]);
        seen.press(KeyCode::Enter)
            .assert_has(&["7    Not read", "unknown"]);
        seen.press(KeyCode::Enter).assert_has(&[
            "Row 7",
            "cDNA change        unknown",
            "Why to look at it",
            "The cell holds no change such as c.76A>T.",
            "Status             Not read",
            "P4 Dan Example",
        ]);
        seen.keys(&[KeyCode::Esc, KeyCode::Esc, KeyCode::Down]);
        seen.assert_has(&[
            "Row 6, for example: KRAS c.34T>A",
            "NM_004985.5, the default transcript of KRAS, has G there.",
        ]);
        // All rows, and one of them that is well.
        seen.keys(&[KeyCode::End, KeyCode::Enter]);
        seen.assert_has(&[
            "4    OK             KRAS NM_004985.5 c.34G>A p",
            "NM_004985.5:c.34G>A",
            "1 of 4",
        ]);
        seen.press(KeyCode::Enter).assert_has(&[
            "Row 4",
            "ClinVar 12584 for tumors: somatic_clinical_impact: Tier I - Strong (for",
            "Status             OK",
        ]);
        // The answer goes on below the note where the window is small.
        seen.press(KeyCode::PageDown).assert_has(&[
            "DNA change         NM_004985.5:c.34G>A",
            "ClinVar            Pathogenic",
        ]);
        seen.press(KeyCode::Right).assert_has(&["Row 5"]);
        seen.keys(&[KeyCode::Left, KeyCode::Left])
            .assert_has(&["Row 4"]);
    });
    for calls in calls {
        let names = [
            "NM_004985.5:c.34G>A p.(Gly12Ser)",
            "NM_000059.4:c.68-7T>A",
            "KRAS c.34T>A",
        ];
        assert_eq!(searched(&calls)[..3], names);
        for call in calls {
            for private in ["Example", "fever", "VUS", "people", "Pathogenic", "said"] {
                assert!(!call.body.contains(private), "{private}");
            }
        }
    }
}

#[test]
fn at_place_in_the_row_details() {
    let desk = Desk::new();
    let path = desk.put("changes.tsv", "Variant\nNM_001330214.1:c.782_783delinsAT\n");
    let data: Value =
        serde_json::from_str(include_str!("../../../../../conformance/at-place.json")).unwrap();
    with(
        |_, call| {
            let mut body = match call.path.as_str() {
                "/info" => data["info"].clone(),
                "/search" => data["search"]["GRCh38"].clone(),
                _ => data["annotate"]["GRCh38"].clone(),
            };
            if let Some(rows) = body["results"].as_array_mut() {
                rows.retain(|row| row["input"] == "NM_001330214.1:c.782_783delinsAT");
            }
            Action::Reply {
                status: 200,
                body: body.to_string(),
            }
        },
        |url| {
            let mut seen = desk.table(url, &path, 120, 40);
            seen.look()
                .keys(&[KeyCode::End, KeyCode::Enter, KeyCode::Enter]);
            seen.assert_has(&["ClinVar has a record at this place for NM_001330214.1:c.782T>A, a different change."]);
        },
    );
}

/// Both words stand side by side, and nothing says which one is right.
#[test]
fn what_differs_from_clinvar_shows_both_words() {
    both("people.tsv", PEOPLE, |seen, _| {
        seen.look().keys(&[KeyCode::Down, KeyCode::Down]);
        seen.assert_has(&[
            "Your table and ClinVar say something else",
            "That doesn’t tell which one is right.",
        ]);
        seen.press(KeyCode::Enter);
        let line = &seen.lines()[2];
        assert!(
            line.contains(" 5 ") && line.contains("VUS") && line.ends_with("Benign"),
            "{line}"
        );
        seen.assert_has(&["Your table: VUS", "ClinVar: Benign, 3 of 4 stars"]);
    });
}

/// A column can be another one, by a key, and back again.
#[test]
fn another_column_can_be_taken_and_given_back() {
    let calls = both("two.tsv", OLD_NAME, |seen, _| {
        seen.assert_has(&["Old name holds DNA changes too, which aren’t looked up."]);
        seen.keys(&[KeyCode::Down, KeyCode::Down, KeyCode::Down]);
        assert!(seen.marked().starts_with("DNA change"));
        seen.press(KeyCode::Right);
        let line = seen.marked();
        assert!(
            line.contains("‹ Old name") && line.contains("yours"),
            "{line}"
        );
        seen.assert_has(&["cDNA holds DNA changes too, which aren’t looked up."]);
        seen.press(KeyCode::Char('x'));
        assert!(seen.marked().contains("‹ cDNA") && seen.marked().contains("guessed"));
        // The gene can't stay where the change is taken from.
        seen.keys(&[KeyCode::Left, KeyCode::Up, KeyCode::Up, KeyCode::Right]);
        assert!(seen.marked().starts_with("Gene"));
        seen.press(KeyCode::Char('x')).keys(&[
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Char('x'),
            KeyCode::Right,
        ]);
        seen.look();
    });
    for calls in calls {
        assert_eq!(searched(&calls)[..2], ["KRAS c.35G>A", "KRAS c.34G>A"]);
    }
}

/// A column that is chosen for something else leaves what it was chosen for before.
#[test]
fn a_column_is_never_two_things() {
    both("two.tsv", OLD_NAME, |seen, _| {
        seen.keys(&[KeyCode::Down; 3]).press(KeyCode::Right);
        assert!(seen.marked().contains("‹ Old name"));
        seen.keys(&[KeyCode::Up, KeyCode::Up, KeyCode::Right, KeyCode::Right]);
        let line = seen.marked();
        assert!(
            line.starts_with("Gene") && line.contains("‹ Old name"),
            "{line}"
        );
        assert_eq!(seen.having("yours").len(), 1);
    });
}

/// A yes was for what stood there. If other choices send something else, they ask again.
#[test]
fn a_yes_is_for_what_stood_there() {
    let calls = both("two.tsv", OLD_NAME, |seen, _| {
        seen.look().assert_has(&[" To check "]);
        // It opens at the line that can settle what was marked.
        seen.press(KeyCode::Char('c')).keys(&[KeyCode::Up; 9]);
        seen.keys(&[KeyCode::Right, KeyCode::Right]);
        assert!(seen.marked().contains("‹ GRCh37"));
        seen.press(KeyCode::Enter)
            .assert_has(&["Look variants up?"]);
        seen.press(KeyCode::Esc);
    });
    for calls in calls {
        assert!(calls.iter().all(|call| !call.body.contains("GRCh37")));
    }
}

/// Without a gene nothing can be asked. One line takes it for all rows.
#[test]
fn a_table_without_a_gene_asks_for_one() {
    let calls = both("no gene.tsv", NO_GENE, |seen, _| {
        seen.assert_has(&["The table names no gene and no transcript."]);
        seen.press(KeyCode::Enter)
            .assert_lacks(&["Look variants up?"]);
        seen.press(KeyCode::Up);
        seen.keys(&[KeyCode::Down; 6]);
        seen.write("nope?");
        seen.press(KeyCode::Enter)
            .assert_has(&["'nope?' is no gene that we know"]);
        seen.keys(&[KeyCode::Backspace; 5]);
        seen.write("KRAS")
            .press(KeyCode::Enter)
            .assert_has(&["2 variants go to"]);
        seen.press(KeyCode::Up);
        seen.look();
        seen.assert_has(&["0 Not read"]);
    });
    for calls in calls {
        assert_eq!(
            searched(&calls)[..2],
            ["KRAS c.34G>A p.Gly12Ser", "KRAS c.35G>A p.Gly12Asp"]
        );
    }
}

/// Without a column that we know, a person can still name it. Then its row of headings counts too.
#[test]
fn a_table_without_a_column_that_we_know_asks_for_it() {
    both(
        "odd.csv",
        "Patient,Notes\nP1,seen\nP2,again\n",
        |seen, _| {
            seen.assert_has(&[
                "The table has no column with DNA or protein changes",
                "none found",
            ]);
            seen.press(KeyCode::Enter)
                .assert_lacks(&["Look variants up?"]);
            seen.keys(&[
                KeyCode::Down,
                KeyCode::Down,
                KeyCode::Down,
                KeyCode::Right,
                KeyCode::Right,
            ]);
            let line = seen.marked();
            assert!(line.contains("yours"), "{line}");
            seen.assert_has(&[BUILD]);
        },
    );
}

/// Several sheets stand in a list with their changes, and so do several tables on one.
#[test]
fn several_sheets_or_tables_are_a_list_to_choose_from() {
    both("everything.xlsx", BOOK, |seen, _| {
        seen.assert_has(&["3 sheets"]);
        assert_eq!(
            seen.marked().split_whitespace().collect::<Vec<_>>(),
            ["Table", "S2", "4"]
        );
        let [first, hidden] = ["Read me & more", "Lists"].map(|name| seen.having(name)[0].clone());
        assert!(
            first.ends_with(" 1") && hidden.ends_with("not read"),
            "{first} {hidden}"
        );
        seen.press(KeyCode::Down)
            .assert_has(&["The file hides this sheet."]);
        seen.press(KeyCode::Enter)
            .assert_has(&["The table has no column with DNA or protein changes"]);
        seen.keys(&[KeyCode::Esc, KeyCode::Up, KeyCode::Enter]);
        assert!(seen.having("Classification")[0].contains("ACMG"));
        seen.press(KeyCode::Enter)
            .assert_has(&["1 row that your file hides is looked up too."]);
    });
    let calls = both("two tables.tsv", TWO, |seen, _| {
        seen.assert_has(&["2 tables"]);
        assert_eq!(
            seen.having("Rows 1 to 5")
                .first()
                .map(|line| line.ends_with(" 1")),
            Some(true)
        );
        seen.press(KeyCode::Down);
        assert!(seen.marked().starts_with("Rows 6 to 8") && seen.marked().ends_with('2'));
        seen.press(KeyCode::Enter);
        assert!(seen.marked().contains("Rows 6 to 8") && seen.marked().contains("2 of 2"));
        // A choice for the second one leaves the first as it was.
        seen.keys(&[KeyCode::Down, KeyCode::Left]);
        assert!(seen.marked().contains("GRCh37") && seen.marked().contains("yours"));
        seen.keys(&[KeyCode::Up, KeyCode::Left]);
        assert!(seen.having(BUILD)[0].contains("GRCh38"));
        seen.look();
        seen.press(KeyCode::End).assert_has(&["4  All rows"]);
        seen.assert_lacks(&["Not finished"]);
    });
    for calls in calls {
        let asked = calls.iter().filter(|call| call.path.ends_with("/search"));
        let builds: Vec<_> = asked
            .map(|call| serde_json::from_str::<Value>(&call.body).unwrap())
            .map(|body| {
                (
                    body["assembly"].clone(),
                    body["variants"].as_array().unwrap().len(),
                )
            })
            .collect();
        assert!(builds.contains(&(json!("GRCh37"), 2)), "{builds:?}");
    }
}

/// The package names the other build, and one key takes it.
#[test]
fn one_key_takes_the_answer_that_the_package_names() {
    let calls = both("places.tsv", PLACES, |seen, _| {
        seen.look();
        seen.assert_has(&[
            "1 of 2 variants doesn't fit GRCh38 but fits GRCh37.",
            "Enter chooses GRCh37 and looks up again.",
            "Enter choose GRCh37",
        ]);
        seen.press(KeyCode::Enter);
        seen.assert_has(&["2 OK   0 To check   0 Not read"]);
        seen.keys(&[KeyCode::Char('c')]);
        assert!(
            seen.marked().contains("GRCh37") && seen.marked().contains("yours"),
            "{}",
            seen.text()
        );
    });
    for calls in calls {
        let last = calls
            .iter()
            .rev()
            .find(|call| call.path.ends_with("/search"))
            .unwrap();
        assert!(last.body.contains("GRCh37"));
    }
}

/// Only the corrected row is asked again. Its own cells stay, and the way back is there.
#[test]
fn a_corrected_row_is_asked_again_alone_and_can_be_taken_back() {
    let calls = both("people.tsv", PEOPLE, |seen, desk| {
        let path = desk.folder.join("people.tsv");
        seen.look();
        seen.keys(&[KeyCode::Down, KeyCode::Enter, KeyCode::Char('n')]);
        seen.assert_has(&["Row 6 should say: c.34T>A"]);
        // Every letter is one, also those that are keys elsewhere.
        seen.keys(&[KeyCode::Backspace; 7]);
        seen.write("quoxls?").assert_has(&["should say: quoxls?"]);
        seen.press(KeyCode::Enter)
            .assert_has(&["Corrected to       quoxls?", "The cell holds no change"]);
        seen.press(KeyCode::Char('n'));
        seen.keys(&[KeyCode::Backspace; 7]);
        seen.write("c.35G>A p.Gly12Asp").press(KeyCode::Enter);
        seen.assert_has(&[
            "Row 6",
            "cDNA change        c.34T>A",
            "Corrected to       c.35G>A p.Gly12Asp",
            "Status             OK",
            "NM_004985.5:c.35G>A",
        ]);
        seen.keys(&[KeyCode::Esc])
            .assert_has(&["No row is left here."]);
        seen.keys(&[KeyCode::Esc])
            .assert_has(&["3 OK   0 To check   1 Not read", "1  Corrected by you"]);
        // Leaving asks once, and Esc stays.
        seen.keys(&[KeyCode::Esc, KeyCode::Esc])
            .assert_has(&["1 correction isn’t saved"]);
        seen.press(KeyCode::Esc).assert_has(&[BUILD]);
        seen.press(KeyCode::Enter).assert_has(&["3 OK"]);
        seen.press(KeyCode::Char('q'))
            .assert_has(&["1 correction isn’t saved", "Quitting loses it."]);
        seen.press(KeyCode::Char('s'))
            .assert_has(&["people-checked.tsv"]);
        seen.press(KeyCode::Enter)
            .assert_has(&["Saved people-checked.tsv"]);
        let saved = fs::read_to_string(path.with_file_name("people-checked.tsv")).unwrap();
        let row = saved.lines().find(|line| line.starts_with("P3")).unwrap();
        assert!(
            row.starts_with("P3 Cyd Example\t63\tKRAS\t\tc.34T>A\t\tLikely pathogenic\tnone\tok\t"),
            "{row}"
        );
        // The way back changes the table again.
        seen.keys(&[
            KeyCode::End,
            KeyCode::Up,
            KeyCode::Enter,
            KeyCode::Char('x'),
        ]);
        seen.keys(&[KeyCode::Esc])
            .assert_has(&["2 OK   0 To check   2 Not read"]);
        seen.assert_lacks(&["Corrected by you"]);
        seen.press(KeyCode::Char('q'))
            .assert_has(&["1 correction isn’t saved"]);
        assert_eq!(seen.app.unsaved_notes(), ["Row 6: (taken back)"]);
        seen.press(KeyCode::Char('x'));
        assert_eq!(seen.app.quits, Some(0));
    });
    for calls in calls {
        let first = calls
            .iter()
            .filter(|call| call.path.ends_with("/search"))
            .count();
        assert_eq!(
            searched(&calls)
                .iter()
                .filter(|name| name.contains("c.35G>A p.Gly12Asp"))
                .count(),
            1
        );
        assert_eq!(
            searched(&calls)
                .iter()
                .filter(|name| name.contains("c.68-7T>A"))
                .count(),
            1,
            "{first}"
        );
    }
}

/// The file is the one that `hgvs table` writes, for each kind and with what somebody chose.
#[test]
fn the_saved_file_is_the_one_of_hgvs_table() {
    let of = |name: &str, text: &[u8], wish: Wish, keys: &[KeyCode]| {
        for (width, height) in SIZES {
            let desk = Desk::new();
            let path = desk.put(name, text);
            with(
                |_, call| answer(call),
                |url| {
                    let mut seen = desk.table(url, &path, width, height);
                    seen.keys(keys).look();
                    seen.keys(&[KeyCode::Char('s'), KeyCode::Enter])
                        .assert_has(&["Saved "]);
                    let (stem, ending) = name.rsplit_once('.').unwrap();
                    let saved =
                        fs::read(path.with_file_name(format!("{stem}-checked.{ending}"))).unwrap();
                    assert!(saved == command(url, &path, wish.clone()), "{name}");
                    assert!(fs::read(&path).unwrap() == text, "the open file stays");
                },
            );
        }
    };
    let none = Wish::default();
    of("people.tsv", PEOPLE.as_bytes(), none.clone(), &[]);
    of(
        "few.csv",
        PEOPLE
            .replace("fever, rash", "fever")
            .replace('\t', ",")
            .as_bytes(),
        none.clone(),
        &[],
    );
    of("places.tsv", PLACES.as_bytes(), none.clone(), &[]);
    of("two.tsv", TWO.as_bytes(), none.clone(), &[KeyCode::Enter]);
    of("everything.xlsx", BOOK, none.clone(), &[KeyCode::Enter]);
    of(
        "lines.jsonl",
        b"{\"gene\":\"KRAS\",\"cdna\":\"c.34G>A\"}\n{\"gene\":\"BRCA2\",\"cdna\":\"c.68-7T>A\"}\n",
        none.clone(),
        &[],
    );
    let build = Wish {
        assembly: Some("GRCh37".to_owned()),
        ..none.clone()
    };
    of("places.tsv", PLACES.as_bytes(), build, &[KeyCode::Left]);
    let columns = Choice {
        dna: Some("Old name".to_owned()),
        ..Choice::default()
    };
    let columns = Wish { columns, ..none };
    of(
        "old.tsv",
        OLD_NAME.as_bytes(),
        columns,
        &[KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Right],
    );
}

/// No file goes without a yes, and never the one that is open.
#[test]
fn a_name_that_is_taken_asks_and_the_open_file_never_goes() {
    both("people.tsv", PEOPLE, |seen, desk| {
        let other = desk.put("people-checked.tsv", "mine");
        seen.keys(&[KeyCode::Char('s')])
            .assert_has(&["l looks the table up first, and then s saves it."]);
        seen.look().keys(&[KeyCode::Char('s'), KeyCode::Enter]);
        assert!(said(seen).contains("y replaces it."));
        assert_eq!(fs::read(&other).unwrap(), b"mine");
        seen.press(KeyCode::Esc);
        seen.keys(&[KeyCode::Home]);
        seen.keys(&[KeyCode::Delete; 18])
            .press(KeyCode::Enter)
            .assert_has(&["The file needs a name."]);
        seen.write("people.tsv").press(KeyCode::Enter);
        assert!(said(seen).contains("it stays as it is."));
        assert_eq!(
            fs::read(desk.folder.join("people.tsv")).unwrap(),
            PEOPLE.as_bytes()
        );
        seen.keys(&[
            KeyCode::Esc,
            KeyCode::Char('s'),
            KeyCode::Enter,
            KeyCode::Char('y'),
        ]);
        seen.assert_has(&["Saved people-checked.tsv"]);
        assert!(fs::read(&other).unwrap().len() > PEOPLE.len());
    });
}

/// The rows were read once and as a whole. If the file changes after that, nothing is lost, and the
/// file that is saved is said to be from before.
#[test]
fn a_file_that_changes_loses_nothing() {
    both("people.tsv", PEOPLE, |seen, desk| {
        seen.look();
        desk.put("people.tsv", "Gene\tcDNA\nTP53\tc.1A>G\n");
        seen.keys(&[KeyCode::End, KeyCode::Enter, KeyCode::Enter, KeyCode::End])
            .assert_has(&["P1 Ada Example"]);
        seen.press(KeyCode::Char('s'))
            .assert_has(&["The file changed since you opened it."]);
        seen.press(KeyCode::Enter)
            .assert_has(&["Saved people-checked.tsv"]);
        let saved = fs::read_to_string(desk.folder.join("people-checked.tsv")).unwrap();
        assert!(saved.contains("P1 Ada Example"));
    });
}

/// It says how far it is. Esc stops, what is there stays, and l asks only for the rest.
#[test]
fn a_look_up_stops_and_goes_on() {
    for (width, height) in SIZES {
        let desk = Desk::new();
        let path = desk.put("long.csv", long(2_500));
        let calls = with(
            |at, call| match answer(call) {
                Action::Reply { status, body } => {
                    let delay = Duration::from_millis(if at > 2 { 400 } else { 0 });
                    Action::Delayed {
                        delay,
                        status,
                        body,
                    }
                }
                other => other,
            },
            |url| {
                let mut seen = desk.table(url, &path, width, height);
                seen.press(KeyCode::Enter);
                seen.touch(KeyCode::Char('y'));
                seen.until(" of 2,500 variants looked up")
                    .assert_has(&["Esc stop, and keep what is there"]);
                seen.press(KeyCode::Esc);
                seen.assert_has(&[
                    "Stopped. l goes on.",
                    "0 OK   0 To check   0 Not read",
                    "Not finished",
                    "Not looked up",
                ]);
                // What is there stays, and says that more can come.
                seen.keys(&[KeyCode::Enter, KeyCode::Enter]);
                seen.assert_has(&[
                    "Status             Not finished",
                    "Read as            NM_004985.5:c.35G>A",
                    "Not everything about this row was asked yet",
                ]);
                seen.keys(&[KeyCode::Esc, KeyCode::Esc]);
                // What ended it goes with the next key. How many rows lack an answer stays.
                seen.keys(&[KeyCode::Down, KeyCode::Up]).assert_has(&[
                    "2,500 rows aren’t finished. If you save now, the file says so.",
                ]);
                seen.keys(&[KeyCode::End, KeyCode::Enter, KeyCode::End])
                    .assert_has(&["Not looked up"]);
                seen.keys(&[KeyCode::Esc, KeyCode::Char('l')]);
                seen.assert_lacks(&["finished", "asked yet"]);
                seen.press(KeyCode::Char('l'))
                    .assert_has(&["Everything was looked up."]);
            },
        );
        let names = searched(&calls);
        let mut once = names.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), 2_500);
        assert!(names.len() < 4_500, "{}", names.len());
    }
}

/// The service answers for a part and then no more. The answers stay, every other row says that it
/// wasn't looked up, and the file can be saved and says so too.
#[test]
fn a_service_that_fails_in_the_middle_leaves_its_answers() {
    for (width, height) in SIZES {
        let desk = Desk::new();
        let path = desk.put("long.csv", long(2_500));
        let is_back = std::sync::atomic::AtomicBool::new(false);
        with(
            |_, call| {
                // The first rows go out together, and only they get an answer.
                let is_first = !call.path.ends_with("/search") || call.body.contains("c.1A>G");
                if !is_first && !is_back.load(Ordering::Relaxed) {
                    return Action::Reply {
                        status: 503,
                        body: "no".to_owned(),
                    };
                }
                answer(call)
            },
            |url| {
                let mut seen = desk.table(url, &path, width, height);
                seen.look();
                let open = seen.having("aren’t finished");
                assert!(open.is_empty(), "why it ended is said first");
                seen.press(KeyCode::Down);
                seen.assert_has(&["l go on"]);
                seen.assert_has(&["Not finished", "Not looked up"]);
                seen.keys(&[KeyCode::Char('s')])
                    .assert_has(&["aren’t finished. If you save now, the file says so."]);
                seen.press(KeyCode::Enter);
                let saved = fs::read_to_string(desk.folder.join("long-checked.csv")).unwrap();
                assert!(saved.contains("wasn't asked yet"));
                is_back.store(true, Ordering::Relaxed);
                seen.press(KeyCode::Char('l'))
                    .assert_lacks(&["l go on", "asked yet"]);
            },
        );
    }
}

#[test]
fn scroll_the_names_before_answering() {
    let calls = both("long.csv", &long(120), |seen, _| {
        seen.press(KeyCode::Enter)
            .assert_has(&["GRCh38  NM_004985.5:c.1A>G"]);
        seen.press(KeyCode::End)
            .assert_has(&["GRCh38  NM_004985.5:c.11A>C", "Depending on the answers"]);
        seen.press(KeyCode::Esc).assert_has(&[BUILD]);
        seen.keys(&[KeyCode::Enter, KeyCode::End, KeyCode::Char('y')])
            .assert_has(&[" OK "]);
    });
    for calls in calls {
        assert_eq!(searched(&calls).last().unwrap(), "NM_004985.5:c.11A>C");
    }
}

/// No key waits for the table, whatever is done with it.
#[test]
fn no_key_waits_for_twenty_thousand_rows() {
    let desk = Desk::new();
    let path = desk.put("long.csv", long(20_000));
    with(
        |_, call| answer(call),
        |url| {
            let mut seen = desk.table(url, &path, 120, 40);
            let mut longest = Vec::new();
            let mut touch = |seen: &mut Seen, keys: &[KeyCode]| {
                for key in keys {
                    longest.push((seen.touch(*key), format!("{key:?}")));
                }
            };
            // The next key comes while the last choice is still read.
            touch(
                &mut seen,
                &[
                    KeyCode::Right,
                    KeyCode::Right,
                    KeyCode::Down,
                    KeyCode::Down,
                    KeyCode::Right,
                    KeyCode::Char('x'),
                ],
            );
            seen.rest();
            touch(&mut seen, &[KeyCode::Enter, KeyCode::Char('y')]);
            seen.until(" looked up");
            touch(&mut seen, &[KeyCode::Down, KeyCode::Up]);
            seen.rest();
            touch(
                &mut seen,
                &[
                    KeyCode::End,
                    KeyCode::Enter,
                    KeyCode::End,
                    KeyCode::PageUp,
                    KeyCode::Enter,
                    KeyCode::Right,
                    KeyCode::Left,
                    KeyCode::Char('n'),
                    KeyCode::Char('1'),
                    KeyCode::Enter,
                ],
            );
            seen.rest();
            touch(
                &mut seen,
                &[KeyCode::Esc, KeyCode::Char('s'), KeyCode::Enter],
            );
            seen.rest();
            seen.assert_has(&["Saved long-checked.csv"]);
            let longest = longest.into_iter().max().unwrap();
            assert!(longest.0 < Duration::from_millis(200), "{longest:?}");
        },
    );
}

/// The screen as one text. A line that a long folder breaks stands in it whole.
pub(super) fn said(seen: &Seen) -> String {
    let lines = seen.lines().join(" ");
    lines.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// With --lookup nobody is asked again, and what goes out stands there before the key.
#[test]
fn a_yes_from_the_command_line_holds_for_tables() {
    let desk = Desk::new();
    let path = desk.put("people.tsv", PEOPLE);
    let calls = with(
        |_, call| answer(call),
        |url| {
            let service = Service::new(Ok(client(url)), String::new(), true);
            let app = App::with_table(desk.folder.clone(), path.clone(), service);
            let mut seen = Seen::new(app, 80, 24);
            seen.assert_has(&["3 variants go to"]);
            seen.press(KeyCode::Enter).assert_has(&["2 OK"]);
        },
    );
    assert!(!calls.is_empty());
}

/// While the service is away, a correction stays with its row, and l asks for it later.
#[test]
fn a_correction_outlasts_a_service_that_is_away() {
    let desk = Desk::new();
    let path = desk.put("people.tsv", PEOPLE);
    let is_away = std::sync::atomic::AtomicBool::new(false);
    with(
        |_, call| match is_away.load(Ordering::Relaxed) {
            true => Action::Reply {
                status: 503,
                body: "no".to_owned(),
            },
            false => answer(call),
        },
        |url| {
            let mut seen = desk.table(url, &path, 80, 24);
            seen.look();
            seen.keys(&[KeyCode::Down, KeyCode::Enter, KeyCode::Char('n')]);
            seen.keys(&[KeyCode::Backspace; 7]).write("c.35G>A");
            is_away.store(true, Ordering::Relaxed);
            seen.press(KeyCode::Enter);
            seen.assert_has(&["Corrected to       c.35G>A", "Not looked up"]);
            is_away.store(false, Ordering::Relaxed);
            seen.press(KeyCode::Char('l'));
            seen.assert_lacks(&["Not looked up"]);
            // Another choice of columns keeps it too, and then the file needs a look-up first.
            seen.keys(&[KeyCode::Esc, KeyCode::Esc, KeyCode::Char('c')]);
            seen.keys(&[KeyCode::Up; 9]).press(KeyCode::Right);
            seen.press(KeyCode::Char('q'))
                .assert_has(&["1 correction isn’t saved"]);
            seen.press(KeyCode::Char('s'));
            seen.assert_has(&["l looks the table up first, and then s saves it."]);
            seen.look().press(KeyCode::Down);
            seen.assert_has(&["Corrected by you"]);
        },
    );
}

/// Every screen of a small window names the way to the help and the way out, and the help has the
/// keys of that screen.
#[test]
fn each_screen_of_a_table_has_its_own_help() {
    let desk = Desk::new();
    let folder = desk.folder.join("a folder with a long name".repeat(4));
    fs::create_dir(&folder).unwrap();
    let path = folder.join("people.tsv");
    fs::write(&path, PEOPLE).unwrap();
    let all = [
        "Another column or genome build",
        "Look up what is left",
        "Everything about the row",
        "The row before and after",
    ];
    with(
        |_, call| answer(call),
        |url| {
            let mut seen = desk.table(url, &path, 80, 24);
            for (at, own) in all.iter().enumerate() {
                match at {
                    0 => &mut seen,
                    1 => seen.look(),
                    2 => seen.keys(&[KeyCode::End, KeyCode::Enter]),
                    _ => seen.press(KeyCode::Enter),
                };
                assert!(
                    seen.lines()[23].contains("? help  q quit"),
                    "{}",
                    seen.text()
                );
                seen.press(KeyCode::Char('?')).assert_has(&[own]);
                let others: Vec<_> = all.iter().filter(|one| *one != own).copied().collect();
                seen.assert_lacks(&others);
                seen.press(KeyCode::Esc);
            }
            // With a correction there are more keys and more lines.
            seen.write("n!").press(KeyCode::Enter);
            let keys = seen.lines()[23].clone();
            assert!(
                keys.contains("x undo") && keys.contains("? help  q quit"),
                "{keys}"
            );
            // The folder is cut at its start, in one line.
            seen.press(KeyCode::Char('s'));
            assert_eq!(seen.having("a long name").len(), 1);
            seen.assert_has(&["In …"]);
        },
    );
}

/// Only the corrected row is asked for, even where the others still wait for their answers.
#[test]
fn a_correction_asks_for_no_other_row() {
    let desk = Desk::new();
    let path = desk.put("people.tsv", PEOPLE);
    let is_away = std::sync::atomic::AtomicBool::new(true);
    let calls = with(
        |_, call| match is_away.load(Ordering::Relaxed) {
            true => Action::Reply {
                status: 503,
                body: "no".to_owned(),
            },
            false => answer(call),
        },
        |url| {
            let mut seen = desk.table(url, &path, 80, 24);
            seen.look().assert_has(&["Not looked up"]);
            // Nobody knows yet what the service has.
            seen.assert_lacks(&["has no gnomAD frequencies"]);
            seen.keys(&[KeyCode::End, KeyCode::Enter, KeyCode::Down, KeyCode::Down]);
            assert!(seen.marked().contains("c.34T>A"));
            is_away.store(false, Ordering::Relaxed);
            seen.press(KeyCode::Char('n'));
            seen.keys(&[KeyCode::Backspace; 7]).write("c.35G>A");
            seen.keys(&[KeyCode::Enter, KeyCode::PageDown])
                .assert_has(&["NM_004985.5:c.35G>A"]);
            seen.press(KeyCode::Esc);
            assert_eq!(seen.having("Not looked up").len(), 2);
        },
    );
    let asked = searched(&calls);
    let after = asked.iter().skip_while(|name| !name.contains("35G>A"));
    assert!(after.clone().count() > 0);
    assert!(
        after.into_iter().all(|name| name.contains("35G>A")),
        "{asked:?}"
    );
}

/// In a small window every screen still stands there. The question says what goes to the service, and
/// what has no room ends in dots.
#[test]
fn every_screen_fits_a_small_window() {
    let desk = Desk::new();
    let path = desk.put("everything.xlsx", BOOK);
    with(
        |_, call| answer(call),
        |url| {
            for (width, height) in [(40, 10), (57, 13)] {
                let mut seen = desk.table(url, &path, width, height);
                assert!(seen.marked().starts_with("Table S2"));
                seen.press(KeyCode::Enter);
                for _ in 0..7 {
                    assert!(!seen.having("take it").is_empty() || seen.marked().contains('‹'));
                    seen.press(KeyCode::Down);
                }
                seen.keys(&[KeyCode::Up, KeyCode::Up, KeyCode::Up])
                    .press(KeyCode::Enter);
                let said = said(&seen);
                assert!(
                    said.contains("Nothing else of your table is sent. Depending on the answers"),
                    "{said}"
                );
                assert!(
                    said.contains("follow. 1 row that your file hides is looked"),
                    "{said}"
                );
                seen.press(KeyCode::Char('y')).assert_has(&[" OK "]);
                seen.keys(&[KeyCode::End, KeyCode::Enter])
                    .assert_has(&["Row"]);
                seen.keys(&[KeyCode::Enter, KeyCode::Char('n')])
                    .assert_has(&["should say:"]);
                seen.keys(&[KeyCode::Esc, KeyCode::Char('s')])
                    .assert_has(&["-checked.xlsx"]);
            }
        },
    );
}

/// A table whose only variant column holds rs numbers opens under any heading and sends only them.
#[test]
fn an_rs_only_table_opens_and_looks_up_in_the_viewer() {
    let typed = "Marker\tNote\nrs113488022\tmelanoma\nRS334\tsickle\n";
    let beside: Value = serde_json::from_str(include_str!(
        "../../../../../conformance/additions/beside.json"
    ))
    .unwrap();
    let reply_for = |name: &str| -> Value {
        let wanted = if name == "rs113488022" {
            "NM_004333.6:c.1799T>A"
        } else {
            name
        };
        beside["answers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|one| one["operation"] == "search" && one["request"]["variant"] == wanted)
            .unwrap()["reply"]
            .clone()
    };
    let rs_service = move |_: usize, call: &Call| -> Action {
        if call.path.ends_with("/info") {
            return answer(call);
        }
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let is_search = call.path.ends_with("/search");
        let mut whole = RECORDED[if is_search { "search" } else { "annotate" }].clone();
        let mut rows = Vec::new();
        for name in asked["variants"].as_array().unwrap() {
            let name = name.as_str().unwrap();
            let mut row = if is_search {
                reply_for(name)
            } else {
                json!({"status": "ok", "hgvs_g": name, "gnomad": {"status": "not_seen"}})
            };
            let parts = row.as_object_mut().unwrap();
            for shared in [
                "assembly",
                "canonical_set",
                "releases",
                "summary",
                "nothing_found",
                "not_held",
            ] {
                parts.remove(shared);
            }
            row["input"] = json!(name);
            rows.push(row);
        }
        whole["results"] = json!(rows);
        Action::Reply {
            status: 200,
            body: whole.to_string(),
        }
    };
    for (width, height) in SIZES {
        let desk = Desk::new();
        let path = desk.put("markers.tsv", typed);
        let calls = with(rs_service, |url| {
            let mut seen = desk.table(url, &path, width, height);
            seen.assert_has(&["markers.tsv", "2 rows", "Marker", "Note isn’t sent"]);
            let rs_line = seen
                .having("guessed")
                .into_iter()
                .find(|line| line.starts_with("rs number"))
                .unwrap_or_else(|| panic!("rs number line missing in\n{}", seen.text()));
            assert!(
                rs_line.contains("Marker") && rs_line.contains("rs113488022, RS334"),
                "{rs_line}"
            );
            seen.assert_lacks(&["DNA change"]);
            seen.press(KeyCode::Enter);
            let prompt = said(&seen);
            assert!(
                prompt.contains("2 variants go to 127.0.0.1:")
                    && prompt.contains(
                        ": 2 rs numbers, such as rs113488022. Nothing else of your table is sent."
                    ),
                "{prompt}"
            );
            seen.press(KeyCode::Char('y'));
            seen.assert_has(&[
                "0 OK   1 To check   1 Not read",
                "Read from the rs number alone. It can stand for other changes too.",
            ]);
            // Open the rows list and inspect both rows.
            seen.press(KeyCode::Enter).assert_has(&[
                "2    To check",
                "rs113488022",
                "3    Not read",
                "RS334",
            ]);
            seen.keys(&[KeyCode::Down, KeyCode::Enter]).assert_has(&[
                "Row 3",
                "RS334",
                "rs334 names several changes:",
            ]);
        });
        assert_eq!(searched(&calls), ["rs113488022", "rs334"]);
    }
}

/// Stepping columns in the viewer updates the label to match whether the chosen column holds rs
/// numbers or DNA changes, and a multi-sheet workbook counts rs-only sheets without zeroing them.
#[test]
fn rs_only_column_label_and_workbook_sheet_count_in_the_viewer() {
    // Switching between an rs column and a DNA column updates the line label.
    let desk = Desk::new();
    let path = desk.put(
        "both.tsv",
        "Col1\tCol2\nrs113488022\tc.34G>A\nrs334\tc.35G>A\n",
    );
    let mut seen = desk.table("http://127.0.0.1:9", &path, 80, 24);
    assert!(
        seen.having("DNA change")
            .iter()
            .any(|line| line.contains("Col2")),
        "{}",
        seen.text()
    );
    // Move to the DNA change line (row index 3: Build, Gene, Transcript, DNA change) and pick Col1.
    seen.keys(&[KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Left]);
    assert!(
        seen.marked().starts_with("rs number")
            && seen.marked().contains("Col1")
            && seen.marked().contains("yours"),
        "{}",
        seen.text()
    );
    // Stepping right back to Col2 restores the DNA change label.
    seen.press(KeyCode::Right);
    assert!(
        seen.marked().starts_with("DNA change") && seen.marked().contains("Col2"),
        "{}",
        seen.text()
    );

    // Multi-sheet workbook: README (0) + SNPs (2 rs numbers) shows 2 for SNPs, not 0.
    use super::tables_kept::book;
    let xlsx = book::zipped(&book::parts(
        &[
            ("README", &book::rows(&[&["About"], &["Study summary"]])),
            (
                "SNPs",
                &book::rows(&[
                    &["Marker", "Note"],
                    &["rs113488022", "melanoma"],
                    &["RS334", "sickle"],
                ]),
            ),
        ],
        "",
        "",
    ));
    let book_path = desk.put("snps.xlsx", &xlsx);
    let mut seen = desk.table("http://127.0.0.1:9", &book_path, 80, 24);
    seen.assert_has(&[
        "2 sheets",
        "Variants",
        "It has the most variants, or you chose it.",
    ]);
    assert_eq!(
        seen.marked().split_whitespace().collect::<Vec<_>>(),
        ["SNPs", "2"]
    );
    assert!(seen.having("README")[0].ends_with(" 0"), "{}", seen.text());
    seen.press(KeyCode::Enter);
    assert!(
        seen.having("rs number")
            .iter()
            .any(|line| line.contains("Marker")),
        "{}",
        seen.text()
    );
}

/// A table of star names opens in the viewer, counts star names by their own word before sending,
/// keeps pairs local, and shows the service's full sentence in the row. Uses the real `POST /search`
/// reply for `CYP2C9*3` recorded on December 30, 2026.
#[test]
fn a_star_name_table_opens_and_looks_up_in_the_viewer() {
    let typed = "Gene\tAllele\tDrug\nCYP2C9\t*3\twarfarin\nCYP2C9\t*1/*3\twarfarin\n";
    const CYP2C9_3_REPLY: &str = r#"{"input":"CYP2C9*3","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 for this change. For the clinical function of CYP2C9*3 it says \"No function\"."],"star_name":{"name":"CYP2C9*3","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"No function"},"name":"NC_000010.11:g.94981296A>C","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false},"hgvs_g":"NC_000010.11:g.94981296A>C","address":"/variant/GRCh38-10-94981296-A-C","names":[{"canonical":true,"catalog":"refseq","consequence":"missense","gene":"CYP2C9","hgvs_c":"NM_000771.4:c.1075A>C","label":"mane_select","location":{"number":7,"region":"exon","total":9},"mane_ensembl":"ENST00000260682.8","protein":{"hgvs_p":"NP_000762.2:p.(Ile359Leu)","prediction":"known"},"so_terms":["SO:0001583"],"strand":"+","transcript":"NM_000771.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":8408,"classifications":[{"kind":"germline","text":"drug response; other","review_status":"criteria provided, multiple submitters, no conflicts"}]}]}}"#;
    let star_service = move |_: usize, call: &Call| -> Action {
        if call.path.ends_with("/info") {
            return answer(call);
        }
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let is_search = call.path.ends_with("/search");
        let mut whole = RECORDED[if is_search { "search" } else { "annotate" }].clone();
        let rows: Vec<Value> = asked["variants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| {
                let name = name.as_str().unwrap();
                if is_search {
                    let mut reply: Value = serde_json::from_str(CYP2C9_3_REPLY).unwrap();
                    reply["input"] = json!(name);
                    reply
                } else {
                    json!({"status": "ok", "hgvs_g": name, "gnomad": {"status": "not_seen"}})
                }
            })
            .collect();
        whole["results"] = json!(rows);
        Action::Reply {
            status: 200,
            body: whole.to_string(),
        }
    };
    for (width, height) in SIZES {
        let desk = Desk::new();
        let path = desk.put("pgx.tsv", typed);
        let calls = with(star_service, |url| {
            let mut seen = desk.table(url, &path, width, height);
            seen.keys(&[
                KeyCode::Down,
                KeyCode::Down,
                KeyCode::Down,
                KeyCode::Right,
                KeyCode::Right,
            ]);
            seen.assert_has(&["pgx.tsv", "2 rows", "Allele", "Drug isn’t sent"]);
            let star_line = seen
                .having("yours")
                .into_iter()
                .find(|line| line.starts_with("Star name"))
                .unwrap_or_else(|| panic!("Star name line missing in\n{}", seen.text()));
            assert!(
                star_line.contains("Allele") && star_line.contains("*3, *1/*3"),
                "{star_line}"
            );
            seen.assert_lacks(&["DNA change"]);
            seen.press(KeyCode::Enter);
            let prompt = said(&seen);
            assert!(
                prompt.contains("1 variant goes to 127.0.0.1:")
                    && prompt.contains(
                        ": 1 star name, such as CYP2C9*3. Nothing else of your table is sent."
                    ),
                "{prompt}"
            );
            seen.press(KeyCode::Char('y'));
            seen.assert_has(&["0 OK   1 To check   1 Not read"]);
            seen.keys(&[KeyCode::End, KeyCode::Enter, KeyCode::Enter]);
            let detail = said(&seen);
            assert!(
                detail.contains("NM_000771.4:c.1075A>C")
                    && detail.contains("Consortium lists CYP2C9*3"),
                "{detail}"
            );
        });
        assert_eq!(searched(&calls), ["CYP2C9*3"]);
    }
}

/// Two columns of star names can be both copies of a person's gene, so the viewer sends neither.
#[test]
fn two_columns_of_star_names_stay_here_in_the_viewer() {
    let desk = Desk::new();
    for typed in [
        "Gene\tAllele 1\tAllele 2\nCYP2C9\t*2\t*3\nCYP2C19\t*1\t*2\n",
        "Gene\tAllele 1\tAllele 2\nCYP2C9\t*2\twt\n",
    ] {
        let path = desk.put("pairs.tsv", typed);
        let (width, height) = SIZES[0];
        let calls = with(
            |_, call| answer(call),
            |url| {
                let mut seen = desk.table(url, &path, width, height);
                let told = said(&seen);
                assert!(told.contains("can be a person's genotype"), "{told}");
                seen.press(KeyCode::Enter);
                seen.press(KeyCode::Char('l'));
                seen.press(KeyCode::Char('y'));
            },
        );
        assert!(
            calls.iter().all(|call| !call.body.contains('*')),
            "{calls:?}"
        );
    }
}

/// A table of chromosome changes without `g.` and genomic stretches (plus one bare place that
/// stays unread) opens in the viewer, counts places on a chromosome before sending, and shows each
/// row's answer.
#[test]
fn chromosome_changes_without_g_and_stretches_open_in_the_viewer() {
    let typed = "Gene\tVariant\n\
        BRAF\tchr7:140753336A>T\n\
        TP53\tchr17:7674220 C>T\n\
        BRAF\tNC_000007.14:140753336A>T\n\
        RHPN2\tchr19:33471512-33484890del\n\
        RHPN2\tchr19:33,471,512-33,484,890 del\n\
        RHPN2\tchr19:33471512\u{2013}33484890 deletion\n\
        RHPN2\tNC_000019.10:g.33471512-33484890del\n\
        \tchrM:3243A>G\n\
        RHPN2\tchr19:33471512-33484890\n";
    let stretch_service = |_: usize, call: &Call| -> Action {
        if call.path.ends_with("/info") {
            return answer(call);
        }
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let is_search = call.path.ends_with("/search");
        let assembly = asked["assembly"].as_str().unwrap_or("GRCh38");
        let kind = match is_search {
            true if assembly == "GRCh37" => "on_grch37",
            true => "search",
            false => "annotate",
        };
        let mut reply = RECORDED[kind].clone();
        let known = reply["results"].as_array().unwrap().clone();
        let rows: Vec<Value> = asked["variants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| {
                let key = name.as_str().unwrap();
                if let Some(row) = known.iter().find(|row| row["input"] == *name) {
                    return row.clone();
                }
                if !is_search {
                    return json!({"input": key, "status": "ok", "hgvs_g": key, "gnomad": {"status": "not_seen"}});
                }
                if key == "chr17:g.7674220C>T" {
                    return json!({
                        "input": key, "status": "ok",
                        "read_as": {"name": "NC_000017.11:g.7674220C>T", "assembly": assembly, "assembly_from": "request", "chose_default_transcript": false},
                        "hgvs_g": "NC_000017.11:g.7674220C>T", "address": "/variant/GRCh38-17-7674220-C-T",
                        "names": [{"canonical": true, "catalog": "refseq", "consequence": "missense", "gene": "TP53", "hgvs_c": "NM_000546.6:c.743G>A", "label": "mane_select", "so_terms": ["SO:0001583"], "strand": "-", "transcript": "NM_000546.6"}],
                        "names_available": 1, "clinvar": {"status": "no_match"},
                    });
                }
                if matches!(key, "chr19:g.33471512_33484890del" | "NC_000019.10:g.33471512_33484890del") {
                    return json!({
                        "input": key, "status": "ok",
                        "read_as": {"name": "NC_000019.10:g.33471512_33484890del", "assembly": assembly, "assembly_from": "request", "chose_default_transcript": false},
                        "hgvs_g": "NC_000019.10:g.33471512_33484890del",
                        "address": "/variant/GRCh38-19-33471512-del",
                        "names": [{"canonical": true, "catalog": "refseq", "consequence": "deletion", "gene": "RHPN2", "hgvs_c": "NM_033103.5:c.1_100del", "label": "mane_select", "so_terms": ["SO:0001572"], "strand": "-", "transcript": "NM_033103.5"}],
                        "names_available": 1, "clinvar": {"status": "no_match"},
                    });
                }
                panic!("unexpected variant in viewer test: {key}");
            })
            .collect();
        reply["results"] = json!(rows);
        Action::Reply {
            status: 200,
            body: reply.to_string(),
        }
    };
    for (width, height) in SIZES {
        let desk = Desk::new();
        let path = desk.put("stretches.tsv", typed);
        let calls = with(stretch_service, |url| {
            let mut seen = desk.table(url, &path, width, height);
            seen.assert_has(&["stretches.tsv", "9 rows", "DNA change", "Variant"]);
            seen.press(KeyCode::Enter);
            let prompt = said(&seen);
            assert!(
                prompt.contains("6 variants go to 127.0.0.1:")
                    && prompt.contains("6 places on a chromosome, such as chr7:g.140753336A>T."),
                "{prompt}"
            );
            seen.press(KeyCode::Char('y'));
            seen.assert_has(&["8 OK   0 To check   1 Not read"]);
        });
        assert_eq!(
            searched(&calls),
            [
                "chr7:g.140753336A>T",
                "chr17:g.7674220C>T",
                "chr19:g.33471512_33484890del",
                "chrM:m.3243A>G",
                "NC_000007.14:g.140753336A>T",
                "NC_000019.10:g.33471512_33484890del",
                "chr17:g.7674220C>T",
                "chr7:g.140753336A>T",
            ]
        );
    }
}
