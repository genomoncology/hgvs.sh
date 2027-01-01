//! Which names of a gene are read in the column of the genes, and nowhere else.

use super::{Reply, ask, private::agreeable, sent, text};
use hgvs_loopback::Call;
use serde_json::{Value, json};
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
        ("LGMD2A", "CAPN3"),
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

/// People write ACTA for ACTA2 too, so the service gets the name itself and can ask.
#[test]
fn a_name_from_before_the_number_is_sent_as_it_is_typed() {
    for typed in ["ACTA", "AC-TA", "GBA", "HARS", "AARS"] {
        let (sent, note) = cell(typed);
        assert_eq!(sent, [format!("{typed} c.35G>A")], "{note}");
    }
    // ABL is a name of MTTP too. The others name their gene in full, or aren't the name alone.
    for (typed, sent) in [
        ("ABL", ""),
        ("ABL1", "ABL1 c.35G>A"),
        ("ACTA (ACTA1)", "ACTA1 c.35G>A"),
        ("acta", ""),
    ] {
        assert_eq!(cell(typed).0.concat(), sent, "{typed}");
    }
    let (_, sent) = read(
        &[],
        "Gene\tcDNA\nACTA\tc.35G>A\n\tc.37G>A\nBRAF\tc.1799T>A\n",
    );
    assert_eq!(sent, ["ACTA c.35G>A", "ACTA c.37G>A", "BRAF c.1799T>A"]);
    // The change says itself where it is. Nothing is sent without one.
    let typed = "Gene\tcDNA\nACTA\tNM_004985.5:c.35G>A\nACTA\tnot done\nACTA\t\n";
    assert_eq!(read(&[], typed).1, ["NM_004985.5:c.35G>A"]);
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
        ("P1", "'P1' can mean A4GALT or"),
        // HGNC and NCBI give each of these names to one gene, and to others with a number behind it.
        ("HBA", "'HBA' can mean CD99 or HBA1 or HBA2 or SCN2A, so"),
        ("HHT", "'HHT' can mean ACVRL1 or ENG or GDF2, so"),
        (
            "MODY",
            "'MODY' can mean ABCC8 or APPL1 or BLK or CEL or GCK or HNF1A and 8 more, so",
        ),
        // FAM20C is called G-CK. GCK is a gene of its own.
        ("G-CK", "'G-CK' can mean FAM20C or GCK, so"),
        ("PKD", "'PKD' can mean"),
        ("ALL", "'ALL' can mean"),
        ("MT", "'MT' can mean"),
        ("Smith", "'Smith' isn't a gene name that we know, so"),
        ("MRN 12345", "'MRN' isn't a gene name that we know, so"),
        // The cell holds more than names of genes.
        ("ID:556677", "'ID' can mean"),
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

/// A service that finds every change in the gene that is asked for. The replies are made by hand from
/// the one for KRAS c.35G>A, in the form of the service's own for `HER2 c.1A>G p.Met1?`.
fn obliging(call: &Call) -> Reply {
    let (status, reply, heads) = agreeable(call);
    if call.path != "/search" {
        return (status, reply, heads);
    }
    let mut reply: Value = serde_json::from_str(&reply).unwrap();
    for row in reply["results"].as_array_mut().unwrap() {
        let name = row["input"].as_str().unwrap().to_owned();
        let gene = name.split(' ').next().unwrap();
        if gene == "TAZ" {
            *row = json!({"input": name, "status": "error", "error": {"code": "ambiguous_gene",
                "message": "Several genes are called TAZ. `TAFAZZIN c.1A>G` fits. `WWTR1 c.1A>G` fits."}});
            continue;
        }
        // Both are official names that the list still has, and the service says today's.
        let today = match gene {
            "MUM1" => "PWWP3A",
            "GBA" => "GBA1",
            "ACTA" => "ACTA1",
            _ => gene,
        };
        if gene != today {
            row["read_as"]["gene_name"] = json!({"typed": gene, "today": today});
        }
        row["read_as"]["protein_agrees"] = json!(name.contains("p."));
        if name.contains("rs") {
            row["read_as"]["rsid_agrees"] = json!(true);
        }
        row["names"][0]["gene"] = json!(if gene == "ACTA" { today } else { gene });
        row["names"][0]["gene_today"] = json!(today);
    }
    (200, reply.to_string(), heads)
}

/// The status and the note of each row.
fn told(typed: &str) -> Vec<(String, String)> {
    let (out, _) = ask(obliging, &["--assembly", "GRCh38", "-"], typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let cells =
        |row: BTreeMap<String, String>| (row["hgvs_status"].clone(), row["hgvs_note"].clone());
    super::rows(&out, '\t').into_iter().map(cells).collect()
}

/// Every protein begins with Met1, so this protein change is there in any gene.
#[test]
fn a_change_of_the_start_confirms_no_gene_by_another_name() {
    for (row, status) in [
        ("ERBB2\tc.1A>G\tp.Met1?\t", "ok"),
        ("HER2\tc.1A>G\tp.Met1?\t", "check"),
        ("HER2\tc.1A>G\tp.(Met1?)\t", "check"),
        ("HER2\tc.2T>C\tM1?\t", "check"),
        ("PARK2\tc.3G>A\tp.M1?\t", "check"),
        ("HER2\tc.36G>A\tp.=\t", "check"),
        ("HER2\tc.36G>A\tp.(=)\t", "check"),
        ("HER2\tc.100+1G>A\tp.?\t", "check"),
        // The service says that this one isn't today's.
        ("MUM1\tc.1A>G\tp.Met1?\t", "check"),
        ("GBA\tc.1A>G\tp.Met1?\t", "check"),
        ("ACTA\tc.1A>G\tp.Met1?\t", "check"),
        ("HER2\tc.2329G>T\tp.Val777Leu\t", "ok"),
        ("HER2\tc.37G>A\tp.Ala13Thr\t", "ok"),
        // The number is that of this change in this gene.
        ("HER2\tc.1A>G\tp.Met1?\trs121913529", "ok"),
    ] {
        let said = told(&format!("Gene\tcDNA\tProtein\trsID\n{row}\n"));
        assert_eq!(said[0].0, status, "{row}: {}", said[0].1);
    }
}

#[test]
fn the_question_which_gene_is_meant_stays_a_question() {
    let said = told("Gene\tcDNA\tProtein\nTAZ\tc.1A>G\tp.Met1?\n");
    assert_eq!(said[0].0, "not_read");
    assert!(
        said[0].1.contains("Several genes are called TAZ."),
        "{}",
        said[0].1
    );
}

/// PWWP3A was officially called MUM1, and IRF4 is called so too.
#[test]
fn a_gene_found_by_a_name_of_several_is_to_check() {
    let said = told(concat!(
        "Gene\tcDNA\tProtein\trsID\n",
        "MUM1\tc.416C>T\tp.Ala139Val\t\n",
        "MUM1\tc.416C>T\tp.Ala139Val\trs121913529\n",
        "GBA\tc.1226A>G\tp.Asn409Ser\t\n",
        "ACTA\tc.541G>A\tp.Asp181Asn\t\n",
    ));
    let status: Vec<_> = said.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(status, ["check", "check", "ok", "ok"], "{said:?}");
    let names = "'MUM1' can mean IRF4 or PWWP3A, so see which gene this row is about.";
    assert!(said[0].1.contains(names), "{}", said[0].1);
    // The list and the service both say it.
    assert_eq!(said[3].1.matches("ACTA is ACTA1 today.").count(), 1);
}

/// ClinVar 9688 puts m.14484T>C in MT-ND6, and LHON was a name of MT-ND4. The reply is the one for
/// KRAS c.35G>A without its names, at a place on the mitochondrion.
#[test]
fn a_gene_that_the_answer_does_not_name_was_not_compared() {
    let bare = |call: &Call| {
        let (status, reply, heads) = agreeable(call);
        let mut reply: Value = serde_json::from_str(&reply).unwrap();
        if call.path == "/search" {
            for row in reply["results"].as_array_mut().unwrap() {
                row["names"] = json!([]);
                row["hgvs_g"] = json!("NC_012920.1:m.14484T>C");
                row["read_as"]["name"] = row["hgvs_g"].clone();
            }
        }
        (status, reply.to_string(), heads)
    };
    for (gene, status, said) in [
        ("MT-ND6", "ok", "MT-ND6"),
        ("LHON", "check", "MT-ND4"),
        ("ND4", "check", "MT-ND4"),
        ("MELAS", "check", "MELAS"),
        ("", "ok", ""),
    ] {
        let typed = format!("Gene\tcDNA\n{gene}\tNC_012920.1:m.14484T>C\nBRAF\tc.1799T>A\n");
        let (out, _) = ask(bare, &["--assembly", "GRCh38", "-"], typed.as_bytes());
        let row = super::rows(&out, '\t').remove(0);
        assert_eq!(row["hgvs_status"], status, "{gene}: {row:?}");
        let text = format!("The answer names no gene, so {said} wasn't compared.");
        assert_eq!(
            row["hgvs_note"].contains(&text),
            !said.is_empty(),
            "{row:?}"
        );
    }
}

/// What is asked and said about one row of KRAS c.35G>A below these two headings.
fn beside(heads: &str, genes: &str) -> (Vec<String>, String, String) {
    let typed = format!("{heads}\tcDNA\tProtein\n{genes}\tc.35G>A\tp.Gly12Asp\n");
    let (out, calls) = ask(obliging, &["-"], typed.as_bytes());
    let row = super::whole_rows(&out, '\t').remove(0);
    (
        sent(&calls),
        row["hgvs_status"].clone(),
        row["hgvs_note"].clone(),
    )
}

/// FAM20C is called G-CK, and capitals don't count.
#[test]
fn a_symbol_of_today_is_its_own_gene_first() {
    for (typed, gene) in [("GCK", "GCK"), ("gck", "GCK"), ("mlc1", "MLC1")] {
        assert_eq!(cell(typed).0, [format!("{gene} c.35G>A")], "{typed}");
    }
}

/// No rule holds the names of the other columns here, and nothing in them is compared.
#[test]
fn the_column_that_says_only_gene_has_the_genes() {
    let cells = ["BRCA2", "MODY", "PARK2"].into_iter().cycle();
    let others = [
        "Gene panel",
        "Panel gene",
        "Locus",
        "Gene list",
        "Disease gene",
        "Nearest gene",
        "Gene synonyms",
        "Previous symbol",
    ];
    for (other, cell) in others.into_iter().zip(cells) {
        for head in [
            "Gene",
            "Genes",
            "Gene symbol",
            "HGNC symbol",
            "GENE_SYMBOL",
            "Gene name",
            "Hugo_Symbol",
        ] {
            {
                for (heads, genes) in [
                    (format!("{other}\t{head}"), format!("{cell}\tGCK")),
                    (format!("{head}\t{other}"), format!("GCK\t{cell}")),
                ] {
                    let (sent, status, note) = beside(&heads, &genes);
                    assert_eq!(sent, ["GCK c.35G>A p.Gly12Asp"], "{heads}");
                    assert_eq!(status, "ok", "{heads} {genes}: {note}");
                }
            }
        }
    }
}

#[test]
fn two_plain_columns_of_genes_have_to_agree() {
    for (heads, genes, rival) in [
        ("Gene\tGene symbol", "TP53\tBRCA1", "BRCA1"),
        ("Hugo_Symbol\tGene", "TP53\tBRCA1", "BRCA1"),
        ("Gene\tGene", "TP53\tBRCA1", "BRCA1"),
        // MYL1 is called MLC-1, and MLC1 is a gene of its own.
        ("Gene\tGene name", "MLC1\tMYL1", "MYL1"),
        ("Gene\tGene name", "MYL1\tMLC1", "MLC1"),
        // PARK2 was the official name of PRKN, and C9orf16 that of BBLN.
        ("Gene\tGene symbol", "TP53\tPARK2", "PARK2"),
        ("Gene\tGene symbol", "TP53\tC9orf16", "C9orf16"),
        ("Gene\tGene symbol\tGene name", "TP53\tTP53\tBRCA1", "BRCA1"),
        ("Gene\tGene symbol", "GCK\tGCK", ""),
        ("Gene\tGene symbol", "PRKN\tPARK2", ""),
        // Not one official symbol: another name, a family, two genes, a full name, nothing.
        ("Gene\tGene name", "TP53\tHER2", ""),
        ("Gene\tGene name", "GCK\tMODY", ""),
        ("Gene\tGene name", "TP53\tBRCA1, BRCA2", ""),
        ("Gene\tGene name", "HOXB13\thomeobox B13", ""),
        ("Gene\tGene name", "BRIP1\tBRCA1 interacting helicase 1", ""),
        ("Gene\tGene name", "BRCA1\t-", ""),
        ("Gene\tGene name", "BRCA1\t", ""),
    ] {
        let (_, status, note) = beside(heads, genes);
        assert_eq!(status == "check", !rival.is_empty(), "{genes}: {note}");
        let said = format!(" names {rival}, and this is in ");
        assert_eq!(note.contains(&said), !rival.is_empty(), "{genes}: {note}");
    }
}

/// A row with a transcript or an rs number alone is compared too, also if its first gene is missing.
#[test]
fn another_plain_column_counts_beside_a_transcript_and_a_number() {
    for (row, is_said) in [
        ("KRAS\tBRCA2\tNM_004985.5:c.35G>A", true),
        ("KRAS\tKRAS\tNM_004985.5:c.35G>A", false),
        ("\tBRCA2\tNM_004985.5:c.35G>A", true),
        ("\tKRAS\tNM_004985.5:c.35G>A", false),
        ("KRAS\tBRCA2\trs121913529", true),
        ("KRAS\tKRAS\trs121913529", false),
    ] {
        let typed = format!("Gene\tSymbol\tVariant\n{row}\nKRAS\tKRAS\tKRAS c.34G>A\n");
        let (rows, _) = read(&[], &typed);
        let said = rows[0]["hgvs_note"].contains(" names BRCA2, and this is in KRAS, so");
        assert_eq!(said, is_said, "{row}: {:?}", rows[0]);
        assert!(!is_said || rows[0]["hgvs_status"] == "check", "{row}");
    }
}
