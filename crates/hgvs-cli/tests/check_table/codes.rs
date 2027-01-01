//! dbSNP writes `rs334`: small letters and no zero in front. `RS1043` can be a study's code for a
//! person, and `RS001` is one, so they stay on the computer.

use super::page::Page;
use super::private::agreeable;
use super::{ask, book, rows, sent, text};
use serde_json::{Value, json};
use std::process::Output;

const KEPT: &str = "A name such as RS1043 or rs001 can be a study's code for a person, so it stayed on your computer. If it is an rs number, write it in small letters and with no zero in front, as in rs1043.";

fn code(cell: &str, row: usize, column: &str, number: usize) -> String {
    format!(
        "'{cell}' in row {row} isn't an rs number, because dbSNP writes none with a zero in front. So column '{column}' ({number}) can hold a study's codes for people, and none of its rs numbers was sent. If the others are rs numbers, correct that cell."
    )
}

/// What is sent for a table, and what the command says.
fn run(args: &[&str], typed: &str) -> (Vec<String>, Output) {
    let args = [&["-"], args].concat();
    let (out, calls) = ask(agreeable, &args, typed.replace(',', "\t").as_bytes());
    if calls.is_empty() {
        return (Vec::new(), out);
    }
    (sent(&calls), out)
}

fn notes(out: &Output) -> Vec<String> {
    let found = rows(out, '\t').into_iter();
    found
        .map(|mut row| row.remove("hgvs_note").unwrap())
        .collect()
}

#[test]
fn codes_of_a_study_are_never_sent_without_a_choice() {
    for (codes, zero) in [
        (&["RS001", "RS002", "RS1043"][..], Some(("RS001", 2))),
        (&["RS1043"], None),
        (&["Rs1043", "rS1044"], None),
        (&["rs001", "rs1043"], Some(("rs001", 2))),
        (&["rs1043", "rs1044", "RS001-A"], Some(("RS001-A", 4))),
        (&["rs1043", "rs0"], Some(("rs0", 3))),
    ] {
        for heading in [
            "Study ID",
            "ID",
            "Name",
            "Initials",
            "Code",
            "Volunteer",
            "Proband",
            "Subject",
            "MRN",
        ] {
            let is_person = ["Subject", "MRN"].contains(&heading);
            let table: Vec<_> = codes.iter().map(|code| [*code, "34", "f"]).collect();
            let head = [heading, "Age", "Sex"];
            let lines = [&head[..]].into_iter();
            let all: Vec<&[&str]> = lines.chain(table.iter().map(|row| &row[..])).collect();
            let of = |by: &str| {
                let lines = all.iter().map(|row| row.join(by) + "\n");
                lines.collect::<String>()
            };
            for bytes in [
                of(",").into_bytes(),
                of("\t").into_bytes(),
                book::simple(&book::rows(&all)),
            ] {
                let (out, calls) = ask(agreeable, &["-"], &bytes);
                assert_eq!(out.status.code(), Some(2), "{heading} {codes:?}");
                assert!(calls.is_empty(), "{heading} {codes:?}");
                let said = text(&out.stderr);
                let want = match zero {
                    _ if is_person => "no column with DNA or protein changes".to_owned(),
                    Some((cell, row)) => code(cell, row, heading, 1),
                    None => KEPT.to_owned(),
                };
                assert!(said.contains(&want), "{said}");
                assert!(is_person || !said.contains("--dna-column"), "{said}");
            }
            // A choice sends capitals, and never a column with a zero in front.
            let (names, _) = run(&["--dna-column", "1"], &of(","));
            assert_eq!(names.is_empty(), is_person || zero.is_some(), "{names:?}");
            // What the message says works.
            if !is_person {
                let small = of(",")
                    .to_lowercase()
                    .replace("rs00", "rs")
                    .replace("rs0", "rs5");
                assert_eq!(
                    run(&[], &small).0.len(),
                    codes.len() - usize::from(small.contains("-a"))
                );
            }
        }
    }
}

#[test]
fn the_way_a_number_is_written_or_its_heading_lets_it_go() {
    for (typed, names) in [
        ("ID,Age\nrs334,34\n", &["rs334"][..]),
        ("rsID,Age\nRS334,34\n", &["rs334"]),
        ("SNP,Age\nRS334,34\n", &["rs334"]),
        ("dbSNP,Age\nRs334,34\n", &["rs334"]),
        ("rsID,Gene\nRS334,RS1\n", &["rs334"]),
        // Blank cells, and those that say nothing, don't end the run. Another text does.
        (
            "rsID,Age\nRS334,1\nNA,2\n-,3\n,4\nRS6025,5\n",
            &["rs334", "rs6025"],
        ),
        (
            "Gene,rsID\nHBB,RS334\nBRAF,novel\nF5,RS6025\nF5,rs6026\n",
            &["rs334", "rs6026"],
        ),
        // A small number goes from among others, and they stay.
        ("ID,Age\nrs334,34\nRS1043,35\n", &["rs334"]),
        // A zero in front keeps the column here under every heading.
        ("rsID,Age\nrs334,34\nRS001,35\n", &[]),
        // The codes don't stand in the way of a column with rs numbers.
        (
            "Study ID,Marker\nRS001,rs334\nRS1043,rs6025\n",
            &["rs334", "rs6025"],
        ),
        (
            "Variant,Marker\nRS1043,rs334\nRS1044,rs6025\n",
            &["rs334", "rs6025"],
        ),
    ] {
        assert_eq!(run(&[], typed).0, names, "{typed}");
    }
    let (_, out) = run(&[], "ID,Age\nrs334,34\nRS1043,35\n");
    assert_eq!(notes(&out)[1], KEPT);
    let (names, _) = run(&["--dna-column", "ID"], "ID,Age\nrs334,34\nRS1043,35\n");
    assert_eq!(names, ["rs334", "rs1043"]);
}

#[test]
fn a_change_is_asked_without_the_code_beside_it() {
    for (typed, names, said) in [
        (
            "DNA,Age\nKRAS c.35G>A RS1043,3\n",
            &["KRAS c.35G>A"][..],
            KEPT,
        ),
        (
            "Gene,DNA\nKRAS,c.35G>A \u{200b}rs334\n",
            &["KRAS c.35G>A rs334"],
            "",
        ),
        ("Gene,Protein\nKRAS,G12D (RS1043)\n", &["KRAS p.G12D"], KEPT),
        (
            "Gene,DNA,Protein\nKRAS,c.35G>A,RS1043\nKRAS,c.34G>A,G12S\n",
            &["KRAS c.35G>A", "KRAS c.34G>A p.G12S"],
            KEPT,
        ),
        (
            "Gene,DNA,Protein\nKRAS,RS1043,G12D\nKRAS,c.34G>A,\n",
            &["KRAS p.G12D", "KRAS c.34G>A"],
            KEPT,
        ),
        (
            "Gene,DNA,rsID\nKRAS,c.35G>A,rs1043\nKRAS,c.34G>A,RS001\n",
            &["KRAS c.35G>A", "KRAS c.34G>A"],
            &code("RS001", 3, "rsID", 3),
        ),
        (
            "Gene,DNA,rsID\nKRAS,c.35G>A,RS1043\n",
            &["KRAS c.35G>A rs1043"],
            "",
        ),
        (
            "Gene,DNA,Study ID\nKRAS,c.35G>A,RS1043\n",
            &["KRAS c.35G>A"],
            "",
        ),
        (
            "Gene,DNA\nKRAS,RS1043\nKRAS,c.35G>A\n",
            &["KRAS c.35G>A"],
            KEPT,
        ),
        (
            "Gene,Variant\nHFE,HFE region RS1043\nKRAS,c.35G>A\n",
            &["KRAS c.35G>A"],
            KEPT,
        ),
        (
            "Gene,DNA\nKRAS,c.35G>A rs334 RS1043\n",
            &["KRAS c.35G>A"],
            "more than one number",
        ),
    ] {
        let (sent, out) = run(&[], typed);
        assert_eq!(sent, names, "{typed}");
        let note = &notes(&out)[0];
        assert!(note.contains(said), "{typed}: {note}");
        let is_kept = said.contains("study's code");
        assert_eq!(note.contains("study's code"), is_kept, "{typed}: {note}");
    }
}

/// Capitals go only in an unbroken run below a heading, whatever genes stand beside them.
#[test]
fn the_heading_and_the_choice_end_at_another_table() {
    for lower in [
        "Patient,KRAS,BRAF",
        "Patient,Age,Sex",
        "Patient,HBB,KRAS",
        "Volunteer,CYP2C9,Sex",
        "Volunteer,Gene,MAF",
        "\n,Age,Sex",
        "\n,KRAS,BRAF",
        "\nPatient,KRAS,BRAF",
        ",,\n,KRAS,BRAF",
        "\n",
    ] {
        for (head, choices) in [
            (
                "SNP",
                &[&[][..], &["--dna-column", "1"], &["--dna-column", "SNP"]][..],
            ),
            (
                "Marker",
                &[&["--dna-column", "A"], &["--dna-column", "Marker"]],
            ),
        ] {
            let typed = format!("{head},Gene,MAF\nRS334,HBB,0.1\n{lower}\nRS1043,mut,wt\n");
            for args in choices {
                let (names, out) = run(args, &typed);
                assert_eq!(names, ["rs334"], "{args:?} {typed}");
                assert!(text(&out.stdout).trim_end().contains(KEPT), "{out:?}");
                // One with a zero in front keeps the numbers above it here too.
                let (names, out) = run(args, &typed.replace("RS1043", "RS001"));
                assert!(names.is_empty(), "{names:?}");
                let said = [text(&out.stdout), text(&out.stderr)].concat();
                assert!(said.contains("isn't an rs number"), "{said}");
            }
        }
    }
    // Only the chosen heading goes on.
    let typed = "Marker,Age\nRS334,1\nMarker,Age\nRS6025,2\nName,Age\nRS1043,3\n";
    let (names, _) = run(&["--dna-column", "Marker"], typed);
    assert_eq!(names, ["rs334", "rs6025"]);
    // A table that lacks a gene still says so.
    let (names, out) = run(&[], "Protein,Age\np.Gly12Asp,3\nRS1043,34\n");
    assert!(names.is_empty());
    assert!(text(&out.stderr).contains("--on"), "{out:?}");
}

/// A choice sends capitals from its column, and nothing from the columns beside it.
#[test]
fn a_choice_counts_for_its_own_column_only() {
    let typed = "Code,Protein\nRS1042,\nrs1043,\nRS1044,\n,RS12\n";
    let (names, out) = run(&["--dna-column", "Code", "--protein-column", "2"], typed);
    assert_eq!(names, ["rs1042", "rs1043", "rs1044"]);
    assert_eq!(notes(&out).pop().unwrap(), KEPT);
}

#[test]
fn a_workbook_takes_the_sheet_whose_numbers_go() {
    let codes = book::rows(&[&["Study ID", "Age"], &["RS1042", "34"], &["RS1043", "35"]]);
    let numbers = book::rows(&[&["Marker"], &["rs334"]]);
    let sheets = [("People", &*codes), ("SNPs", &*numbers)];
    let file = book::zipped(&book::parts(&sheets, "", ""));
    let (_, calls) = ask(agreeable, &["-"], &file);
    assert_eq!(sent(&calls), ["rs334"]);
}

#[test]
fn the_page_keeps_codes_and_says_what_to_do() {
    for (typed, said, chosen) in [
        ("Study ID,Age\nRS1043,35\n", KEPT, &["rs1043"][..]),
        (
            "Study ID,Age\nRS1043,35\nRS001,34\n",
            &code("RS001", 3, "Study ID", 1),
            &[],
        ),
    ] {
        let is_csv = json!({"isCsv": true});
        let mut page = Page::open(&agreeable, typed.as_bytes(), &is_csv).unwrap();
        let plan = page.plan(&json!({})).unwrap();
        assert_eq!(plan["fault"]["message"], said);
        page.plan(&json!({"tables": [{"columns": {"dna": 1}}]}))
            .unwrap();
        page.look_up().unwrap();
        assert_eq!(sent(&page.sent), chosen);
    }
}

#[test]
fn a_text_that_a_person_writes_for_a_row_keeps_codes_too() {
    let typed = b"Gene,DNA,Protein\nKRAS,c.35G>A,RS1043\nKRAS,c.34G>A,G12S\n";
    let mut page = Page::open(&agreeable, typed, &json!({"isCsv": true})).unwrap();
    page.plan(&json!({})).unwrap();
    for (text, names) in [
        ("RS1043", json!([])),
        ("rs001", json!([])),
        ("KRAS c.34G>A RS1044", json!([])),
        ("RS1 c.214G>A RS1044", json!([])),
        ("rs1043", json!(["rs1043"])),
        ("KRAS c.34G>A rs1044", json!(["KRAS c.34G>A rs1044"])),
        ("KRAS c.34G>A", json!(["KRAS c.34G>A"])),
        ("RS1 c.214G>A", json!(["RS1 c.214G>A"])),
    ] {
        let fixed = page
            .wait(&json!({"do": "correct", "row": 2, "text": text}))
            .unwrap();
        assert_eq!(fixed["names"], names, "{text}: {fixed}");
        let said = Value::to_string(&fixed);
        assert_eq!(said.contains(KEPT), names == json!([]), "{said}");
    }
}

#[test]
fn another_reason_goes_before_the_one_about_codes() {
    // Without headings nobody can choose the column by what it is.
    let (names, out) = run(&["--dna-column", "1"], "RS1042,34\nRS1043,35\n");
    assert!(names.is_empty());
    assert!(text(&out.stderr).contains("no headings"), "{out:?}");
    // The column with the numbers was chosen for something else.
    let (names, out) = run(&["--gene-column", "1"], "Marker,Age\nrs334,34\n");
    assert!(names.is_empty());
    assert!(!text(&out.stderr).contains("study's code"), "{out:?}");
}

#[test]
fn a_number_that_goes_from_another_cell_of_its_row_is_not_said_to_stay() {
    for (cell, stays) in [("RS334", false), ("RS335", true)] {
        let table = format!("Gene,cDNA,SNP\nHBB,c.20A>T {cell},rs334\n");
        let (_, out) = run(&[], &table);
        let note = &notes(&out)[0];
        assert_eq!(note.contains("stayed on your computer"), stays, "{note}");
    }
}
