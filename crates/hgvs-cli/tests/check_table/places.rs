//! Places and changes beside the one that is looked up. A row speaks only about itself, and only if
//! something in it can't be true together. What is so for a whole column is said once for the file.

use super::silent::{failing, short};
use super::*;

/// The rows and what was said about the file.
fn table(args: &[&str], typed: &str) -> (Vec<[String; 2]>, String) {
    let (out, _) = ask(recorded, &[args, &["-"]].concat(), typed.as_bytes());
    let said = text(&out.stderr).to_owned();
    assert_eq!(out.status.code(), Some(0), "{said}");
    let found = short(&out).into_iter();
    (
        found.map(|[status, note, _]| [status, note]).collect(),
        said,
    )
}

/// One variant with this beside it.
fn one(args: &[&str], change: &str, heading: &str, beside: &str) -> ([String; 2], String) {
    let (transcript, change) = change.split_once(':').unwrap();
    let typed = format!("Transcript\tcDNA\t{heading}\n{transcript}\t{change}\t{beside}\n");
    let (mut rows, said) = table(args, &typed);
    (rows.remove(0), said)
}

const G12S: &str = "NM_004985.5:c.34G>A";
const V600E: &str = "NM_004333.6:c.1799T>A";
const V600K: &str = "NM_004333.6:c.1798_1799delinsAA";
const F508DEL: &str = "NM_000492.4:c.1521_1523del";

fn is_ok(args: &[&str], change: &str, heading: &str, beside: &str) {
    let ([status, note], _) = one(args, change, heading, beside);
    let expected = match change {
        V600K => "gnomAD doesn't list changes of several bases together.",
        _ => "",
    };
    assert_eq!(
        (&*status, &*note),
        ("ok", expected),
        "{change} {heading}: {beside}"
    );
}

fn is_check(args: &[&str], change: &str, heading: &str, beside: &str) -> String {
    let ([status, note], _) = one(args, change, heading, beside);
    assert_eq!(status, "check", "{change} {heading}: {beside}: {note}");
    note
}

/// Each way to write the place of V600E, and the build that it names.
const WAYS: [&str; 43] = [
    "NC_000007.14:g.140753336A>T",
    "NC_000007.14:140753335:A:T",
    "NC_000007.14:140753335:1:T",
    "hg38 chr7:140753336",
    "GRCh38:7:140753336:A:T",
    "Chr7(GRCh38):g.140753336A>T",
    "chr7:140753336 (hg38)",
    "chr7:g.140753336A>T",
    "chr7:g.140753336 A>T",
    "7:g.140753336A>T",
    "chr7 (140753336)",
    "chr7:140753336",
    "chr7:140,753,336 T>A",
    "chr7:140753336-140753336",
    "7:140753336:A:T",
    "chr7_140753336_A_T",
    "chr7|140753336|A|T",
    "chr7:140753336 A/T",
    "7:140753336",
    "Chr 7: 140753336",
    "Chr. 7: 140,753,336",
    "chromosome 7:140753336",
    "CHR07:140753336",
    "7q34:140753336",
    "chr7q34 (140753336)",
    "chr7,140753336",
    "hg38_chr7_140753336_A_T",
    "GRCh38/chr7:140753336",
    "7:140753336_A/T",
    "7 140753336 140753336 A T",
    "chr7:140753336..140753336",
    "chr7:140753335-140753336",
    "chr7:140753335-140753336 A>T",
    "chr7:140753336 - 140753337",
    "chr7:140753336 (hg19: 140453136)",
    "chr7:140753336 (GRCh38), chr7:140453136 (GRCh37)",
    "chr7",
    "Chromosome 7",
    "hg38.chr7:140753336",
    "chr7 140753336",
    "chr7(hg19)140453136",
    "hg19:chr7:140453136",
    "NC_000007.13:140453135:A:T",
];

#[test]
fn a_place_is_compared_however_it_is_written() {
    // Without a build, the same text could be an identifier under a general heading.
    is_ok(&[], G12S, "Place", "7-140753336-A-T");
    let mixed = "Transcript\tcDNA\tNotes\nNM_004985.5\tc.34G>A\t7-140753336-A-T\nNM_004985.5\tc.34G>A\tchr7:g.140753336A>T\n";
    let (rows, _) = table(&[], mixed);
    assert_eq!(rows[0], ["ok", ""]);
    assert_eq!(
        rows[1],
        [
            "check",
            "'chr7:g.140753336A>T' is on chromosome 7, and this answer is on chromosome 12."
        ]
    );
    is_ok(&[], V600E, "Variant ID", "7-140753336-A-T");
    assert_eq!(
        is_check(&[], G12S, "Variant ID", "7-140753336-A-T"),
        "'7-140753336-A-T' is on chromosome 7, and this answer is on chromosome 12."
    );
    for place in WAYS {
        is_ok(&[], V600E, "Place", place);
        let note = is_check(&[], G12S, "Place", place);
        let first = place.split(" (GRCh38), ").next().unwrap();
        assert_eq!(
            note,
            format!("'{first}' is on chromosome 7, and this answer is on chromosome 12.")
        );
    }
    let chromosomes = [
        ("Chromosome", "7"),
        ("Chr", "chr7"),
        ("Cytoband", "7q34"),
        ("Locus", "7q34"),
        ("Locus", "7q34.1-q35"),
    ];
    for (heading, chromosome) in chromosomes {
        is_ok(&[], V600E, heading, chromosome);
        is_check(&[], G12S, heading, chromosome);
    }
}

#[test]
fn another_place_on_the_same_chromosome_is_to_check_whatever_its_build() {
    for place in [
        "NC_000007.14:g.140753346A>T",
        "NC_000007.14:140753345:A:T",
        "hg38 chr7:140753346",
        "chr7:140753346",
        "hg19 chr7:140453146",
        "NC_000007.13:g.140453146A>T",
        "chr7:140753000-140753300",
        // The same place, where one base is exchanged for another one.
        "chr7:g.140753336A>G",
        "NC_000007.14:140753335:A:C",
        // The base that a deletion takes isn't exchanged.
        "chr7:g.140753336del",
    ] {
        let note = is_check(&[], V600E, "Place", place);
        assert!(
            note.contains(&format!("'{place}' isn't the place")),
            "{note}"
        );
    }
    for heading in ["hg19", "Place (GRCh37)"] {
        is_ok(&[], V600E, heading, "chr7:g.140453136A>T");
        let note = is_check(&[], V600E, heading, "chr7:g.140453137C>T");
        assert_eq!(
            note,
            "'chr7:g.140453137C>T' isn't the place of this answer on GRCh37, which is NC_000007.13:g.140453136A>T."
        );
    }
}

#[test]
fn a_place_that_names_its_build_is_told_the_answer_there() {
    for place in [
        "hg19 chr7:140453146",
        "NC_000007.13:140453145:A:T",
        "chr7:140453146 (GRCh37)",
    ] {
        assert_eq!(
            is_check(&[], V600E, "Place", place),
            format!(
                "'{place}' isn't the place of this answer on GRCh37, which is NC_000007.13:g.140453136A>T."
            )
        );
    }
}

/// A column that was taken for something else is looked at too.
#[test]
fn a_protein_or_transcript_column_can_hold_another_change() {
    let head = "Transcript\tcDNA\tProtein\nNM_004985.5\tc.34G>A\t";
    let (rows, said) = table(&["-q"], &format!("{head}c.35G>A p.Gly12Ser\n"));
    assert_eq!(rows[0][0], "check", "{rows:?}");
    assert!(
        said.contains("'Protein' (3) also holds DNA changes"),
        "{said}"
    );
    let (rows, _) = table(&[], &format!("{head}p.Gly12Ser chr7:140753336\n"));
    assert_eq!(rows[0][0], "check", "{rows:?}");
}

#[test]
fn what_can_be_the_same_change_is_no_contradiction() {
    for (change, others) in [
        (
            V600K,
            &[
                "c.1798_1799delGTinsAA",
                "c.1798_1799GT>AA",
                "c.1798_1799delinsAA",
            ][..],
        ),
        (G12S, &["c.34delGinsA", "c.34G>A", "c.34delinsA"]),
        (
            F508DEL,
            &["c.1521_1523delCTT", "c.1520_1522del", "c.1522_1524delTTT"],
        ),
    ] {
        for other in others {
            is_ok(&[], change, "HGVS", other);
        }
    }
    for (change, others) in [
        (V600K, &["c.1798_1799delGTinsAG", "c.1799T>A"][..1]),
        (G12S, &["c.34G>T", "c.35G>A", "c.34del", "c.34delinsT"]),
        (F508DEL, &["c.1521del", "c.2621_2623del", "c.1521_1523dup"]),
    ] {
        for other in others {
            is_check(&[], change, "HGVS", other);
        }
    }
    for place in [
        "chr7:g.140753336_140753337AC>TT",
        "chr7:g.140753336_140753337delinsTT",
        "chr7:140753336 AC>TT",
        "NC_000007.14:140753335:AC:TT",
        "NC_000007.14:140753335:2:TT",
        "chr7:140753336-140753337",
        // An exon and an amplicon that hold it.
        "chr7:140753275-140753393",
        "7:140,753,000-140,754,000",
    ] {
        is_ok(&["--assembly", "GRCh38"], V600K, "Place", place);
    }
    // In a repeat, a deletion can be written at each copy, and a VCF gives the base before it.
    for place in [
        "chr7:g.117559592_117559594del",
        "chr7:g.117559590_117559592del",
        "7-117559590-ATCT-A",
        "NC_000007.14:117559590:TCTT:T",
        "chr7:117559591",
        "chr7:117559591 CTT>-",
    ] {
        is_ok(&["--assembly", "GRCh38"], F508DEL, "Place", place);
    }
    is_check(
        &["--assembly", "GRCh38"],
        F508DEL,
        "Place",
        "chr7:117569591",
    );
}

#[test]
fn a_start_and_an_end_are_one_place() {
    let row = |start: &str, end: &str| {
        let typed = format!(
            "Transcript\tChr\tStart (hg38)\tEnd (hg38)\tcDNA\nNM_004333.6\tchr7\t{start}\t{end}\tc.1799T>A\n"
        );
        table(&[], &typed).0.remove(0)
    };
    for (start, end) in [
        ("140753336", "140753336"),
        ("140753335", "140753336"),
        ("140753275", "140753393"),
        ("140753336", ""),
    ] {
        assert_eq!(row(start, end), ["ok", ""], "{start} {end}");
    }
    let [status, note] = row("140753375", "140753393");
    assert_eq!(status, "check");
    assert!(note.contains("'chr7:140753375-140753393'"), "{note}");
}

#[test]
fn a_position_can_be_a_range_or_have_its_bases() {
    let beside = |change: &str, position: &str| {
        let (transcript, change) = change.split_once(':').unwrap();
        let typed = format!(
            "Transcript\tChr\tPosition (hg38)\tcDNA\n{transcript}\t7\t{position}\t{change}\n"
        );
        table(&[], &typed).0.remove(0)
    };
    for position in [
        "140753336-140753337",
        "140,753,336",
        "140753336A>T",
        "140753336 A/T",
    ] {
        assert_eq!(beside(V600E, position), ["ok", ""], "{position}");
    }
    for position in ["140753346-140753347", "140753336A>G", "140753346 A/T"] {
        let [status, note] = beside(V600E, position);
        assert_eq!(status, "check", "{position}");
        assert!(note.contains(&format!("'7:{position}'")), "{note}");
    }
}

#[test]
fn a_place_without_an_exact_number_is_compared_by_its_chromosome() {
    let row = |change: &str, place: &str| {
        let (transcript, change) = change.split_once(':').unwrap();
        let good = "NM_004333.6\tc.1799T>A\tchr7:140753336\n";
        let typed =
            format!("Transcript\tcDNA\tPlace\n{good}{good}{transcript}\t{change}\t{place}\n");
        table(&[], &typed).0.remove(2)
    };
    for place in [
        "chr7:140.4-141.2 Mb",
        "chr7:140M",
        "NC_000007.14:g.(?_140753275)_(?_?)del",
    ] {
        let note = format!("'{place}' in 'Place' wasn't compared.");
        assert_eq!(row(V600E, place), ["ok", &*note]);
        assert_eq!(row(G12S, place)[0], "check", "{place}");
    }
    assert_eq!(row(V600E, "chr7 (25 patients)"), ["ok", ""]);
}

/// Four variants with their places on GRCh38, on GRCh37 and in the transcript.
const FOUR: [[&str; 6]; 4] = [
    ["NM_004985.5", "c.34G>A", "12", "25245351", "25398285", "34"],
    ["NM_004985.5", "c.35G>A", "12", "25245350", "25398284", "35"],
    [
        "NM_004333.6",
        "c.1799T>A",
        "7",
        "140753336",
        "140453136",
        "1799",
    ],
    [
        "NM_000059.4",
        "c.68-7T>A",
        "13",
        "32319070",
        "32893207",
        "68",
    ],
];

/// These variants with one of the last three as a number beside the chromosome, or as one text.
fn four(
    args: &[&str],
    heading: &str,
    number: usize,
    other: Option<&str>,
) -> (Vec<[String; 2]>, String) {
    let mut typed = format!("Transcript\tcDNA\tChr\t{heading}\n");
    for (at, row) in FOUR.iter().enumerate() {
        let number = other.filter(|_| at == 3).unwrap_or(row[number]);
        typed += &format!("{}\t{}\t{}\t{number}\n", row[0], row[1], row[2]);
    }
    table(args, &typed)
}

/// What is said of them if nothing speaks against any.
fn ok() -> [[String; 2]; 4] {
    let splicing = "NM_000059.4: 7 bases from a splice site, so it may affect splicing.";
    ["", "", "", splicing].map(|note| ["ok".to_owned(), note.to_owned()])
}

#[test]
fn a_number_is_a_place_only_if_the_rest_of_its_column_is() {
    for heading in ["Position", "POS", "Start"] {
        let (rows, said) = four(&[], heading, 3, None);
        assert_eq!(rows, ok(), "{heading}");
        assert!(!said.contains("wasn't compared"), "{said}");
        let (rows, _) = four(&[], heading, 3, Some("32319170"));
        assert_eq!(rows[..3], ok()[..3]);
        assert_eq!(rows[3][0], "check");
        assert!(rows[3][1].contains("'13:32319170'"), "{rows:?}");
        // The place in the transcript, whatever the build.
        for args in [&[][..], &["--assembly", "GRCh38"], &["-q"]] {
            let (rows, said) = four(args, heading, 5, None);
            assert_eq!(rows, ok(), "{heading}");
            let line = format!("What '{heading}' holds wasn't compared with the answers.");
            assert_eq!(said.matches(&line).count(), 1, "{said}");
        }
    }
    // One that says what it counts is compared alone too.
    let typed = "Transcript\tcDNA\tChr\tGenomic position\nNM_004333.6\tc.1799T>A\t7\t140753999\n";
    assert_eq!(table(&[], typed).0[0][0], "check");
    let typed = "Transcript\tcDNA\tChr\tPosition\nNM_004333.6\tc.1799T>A\t7\t600\n";
    let (rows, said) = table(&["--assembly", "GRCh38"], typed);
    assert_eq!(rows, [["ok", ""]]);
    assert!(
        said.contains("What 'Position' holds wasn't compared"),
        "{said}"
    );
}

#[test]
fn a_column_on_the_other_build_is_said_once() {
    let line = "Most places in 'Position' fit GRCh37 and not GRCh38. If the table is on GRCh37, add --assembly GRCh37.";
    for args in [&[][..], &["--assembly", "GRCh38"], &["-q"]] {
        let (rows, said) = four(args, "Position", 4, None);
        assert_eq!(rows, ok(), "{args:?}");
        assert_eq!(said.matches(line).count(), 1, "{said}");
        // One that is somewhere else is still found.
        let (rows, _) = four(args, "Position", 4, Some("32893999"));
        assert_eq!(rows[..3], ok()[..3]);
        assert_eq!(rows[3][0], "check", "{rows:?}");
    }
    // A single row on the other build is no matter of the column.
    let (rows, said) = four(&[], "Position", 3, Some("32893207"));
    assert_eq!(rows[3][0], "check");
    assert!(rows[3][1].ends_with("It fits GRCh37."), "{rows:?}");
    assert!(!said.contains("Most places"), "{said}");
    // On the build that the column has, nothing is left to say.
    let (rows, said) = four(&["--assembly", "GRCh37"], "Position", 4, None);
    assert_eq!(rows, ok());
    assert!(!said.contains("Most places"), "{said}");
    // Two columns share the line.
    let typed = "Transcript\tcDNA\tPlace\tChr\tPosition\nNM_004333.6\tc.1799T>A\tchr7:140453136\t7\t140453136\n";
    let (_, said) = table(&[], typed);
    let line = "Most places in 'Place' and 'Position' fit GRCh37 and not GRCh38.";
    assert_eq!(said.matches("Most places").count(), 1, "{said}");
    assert!(said.contains(line), "{said}");
    // The heading names it.
    let (rows, said) = four(&[], "Position (hg19)", 4, None);
    assert_eq!(rows, ok());
    assert!(!said.contains("Most places"), "{said}");
}

#[test]
fn what_cannot_be_read_is_named_without_a_reason() {
    for odd in ["NG_007524.2:g.10570G>A", "NW_025791803.1:g.280628T>C"] {
        cannot_be_read(odd);
    }
    // Beside one that can be read, it says nothing.
    let both = "NW_025791803.1:g.280628T>C (NC_000012.12:g.25245351C>T)";
    let row = format!("NM_004985.5\tc.34G>A\t{both}\n");
    let (rows, said) = table(
        &[],
        &format!("Transcript\tcDNA\tGenomic\n{}", row.repeat(3)),
    );
    assert_eq!(rows, vec![["ok", ""]; 3], "{said}");
    // The change on the transcript is what counts here.
    let cell = |change| format!("NC_000012.12(NM_004985.5):{change}");
    is_ok(&[], G12S, "Intronic", &cell("c.34G>A"));
    is_check(&[], G12S, "Intronic", &cell("c.34+5G>A"));
    is_check(&[], G12S, "Intronic", "NC_000007.14(NM_004985.5):c.34G>A");
}

fn cannot_be_read(odd: &str) {
    let head = "Transcript\tcDNA\tGenomic\n";
    let good = "NM_004333.6\tc.1799T>A\tchr7:g.140753336A>T\n";
    let bad = format!("NM_004985.5\tc.34G>A\t{odd}\n");
    let note = format!("'{odd}' in 'Genomic' wasn't compared.");
    // One cell.
    let (rows, said) = table(&[], &format!("{head}{good}{good}{bad}"));
    assert_eq!(rows[2], ["ok", &*note]);
    assert_eq!(rows[..2], [["ok", ""], ["ok", ""]]);
    assert!(!said.contains("wasn't"), "{said}");
    // The column.
    for quiet in [&[][..], &["-q"]] {
        let (rows, said) = table(quiet, &format!("{head}{bad}{bad}{good}"));
        assert_eq!(rows, vec![["ok", ""]; 3]);
        let line = "'Genomic' (3) wasn't looked up or compared.";
        assert_eq!(said.matches(line).count(), 1, "{said}");
    }
    // What can be read in such a column is still compared.
    let wrong = good.replace("140753336", "140753999");
    let (rows, _) = table(&[], &format!("{head}{bad}{bad}{wrong}"));
    assert_eq!(rows[2][0], "check");
}

#[test]
fn columns_that_nobody_compares_are_named() {
    for quiet in [&[][..], &["-q"]] {
        let typed = "Gene\tcDNA\tProtein\tPosition\tNearest gene\nKRAS\tc.34G>A\tp.Gly12Ser\t25245351\tLRMP\n";
        let (_, said) = table(quiet, typed);
        for name in ["'Position' (4)", "'Nearest gene' (5)"] {
            let line = format!("{name} wasn't looked up or compared.");
            assert_eq!(said.matches(&line).count(), 1, "{said}");
        }
    }
}

#[test]
fn a_failure_on_the_other_build_is_said_and_counted() {
    let typed = "Transcript\tcDNA\tPlace\nNM_004333.6\tc.1799T>A\tchr7:140453136\n";
    let service = failing("timeout", |kind, _| kind == "on_grch37");
    let (out, _) = ask(service, &["-"], typed.as_bytes());
    let [status, note, _] = short(&out).remove(0);
    assert_eq!(status, "check");
    assert_eq!(
        note,
        "Whether 'chr7:140453136' is its place on GRCh37 couldn't be looked up, so ask again."
    );
    assert_eq!(out.status.code(), Some(4));
    // Refused there, it is only not compared.
    let service = failing("not_found", |kind, _| kind == "on_grch37");
    let (out, _) = ask(service, &["-"], typed.as_bytes());
    assert_eq!(short(&out)[0][..2], ["ok", ""]);
    assert!(text(&out.stderr).contains("What 'Place' holds wasn't compared with the answers."));
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn nothing_of_a_place_is_sent() {
    let typed = "Transcript\tcDNA\tPlace\nNM_004333.6\tc.1799T>A\tchr7:140453136\n";
    let (_, calls) = ask(recorded, &["-"], typed.as_bytes());
    assert_eq!(sent(&calls), [V600E, V600E]);
}

/// In a long repeat, the same deletion can be written far away.
#[test]
fn a_repeat_can_move_a_deletion_far() {
    let deleted = "NM_000044.6:c.237_239del";
    for (heading, place) in [
        ("Place", "X-67545316-TGCA-T"),
        ("Place", "chrX:67545316"),
        ("Place", "chrX:g.67545317_67545319del"),
        ("Place", "NC_000023.11:67545315:TGCA:T"),
        ("HGVS", "c.171_173del"),
    ] {
        is_ok(&["--assembly", "GRCh38"], deleted, heading, place);
    }
    for place in [
        "chrX:g.67545317_67545319dup",
        "chrX:g.67545317_67545322del",
        "chrX:g.67546317_67546319del",
    ] {
        is_check(&["--assembly", "GRCh38"], deleted, "Place", place);
    }
}

/// The lines about columns with other findings.
fn findings(said: &str) -> Vec<&str> {
    let lines = said.lines();
    lines
        .filter(|line| line.contains("other findings"))
        .collect()
}

/// A patient's second finding isn't a contradiction.
#[test]
fn a_column_with_other_findings_is_said_once() {
    let head = "Transcript\tcDNA\tProtein\tcDNA 2\tProtein 2\tVariant 2\n";
    let second = [
        "NM_004985.5\tc.34G>A\tp.Gly12Ser\tc.1799T>A\tp.Val600Glu\tchr7:g.140753336A>T\n",
        "NM_004333.6\tc.1799T>A\tp.Val600Glu\tc.34G>A\tp.Gly12Ser\t12-25245351-C-T\n",
        "NM_004985.5\tc.35G>A\tp.Gly12Asp\tc.163C>T\tp.Arg55Cys\t(chr10:127,371,251-131,978,075)\u{d7}1\n",
    ];
    let typed = format!("{head}{}", second.concat());
    for args in [&[][..], &["-q"], &["--assembly", "GRCh38"]] {
        let (rows, said) = table(args, &typed);
        assert_eq!(rows, vec![["ok", ""]; 3], "{said}");
        assert_eq!(
            findings(&said),
            [
                "Most changes in 'cDNA 2', 'Protein 2' and 'Variant 2' aren't the ones that were looked up. They count as other findings, and no row is to check for them."
            ]
        );
    }
    // Two rows are too few to tell, and so is one.
    let head = "Transcript\tcDNA\tcDNA 2\n";
    let row = "NM_004985.5\tc.34G>A\tc.1799T>A\n";
    for count in [1, 2] {
        let (rows, said) = table(&[], &format!("{head}{}", row.repeat(count)));
        assert!(rows.iter().all(|[status, _]| status == "check"), "{rows:?}");
        assert!(findings(&said).is_empty(), "{said}");
    }
    let row = "KRAS\tchr7:g.140753336A>T\tc.34G>A\tp.Gly12Ser\n";
    let (rows, said) = table(&[], &format!("Gene\tHGVSg\tcDNA\tProtein\n{row}"));
    assert_eq!(rows[0][0], "check");
    assert!(findings(&said).is_empty(), "{said}");
}

#[test]
fn a_column_that_mostly_matches_still_marks_the_others() {
    let same = "NM_004333.6\tc.1799T>A\tc.1799T>A\tchr7:g.140753336A>T\n";
    let other = "NM_004985.5\tc.34G>A\tc.35G>A\tchr7:g.140753336A>T\n";
    let head = "Transcript\tcDNA\tcDNA 2\tPlace 2\n";
    for (of_same, of_other) in [(2, 1), (3, 3)] {
        let typed = format!("{head}{}{}", same.repeat(of_same), other.repeat(of_other));
        let (rows, said) = table(&[], &typed);
        assert_eq!(rows[..of_same], vec![["ok", ""]; of_same]);
        for [status, note] in &rows[of_same..] {
            assert_eq!(status, "check");
            assert!(note.contains("'c.35G>A' in 'cDNA 2'"), "{note}");
            assert!(note.contains("is on chromosome 7"), "{note}");
        }
        assert!(findings(&said).is_empty(), "{said}");
    }
}

/// What a column holds is said in one sentence, once it is known whether it could be compared.
#[test]
fn a_column_gets_one_sentence() {
    let (_, said) = four(&["--assembly", "GRCh38"], "Position", 5, None);
    let lines = |said: &str, name: &str| {
        let found = said.lines().filter(|line| line.contains(name));
        found.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(
        lines(&said, "'Position'"),
        ["What 'Position' holds wasn't compared with the answers."]
    );
    let old = "Transcript\tcDNA\tPlace (hg18)\nNM_004333.6\tc.1799T>A\tchr7:g.140099605A>T\n";
    assert_eq!(
        lines(&table(&[], old).1, "hg18"),
        ["What 'Place (hg18)' holds wasn't compared with the answers."]
    );
    let (_, said) = four(&[], "Position", 3, None);
    assert_eq!(
        lines(&said, "'Position'"),
        [
            "'Chr' and 'Position' hold places in the genome. They weren't looked up, only compared with the answers."
        ]
    );
}

/// Two columns can have the same heading, and one of them can be the one that is looked up.
#[test]
fn columns_with_the_same_heading_are_told_apart() {
    let head = [
        "Transcript",
        "Variant 1",
        "Variant 2",
        "Variant 1",
        "Variant 2",
        "Place",
    ];
    let first = [
        "NM_004985.5",
        "c.34G>A",
        "p.Gly12Ser",
        "c.1799T>A",
        "p.Val600Glu",
        "chr12:25245351",
    ];
    let typed = [head, first, first, first].map(|row| row.join("\t"));
    let (rows, said) = table(&[], &format!("{}\n", typed.join("\n")));
    assert_eq!(rows, vec![["ok", ""]; 3], "{said}");
    let line = |first: &str, last: &str| {
        format!(
            "Most changes in 'Variant 1' ({first}) and 'Variant 2' ({last}) aren't the ones that were looked up. They count as other findings, and no row is to check for them."
        )
    };
    assert_eq!(findings(&said), [line("4", "5")]);
    // A heading that comes once stays as it is.
    let place = "'Place' holds places in the genome. They weren't looked up, only compared with the answers.";
    assert!(said.lines().any(|line| line == place), "{said}");

    let typed: [&[&str]; 4] = [&head, &first, &first, &first];
    let (_, done) = excel::finished(&book::simple(&book::rows(&typed)), &[]);
    assert_eq!(findings(&done.said), [line("D", "E")]);

    let head = "Transcript\tcDNA\tPlace\tPosition (hg18)\tPlace\tPosition (hg18)\n";
    let row =
        "NM_004985.5\tc.34G>A\tchr12:25398285\tchr12:25289552\tchr12:25398285\tchr12:25289552\n";
    let (_, said) = table(&["--assembly", "GRCh38"], &format!("{head}{row}"));
    for line in [
        "Most places in 'Place' (3) and 'Place' (5) fit GRCh37 and not GRCh38. If the table is on GRCh37, add --assembly GRCh37.",
        "What 'Position (hg18)' (4) and 'Position (hg18)' (6) hold wasn't compared with the answers.",
    ] {
        assert!(said.lines().any(|said| said == line), "{said}");
    }
}

/// The columns of two alleles, with the protein change of each in its own cell.
const ALLELES: [[&str; 3]; 4] = [
    [
        "NM_000492.4",
        "c.1521_1523del(p.Phe508del)",
        "c.1624G>T(p.Gly542*)",
    ],
    ["NM_004985.5", "c.34G>A(p.Gly12Ser)", "c.35G>A(p.Gly12Asp)"],
    [
        "NM_004333.6",
        "c.1799T>A(p.Val600Glu)",
        "c.1798_1799delinsAA(p.Val600Lys)",
    ],
    [
        "NM_000492.4",
        "c.1624G>T(p.Gly542*)",
        "c.1521_1523del(p.Phe508del)",
    ],
];

/// A table with these rows.
fn sheet(heads: &[&str], rows: &[Vec<&str>]) -> String {
    let rows = rows.iter().map(|row| row.join("\t"));
    let all: Vec<_> = std::iter::once(heads.join("\t")).chain(rows).collect();
    format!("{}\n", all.join("\n"))
}

/// The line about these columns with other findings, of which no row was marked for one.
fn unmarked(columns: &str) -> String {
    format!(
        "Most changes in {columns} aren't the ones that were looked up. They count as other findings, and no row is to check for them."
    )
}

#[test]
fn the_protein_change_of_a_second_allele_is_its_own() {
    let rows = ALLELES.map(Vec::from);
    for [first, second] in [
        ["Variant 1", "Variant 2"],
        ["Allele 1", "Allele 2"],
        ["Mutation 1", "Mutation 2"],
        ["cDNA change 1", "cDNA change 2"],
        ["Variant", "Second variant"],
        ["Variant", "Second protein change"],
    ] {
        let typed = sheet(&["Transcript", first, second], &rows);
        let (found, said) = table(&[], &typed);
        assert_eq!(found, vec![["ok", ""]; 4], "{second}: {said}");
        assert_eq!(findings(&said), [unmarked(&format!("'{second}'"))]);
        let not_looked_up = format!(
            "'{second}' (3) also holds DNA changes, and they weren't looked up. Take it with --dna-column 3."
        );
        for args in [&[][..], &["-q"], &["--dry-run"]] {
            let (out, _) = ask(recorded, &[args, &["-"]].concat(), typed.as_bytes());
            let said = text(&out.stderr);
            let lines = said.lines().filter(|line| *line == not_looked_up);
            assert_eq!(lines.count(), 1, "{args:?}: {said}");
        }
    }
    let cut = |cell: &'static str| cell.split_once('(').unwrap();
    let only = ALLELES.map(|[on, first, second]| vec![on, cut(first).0, cut(second).0]);
    let heads = ["Transcript", "Variant 1", "Variant 2"];
    let (found, said) = table(&[], &sheet(&heads, &only));
    assert_eq!(found, vec![["ok", ""]; 4], "{said}");
    let split = ALLELES.map(|[on, first, second]| {
        let ((dna, protein), (other_dna, other)) = (cut(first), cut(second));
        let bare = |text: &'static str| text.trim_end_matches(')');
        vec![on, dna, bare(protein), other_dna, bare(other)]
    });
    let heads = ["Transcript", "cDNA 1", "Protein 1", "cDNA 2", "Protein 2"];
    let (found, said) = table(&[], &sheet(&heads, &split));
    assert_eq!(found, vec![["ok", ""]; 4], "{said}");
    assert_eq!(findings(&said), [unmarked("'cDNA 2' and 'Protein 2'")]);
}

/// The looked-up cell of one row names another protein change than its DNA change gives.
#[test]
fn an_allele_whose_names_contradict_each_other_is_never_ok() {
    let mut rows = ALLELES.map(Vec::from);
    rows[1][1] = "c.34G>A(p.Gly12Asp)";
    let (found, said) = table(&[], &sheet(&["Transcript", "Allele 1", "Allele 2"], &rows));
    assert_eq!(found[1][0], "not_read", "{found:?}");
    assert!(found[1][1].contains("not p.Gly12Asp"), "{found:?}");
    for at in [0, 2, 3] {
        assert_eq!(found[at], ["ok", ""], "{said}");
    }
    assert_eq!(findings(&said), [unmarked("'Allele 2'")]);
}

/// One column can hold the protein changes of the first of two alleles.
#[test]
fn a_protein_column_beside_two_alleles_is_still_compared() {
    let heads = ["Transcript", "Allele 1", "Allele 2", "Protein change"];
    let own =
        |[_, first, _]: [&'static str; 3]| first.split_once('(').unwrap().1.trim_end_matches(')');
    let mut rows = ALLELES.map(|row| [Vec::from(row), vec![own(row)]].concat());
    let (found, said) = table(&[], &sheet(&heads, &rows));
    assert_eq!(found, vec![["ok", ""]; 4], "{said}");
    assert!(
        said.contains("Protein change: 'Protein change' (4)."),
        "{said}"
    );
    assert_eq!(findings(&said), [unmarked("'Allele 2'")]);
    rows[2][3] = "p.Val600Lys";
    let (found, said) = table(&[], &sheet(&heads, &rows));
    assert_eq!(found[2][0], "check", "{found:?}");
    assert!(found[2][1].contains("two protein changes"), "{found:?}");
    assert_eq!(findings(&said), [unmarked("'Allele 2'")]);
}

/// Two columns can name the same change. Then the protein change in the second one is compared too.
#[test]
fn a_protein_change_beside_the_change_that_was_looked_up_is_compared() {
    let names = [
        [
            "NM_004985.5",
            "c.34G>A",
            "NM_004985.5(KRAS):c.34G>A (p.Gly12Ser)",
        ],
        [
            "NM_004333.6",
            "c.1799T>A",
            "NM_004333.6(BRAF):c.1799T>A (p.Val600Glu)",
        ],
        [
            "NM_000492.4",
            "c.1624G>T",
            "NM_000492.4(CFTR):c.1624G>T (p.Gly542Ter)",
        ],
        [
            "NM_000492.4",
            "c.1521_1523del",
            "NM_000492.4(CFTR):c.1521_1523del (p.Phe508del)",
        ],
    ];
    let both = [
        ["NM_004985.5", "c.34G>A(p.Gly12Ser)", "c.34G>A (p.G12S)"],
        [
            "NM_004333.6",
            "c.1799T>A(p.Val600Glu)",
            "c.1799T>A (p.V600E)",
        ],
        ["NM_000492.4", "c.1624G>T(p.Gly542*)", "c.1624G>T (p.G542X)"],
        [
            "NM_000492.4",
            "c.1521_1523del(p.Phe508del)",
            "c.1521_1523del (p.F508del)",
        ],
    ];
    let genome = [
        ["NM_004985.5", "c.34G>A", "chr12:g.25245351C>T (p.Gly12Ser)"],
        [
            "NM_004333.6",
            "c.1799T>A",
            "chr7-140753336-A-T (p.Val600Glu)",
        ],
        [
            "NM_000492.4",
            "c.1624G>T",
            "chr7:g.117587778G>T (p.Gly542Ter)",
        ],
        [
            "NM_000492.4",
            "c.1521_1523del",
            "chr7:g.117559592_117559594del (p.Phe508del)",
        ],
    ];
    for (heading, rows) in [
        ("ClinVar name", names),
        ("Variant 2", both),
        ("Place", genome),
    ] {
        let heads = ["Transcript", "cDNA", heading];
        let mut rows = rows.map(|row| row.map(str::to_owned).to_vec());
        let typed = |rows: &[Vec<String>]| {
            let rows: Vec<Vec<&str>> = rows
                .iter()
                .map(|row| row.iter().map(String::as_str).collect())
                .collect();
            sheet(&heads, &rows)
        };
        let (found, said) = table(&[], &typed(&rows));
        assert_eq!(found, vec![["ok", ""]; 4], "{heading}: {said}");
        rows[1][2] = rows[1][2]
            .replace("Val600Glu", "Val600Lys")
            .replace("V600E", "V600K");
        let (found, said) = table(&[], &typed(&rows));
        assert_eq!(found[1][0], "check", "{heading}: {found:?}");
        let own = format!(
            "in '{heading}' isn't the protein change of this answer, which is p.(Val600Glu)."
        );
        assert!(found[1][1].contains(&own), "{found:?}");
        for at in [0, 2, 3] {
            assert_eq!(found[at], ["ok", ""], "{heading}: {said}");
        }
        assert!(findings(&said).is_empty(), "{said}");
    }
}

/// ClinVar names a copy of amino acids as an insertion, and the answer names it as a copy.
#[test]
fn a_copy_that_is_named_as_an_insertion_is_the_same_change() {
    let rows = [
        [
            "NM_000218.3",
            "c.1174_1176dup",
            "p.Trp392_Lys393insTrp",
            "chr11:g.2587615_2587617dup",
        ],
        [
            "NM_004448.4",
            "c.2313_2324dup",
            "p.Ala775_Gly776insTyrValMetAla",
            "chr17:g.39724731_39724742dup",
        ],
        [
            "NM_005228.5",
            "c.2300_2308dup",
            "p.V769_D770insASV",
            "chr7:g.55181309_55181317dup",
        ],
    ];
    let wrong = [
        "p.Trp392_Lys393insGly",
        "p.Ala775_Gly776insTyrValAla",
        "p.V769_D770insGSV",
    ];
    for (heading, is_place) in [("ClinVar name", false), ("Genomic", true)] {
        let made = |proteins: [&str; 3]| {
            let rows = rows
                .iter()
                .zip(proteins)
                .map(|([on, dna, _, place], protein)| {
                    let name = if is_place { place } else { dna };
                    format!("{on}\t{dna}\t{name} ({protein})\n")
                });
            format!("Transcript\tcDNA\t{heading}\n{}", rows.collect::<String>())
        };
        let (found, said) = table(&[], &made(rows.map(|[_, _, protein, _]| protein)));
        assert_eq!(found, vec![["ok", ""]; 3], "{heading}: {said}");
        let (found, _) = table(&[], &made(wrong));
        for ([status, note], protein) in found.iter().zip(wrong) {
            assert_eq!(status, "check", "{heading}: {note}");
            assert!(note.starts_with(&format!("'{protein}' in '{heading}' isn't")));
        }
    }
    let alleles = |protein: &str| {
        let first = "NM_000218.3\tc.1174_1176dup(p.Trp392dup)";
        table(
            &[],
            &format!("Transcript\tAllele 1\tAllele 2\n{first}\tc.1174_1176dup({protein})\n"),
        )
        .0
    };
    assert_eq!(alleles("p.Trp392_Lys393insTrp"), [["ok", ""]]);
    assert_eq!(alleles("p.Trp392_Lys393insGly")[0][0], "check");
}

#[test]
fn a_wrong_place_beside_a_name_with_its_protein_change_is_to_check() {
    let mut rows = [
        vec!["NM_004985.5", "c.34G>A(p.Gly12Ser)", "chr12-25245351-C-T"],
        vec![
            "NM_004333.6",
            "c.1799T>A(p.Val600Glu)",
            "chr7-140753336-A-T",
        ],
        vec!["NM_000492.4", "c.1624G>T(p.Gly542*)", "chr7-117587778-G-T"],
    ];
    let heads = ["Transcript", "HGVS", "gnomAD ID"];
    assert_eq!(table(&[], &sheet(&heads, &rows)).0, vec![["ok", ""]; 3]);
    rows[2][2] = "chr7-140753336-A-T";
    let unnamed = ["Transcript", "HGVS", "cpra"];
    assert_eq!(table(&[], &sheet(&unnamed, &rows)).0, vec![["ok", ""]; 3]);
    let (found, _) = table(&[], &sheet(&heads, &rows));
    assert_eq!(found[..2], vec![["ok", ""]; 2]);
    assert_eq!(found[2][0], "check", "{found:?}");
}

/// A row that is marked for one of them doesn't take them apart.
#[test]
fn columns_with_the_same_said_of_them_share_a_line() {
    let rows = [
        vec!["NM_004985.5", "c.34G>A", "12", "25245351"],
        vec!["NM_004333.6", "c.1799T>A", "7", "140753336"],
        vec!["NM_000492.4", "c.1624G>T", "7", "140753336"],
    ];
    let heads = ["Transcript", "cDNA", "Chr", "Position GRCh38"];
    let (found, said) = table(&[], &sheet(&heads, &rows));
    let status: Vec<_> = found.iter().map(|[status, _]| status.as_str()).collect();
    assert_eq!(status, ["ok", "ok", "check"], "{found:?}");
    let line = "'Chr' and 'Position GRCh38' hold places in the genome. They weren't looked up, only compared with the answers.";
    let lines = said
        .lines()
        .filter(|line| line.contains("places in the genome"));
    assert_eq!(lines.collect::<Vec<_>>(), [line]);
}

/// The line about a column is written from the rows that were marked, so it can't deny one.
#[test]
fn the_line_for_the_file_never_denies_a_marked_row() {
    let marked = "Most changes in 'Allele 2' aren't the ones that were looked up. They count as other findings.";
    let heads = ["Transcript", "Allele 1", "Allele 2"];
    let mut rows = ALLELES.map(Vec::from).to_vec();
    rows.push(vec![
        "NM_004985.5",
        "c.35G>A(p.Gly12Asp)",
        "c.34G>A(p.Gly12Ser)",
    ]);
    // One row names the same DNA change twice, with another protein change.
    rows[1][2] = "c.34G>A(p.Gly12Asp)";
    let (found, said) = table(&[], &sheet(&heads, &rows));
    let status: Vec<_> = found.iter().map(|[status, _]| status.as_str()).collect();
    assert_eq!(status, ["ok", "check", "ok", "ok", "ok"], "{found:?}");
    assert_eq!(findings(&said), [marked]);
    // A column that a person names is compared with the changes of the other one.
    let rows = ALLELES.map(Vec::from);
    let (found, said) = table(&["--protein-column", "3"], &sheet(&heads, &rows));
    assert!(
        found.iter().all(|[status, _]| status == "check"),
        "{found:?}"
    );
    assert_eq!(findings(&said), [marked]);
}
