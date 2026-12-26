//! `hgvs table`: a table in, the same table out, with our columns behind it.
//! The replies are a real service's, recorded by record.py. The people in these tables are made up.

mod above;
mod book;
mod builds;
mod columns;
mod elsewhere;
mod excel;
mod hidden;
mod listed;
mod notes;
mod page;
mod papers;
mod places;
mod private;
mod refused;
mod silent;

use super::command;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Output, Stdio};
use std::sync::LazyLock;

static RECORDED: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("replies.json")).unwrap());

pub(super) const TABLE_HEADS: [&str; 13] = [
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

pub(super) const KRAS_G12S: [&str; 12] = [
    "check",
    "The table names no transcript, so this is on NM_004985.5, the gene's default one, and nothing confirms it.",
    "NM_004985.5:c.34G>A",
    "KRAS",
    "NM_004985.5:c.34G>A",
    "NP_004976.2:p.(Gly12Ser)",
    "NC_000012.12:g.25245351C>T",
    "12584",
    "Pathogenic",
    "2",
    "",
    "0.00000342331",
];

pub(super) const DATA_PREFIX: &str =
    "GRCh38, clinvar 2026_May, gnomad 4.1 exomes, names 2026-12-23, asked ";

/// An Excel file with one variant, for the examples of docs/details.md.
pub(super) fn workbook() -> Vec<u8> {
    book::simple(&book::rows(&[&["Gene", "cDNA"], &["KRAS", "c.34G>A"]]))
}

/// Checks that sheet XML holds `Gene, cDNA` + all 13 headings and the full annotated KRAS G12S row.
pub(super) fn check_kras_sheet(xml: &str) -> Result<(), String> {
    let map: BTreeMap<String, String> = book::cells(xml)
        .into_iter()
        .map(|(at, _, val)| (at, val))
        .collect();
    let cols = 'A'..='O';
    for (col, want) in cols
        .clone()
        .zip(["Gene", "cDNA"].into_iter().chain(TABLE_HEADS))
    {
        let cell = format!("{col}1");
        let got = map.get(&cell).map(String::as_str).unwrap_or("");
        if got != want {
            return Err(format!("cell {cell}: got {got:?}, want {want:?}"));
        }
    }
    for (col, want) in cols.zip(["KRAS", "c.34G>A"].into_iter().chain(KRAS_G12S)) {
        let cell = format!("{col}2");
        let got = map.get(&cell).map(String::as_str).unwrap_or("");
        if got != want {
            return Err(format!("cell {cell}: got {got:?}, want {want:?}"));
        }
    }
    let data = map.get("O2").map(String::as_str).unwrap_or("");
    if !data.starts_with(DATA_PREFIX) {
        return Err(format!(
            "cell O2: got {data:?}, want prefix {DATA_PREFIX:?}"
        ));
    }
    Ok(())
}

/// Checks sheet 1 of an `.xlsx` workbook for the annotated KRAS G12S row.
pub(super) fn check_kras_workbook(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(b"PK") {
        return Err("not a zip/xlsx archive".into());
    }
    let parts = book::unzipped(bytes);
    let xml = book::text_of(&parts, "xl/worksheets/sheet1.xml");
    check_kras_sheet(&xml)
}

type Reply = (u16, String, Vec<(String, String)>);

/// Where the replies to a request are.
fn recording(path: &str, asked: &Value) -> &'static str {
    match path {
        "/search" if asked["assembly"] == "GRCh37" => "on_grch37",
        "/search" => "search",
        _ if asked["fields"] == json!(["names"]) => "transcripts",
        _ => "annotate",
    }
}

/// Answer as the service did. A name that isn't recorded shows that the command cut it wrongly.
pub(super) fn recorded(call: &Call) -> Reply {
    let reply = match &*call.path {
        "/info" => RECORDED["info"].clone(),
        path @ ("/search" | "/annotate") => {
            let asked: Value = serde_json::from_str(&call.body).unwrap();
            let mut reply = RECORDED[recording(path, &asked)].clone();
            let rows = reply["results"].as_array().unwrap().clone();
            let row = |name: &Value| {
                let row = rows.iter().find(|row| row["input"] == *name);
                row.unwrap_or_else(|| panic!("{name} isn't recorded"))
                    .clone()
            };
            let asked = asked["variants"].as_array().unwrap().iter();
            reply["results"] = asked.map(row).collect();
            reply
        }
        path => {
            let gene = path
                .strip_prefix("/gene/")
                .and_then(|path| path.split('?').next());
            let gene = gene.and_then(|gene| RECORDED["genes"].get(gene));
            gene.unwrap_or_else(|| panic!("{path} isn't recorded"))
                .clone()
        }
    };
    (200, reply.to_string(), Vec::new())
}

fn ask(
    service: impl Fn(&Call) -> Reply + Send + Sync,
    args: &[&str],
    typed: &[u8],
) -> (Output, Vec<Call>) {
    let (out, calls) = serve(&service, |url| {
        let mut child = command()
            .args(["--url", url, "table"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            // The command may stop before it has read everything.
            drop(stdin.write_all(typed));
        }
        child.wait_with_output()
    })
    .unwrap();
    page::agrees(&service, args, typed, &out);
    (out, calls)
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

/// The rows below the headings, each by the names of its columns.
fn rows(out: &Output, delimiter: char) -> Vec<BTreeMap<String, String>> {
    let mut lines = text(&out.stdout).lines().map(|line| line.split(delimiter));
    let heads: Vec<&str> = lines.next().unwrap().collect();
    let row = |cells: std::str::Split<'_, char>| {
        let cells: Vec<&str> = cells.collect();
        assert_eq!(cells.len(), heads.len(), "{cells:?}");
        let pairs = heads.iter().zip(cells);
        pairs
            .map(|(head, cell)| ((*head).to_owned(), cell.to_owned()))
            .collect()
    };
    lines.map(row).collect()
}

/// The table by its rows, for input with tabs. It must have an answer.
fn answered(args: &[&str], typed: &str) -> Vec<BTreeMap<String, String>> {
    let args: Vec<_> = args.iter().copied().chain(["-"]).collect();
    let (out, _) = ask(recorded, &args, typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let found = rows(&out, '\t');
    assert_eq!(found.len() + 1, typed.lines().count(), "a row is missing");
    found
}

/// What the command says about a table that it refuses. Nothing may be sent or written.
fn refused(args: &[&str], typed: &[u8]) -> String {
    let (out, calls) = ask(recorded, args, typed);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert_eq!((text(&out.stdout), calls.len()), ("", 0));
    text(&out.stderr).to_owned()
}

/// Every name in the requests, in order.
fn sent(calls: &[Call]) -> Vec<String> {
    let of = |call: &Call| -> Vec<String> {
        let body: Value = serde_json::from_str(&call.body).unwrap();
        serde_json::from_value(body["variants"].clone()).unwrap()
    };
    calls
        .iter()
        .filter(|call| call.path == "/search")
        .flat_map(of)
        .collect()
}

const PEOPLE: &str = "Patient,Age,Gene,Transcript,cDNA change,Protein change,ACMG,Phenotype
P1 Ada Example,41,KRAS,NM_004985.5,c.34G>A,p.(Gly12Ser),Pathogenic,\"fever, rash\"
P2 Bob Example,7,BRCA2,NM_000059.4,c.68-7T>A,,VUS,\"said \"\"no\"\"
twice\"
P3 Cyd Example,63,KRAS,,c.34T>A,,Likely pathogenic,none
";

#[test]
fn the_same_table_comes_back_with_our_columns_behind_it() {
    let (out, calls) = ask(recorded, &["-"], PEOPLE.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let told = text(&out.stdout);
    let head = "Patient,Age,Gene,Transcript,cDNA change,Protein change,ACMG,Phenotype,hgvs_status,hgvs_note,hgvs_read_as,hgvs_gene,hgvs_c,hgvs_p,hgvs_g,clinvar_id,clinvar_class,clinvar_stars,clinvar_differs,gnomad_frequency,hgvs_data\n";
    assert_eq!(told.lines().next().unwrap(), head.trim_end());
    let day = told.split("asked ").nth(1).unwrap().get(..10).unwrap();
    let data =
        format!("\"GRCh38, clinvar 2026_May, gnomad 4.1 exomes, names 2026-12-23, asked {day}\"");
    let expected = format!(
        "{head}P1 Ada Example,41,KRAS,NM_004985.5,c.34G>A,p.(Gly12Ser),Pathogenic,\"fever, rash\",ok,,NM_004985.5:c.34G>A,KRAS,NM_004985.5:c.34G>A,NP_004976.2:p.(Gly12Ser),NC_000012.12:g.25245351C>T,12584,Pathogenic,2,no,0.00000342331,{data}
P2 Bob Example,7,BRCA2,NM_000059.4,c.68-7T>A,,VUS,\"said \"\"no\"\"
twice\",ok,,NM_000059.4:c.68-7T>A,BRCA2,NM_000059.4:c.68-7T>A,,NC_000013.11:g.32319070T>A,52187,Benign,3,yes,0.00246904,{data}
P3 Cyd Example,63,KRAS,,c.34T>A,,Likely pathogenic,none,not_read,\"NM_004985.5, the default transcript of KRAS, has G there. It fits on none of the others.\",,,,,,,,,,,{data}
"
    );
    assert_eq!(told, expected.replace("\"\"\ntwice", "\"\" twice"));
    let file = std::env::temp_dir().join(format!("table-notes-{}.csv", std::process::id()));
    let (saved, _) = ask(
        recorded,
        &["-", "-o", file.to_str().unwrap()],
        PEOPLE.as_bytes(),
    );
    assert!(saved.status.success() && saved.stdout.is_empty());
    assert_eq!(std::fs::read(file).unwrap(), expected.as_bytes());
    assert_eq!(
        sent(&calls),
        [
            "NM_004985.5:c.34G>A p.(Gly12Ser)",
            "NM_000059.4:c.68-7T>A",
            "KRAS c.34T>A"
        ]
    );
}

#[test]
fn nothing_but_names_leaves_the_computer() {
    let (_, calls) = ask(recorded, &["-"], PEOPLE.as_bytes());
    for call in &calls {
        for private in [
            "Example", "Ada", "P1", "41", "fever", "rash", "said", "Patho", "VUS", "ACMG",
        ] {
            assert!(
                !call.body.contains(private),
                "{private} was sent: {}",
                call.body
            );
        }
    }
    let bodies: Vec<Value> = calls
        .iter()
        .filter(|call| !call.body.is_empty())
        .map(|call| serde_json::from_str(&call.body).unwrap())
        .collect();
    assert_eq!(
        bodies,
        [
            json!({"assembly": "GRCh38", "variants": ["NM_004985.5:c.34G>A p.(Gly12Ser)", "NM_000059.4:c.68-7T>A", "KRAS c.34T>A"]}),
            json!({"assembly": "GRCh38", "transcripts": "canonical", "fields": ["gnomad"], "variants": ["NC_000012.12:g.25245351C>T", "NC_000013.11:g.32319070T>A"]}),
        ]
    );
}

#[test]
fn a_dry_run_shows_the_columns_and_names_and_sends_nothing() {
    let (out, calls) = ask(recorded, &["--dry-run", "-"], PEOPLE.as_bytes());
    assert_eq!((out.status.code(), calls.len()), (Some(0), 0));
    assert_eq!(
        text(&out.stdout),
        "row\tname\tnote\n2\tNM_004985.5:c.34G>A p.(Gly12Ser)\t\n3\tNM_000059.4:c.68-7T>A\t\n4\tKRAS c.34T>A\t\n"
    );
    assert_eq!(
        text(&out.stderr),
        "Headings: row 1. Gene: 'Gene' (3). Transcript: 'Transcript' (4). DNA change: 'cDNA change' (5). Protein change: 'Protein change' (6). Classification: 'ACMG' (7).\nNothing was sent.\n"
    );
}

#[test]
fn the_summary_counts_rows_in_and_out() {
    let (out, _) = ask(recorded, &["-"], PEOPLE.as_bytes());
    let said = text(&out.stderr);
    assert_eq!(
        said.lines().nth(1).unwrap(),
        "3 rows in, 3 rows out: 2 ok, 0 to check, 1 not read, 0 without a variant. 1 differs from ClinVar.",
        "{said}"
    );
    let (out, _) = ask(recorded, &["-", "--quiet"], PEOPLE.as_bytes());
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn a_file_goes_to_a_file_and_never_over_itself() {
    let folder = std::env::temp_dir().join(format!("hgvs-table-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (given, made) = (folder.join("in.csv"), folder.join("out.csv"));
    std::fs::write(&given, PEOPLE).unwrap();
    let (given, made) = (given.to_str().unwrap(), made.to_str().unwrap());
    let (out, _) = ask(recorded, &[given, "-o", made], b"");
    assert_eq!((out.status.code(), text(&out.stdout)), (Some(0), ""));
    let written = std::fs::read_to_string(made).unwrap();
    assert!(written.starts_with("Patient,Age,Gene"), "{written}");
    assert!(refused(&[given, "-o", given], b"").contains("must not overwrite"));
    assert_eq!(std::fs::read_to_string(given).unwrap(), PEOPLE);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn every_byte_that_was_there_stays() {
    let given = b"\xef\xbb\xbfTable S1: \"variants\"\r\n\r\nNr;Gene;cDNA;Note\r\n1;KRAS;c.34G>A;caf\xc3\xa9\r\n;;;\r\n* = new;\r\n";
    let file = std::env::temp_dir().join(format!("table-original-{}.csv", std::process::id()));
    let (out, _) = ask(recorded, &["-", "-o", file.to_str().unwrap()], given);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let made = std::fs::read_to_string(file).unwrap();
    let made: Vec<&str> = made.split("\r\n").collect();
    let given: Vec<&str> = text(given).split("\r\n").collect();
    assert_eq!(made.len(), given.len());
    for (made, given) in made.iter().zip(&given) {
        assert!(made.starts_with(given), "{given} became {made}");
    }
    let shape: Vec<_> = made.iter().map(|line| line.split(';').count()).collect();
    assert_eq!(shape, [17, 1, 17, 17, 17, 17, 1]);
}

#[test]
fn bytes_that_are_not_utf_8_stay_as_they_are() {
    let given = b"\xef\xbb\xbfGene,cDNA,Name\nKRAS,c.34G>A,Ren\xe9\xef\xbb\xbfe\n";
    let (out, _) = ask(recorded, &["-"], given);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let kept = b"\nKRAS,c.34G>A,Ren\xe9 e,check,";
    assert!(out.stdout.windows(kept.len()).any(|part| part == kept));
}

#[test]
fn a_stray_quote_never_swallows_rows() {
    let found = answered(
        &[],
        "Gene\tcDNA\tNote\nKRAS\tc.34G>A\t\"new\nKRAS\tc.35G>A\t5\" long\nKRAS\tc.34G>A\t\"x\" y\n",
    );
    let notes: Vec<_> = found.iter().map(|row| row["Note"].as_str()).collect();
    assert_eq!(notes, ["\"new", "5\" long", "\"x\" y"]);
}

#[test]
fn our_columns_from_an_earlier_run_stay_beside_the_new_ones() {
    let found = answered(
        &[],
        "Gene\tcDNA\thgvs_status\thgvs_c\nKRAS\tc.34G>A\tok\told\n",
    );
    assert_eq!(
        (&*found[0]["hgvs_status"], &*found[0]["hgvs_c"]),
        ("ok", "old")
    );
    assert_eq!(found[0]["hgvs_status_2"], "check");
    assert_eq!(found[0]["hgvs_c_2"], "NM_004985.5:c.34G>A");
}

#[test]
fn every_kind_of_file_keeps_its_rows_and_bytes() {
    let rows = [
        "\"Table, 1; a\tb\"",
        "",
        "Gene|cDNA|Note",
        "KRAS|c.34G>A|\"x\"\"y\"",
        "CFTR|c.1521_1523del|",
        "|| ",
    ];
    let output = std::env::temp_dir().join(format!("table-endings-{}.tsv", std::process::id()));
    for delimiter in [",", ";", "\t"] {
        for end in ["\n", "\r\n", "\r"] {
            for (mark, last) in [("", end), ("\u{feff}", end), ("", "")] {
                let given: Vec<_> = rows.iter().map(|row| row.replace('|', delimiter)).collect();
                let file = format!("{mark}{}{last}", given.join(end));
                let (out, _) = ask(
                    recorded,
                    &["-", "-o", output.to_str().unwrap()],
                    file.as_bytes(),
                );
                assert_eq!(
                    out.status.code(),
                    Some(0),
                    "{file:?}: {}",
                    text(&out.stderr)
                );
                let made = std::fs::read_to_string(&output).unwrap();
                let (shown, _) = ask(recorded, &["-"], file.as_bytes());
                assert_eq!(
                    text(&shown.stdout),
                    made.replace(end, "\n")
                        .replace("Table, 1; a\tb", "Table, 1; a b")
                );
                assert_eq!(
                    (made.starts_with('\u{feff}'), made.ends_with(end)),
                    (!mark.is_empty(), !last.is_empty())
                );
                let made: Vec<_> = made.trim_start_matches('\u{feff}').split(end).collect();
                assert_eq!(
                    made.len(),
                    rows.len() + usize::from(!last.is_empty()),
                    "{file:?}"
                );
                for (made, given) in made.iter().zip(&given) {
                    assert!(made.starts_with(given), "{given:?} became {made:?}");
                }
                assert!(
                    text(&out.stderr).contains("3 rows in, 3 rows out: 0 ok, 2 to check"),
                    "{}",
                    text(&out.stderr)
                );
            }
        }
    }
}

#[test]
fn quotes_hold_a_cell_together_and_never_join_rows() {
    // A space behind the quote doesn't end the text at its comma.
    let typed = b"Person,Gene,cDNA\n\"Example, Ada\" ,KRAS,c.34G>A\n";
    let (out, calls) = ask(recorded, &["-"], typed);
    assert_eq!(sent(&calls), ["KRAS c.34G>A"]);
    assert!(
        text(&out.stdout)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("\"Example, Ada\" ,KRAS,c.34G>A,check,")
    );
    // An open quote in a table with tabs, and another cell below that ends with one.
    let typed =
        "Note\tGene\tcDNA\n\"wide\tKRAS\tc.34G>A\nx\tKRAS\tc.35G>A\nsaid \"no\"\tKRAS\tc.35G>A\n";
    let found = answered(&[], typed);
    assert_eq!(found.len(), 3);
}

#[test]
fn terminal_and_saved_table_differ_only_where_the_name_would_be_hidden() {
    let file = std::env::temp_dir().join(format!("table-display-{}.tsv", std::process::id()));
    let typed = "Gene\tcDNA\tNote\nKRAS\tc.34G>A\tA\u{200b}B\u{9b}C\x1b[2J\n";
    let (saved, _) = ask(
        recorded,
        &["-", "-o", file.to_str().unwrap()],
        typed.as_bytes(),
    );
    assert!(saved.status.success() && saved.stdout.is_empty());
    let raw = std::fs::read_to_string(file).unwrap();
    assert_eq!(
        raw.split('\n').nth(1).unwrap().split('\t').nth(2),
        Some("A\u{200b}B\u{9b}C\x1b[2J")
    );
    let (shown, _) = ask(recorded, &["-"], typed.as_bytes());
    assert_eq!(
        text(&shown.stdout),
        raw.replace("A\u{200b}B\u{9b}C\x1b[2J", "A B C [2J")
    );
}

#[test]
fn terminal_carriage_returns_in_cells_do_not_rewrite_the_row() {
    let typed = b"Gene,cDNA,Note\r\nKRAS,c.34G>A,\"first\rthen\nnext\tlast\"\r\n";
    let file = std::env::temp_dir().join(format!("table-returns-{}.csv", std::process::id()));
    let (saved, _) = ask(recorded, &["-", "-o", file.to_str().unwrap()], typed);
    assert!(saved.status.success() && saved.stdout.is_empty());
    let raw = std::fs::read_to_string(file).unwrap();
    assert!(raw.contains("\r\nKRAS,c.34G>A,\"first\rthen\nnext\tlast\","));
    let (shown, _) = ask(recorded, &["-"], typed);
    assert_eq!(
        text(&shown.stdout),
        raw.replace("\r\n", "\n")
            .replace("first\rthen\nnext\tlast", "first then next last")
    );
}
