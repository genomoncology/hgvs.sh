//! Signs that nobody sees. Many a PDF gives a soft hyphen for a minus, and without it the name is
//! another variant's.

use super::{
    ask,
    book::{cells, rows, simple, text_of, unzipped},
    private::agreeable,
    refused, sent, text,
};
use std::collections::BTreeMap;

type Row = BTreeMap<String, String>;

/// Signs that can be a lost one, and what they would be.
const LOST: [(char, &str); 4] = [
    ('\u{ad}', "-"),
    ('\u{2062}', "*"),
    ('\u{2063}', ","),
    ('\u{2064}', "+"),
];

/// Signs that never stand for another one.
const NOTHING: [char; 15] = [
    '\u{180e}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202c}',
    '\u{202d}', '\u{2060}', '\u{2061}', '\u{2066}', '\u{2069}', '\u{fe0f}', '\u{feff}',
];

/// The rows of a table with tabs, and the names that were sent.
fn read(args: &[&str], typed: &str) -> (Vec<Row>, Vec<String>) {
    let args = [args, &["-"]].concat();
    let (out, calls) = ask(agreeable, &args, typed.as_bytes());
    assert_eq!(
        out.status.code(),
        Some(0),
        "{typed:?}: {}",
        text(&out.stderr)
    );
    (super::rows(&out, '\t'), sent(&calls))
}

/// One row below these headings.
fn one(heads: &str, row: &str) -> (Row, Vec<String>) {
    let (mut found, sent) = read(&[], &format!("{heads}\n{row}\n"));
    assert_eq!(found.len(), 1, "{row:?}");
    (found.remove(0), sent)
}

const HEADS: &str = "Transcript\tcDNA";

#[test]
fn a_soft_hyphen_that_can_be_a_minus_is_never_dropped() {
    let both = "A hidden sign stands in this name, and it can be a lost minus. Write c.529-8C>T or c.5298C>T, whichever is meant.";
    for (heads, before) in [
        (HEADS, "NM_012213.3\t"),
        ("Gene\tcDNA", "MLYCD\t"),
        ("Variant\tn", "NM_012213.3:"),
        ("Variant\tn", "MLYCD "),
    ] {
        let row = format!("{before}c.529\u{ad}8C>T");
        let end = if heads.ends_with('n') { "\t1" } else { "" };
        let (found, sent) = one(heads, &format!("{row}{end}"));
        assert_eq!(found["hgvs_status"], "not_read", "{row:?}");
        assert!(found["hgvs_note"].starts_with(both), "{found:?}");
        assert_eq!(sent, [""; 0]);
    }
    // Each sign that a person can see is read as the minus that it is.
    for minus in [
        "-", "\u{2010}", "\u{2011}", "\u{2013}", "\u{2212}", "-\u{ad}", "\u{ad}-",
    ] {
        let (found, sent) = one(HEADS, &format!("NM_012213.3\tc.529{minus}8C>T"));
        assert_eq!(sent, ["NM_012213.3:c.529-8C>T"], "{minus:?}");
        assert_eq!(found["hgvs_status"], "ok", "{found:?}");
    }
}

#[test]
fn each_place_of_a_lost_sign_shows_both_ways_to_read_it() {
    for (change, with, without) in [
        ("c.529|8C>T", "c.529-8C>T", "c.5298C>T"),
        ("c.|529C>T", "c.-529C>T", "c.529C>T"),
        ("g.|529C>T", "g.-529C>T", "g.529C>T"),
        ("n.|529C>T", "n.-529C>T", "n.529C>T"),
        ("c.| 529C>T", "c.-529C>T", "c.529C>T"),
        ("c. |529C>T", "c.-529C>T", "c.529C>T"),
        ("c.*|529C>T", "c.*-529C>T", "c.*529C>T"),
        ("c.88_|90del", "c.88_-90del", "c.88_90del"),
        ("c.(|88_90)del", "c.(-88_90)del", "c.(88_90)del"),
        ("c.|?_90del", "c.-?_90del", "c.?_90del"),
        ("c.88|1_89|1del", "c.88-1_89-1del", "c.881_891del"),
        ("c.[529|8C>T]", "c.529-8C>T", "c.5298C>T"),
    ] {
        for (hidden, sign) in LOST {
            for more in ["", "\u{200b}"] {
                let change = change.replace('|', &format!("{more}{hidden}{more}"));
                let (found, sent) = one(HEADS, &format!("NM_012213.3\t{change}"));
                let both = format!(
                    "Write {} or {without}, whichever is meant.",
                    with.replace('-', sign)
                );
                assert_eq!(found["hgvs_status"], "not_read", "{change:?}");
                assert!(found["hgvs_note"].contains(&both), "{change:?}: {found:?}");
                assert_eq!(sent, [""; 0], "{change:?}");
            }
        }
    }
}

/// The sign can also stand in another part of what was read.
#[test]
fn a_row_with_such_a_sign_is_never_ok() {
    let heads = "Gene\tTranscript\tcDNA\tProtein\tNote";
    for (row, status, said) in [
        (
            "KRAS\tNM_004985.5\tc.35G>A\tp.G|12D\t",
            "check",
            "p.G-12D or p.G12D",
        ),
        (
            "KRAS\tNM_004985.5\tc.35G>A\tp.Gly1|2Asp\t",
            "check",
            "p.Gly1-2Asp or p.Gly12Asp",
        ),
        ("KRAS\tNM_004985.5\t\tG|12D\t", "not_read", "G-12D or G12D"),
        (
            "KRAS\tNM_004985.5\tc.35G>A (exon |2)\t\t",
            "check",
            "-2) or 2)",
        ),
        (
            "KRAS\tNM_004985.5\tc.35G>A, c.529|8C>T\t\t",
            "ok; not_read",
            "c.529-8C>T or c.5298C>T",
        ),
        (
            "KRAS\tNM_004|985.5\tc.35G>A\tp.Gly12Asp\t",
            "check",
            "NM_004-985.5 or NM_004985.5",
        ),
        (
            // The gene is from the row above.
            "\tNM_004|985.5\tc.35G>A\tp.Gly12Asp\t",
            "check",
            "NM_004-985.5 or NM_004985.5",
        ),
        (
            "\tNM_004985.5|1\tc.35G>A\tp.Gly12Asp\t",
            "check",
            "NM_004985.5-1 or NM_004985.51",
        ),
        ("BRCA1|2\t\tc.35G>A\t\t", "not_read", "BRCA1-2 or BRCA12"),
        (
            "KRAS\tNM_004985.5\t529|8C>T\t\t",
            "not_read",
            "c.529-8C>T or c.5298C>T",
        ),
        ("NKX2|1\t\tc.35G>A\t\t", "not_read", "NKX2-1 or NKX21"),
        (
            "NKX2|1\tNM_004985.5\tc.35G>A\t\t",
            "check",
            "NKX2-1 or NKX21",
        ),
        (
            "\t\tNC_000007.1|4:g.140753336A>T\t\t",
            "not_read",
            "NC_000007.1-4:g.140753336A>T or NC_000007.14:g.140753336A>T",
        ),
    ] {
        let row = row.replace('|', "\u{ad}");
        // The row above has a gene and an answer, so that the table is one.
        let typed = format!("{heads}\nKRAS\tNM_004985.5\tc.35G>A\tp.Gly12Asp\t\n{row}\n");
        let (found, sent) = read(&[], &typed);
        assert_eq!(found[0]["hgvs_status"], "ok");
        assert_eq!(found[1]["hgvs_status"], status, "{row:?}: {:?}", found[1]);
        let note = &found[1]["hgvs_note"];
        assert!(
            note.contains("A hidden sign stands in this name")
                && note.contains(&format!("{said}, whichever is meant.")),
            "{row:?}: {note}"
        );
        assert_eq!(note.matches("whichever").count(), 1, "{note}");
        for name in sent {
            assert!(
                [
                    "NM_004985.5:c.35G>A p.Gly12Asp",
                    "NM_004985.5:c.35G>A",
                    "KRAS c.35G>A p.Gly12Asp"
                ]
                .contains(&&*name),
                "{row:?}: {name}"
            );
        }
    }
    // A column that isn't read changes nothing.
    let typed = format!("{heads}\nKRAS\tNM_004985.5\tc.35G>A\tp.Gly12Asp\t5\u{ad}6\n");
    assert_eq!(read(&[], &typed).0[0]["hgvs_status"], "ok");
}

#[test]
fn a_break_for_the_end_of_a_line_goes_without_a_word() {
    let heads = "Ge|ne\tTran|script\tcD|NA\tPro|tein\tAC|MG";
    for row in [
        "KRAS\tNM_|004985.5\tc.35G>A\tp.Gly|12|Asp\tPatho|genic",
        "KR|AS\tNM_004985|.5\t|c.35G>|A|\tp.(Gly12|Asp)\tPathogenic",
        "KRAS\tNM_004985.|5\tc.35G|>A synony|mous\tp.Gly12Asp\tPathogenic",
        "KRAS\t|NM_004985.5|\tc.35|G>A\tp.Gly12Asp|\tlikely patho|genic",
    ] {
        for hidden in ['\u{ad}', '\u{2064}'] {
            let typed = format!("{heads}\n{row}\n").replace('|', &hidden.to_string());
            let (found, sent) = read(&[], &typed);
            let name = if row.contains('(') {
                "NM_004985.5:c.35G>A p.(Gly12Asp)"
            } else {
                "NM_004985.5:c.35G>A p.Gly12Asp"
            };
            assert_eq!(sent, [name], "{typed:?}");
            assert_eq!(found[0]["hgvs_status"], "ok", "{typed:?}");
            assert!(!found[0]["hgvs_note"].contains("hidden"), "{found:?}");
            assert_eq!(found[0]["clinvar_differs"], "no", "{typed:?}");
        }
    }
}

#[test]
fn a_sign_that_never_stands_for_another_goes_anywhere() {
    for hidden in NOTHING {
        let row = "KRAS\tNM_0|04985.5\tc.|3|5G>A\tp.G|12D".replace('|', &hidden.to_string());
        let (found, sent) = one("Gene\tTranscript\tcDNA\tProtein", &row);
        assert_eq!(sent, ["NM_004985.5:c.35G>A p.G12D"], "{row:?}");
        assert_eq!(found["hgvs_status"], "ok", "{row:?}");
        assert!(!found["hgvs_note"].contains("hidden"), "{found:?}");
    }
}

/// `c.12-5A>T` can look like `c.5-12A>T`, and `c.21A>T` like `c.12A>T`.
#[test]
fn a_sign_that_turns_numbers_around_is_said() {
    for change in [
        "c.\u{61c}12-5A>T",
        "c.\u{202e}12\u{202c}A>T",
        "c.35ins\u{202e}CAG",
    ] {
        let (found, sent) = one(HEADS, &format!("NM_004985.5\t{change}"));
        assert_eq!(sent, [""; 0], "{change:?}");
        assert_eq!(found["hgvs_status"], "not_read", "{change:?}");
        assert!(
            found["hgvs_note"].contains("changes the order in which other signs are shown"),
            "{found:?}"
        );
    }
    // Beside a name it turns nothing.
    let (found, _) = one(HEADS, "NM_004985.5\t\u{61c}c.35G>A\u{61c}");
    assert_eq!(found["hgvs_status"], "ok", "{found:?}");
}

/// Excel keeps the sign as it is or by its number, and a CSV file has other bytes for it.
#[test]
fn every_kind_of_file_says_it() {
    let table: &[&[&str]] = &[
        &["Transcript", "cDNA"],
        &["NM_012213.3", "c.529\u{ad}8C>T"],
        &["NM_004985.5", "c.35G>A"],
    ];
    let folder = std::env::temp_dir().join(format!("hgvs-hidden-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (given, made) = (folder.join("in.xlsx"), folder.join("out.xlsx"));
    for inside in [rows(table), rows(table).replace('\u{ad}', "&#173;")] {
        std::fs::write(&given, simple(&inside)).unwrap();
        let args = [given.to_str().unwrap(), "-o", made.to_str().unwrap()];
        let (out, calls) = ask(agreeable, &args, b"");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(sent(&calls), ["NM_004985.5:c.35G>A"]);
        let parts = unzipped(&std::fs::read(&made).unwrap());
        let found = cells(&text_of(&parts, "xl/worksheets/sheet1.xml"));
        let at = |place: &str| {
            let cell = found.iter().find(|(at, _, _)| at == place);
            cell.map(|(_, _, text)| text.replace("&gt;", ">")).unwrap()
        };
        assert_eq!((&*at("C2"), &*at("C3")), ("not_read", "ok"));
        assert!(at("D2").contains("c.529-8C>T or c.5298C>T"), "{}", at("D2"));
    }
    std::fs::remove_dir_all(folder).unwrap();
    for typed in [
        &b"Transcript,cDNA\r\nNM_012213.3,c.529\xc2\xad8C>T\r\n"[..],
        b"Transcript,cDNA\r\nNM_012213.3,c.529\xad8C>T\r\n",
        b"Transcript,cDNA\r\nNM_012213.3,c.529\x968C>T\r\n",
        b"Transcript,cDNA\r\nNM_012213.3,c.529\x028C>T\r\n",
    ] {
        let (out, calls) = ask(agreeable, &["-"], typed);
        assert_eq!(sent(&calls), [""; 0]);
        let made = String::from_utf8_lossy(&out.stdout);
        assert!(made.contains(",not_read,"), "{made}");
    }
    let said = refused(&["--on", "NM_012\u{ad}213.3", "-"], b"cDNA,n\nc.76A>T,1\n");
    assert!(said.contains("no transcript such as"), "{said}");
}
