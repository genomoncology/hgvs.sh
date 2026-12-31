//! Which names of a gene are read in the column of the genes, and nowhere else.

use super::{ask, private::agreeable, sent, text};
use std::collections::BTreeMap;

const KNOWN: &str = "NM_004333.6\tc.1799T>A\tp.Val600Glu\n";

fn read(args: &[&str], typed: &str) -> (Vec<BTreeMap<String, String>>, Vec<String>) {
    let (out, calls) = ask(agreeable, &[args, &["-"]].concat(), typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    (super::rows(&out, '\t'), sent(&calls))
}

/// What a gene cell alone in its table is asked as, and the note.
fn cell(gene: &str) -> (Vec<String>, String) {
    let (rows, sent) = read(
        &[],
        &format!("Gene\tcDNA\nBRAF\tc.1799T>A\n{gene}\tc.35G>A\n"),
    );
    let sent = sent.into_iter().filter(|name| name != "BRAF c.1799T>A");
    (sent.collect(), rows[1]["hgvs_note"].clone())
}

#[test]
fn another_name_of_one_gene_is_asked_under_todays() {
    for (typed, today) in [
        ("HER2", "ERBB2"),
        ("HER-2", "ERBB2"),
        ("PARK2", "PRKN"),
        ("P53", "TP53"),
        ("p53", "TP53"),
        ("MRE11A", "MRE11"),
        ("c-KIT", "KIT"),
        ("PD-L1", "CD274"),
        ("PDL1", "CD274"),
        ("parkin", "PRKN"),
        ("HER2/neu", "ERBB2"),
        // C9orf16 is an earlier name that the list has for itself too.
        ("C9ORF16", "BBLN"),
    ] {
        let (sent, note) = cell(typed);
        assert_eq!(sent, [format!("{today} c.35G>A")], "{typed}: {note}");
        let name = typed.split(['/', ' ']).next().unwrap();
        let count = note.matches(&format!("{name} is {today} today.")).count();
        assert_eq!(count, 1, "{note}");
    }
    for typed in ["kras", "Kras", "KRAS (K-Ras)"] {
        let (sent, note) = cell(typed);
        assert_eq!(sent, ["KRAS c.35G>A"], "{typed}: {note}");
        assert!(!note.contains(" today."), "{typed}: {note}");
    }
}

#[test]
fn two_names_of_one_gene_in_a_cell_are_one_gene() {
    for (typed, today) in [
        ("HER2 (ERBB2)", "ERBB2"),
        ("ERBB2/HER2", "ERBB2"),
        // MLL2 is also a name of KMT2B.
        ("KMT2D (MLL2)", "KMT2D"),
    ] {
        let (sent, note) = cell(typed);
        assert_eq!(sent, [format!("{today} c.35G>A")], "{typed}: {note}");
        assert!(!note.contains(" today."), "{typed}: {note}");
    }
    let (sent, note) = cell("HER2/EGFR");
    assert_eq!(sent, [""; 0]);
    assert!(note.contains("several genes: HER2, EGFR"), "{note}");
}

#[test]
fn a_name_of_several_genes_is_not_sent() {
    for (typed, said) in [
        ("MLL2", "'MLL2' can mean KMT2B or KMT2D, so"),
        ("NS", "'NS' can mean GNL3 or KRAS or SPINK5, so"),
        ("P1", "'P1' can mean 6 genes, so"),
        ("Smith", "'Smith' isn't a gene name that we know, so"),
        ("MRN 12345", "'MRN' isn't a gene name that we know, so"),
        // The cell holds more than names of genes.
        ("ID:556677", "'ID' isn't a gene name that we know, so"),
        (
            "p53 (Smith)",
            "'p53 (Smith)' isn't a gene name that we know, so",
        ),
        // Another gene is called ICE.
        ("iCE", "'iCE' can mean CASP1 or CES2, so"),
        // CD244 is called NAIL, and GART is called AIRS.
        ("nail", "'nail' isn't a gene name that we know, so"),
        ("Airs", "'Airs' isn't a gene name that we know, so"),
    ] {
        let (sent, note) = cell(typed);
        assert_eq!(sent, [""; 0], "{typed}");
        assert!(note.starts_with(said), "{typed}: {note}");
    }
}

/// `ASD`, `FS` and `HER2` in a note, a heading or before a change are no reason to doubt a row, and
/// nothing is asked by them.
#[test]
fn another_name_counts_only_in_the_column_of_the_genes() {
    let typed = format!(
        "Transcript\tcDNA\tProtein\tNote\n\t\t\tHER2\n{}{}",
        KNOWN.replace('\n', "\tASD, HER2\n"),
        "\tHER2 c.35G>A\t\tHER2\n"
    );
    let (rows, sent) = read(&["--on", "KRAS"], &typed);
    assert_eq!(rows[1]["hgvs_status"], "ok", "{:?}", rows[1]);
    assert!(!format!("{rows:?}").contains("ERBB2"), "{rows:?}");
    assert!(sent.iter().all(|name| !name.contains("HER2")), "{sent:?}");
    let (out, _) = ask(agreeable, &["--on", "HER2", "-"], b"n\tcDNA\n1\tc.35G>A\n");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
}

/// The gene of a transcript's answer is compared with what the other name means.
#[test]
fn an_answer_in_another_gene_is_to_check() {
    let table = |gene: &str| {
        let typed =
            format!("Gene\tTranscript\tcDNA\tProtein\n{gene}\tNM_004985.5\tc.35G>A\tp.Gly12Asp\n");
        read(&[], &typed).0.remove(0)
    };
    // KRAS2 is an older name of KRAS.
    assert_eq!(table("KRAS2")["hgvs_status"], "ok", "{:?}", table("KRAS2"));
    let other = table("HER2");
    assert_eq!(other["hgvs_status"], "check");
    assert!(other["hgvs_note"].contains("The table says ERBB2, but this is in KRAS."));
}

#[test]
fn a_star_name_goes_with_another_name_of_its_gene() {
    let (_, sent) = read(
        &["--dna-column", "Allele"],
        "Gene\tAllele\nCPD6\t*4\nCYP2C9\t*2\n",
    );
    assert_eq!(sent, ["CYP2D6*4", "CYP2C9*2"]);
    // Both copies of a person's gene stay here.
    let typed = b"Gene\tAllele 1\tAllele 2\nCPD6\t*4\t*10\nP450-DB1\t*1\t*4\n";
    let (_, calls) = ask(agreeable, &["-"], typed);
    let bodies = calls.iter().map(|call| call.body.as_str());
    assert!(!bodies.collect::<String>().contains('*'));
}
