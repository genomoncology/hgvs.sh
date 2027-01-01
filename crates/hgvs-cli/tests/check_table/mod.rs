//! `hgvs table`: a table in, the same table out, with our columns behind it.
//! The replies are a real service's, recorded by record.py. The people in these tables are made up.

mod above;
pub(crate) mod book;
mod builds;
mod codes;
mod columns;
mod elsewhere;
mod excel;
mod four_columns;
mod genes;
mod hidden;
mod listed;
mod notes;
mod page;
mod papers;
mod places;
mod private;
mod refused;
mod silent;
mod stretches;

use super::command;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Output, Stdio};
use std::sync::LazyLock;

static RECORDED: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("replies.json")).unwrap());

static FILE_CASES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/files/questions.json")).unwrap()
});

fn table_cells<const N: usize>(key: &str) -> [&'static str; N] {
    std::array::from_fn(|i| FILE_CASES["tables"][key][i].as_str().unwrap())
}

pub(super) static TABLE_HEADS: LazyLock<[&str; 13]> = LazyLock::new(|| table_cells("added"));
pub(super) static KRAS_G12S: LazyLock<[&str; 12]> = LazyLock::new(|| table_cells("expected"));

/// The last cell of a row on GRCh38, up to the day.
static DATA: LazyLock<String> = LazyLock::new(|| {
    let names = RECORDED["search"]["releases"]["names"].as_str().unwrap();
    format!("GRCh38, clinvar 2026_May, gnomad 4.1 exomes, names {names}, asked ")
});

pub(super) fn data_prefix() -> &'static str {
    &DATA
}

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
        .zip(table_cells::<2>("header").into_iter().chain(*TABLE_HEADS))
    {
        let cell = format!("{col}1");
        let got = map.get(&cell).map(String::as_str).unwrap_or("");
        if got != want {
            return Err(format!("cell {cell}: got {got:?}, want {want:?}"));
        }
    }
    for (col, want) in cols.zip(table_cells::<2>("row").into_iter().chain(*KRAS_G12S)) {
        let cell = format!("{col}2");
        let got = map.get(&cell).map(String::as_str).unwrap_or("");
        if got != want {
            return Err(format!("cell {cell}: got {got:?}, want {want:?}"));
        }
    }
    let data = map.get("O2").map(String::as_str).unwrap_or("");
    // The recordings that this is for are of different days.
    let prefix = "GRCh38, clinvar 2026_May, gnomad 4.1 exomes, names ";
    if !data.starts_with(prefix) {
        return Err(format!("cell O2: got {data:?}, want prefix {prefix:?}"));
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
        "/annotate" => "annotate",
        _ => panic!("{path} isn't recorded"),
    }
}

/// Answer as the service did. A name that isn't recorded shows that the command cut it wrongly.
pub(super) fn recorded(call: &Call) -> Reply {
    if call.path == "/info" {
        return (200, RECORDED["info"].to_string(), Vec::new());
    }
    let asked: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let mut reply = RECORDED[recording(&call.path, &asked)].clone();
    let rows = reply["results"].as_array().unwrap().clone();
    let row = |name: &Value| {
        let row = rows.iter().find(|row| row["input"] == *name);
        row.unwrap_or_else(|| panic!("{name} isn't recorded"))
            .clone()
    };
    let asked = asked["variants"].as_array().unwrap().iter();
    reply["results"] = asked.map(row).collect();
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
///
/// Most rows here are about KRAS and BRAF, which ClinVar has classes for tumors of. `beside/files.rs`
/// and the shared examples look at that sentence, so the notes come without it.
fn rows(out: &Output, delimiter: char) -> Vec<BTreeMap<String, String>> {
    let mut found = whole_rows(out, delimiter);
    for note in found.iter_mut().filter_map(|row| row.get_mut("hgvs_note")) {
        while let Some(middle) = note.find(" for tumors: ") {
            let start = note[..middle].rfind("ClinVar ").unwrap();
            let end = middle + note[middle..].find('.').unwrap() + 1;
            let before = note[..start].trim_end().len();
            note.replace_range(before..end, "");
        }
        *note = note.trim_start().to_owned();
    }
    found
}

fn whole_rows(out: &Output, delimiter: char) -> Vec<BTreeMap<String, String>> {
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
    let data = format!("\"{}{day}\"", data_prefix());
    let tumors = "ClinVar 12584 for tumors: somatic_clinical_impact: Tier I - Strong (for diagnosis (1); also Tier II - Potential, for diagnosis (1)), oncogenicity: Oncogenic.";
    let expected = format!(
        "{head}P1 Ada Example,41,KRAS,NM_004985.5,c.34G>A,p.(Gly12Ser),Pathogenic,\"fever, rash\",ok,\"{tumors}\",NM_004985.5:c.34G>A,KRAS,NM_004985.5:c.34G>A,NP_004976.2:p.(Gly12Ser),NC_000012.12:g.25245351C>T,12584,Pathogenic,2,no,0.00000342331,{data}
P2 Bob Example,7,BRCA2,NM_000059.4,c.68-7T>A,,VUS,\"said \"\"no\"\"
twice\",ok,\"NM_000059.4: 7 bases from a splice site, so it may affect splicing.\",NM_000059.4:c.68-7T>A,BRCA2,NM_000059.4:c.68-7T>A,,NC_000013.11:g.32319070T>A,52187,Benign,3,yes,0.00246904,{data}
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
            json!({"variants": ["NM_004985.5:c.34G>A p.(Gly12Ser)", "NM_000059.4:c.68-7T>A", "KRAS c.34T>A"]}),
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
    // The note has a semicolon of its own, in quotes.
    let count = |line: &&str| {
        line.split('"')
            .step_by(2)
            .flat_map(|part| part.split(';'))
            .count()
    };
    let shape: Vec<_> = made.iter().map(count).collect();
    assert!(
        made[3].contains(";\"The table names no transcript"),
        "{}",
        made[3]
    );
    // The title has a quoted word, which starts another part, and so does the quoted note.
    assert_eq!(shape, [18, 1, 17, 18, 17, 17, 1]);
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

#[test]
fn only_a_whole_printed_address_goes_out_unchanged() {
    let names = [
        "GRCh37-17-7577094-G-A",
        "7-140753336-A-T",
        "grch38‐chr7‑140753336‒a–t",
        "hg19—X―1196876−C-G",
        "hg38-mt-1-g-c",
        "chrM-1-GA-A",
        "GRCh37-Y-2600000-T-A",
        "b37-7-140453136-A-*",
        "NCBI38-7-140753336-.-T",
    ];
    let typed = format!("Variant\n {} \n", names.join(" \n "));
    for args in [
        vec!["--dry-run", "-"],
        vec!["--dry-run", "--dna-column", "Variant", "-"],
    ] {
        let (out, calls) = ask(recorded, &args, typed.as_bytes());
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let mut expected = String::from("row\tname\tnote\n");
        for (i, name) in names.iter().enumerate() {
            expected.push_str(&format!("{}\t{name}\t\n", i + 2));
        }
        assert_eq!(text(&out.stdout), expected);
        assert!(calls.is_empty());
    }
    for other in [
        "7-14-2025",
        "2025-07-14",
        "555-123-4567",
        "HLA-A",
        "NKX2-5",
        "1-2-A-B",
        "7-140753336-140753339",
        "7-140753336-A--T",
        "id GRCh37-17-7577094-G-A",
        "7-140753336-A-T extra",
    ] {
        let typed = format!("Variant\n{other}\n");
        let (out, calls) = ask(recorded, &["--dry-run", "-"], typed.as_bytes());
        assert_eq!(out.status.code(), Some(2), "{other}: {}", text(&out.stdout));
        assert!(calls.is_empty());
    }
}

fn address_reply(call: &Call) -> Reply {
    static REPLIES: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../../conformance/notes/replies.json")).unwrap()
    });
    let replies = &*REPLIES;
    if call.path == "/info" {
        let mut info = replies["info"].clone();
        for build in info["assemblies"].as_array_mut().unwrap() {
            build["sources"] = json!(["names", "clinvar"]);
            build["fields"]
                .as_array_mut()
                .unwrap()
                .retain(|f| !f.as_str().unwrap().starts_with("gnomad"));
            build["releases"].as_object_mut().unwrap().remove("gnomad");
        }
        return (200, info.to_string(), vec![]);
    }
    assert_eq!(call.path, "/search");
    let body: Value = serde_json::from_str(&call.body).unwrap();
    if body["variants"] == json!(["NM_004333.6:c.1799T>A"]) {
        assert_eq!(body, json!({"variants":["NM_004333.6:c.1799T>A"]}));
        // This recording is of another day.
        let mut reply: Value = serde_json::from_str(&recorded(call).1).unwrap();
        reply["releases"] = replies["search"]["GRCh38"]["releases"].clone();
        return (200, reply.to_string(), vec![]);
    }
    let name = body["variants"][0].as_str().unwrap();
    let build = body["assembly"].as_str().unwrap_or("GRCh38");
    match name {
        "GRCh37-17-7577538-C-T" => assert_eq!(body, json!({"assembly":"GRCh37","variants":[name]})),
        "GRCh38-17-7577538-C-T" => assert_eq!(body, json!({"assembly":"GRCh38","variants":[name]})),
        "17-7577538-C-T" => assert_eq!(body["variants"], json!([name])),
        _ => panic!("unexpected request {body}"),
    }
    let mut reply = replies["search"][build].clone();
    let mut row = reply["results"][2].clone();
    row["input"] = json!(name);
    row.as_object_mut()
        .unwrap()
        .remove("same_number_on_other_build");
    reply["results"] = json!([row]);
    (200, reply.to_string(), vec![])
}

#[test]
fn printed_addresses_in_a_column_keep_the_change_and_build() {
    const OLD: &str = "GRCh37-17-7577538-C-T";
    const NEW: &str = "GRCh38-17-7577538-C-T";
    let mixed = format!("Variant\n{OLD}\nNM_004333.6:c.1799T>A\n");
    let (out, _) = ask(address_reply, &["-"], mixed.as_bytes());
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        rows(&out, '\t')
            .iter()
            .map(|r| &r["hgvs_g"])
            .collect::<Vec<_>>(),
        ["NC_000017.10:g.7577538C>T", "NC_000007.14:g.140753336A>T"]
    );
    let typed = format!("ID\tVariant\n1\t{OLD}\n2\t{NEW}\n3\t{OLD}\n");
    for args in [vec!["-"], vec!["--address", "--dna-column", "Variant", "-"]] {
        let (out, _) = ask(address_reply, &args, typed.as_bytes());
        assert!(out.status.success(), "{}", text(&out.stderr));
        let got = rows(&out, '\t');
        for build in ["GRCh37", "GRCh38"] {
            assert!(
                text(&out.stderr).contains(&format!("no gnomAD frequencies for {build},")),
                "{}",
                text(&out.stderr)
            );
        }
        assert_eq!(got.len(), 3);
        for (at, (name, build, change)) in [
            (OLD, "GRCh37", "NC_000017.10:g.7577538C>T"),
            (NEW, "GRCh38", "NC_000017.11:g.7577538C>T"),
            (OLD, "GRCh37", "NC_000017.10:g.7577538C>T"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = &got[at];
            assert_eq!(row["ID"], (at + 1).to_string());
            assert_eq!(row["Variant"], name);
            assert_eq!(row["hgvs_g"], change);
            assert_eq!(row["hgvs_data"].split(',').next(), Some(build));
            let expected = args
                .contains(&"--address")
                .then(|| format!("/variant/{name}"));
            assert_eq!(row.get("hgvs_address"), expected.as_ref());
        }
    }
}

#[test]
fn sample_numbers_are_never_looked_up_by_guessing() {
    let service = |call: &Call| {
        for id in ["17-1234-A-T", "12-25245300-C-A"] {
            assert!(
                !call.body.contains(id) && !call.path.contains(id),
                "{}",
                call.body
            );
        }
        recorded(call)
    };
    for (columns, fields, name) in [
        ("Variant", "chr7:g.140753336A>T", "chr7:g.140753336A>T"),
        ("Gene\tProtein", "BRAF\tp.Val600Glu", "BRAF p.Val600Glu"),
    ] {
        for heading in ["Sample ID", "Number"] {
            let table =
                format!("{heading}\t{columns}\n17-1234-A-T\t{fields}\n12-25245300-C-A\t{fields}\n");
            let (out, calls) = ask(service, &["-"], table.as_bytes());
            assert!(out.status.success(), "{}", text(&out.stderr));
            assert_eq!(sent(&calls).first().unwrap(), name);
            if heading == "Sample ID" {
                assert!(!text(&out.stderr).contains("'Sample ID' holds places"));
            }
            if columns == "Variant" {
                assert_eq!(
                    rows(&out, '\t')
                        .iter()
                        .map(|r| &r["hgvs_g"])
                        .collect::<Vec<_>>(),
                    ["NC_000007.14:g.140753336A>T"; 2]
                );
            }
        }
    }
    // Dashes in adjoining identifiers do not turn an accession into a printed row.
    let extra = b"Variant\nSpecimen NC_000007.13:g.140453136A>T note-A-17-22-4\n";
    let (out, _) = ask(recorded, &["--dry-run", "-"], extra);
    let name = text(&out.stdout)
        .lines()
        .nth(1)
        .unwrap()
        .split('\t')
        .nth(1)
        .unwrap();
    assert_eq!(name, "NC_000007.13:g.140453136A>T");
    let typed = b"Sample ID\nNM_004333.6:c.1799T>A\n17-1234-A-T\n";
    refused(&["-"], typed);
    refused(&["--dna-column", "Sample ID", "-"], typed);
    for heading in [
        "Sample",
        "patientNumber",
        "CASE",
        "Order no.",
        "ID",
        "Study identifier",
        "sampleid",
        "PATIENTID",
        "caseNo",
    ] {
        let table = format!("{heading}\n17-1234-A-T\n12-25245300-C-A\n");
        refused(&["-"], table.as_bytes());
        if !matches!(heading, "ID" | "Study identifier") {
            refused(&["--dna-column", heading, "-"], table.as_bytes());
            continue;
        }
        let (out, _) = ask(
            recorded,
            &["--dry-run", "--dna-column", heading, "-"],
            table.as_bytes(),
        );
        assert_eq!(
            text(&out.stdout),
            "row\tname\tnote\n2\t17-1234-A-T\t\n3\t12-25245300-C-A\t\n"
        );
    }
}

#[test]
fn a_bare_row_needs_a_variant_heading_or_a_choice() {
    const BARE: &str = "17-7577538-C-T";
    const LABELLED: &str = "GRCh38-17-7577538-C-T";
    let looked_up = |heading: &str, name: &str, options: &[&str]| {
        let table = format!("{heading}\n{name}\n");
        let (out, calls) = ask(address_reply, options, table.as_bytes());
        assert!(out.status.success(), "{heading} {}", text(&out.stderr));
        assert_eq!(sent(&calls).first().unwrap(), name);
        let result = rows(&out, '\t');
        assert_eq!(result[0][heading], name);
        assert_eq!(result[0]["hgvs_g"], "NC_000017.11:g.7577538C>T");
    };
    for heading in [
        "Variant ID",
        "variant_id",
        "gnomAD ID",
        "gnomad",
        "DNA",
        "HGVS",
        "Mutation",
    ] {
        looked_up(heading, BARE, &["-"]);
    }
    for heading in [
        "Barcode",
        "Specimen",
        "MRN",
        "Subject",
        "Participant",
        "Accession",
        "Lab number",
        "Pt",
        "Tube",
        "Name",
        "Notes",
        "Position",
        "Sample Variant ID",
        "Patient DNA",
        "Case Variant",
        "Variant Order ID",
        "Specimen Variant ID",
        "ID",
    ] {
        let table = format!("{heading}\n17-1234-A-T\n");
        if !matches!(
            heading,
            "Accession" | "Lab number" | "Name" | "Notes" | "Position" | "ID"
        ) {
            refused(&["-"], table.as_bytes());
            refused(&["--dna-column", heading, "-"], table.as_bytes());
            refused(&["-"], format!("{heading}\n{LABELLED}\n").as_bytes());
            continue;
        }
        for args in [vec!["-"], vec!["--dry-run", "-"]] {
            let (out, calls) = ask(address_reply, &args, table.as_bytes());
            assert!(calls.is_empty(), "{heading} sent {:?}", sent(&calls));
            assert_eq!(out.status.code(), Some(2), "{heading}");
            assert!(out.stdout.is_empty());
            let message = text(&out.stderr);
            assert!(
                message.contains(heading) && message.contains("--dna-column"),
                "{message}"
            );
        }
        looked_up(heading, BARE, &["--dna-column", heading, "-"]);
        looked_up(heading, LABELLED, &["-"]);
    }
}

#[test]
fn json_lines_preview_and_output_keep_the_objects() {
    let help = command().args(["table", "--help"]).output().unwrap();
    let help = text(&help.stdout);
    for word in [
        "JSON Lines",
        ".jsonl",
        ".ndjson",
        "variants.jsonl --dry-run",
    ] {
        assert!(help.contains(word), "missing {word}");
    }
    for ext in ["jsonl", "ndjson"] {
        let path = std::env::temp_dir().join(format!("table-{}.{}", std::process::id(), ext));
        let original = r#"{"id":"001","Variant":"KRAS c.34G>A","other":[1.00,null]}"#;
        std::fs::write(&path, original).unwrap();
        let run = |args: &[&str]| {
            serve(recorded, |url| {
                command()
                    .args(["--url", url, "table"])
                    .arg(&path)
                    .args(args)
                    .output()
            })
            .unwrap()
        };
        let (preview, calls) = run(&["--dry-run"]);
        assert!(calls.is_empty());
        assert_eq!(
            text(&preview.stdout),
            "row\tname\tnote\n2\tKRAS c.34G>A\t\n"
        );
        let (out, calls) = run(&[]);
        assert_eq!(sent(&calls), ["KRAS c.34G>A"]);
        assert!(text(&out.stdout).starts_with(original.trim_end_matches('}')));
        let row: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(row["hgvs_g"], "NC_000012.12:g.25245351C>T");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn json_lines_explains_the_broken_line_and_checks_output_first() {
    let file = std::env::temp_dir().join(format!("broken-table-{}.jsonl", std::process::id()));
    for bad in ["{", "[]", "", r#"{"id":1,"id":2}"#] {
        std::fs::write(&file, format!("{{\"Variant\":\"KRAS c.34G>A\"}}\n{bad}\n")).unwrap();
        let (out, calls) = serve(recorded, |url| {
            command().args(["--url", url, "table"]).arg(&file).output()
        })
        .unwrap();
        assert!(calls.is_empty());
        assert_eq!(out.status.code(), Some(2));
        let message = text(&out.stderr);
        assert!(
            message.contains("line 2")
                && message.contains("one object")
                && !message.contains("line 1"),
            "{message}"
        );
        if bad.contains("id") {
            assert!(message.contains("duplicate"), "{message}");
        }
    }
    std::fs::remove_file(file).unwrap();
    for ext in ["csv", "ndjson"] {
        let file = std::env::temp_dir().join(format!("empty-table-{}.{}", std::process::id(), ext));
        std::fs::write(&file, "").unwrap();
        let out = command()
            .arg("table")
            .arg(&file)
            .args(["-o", "checked.xlsx"])
            .output()
            .unwrap();
        assert!(
            text(&out.stderr).contains("can't become an Excel file"),
            "{}",
            text(&out.stderr)
        );
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
fn output_name_is_checked_before_reading_the_chosen_sheet() {
    let run = |bytes: &[u8]| {
        let mut child = command()
            .args(["table", "-", "--sheet", "absent", "-o", "checked.xlsm"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(bytes).unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        text(&out.stderr).to_owned()
    };
    assert!(run(&workbook()).contains("name it .xlsx"));
    assert!(run(b"").contains("Only an Excel file has sheets"));
}

#[test]
fn shared_file_tables() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/files");
    let temp = std::env::temp_dir().join(format!("tables-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let routes: Value =
        serde_json::from_str(include_str!("../../../../conformance/files/service.json")).unwrap();
    let answer = |call: &Call| {
        let route = routes["tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["path"] == call.path)
            .unwrap();
        let body = if call.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&call.body).unwrap()
        };
        assert_eq!(route["body"], body);
        (200, route["response"].to_string(), vec![])
    };
    serve(answer, |url| {
        let client = hgvs_sh::Client::new(url).unwrap();
        for format in FILE_CASES["tables"]["formats"].as_array().unwrap() {
            let ext = format.as_str().unwrap();
            let from = root.join(format!("variants.{ext}"));
            let to = temp.join(format!("checked.{ext}"));
            let mut table = hgvs_sh::Table::open(&from).unwrap();
            table.plan().unwrap();
            table.annotate(&client).unwrap().save(&to).unwrap();
            let native = std::fs::read(&to)?;
            let cli = temp.join(format!("command.{ext}"));
            let out = command()
                .args(["--url", url, "table"])
                .arg(&from)
                .arg("-o")
                .arg(&cli)
                .output()?;
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let made = std::fs::read(cli)?;
            if ext == "xlsx" {
                for bytes in [native, made] {
                    check_kras_workbook(&bytes).unwrap();
                }
            } else {
                assert_eq!(native, made);
                check_saved_cells(ext, native);
            }
        }
        std::fs::remove_dir_all(temp)?;
        Ok(())
    })
    .unwrap();
}

fn check_saved_cells(ext: &str, bytes: Vec<u8>) {
    let case = &FILE_CASES["tables"];
    let strings = |key: &str| serde_json::from_value::<Vec<String>>(case[key].clone()).unwrap();
    let headers = [strings("header"), strings("added")].concat();
    let expected = [strings("row"), strings("expected")].concat();
    let cells = if ext == "jsonl" {
        let record: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(record.as_object().unwrap().len(), headers.len());
        headers
            .iter()
            .map(|key| match record.get(key).unwrap() {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            })
            .collect::<Vec<_>>()
    } else {
        let sheet =
            hgvs_sh::table::Sheet::read(bytes, if ext == "csv" { b',' } else { b'\t' }).unwrap();
        assert_eq!(sheet.cells().count(), 2);
        assert_eq!(sheet.row(0), headers);
        sheet.row(1).to_vec()
    };
    let (release, values) = cells.split_last().unwrap();
    assert_eq!(values, expected, "{ext}");
    assert!(release.starts_with(case["releasePrefix"].as_str().unwrap()));
}
