//! What a row may take from a row above it. A transcript belongs to one gene, so a row about
//! another gene never gets it.

use super::{ask, private::agreeable, sent, text};
use std::collections::BTreeMap;

const HEADS: &str = "Gene\tTranscript\tcDNA\tProtein";
const KRAS: &str = "NM_004985.5\tc.35G>A\tp.Gly12Asp";

/// The rows of a table and the names that were sent. The service here agrees with any name, so
/// that only the command itself can doubt a row.
fn read(typed: &str) -> (Vec<BTreeMap<String, String>>, Vec<String>) {
    read_on(&[], typed)
}

fn read_on(args: &[&str], typed: &str) -> (Vec<BTreeMap<String, String>>, Vec<String>) {
    let (out, calls) = ask(agreeable, &[args, &["-"]].concat(), typed.as_bytes());
    assert_eq!(
        out.status.code(),
        Some(0),
        "{typed:?}: {}",
        text(&out.stderr)
    );
    (super::rows(&out, '\t'), sent(&calls))
}

/// Each gene of a table keeps its own rows, also if signs that nobody sees stand in its cells.
#[test]
fn the_column_of_the_genes_is_found_with_hidden_signs_in_it() {
    for sign in ["", "\u{200b}", "\u{ad}", "\u{feff}", "\u{2064}"] {
        let typed = format!(
            "{HEADS}\nKRAS{sign}\t{KRAS}\nNRAS{sign}\t\tc.35G>A\tp.Gly12Asp\nHRAS{sign}\t\tc.35G>A\tp.Gly12Asp\n"
        );
        let (_, sent) = read(&typed);
        let expected = [
            "NM_004985.5:c.35G>A p.Gly12Asp",
            "NRAS c.35G>A p.Gly12Asp",
            "HRAS c.35G>A p.Gly12Asp",
        ];
        assert_eq!(sent, expected, "{sign:?}");
        // The transcripts of two genes are swapped.
        let typed =
            format!("{HEADS}\nNRAS{sign}\t{KRAS}\nHRAS{sign}\t{KRAS}\nNRAS{sign}\t{KRAS}\n");
        for row in read(&typed).0 {
            assert_eq!(row["hgvs_status"], "check", "{sign:?}: {row:?}");
            assert!(row["hgvs_note"].contains("RAS"), "{row:?}");
        }
    }
}

#[test]
fn a_gene_with_a_hidden_sign_gets_no_transcript_from_above() {
    for genes in [
        &["NKX2|5", "HLA|A"][..],
        &["NKX2|5", "NKX2|1"],
        &["HLA|A", "HLA|B"],
        &["NKX2|5"],
        &["HLA|A", "NKX2|5", "BRCA1|2", "MT|TP"],
    ] {
        let rows = genes.iter().map(|gene| format!("{gene}\t\tc.35G>A\t\n"));
        let rows = rows.collect::<String>().replace('|', "\u{ad}");
        let (found, sent) = read(&format!("{HEADS}\nKRAS\t{KRAS}\n{rows}"));
        assert_eq!(found[0]["hgvs_status"], "ok");
        for (row, gene) in found.iter().skip(1).zip(genes) {
            assert_ne!(row["hgvs_status"], "ok", "{gene}: {row:?}");
            assert!(!row["hgvs_note"].contains("from a row above"), "{row:?}");
        }
        let borrowed = sent.iter().filter(|name| name.starts_with("NM_004985.5"));
        assert_eq!(borrowed.count(), 1, "{sent:?}");
    }
}

/// A protein column that nobody can read is still one, and its rows are never `ok`.
#[test]
fn the_column_of_the_proteins_is_found_with_hidden_signs_in_it() {
    let row = "KRAS\tNM_004985.5\tc.35G>A\tG|12D\n".replace('|', "\u{ad}");
    let (found, _) = read(&format!("{HEADS}\n{row}{row}"));
    for row in found {
        assert_eq!(row["hgvs_status"], "check", "{row:?}");
        assert!(row["hgvs_note"].contains("G-12D or G12D"), "{row:?}");
    }
}

#[test]
fn a_column_of_genes_that_is_not_read_puts_what_was_taken_in_doubt() {
    let said =
        "seems to hold genes and wasn't read, so see whether this row is about the same gene.";
    for (heads, first, second) in [
        // Small letters aren't an official name, and neither is a description.
        (HEADS, "kras", "nras"),
        (HEADS, "K-ras gene", "N-ras gene"),
        (HEADS, "3845", "4893"),
        // Nothing says that this column holds genes but its cells.
        ("Name\tTranscript\tcDNA\tProtein", "KRAS", "NRAS"),
        ("Name\tTranscript\tcDNA\tProtein", "KRAS|", "NRAS|"),
    ] {
        let typed = format!("{heads}\n{first}\t{KRAS}\n{second}\t\tc.35G>A\tp.Gly12Asp\n");
        let (found, _) = read(&typed.replace('|', "\u{200b}"));
        assert_eq!(found[0]["hgvs_status"], "ok", "{first}: {:?}", found[0]);
        assert_eq!(found[1]["hgvs_status"], "check", "{second}: {:?}", found[1]);
        assert!(found[1]["hgvs_note"].contains(said), "{:?}", found[1]);
    }
    // The same beside a column of genes that is read.
    let typed = format!(
        "Gene\tSymbol\t{}\nKRAS\tKRAS\t{KRAS}\n\tNRAS\t\tc.35G>A\tp.Gly12Asp\n",
        &HEADS[5..]
    );
    let (found, _) = read(&typed);
    assert_eq!(found[0]["hgvs_status"], "ok");
    assert_eq!(found[1]["hgvs_status"], "check", "{:?}", found[1]);
    assert!(found[1]["hgvs_note"].contains("Column 2 ('Symbol')"));
}

#[test]
fn a_transcript_from_above_counts_only_for_the_same_gene() {
    // An empty gene is the one above, and its transcript goes with it.
    let empty = "\t\tc.35G>A\tp.Gly12Asp\n";
    let (found, sent) = read(&format!("{HEADS}\nKRAS\t{KRAS}\n{empty}"));
    assert_eq!(sent, ["NM_004985.5:c.35G>A p.Gly12Asp"]);
    assert_eq!(found[1]["hgvs_status"], "ok", "{:?}", found[1]);
    // A gene of its own in the cell of the change speaks against it, or for it.
    let own = "\t\tNRAS c.35G>A\tp.Gly12Asp\n";
    let (_, sent) = read(&format!("{HEADS}\nKRAS\t{KRAS}\n{own}"));
    assert_eq!(sent[1], "NRAS c.35G>A p.Gly12Asp");
    let own = "\t\tKRAS c.35G>A\tp.Gly12Asp\n";
    let (found, sent) = read(&format!("{HEADS}\nKRAS\t{KRAS}\n{own}"));
    assert_eq!((sent.len(), &*found[1]["hgvs_status"]), (1, "ok"));
    let own = "\tNRAS c.35G>A\tp.Gly12Asp\n";
    let (_, sent) = read(
        &format!("{}\n{KRAS}\n{own}", &HEADS[5..])
            .replace("\tNRAS", "NRAS")
            .replace("\nNRAS", "\n\tNRAS"),
    );
    assert_eq!(sent[1], "NRAS c.35G>A p.Gly12Asp");
    // Nobody knows which gene the row is about.
    for (heads, first, second, said) in [
        (HEADS, "HER2\t", "\t", "The row names no gene that we know"),
        (&HEADS[5..], "", "", "The row names no gene that we know"),
        (
            HEADS,
            "KRAS\t",
            "\t\tHER2 ",
            "'HER2' stands before the change",
        ),
        (
            HEADS,
            "KRAS\t",
            "\t\tNKX2\u{ad}5 ",
            "'NKX2<hidden sign>5' stands before the change",
        ),
    ] {
        let change = "c.35G>A\tp.Gly12Asp";
        let gap = if second.contains("\t\t") { "" } else { "\t" };
        let other = "BRAF\tNM_004333.6\tc.1799T>A\tp.Val600Glu\n";
        let other = if heads == HEADS { other } else { &other[5..] };
        let typed = format!("{heads}\n{other}{first}{KRAS}\n{second}{gap}{change}\n");
        let (found, _) = read(&typed);
        assert_eq!(
            found[2]["hgvs_status"], "check",
            "{typed:?}: {:?}",
            found[2]
        );
        assert!(
            found[2]["hgvs_note"].contains(said),
            "{typed:?}: {:?}",
            found[2]
        );
    }
}

/// The status of each row, and the note of the last one.
fn last(args: &[&str], typed: &str) -> (Vec<String>, String) {
    let (found, _) = read_on(args, typed);
    let status = found.iter().map(|row| row["hgvs_status"].clone());
    (
        status.collect(),
        found[found.len() - 1]["hgvs_note"].clone(),
    )
}

const BLANK: &str = "\tc.35G>A\tp.Gly12Asp";

/// Nobody knows which of two genes an empty cell below them means.
#[test]
fn an_empty_gene_below_two_genes_is_to_check() {
    for genes in [
        "KRAS, NRAS",
        "KRAS/NRAS",
        "KRAS and NRAS",
        "NRAS|KRAS",
        "KRAS (HER2, NRAS)",
    ] {
        let typed = format!("{HEADS}\nBRAF\t{KRAS}\n{genes}\t{KRAS}\n\t{BLANK}\n\t{BLANK}\n");
        let (status, note) = last(&[], &typed);
        assert_eq!(status[1..], ["ok", "check", "check"], "{genes}: {note}");
        assert!(note.contains("The gene cell above names "), "{note}");
        assert!(note.contains("and this is in KRAS"), "{note}");
    }
    // Two names of one gene are no second gene.
    for genes in ["KRAS", "KRAS (RAS)"] {
        let typed = format!("{HEADS}\n{genes}\t{KRAS}\n\t{BLANK}\n");
        assert_eq!(last(&[], &typed).0, ["ok"; 2], "{genes}");
    }
}

/// A gene in a row without a change is a heading, in whatever column it stands.
#[test]
fn an_empty_gene_below_a_heading_with_another_gene_is_to_check() {
    for heading in [
        "\t\tNRAS\t",
        "\t\t\tNRAS",
        "\tVariants in NRAS\t\t",
        "\t\tNRAS exon 2\t",
    ] {
        let typed = format!("{HEADS}\nKRAS\t{KRAS}\n{heading}\n\t{BLANK}\n\t{BLANK}\n");
        let (status, note) = last(&[], &typed);
        assert_eq!(status[2..], ["check"; 2], "{heading:?}: {note}");
        assert!(note.contains("Row 3 names "), "{note}");
        // The same if the gene is the one given for the whole table.
        let typed = format!("Exon{HEADS}\n2\t\tc.35G>A\tp.Gly12Asp\n{heading}\n\t{BLANK}\n");
        let typed = typed.replacen("ExonGene", "Exon", 1);
        let (status, note) = last(&["--on", "KRAS"], &typed);
        assert_eq!((&*status[0], &*status[2]), ("ok", "check"), "{note}");
        // A gene in its own column ends what the heading says.
        let typed = format!("{HEADS}\nBRAF\t{KRAS}\n{heading}\nKRAS\t{KRAS}\n\t{BLANK}\n");
        assert_eq!(last(&[], &typed).0[2..], ["ok"; 2], "{heading:?}");
    }
    // The same gene, and a heading without one, say nothing against it.
    for heading in ["\t\tKRAS\t", "\t\tExon 2\t"] {
        let typed = format!("{HEADS}\nKRAS\t{KRAS}\n{heading}\n\t{BLANK}\n");
        assert_eq!(last(&[], &typed).0[2], "ok", "{heading:?}");
    }
}

#[test]
fn a_gene_of_the_row_goes_before_the_one_that_was_given() {
    let on = &["--on", "KRAS"][..];
    let typed = "Gene\tcDNA\tProtein\nNRAS\tc.35G>A\t\nKRAS\tc.35G>A\t\n\tHRAS c.35G>A\t\n";
    let (_, sent) = read_on(on, typed);
    assert_eq!(sent, ["NRAS c.35G>A", "KRAS c.35G>A", "HRAS c.35G>A"]);
    // One that isn't official can't be asked for, and it speaks against the given one.
    for gene in ["K-RASX", "HER2", "KRAS, NRAS"] {
        let typed = format!("Gene\tcDNA\tProtein\n{gene}{BLANK}\n");
        let (found, sent) = read_on(on, &typed);
        assert_eq!(sent, ["KRAS c.35G>A p.Gly12Asp"], "{gene}");
        assert_eq!(found[0]["hgvs_status"], "check", "{gene}: {:?}", found[0]);
    }
    // So does another gene in any other cell of the row, but not of a row with a gene of its own.
    let heads = "Gene\tcDNA\tProtein\tRemark";
    for remark in ["NRAS wild type", "NRAS"] {
        let (status, note) = last(on, &format!("{heads}\n{BLANK}\t{remark}\n"));
        assert_eq!(status, ["check"], "{note}");
        assert!(note.contains("The row names "), "{note}");
        let typed = format!("{heads}\nKRAS{BLANK}\t{remark}\n");
        assert_eq!(last(on, &typed).0, ["ok"], "{remark}");
    }
    // Other names of genes also mean other things: ASD is ARSD, and autism.
    for remark in ["seen before", "ASD", "P1"] {
        let typed = format!("{heads}\n{BLANK}\t{remark}\n");
        assert_eq!(last(on, &typed).0, ["ok"], "{remark}");
    }
    // Two official genes in one row.
    let typed = "Gene\tcDNA\tProtein\nKRAS\tNRAS c.35G>A\tp.Gly12Asp\n";
    let (status, note) = last(&[], typed);
    assert_eq!(status, ["check"], "{note}");
    // A transcript from above stays doubtful: only a person says of which gene the row is.
    let typed = format!("Transcript\tcDNA\tProtein\n{KRAS}\n{BLANK}\n");
    assert_eq!(last(on, &typed).0, ["ok", "check"]);
}

/// `AR` is a gene in the column of genes, and autosomal recessive in any other one.
#[test]
fn a_word_with_another_meaning_is_a_gene_only_in_the_column_of_genes() {
    let heads = "Gene\tTranscript\tcDNA\tProtein\tInheritance";
    for word in ["AR", "AD", "MUT", "INS", "MAF", "MAF 0.01", "HR", "GC"] {
        // The gene is given, or it's written once and the cells below it are empty.
        let typed = format!("cDNA\tProtein\tInheritance\nc.35G>A\tp.Gly12Asp\t{word}\n");
        let (status, note) = last(&["--on", "KRAS"], &typed);
        assert_eq!(status, ["ok"], "{word}: {note}");
        let other = format!("\t{BLANK}\tmissense\n").repeat(3);
        let typed = format!("{heads}\nKRAS\t{KRAS}\t\n{other}\t\t\t\t{word}\n\t{BLANK}\t{word}\n");
        let (status, note) = last(&[], &typed);
        assert_eq!(status[4..], ["no_variant", "ok"], "{word}: {note}");
    }
    let inherited = format!("\t{BLANK}\tAR\n").repeat(3);
    let typed = format!("{heads}\nKRAS\t{KRAS}\tAR\n{inherited}");
    assert_eq!(last(&[], &typed).0, ["ok"; 4]);
    for remark in ["TP53", "AR, TP53"] {
        let typed = format!("{heads}\nKRAS\t{KRAS}\t\n\t{BLANK}\t{remark}\n");
        let (status, note) = last(&[], &typed);
        assert_eq!(status, ["ok", "check"], "{remark}");
        assert!(note.contains("The row names TP53"), "{note}");
    }
    for gene in ["AR", "MUT", "INS", "MAF", "HR", "GC"] {
        let typed = format!("Gene\tcDNA\n{gene}\tc.35G>A\n");
        assert_eq!(
            read_on(&["--on", "KRAS"], &typed).1,
            [format!("{gene} c.35G>A")]
        );
        let typed = format!("{HEADS}\nKRAS\t{KRAS}\n{gene}\t\t\t\n\t{BLANK}\n");
        let (status, note) = last(&["--on", "KRAS"], &typed);
        assert_eq!(status[2], "check", "{gene}: {note}");
    }
    // In front of a change, all but `AR` and the like are genes too.
    let typed = format!("{HEADS}\nKRAS\t{KRAS}\n\t\tINS c.35G>A\t\n");
    assert_eq!(read(&typed).1[1], "INS c.35G>A");
}
