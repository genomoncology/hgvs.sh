//! Which column holds what, and how its cells become names.

use super::{answered, ask, recorded, refused, rows, sent, text};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The names that a table with tabs asks for.
fn names(args: &[&str], typed: &str) -> Vec<String> {
    let args: Vec<_> = args.iter().copied().chain(["-"]).collect();
    let (out, calls) = ask(recorded, &args, typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(rows(&out, '\t').len() + 1, typed.lines().count());
    sent(&calls)
}

#[test]
fn a_cell_with_its_own_transcript_needs_no_other_column() {
    let typed = "Variant\nNM_004985.5:c.34G>A\nNM_000059.4(BRCA2):c.68-7T>A\nNM_004985.5(KRAS):c.34G>A (p.Gly12Ser)\n";
    assert_eq!(names(&["--dry-run"], typed), [""; 0]);
    let typed =
        "Variant\tx\nNM_004985.5:c.34G>A\t1\nNM_000059.4(BRCA2):c.68-7T>A\t2\nKRAS:c.35G>A\t3\n";
    assert_eq!(
        names(&[], typed),
        [
            "NM_004985.5:c.34G>A",
            "NM_000059.4:c.68-7T>A",
            "KRAS c.35G>A"
        ]
    );
}

#[test]
fn a_table_about_one_gene_needs_on() {
    let typed = "Case\tcDNA\tProtein\n1\tc.34G>A\tp.Gly12Ser\n";
    let said = refused(&["-"], typed.as_bytes());
    assert!(
        said.contains(
            "Add --on with the gene or the transcript, such as --on BRAF or --on NM_004333.6"
        ),
        "{said}"
    );
    assert_eq!(names(&["--on", "KRAS"], typed), ["KRAS c.34G>A p.Gly12Ser"]);
    let typed = "Case\tcDNA\n1\tc.34G>A\n";
    assert_eq!(
        names(&["--on", "NM_004985.5"], typed),
        ["NM_004985.5:c.34G>A"]
    );
    let said = refused(&["--on", "NM_004985", "-"], typed.as_bytes());
    assert!(said.contains("version"), "{said}");
}

#[test]
fn on_never_hides_what_the_row_says() {
    let found = answered(
        &["--on", "NM_004985.5"],
        "Gene\tcDNA\nKRAS\tc.34G>A\nBRAF\tc.35G>A\n",
    );
    assert_eq!(found[0]["hgvs_status"], "ok");
    assert_eq!(found[1]["hgvs_status"], "check");
    assert_eq!(
        found[1]["hgvs_note"],
        "The table says BRAF, but this is in KRAS."
    );
}

#[test]
fn headings_may_stand_below_a_title() {
    let typed = "Table 2. Variants in KRAS and others\t\t\n\t\t\nID\tGene name\tNucleotide change\nGroup A\t\t\n7\tKRAS\tc.34G>A\n";
    let found = {
        let (out, _) = ask(recorded, &["-"], typed.as_bytes());
        let told = text(&out.stdout).to_owned();
        assert!(text(&out.stderr).starts_with("Headings: row 3."));
        told
    };
    let ours: Vec<_> = found
        .lines()
        .map(|line| line.split('\t').nth(3).unwrap().to_owned())
        .collect();
    assert_eq!(ours, ["", "", "hgvs_status", "no_variant", "check"]);
}

#[test]
fn a_row_with_a_protein_change_is_never_the_headings() {
    let typed = "Name\tMutation\tn\nBRAF\tp.V600E\t9\nKRAS\tc.35G>A\t3\n";
    assert_eq!(
        names(&["--gene-column", "1"], typed),
        ["BRAF p.V600E", "KRAS c.35G>A"]
    );
}

#[test]
fn a_table_without_headings_is_refused() {
    let said = refused(&["-"], b"KRAS\tc.34G>A\nKRAS\tc.35G>A\n");
    assert!(said.contains("no headings"), "{said}");
}

#[test]
fn a_gene_named_once_counts_for_the_rows_below_it() {
    let typed = "Gene\tcDNA\nKRAS\tc.34G>A\n\tc.35G>A\nCFTR\tc.1521_1523del\n";
    let found = answered(&[], typed);
    assert_eq!(found[1]["hgvs_gene"], "KRAS");
    assert!(found[1]["hgvs_note"].starts_with("The gene is from a row above."));
    let typed = "Gene\tcDNA\nKRAS (NM_004985.5)\tc.34G>A\n\tc.35G>A\nCFTR\tc.1521_1523del\n";
    let found = answered(&[], typed);
    assert_eq!(found[1]["hgvs_note"], "The gene is from a row above.");
}

#[test]
fn an_empty_gene_is_not_filled_where_the_table_repeats_its_genes() {
    let found = answered(&[], "Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\n\tc.35G>A\n");
    assert_eq!(found[2]["hgvs_status"], "not_read");
    assert_eq!(
        found[2]["hgvs_note"],
        "The row names no gene and no transcript."
    );
}

#[test]
fn two_changes_in_a_cell_stay_one_row_with_two_answers() {
    let typed = "Gene\tcDNA\tProtein\tACMG\nKRAS\tc.34G>A; c.35G>A\tp.Gly12Ser; p.Gly12Asp\tPathogenic\nCFTR\tc.[1521_1523del];[1521_1523del]\t\tP\nKRAS\tc.34G>A/c.34T>A\t\tVUS; P\n";
    let found = answered(&[], typed);
    assert_eq!(found[0]["hgvs_status"], "ok; ok");
    assert_eq!(
        found[0]["hgvs_p"],
        "NP_004976.2:p.(Gly12Ser); NP_004976.2:p.(Gly12Asp)"
    );
    assert_eq!(found[0]["clinvar_id"], "12584; 12582");
    // One word for two changes doesn't say which it's about.
    assert_eq!(found[0]["clinvar_differs"], "not compared; not compared");
    assert_eq!(
        (&*found[1]["hgvs_c"], &*found[1]["clinvar_differs"]),
        ("NM_000492.4:c.1521_1523del", "no")
    );
    assert_eq!(
        (&*found[2]["hgvs_status"], &*found[2]["clinvar_differs"]),
        ("check; not_read", "yes; ")
    );
}

#[test]
fn proteins_that_cannot_be_matched_are_said_and_not_sent() {
    let found = answered(
        &[],
        "Gene\tcDNA\tProtein\nKRAS\tc.34G>A, c.35G>A\tp.Gly12Ser\n",
    );
    assert!(found[0]["hgvs_note"].starts_with("The row has 2 DNA changes and 1 protein change, so the protein changes weren't compared."), "{:?}", found[0]);
    assert_eq!(found[0]["hgvs_status"], "check; check");
}

#[test]
fn a_cut_never_drops_a_part_of_a_change() {
    let typed = "Gene\tcDNA\nKRAS\tc.34G>A/T\nKRAS\tc.34G>Aa\nKRAS\tc.34(G>A)\nKRAS\tc.34_?del\nKRAS\tc.34 G>A\nKRAS\tc.34G>A* new\nKRAS\tc.34G>A(het)\nKRAS\tc.34_36delGGTinsA\nKRAS\tc.34_36del GGT ins A\n";
    let (out, _) = ask(recorded, &["--dry-run", "-"], typed.as_bytes());
    let cut: Vec<_> = text(&out.stdout)
        .lines()
        .skip(1)
        .map(|line| line.split('\t').nth(1).unwrap())
        .collect();
    assert_eq!(
        cut,
        [
            "KRAS c.34G>A/T",
            "",
            "KRAS c.34(G>A)",
            "KRAS c.34_?del",
            "KRAS c.34G>A",
            "KRAS c.34G>A",
            "KRAS c.34G>A",
            "KRAS c.34_36delGGTinsA",
            "KRAS c.34_36delGGTinsA"
        ]
    );
}

#[test]
fn a_heading_that_lies_is_not_believed() {
    let typed = "Gene\tSymbol\tcDNA\nNA\tKRAS\tc.34G>A\nNA\tKRAS\tc.35G>A\n";
    assert_eq!(names(&[], typed), ["KRAS c.34G>A", "KRAS c.35G>A"]);
    let said = refused(&["-"], b"Gene\tcDNA\nNA\tc.34G>A\nYES\tc.35G>A\n");
    assert!(said.contains("--on"), "{said}");
}

#[test]
fn the_options_overrule_the_guess() {
    let typed = "a\tb\tc\td\te\nKRAS\tCFTR\tc.34G>A\tG12S\tLP\n";
    let args = [
        "--gene-column",
        "1",
        "--dna-column",
        "c",
        "--protein-column",
        "D",
        "--class-column",
        "5",
    ];
    let (out, calls) = ask(
        recorded,
        &[&args[..], &["--dry-run", "-"]].concat(),
        typed.as_bytes(),
    );
    assert_eq!(calls.len(), 0);
    assert_eq!(
        text(&out.stdout).lines().nth(1),
        Some("2\tKRAS c.34G>A p.G12S\t")
    );
    let said = refused(&["--gene-column", "Genes", "-"], typed.as_bytes());
    assert!(
        said.contains("no column 'Genes'") && said.contains("a, b, c, d, e"),
        "{said}"
    );
    let said = refused(
        &["--gene-column", "x", "-"],
        b"x\tx\tcDNA\nKRAS\tKRAS\tc.34G>A\n",
    );
    assert!(said.contains("2 columns"), "{said}");
}

#[test]
fn another_column_with_dna_changes_is_said() {
    let typed =
        "Gene\tAllele 1\tAllele 2\nCFTR\tc.1521_1523del\tc.1624G>T\nCFTR\tc.1521_1523del\t\n";
    let (out, _) = ask(recorded, &["-"], typed.as_bytes());
    let said = text(&out.stderr);
    assert!(said.contains("'Allele 2' (3) also holds DNA changes, and they weren't looked up. Take it with --dna-column 3."), "{said}");
}

#[test]
fn classes_are_compared_by_group() {
    let classes = [
        ("Pathogenic", "no"),
        ("LP", "no"),
        ("Likely pathogenic (PS3, PM2)", "no"),
        ("Class 5", "no"),
        ("P/LP", "no"),
        ("LPV", "no"),
        ("LBV", "yes"),
        ("VUS", "yes"),
        ("Uncertain significance", "yes"),
        ("likely benign", "yes"),
        ("see text", "not compared"),
        ("Pathogenic or VUS", "not compared"),
        ("n/a", ""),
        ("", ""),
    ];
    let typed: String = classes
        .iter()
        .map(|(class, _)| format!("KRAS\tc.34G>A\t{class}\n"))
        .collect();
    let found = answered(&[], &format!("Gene\tcDNA\tClassification\n{typed}"));
    for ((class, differs), row) in classes.iter().zip(found) {
        assert_eq!(row["clinvar_differs"], *differs, "{class}");
    }
}

#[test]
fn headings_of_programs_are_read_too() {
    for heading in ["geneSymbol", "GeneName", "Gene.refGene", "hgnc_gene"] {
        let typed = format!("{heading}\tHGVSc\nKRAS\tc.34G>A\n");
        assert_eq!(names(&[], &typed), ["KRAS c.34G>A"], "{heading}");
    }
}

#[test]
fn a_cut_never_drops_a_part_of_a_protein_change() {
    let typed = "Gene\tcDNA\nKRAS\tc.34G>A p.12G/S\nKRAS\tc.34G>A, p.(12-13insSer)\nKRAS\tc.34G>A p.Gly12Ser/c.35G>A\n";
    let (out, _) = ask(recorded, &["--dry-run", "-"], typed.as_bytes());
    let lines = text(&out.stdout).lines().skip(1);
    let cut: Vec<_> = lines.map(|line| line.split('\t').nth(1).unwrap()).collect();
    assert_eq!(
        cut,
        [
            "KRAS c.34G>A p.12G/S",
            "KRAS c.34G>A p.(12-13insSer)",
            "KRAS c.34G>A p.Gly12Ser",
            "KRAS c.35G>A"
        ]
    );
}

#[test]
fn a_table_on_its_side_is_refused_with_how_to_turn_it() {
    let typed = b"\tPerson 1\tPerson 2\tPerson 3\nGene\tKRAS\tKRAS\tCFTR\ncDNA\tc.34G>A\tc.35G>A\tc.1624G>T\n";
    let said = refused(&["-"], typed);
    assert!(
        said.contains("Row 3 holds 3 DNA changes side by side") && said.contains("Transpose"),
        "{said}"
    );
    // One variant in the words of three programs isn't such a table.
    let typed = "Gene\tcDNA\ta\tb\nKRAS\tc.34G>A\tc.34G>A\tc.100G>A\n";
    assert_eq!(names(&[], typed), ["KRAS c.34G>A"]);
}

/// The status and the note of one cell beside KRAS, with the names that were sent.
fn cell(cell: &str) -> (String, String, Vec<String>) {
    let typed = format!("Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\t{cell}\n");
    let (out, calls) = ask(recorded, &["-"], typed.as_bytes());
    let row = rows(&out, '\t').remove(1);
    let mut names = sent(&calls);
    names.remove(0);
    (row["hgvs_status"].clone(), row["hgvs_note"].clone(), names)
}

#[test]
fn a_second_change_never_vanishes() {
    for (typed, second) in [
        ("c.35G>A;34G>T", "34G>T"),
        ("c.35G>A, 34G>T", "34G>T"),
        ("c.35G>A and 34_36del", "34_36del"),
        ("34G>T; c.35G>A", "34G>T"),
        ("c.35G>A (p.Gly12Asp); 34+5G>T", "34+5G>T"),
    ] {
        let (status, note, names) = cell(typed);
        assert!(status.contains("not_read"), "{typed}: {status}");
        assert!(
            note.contains(&format!("'{second}' has no c. in front")),
            "{typed}: {note}"
        );
        assert!(
            names.iter().all(|name| name.starts_with("KRAS c.35G>A")),
            "{names:?}"
        );
    }
    for typed in ["c.35G>A or T", "c.35G>A, T", "c.35G>A / T", "c.35G>A;T"] {
        let (status, note, names) = cell(typed);
        assert_eq!((&*status, names.len()), ("not_read", 0), "{typed}: {note}");
    }
    // A place on the genome and a word about the row are no second change.
    for typed in [
        "c.35G>A (chr12:25245350C>T)",
        "c.35G>A, 25245350C>T",
        "c.35G>A, het",
        "c.35G>A; 2 cases",
        "c.35G>A exon 2",
    ] {
        let (status, note, names) = cell(typed);
        assert_eq!(names, ["KRAS c.35G>A"], "{typed}: {status} {note}");
    }
}

#[test]
fn a_deletion_keeps_what_follows_a_space() {
    for typed in [
        "c.100del 10bp",
        "c.100del 10 bp",
        "c.100del (10bp)",
        "c.100del 10",
        "c.100del CTT",
        "c.100del ctt",
        "c.1521_1523del CTTTinsA",
        "c.1521_1523del(4)",
    ] {
        let (status, note, names) = cell(typed);
        assert_eq!(
            (&*status, names.len()),
            ("not_read", 0),
            "{typed}: {names:?} {note}"
        );
        assert!(!note.is_empty(), "{typed}");
    }
    let typed = "Gene\tcDNA\nCFTR\tc.1521_1523del CTTinsA\nCFTR\tc.1521_1523del 3bp\nCFTR\tc.1521_1523del (p.Phe508del)\nCFTR\tc.1521_1523del het\n";
    let (out, _) = ask(recorded, &["--dry-run", "-"], typed.as_bytes());
    let lines = text(&out.stdout).lines().skip(1);
    let cut: Vec<_> = lines.map(|line| line.split('\t').nth(1).unwrap()).collect();
    assert_eq!(
        cut,
        [
            "CFTR c.1521_1523delCTTinsA",
            "CFTR c.1521_1523del",
            "CFTR c.1521_1523del p.Phe508del",
            "CFTR c.1521_1523del"
        ]
    );
}

#[test]
fn two_protein_changes_of_one_row_have_to_agree() {
    let typed = "Gene\tcDNA\tProtein\nKRAS\tc.34G>A (p.Gly12Ser)\tp.Gly12Asp\nKRAS\tc.34G>A (p.Gly12Ser)\tG12S\nKRAS\tc.34G>A p.(Gly12Ser)\tp.Gly12Ser\n";
    let found = answered(&[], typed);
    let status: Vec<_> = found
        .iter()
        .map(|row| row["hgvs_status"].as_str())
        .collect();
    assert_eq!(status, ["check", "ok", "ok"]);
    assert_eq!(
        found[0]["hgvs_note"].split_once(". ").unwrap().0,
        "The row has two protein changes, p.Gly12Ser and p.Gly12Asp"
    );
}

/// An unknown effect is neither an unchanged amino acid nor one that somebody names.
#[test]
fn a_question_mark_agrees_with_no_other_protein_change() {
    // The service answers the DNA change alone, whatever stands beside it.
    let service = |call: &Call| {
        let mut call = call.clone();
        call.body = call.body.replace(" p.Gly12?", "");
        let (status, reply, headers) = recorded(&call);
        let reply = reply.replace("\"KRAS c.34G>A\"", "\"KRAS c.34G>A p.Gly12?\"");
        (status, reply, headers)
    };
    for (beside, is_same) in [("p.Gly12=", false), ("G12D", false), ("G12?", true)] {
        let typed = format!("Gene\tcDNA\tProtein\nKRAS\tc.34G>A (p.Gly12?)\t{beside}\n");
        let (out, _) = ask(service, &["-"], typed.as_bytes());
        let note = &rows(&out, '\t')[0]["hgvs_note"];
        let said = note.contains("The row has two protein changes");
        assert_eq!(said, !is_same, "{beside}: {note}");
    }
}

#[test]
fn a_transcript_without_a_version_needs_the_protein_change() {
    let typed = "Gene\tTranscript\tcDNA\tProtein\nKRAS\tNM_004985\tc.34G>A\tp.Gly12Ser\nKRAS\tNM_004985\tc.34G>A\t\n";
    let found = answered(&[], typed);
    let status: Vec<_> = found
        .iter()
        .map(|row| row["hgvs_status"].as_str())
        .collect();
    assert_eq!(status, ["ok", "check"]);
}

#[test]
fn a_protein_change_alone_is_looked_up_by_its_gene() {
    let said = refused(&["-"], b"n\tProtein\n1\tp.Gly12Ser\n2\tp.Gly12Asp\n");
    assert!(said.contains("Add --on"), "{said}");
    let typed = "Gene\tTranscript\tProtein\n\tNM_004333.6\tp.Val600Glu\nBRAF\t\tp.V600E\n";
    let (out, calls) = ask(recorded, &["-"], typed.as_bytes());
    assert_eq!(sent(&calls), ["BRAF p.V600E"]);
    let found = rows(&out, '\t');
    assert_eq!(
        found[0]["hgvs_note"],
        "A protein change alone is looked up by its gene, and the row names none."
    );
}

/// Papers count these in an older way, and the names mean other variants by today's numbers.
#[test]
fn a_name_that_clinvar_lists_for_another_variant_says_so() {
    let typed =
        "Gene\tVariant\nBRCA2\tc.6174delT\nF2\tc.20210G>A\nF7\tp.R304Q\nCFTR\tc.1521_1523delCTT\n";
    let found = answered(&[], typed);
    let of = |at: usize| (&*found[at]["hgvs_status"], &*found[at]["hgvs_note"]);
    let (status, note) = of(0);
    assert_eq!(
        (status, &*found[0]["hgvs_c"]),
        ("check", "NM_000059.4:c.6174del")
    );
    assert!(note.ends_with("ClinVar also lists 6174delT as another name for NM_000059.4:c.5946del (p.Ser1982fs). Check which one the table means."), "{note}");
    assert_eq!(
        of(1),
        (
            "ok",
            "ClinVar lists 20210G-A as another name for this variant."
        )
    );
    let (status, note) = of(2);
    assert_eq!(status, "check");
    assert!(note.starts_with("ClinVar also lists ARG304GLN as another name for NM_019616.4:c.1025G>A (p.Arg342Gln). Check which one the table means."), "{note}");
    assert!(!of(3).1.contains("ClinVar"), "{}", of(3).1);
}

/// The sentences are put into recorded replies by hand, in place of the service's own.
#[test]
fn the_services_sentences_about_the_reading_stand_in_the_note_and_change_no_status() {
    let service = |call: &Call| {
        let (status, reply, heads) = recorded(call);
        let mut reply: Value = serde_json::from_str(&reply).unwrap();
        for row in reply["results"].as_array_mut().into_iter().flatten() {
            if row["read_as"].is_object() {
                row["read_as"]["said"] = json!([
                    "It is an old name.",
                    "It is an old name.",
                    // A terminal must not take it for a command.
                    "So\u{1b}it's this one."
                ]);
                row["read_as"]["new_field"] = json!({"depth": 1});
            }
        }
        (status, reply.to_string(), heads)
    };
    let typed = "Gene\tVariant\nBRCA2\tc.6174delT\nF2\tc.20210G>A\n";
    let (out, _) = ask(service, &["-"], typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let mut found = rows(&out, '\t');
    let mut before = answered(&[], typed);
    let notes = |rows: &mut [BTreeMap<String, String>]| -> Vec<String> {
        let rows = rows.iter_mut();
        rows.map(|row| row.remove("hgvs_note").unwrap()).collect()
    };
    let (notes, ours) = (notes(&mut found), notes(&mut before));
    assert_eq!(found, before);
    let said = "It is an old name. So it's this one.";
    // What the service leaves out stands behind its sentences.
    let other = "ClinVar lists 20210G-A as another name for this variant.";
    assert_eq!(notes[1], format!("{said} {other}"));
    // What makes a person look at the row stays, because it says why.
    assert!(
        notes[0].contains(said) && notes[0].ends_with(" Check which one the table means."),
        "{notes:?}"
    );
    let own = "We left out the reference bases because the position already identifies them.";
    assert_eq!(notes[0].replace(said, own), ours[0]);
}

/// Gene, DNA and protein change of rows whose transcript nobody names. PTEN's and APC's fit another
/// place too, but ClinVar doesn't list that one, so the service doesn't count it.
const NO_TRANSCRIPT: &str = "Gene\tcDNA\tProtein\nSSPN\tc.166C>G\tp.(Leu56Val)\nBRCA1\tc.1573G>A\tp.(Val525Ile)\nAPC\tc.3682C>T\t\nKRAS\tc.34G>A\tp.Gly12Ser\nPTEN\tc.560A>G\tp.(Asp187Gly)\nAPC\tc.5898T>G\tp.(Asn1966Lys)\n";

#[test]
fn a_name_that_fits_another_place_is_checked() {
    let found = answered(&[], NO_TRANSCRIPT);
    let status = found.iter().map(|row| row["hgvs_status"].as_str());
    let status: Vec<_> = status.collect();
    assert_eq!(status, ["check", "check", "check", "ok", "ok", "ok"]);
    // The service names the first of these places itself.
    let way_on = "so look up which transcript the table counts on.";
    for (row, note) in [
        (
            "NM_001135823.1:c.166C>G",
            format!("The same name fits another place too, {way_on}"),
        ),
        (
            "NM_001408508.1:c.1573G>A",
            format!("The same name fits 2 other places too, {way_on}"),
        ),
        (
            "NM_001354899.2:c.3682C>T",
            format!("The same name fits 5 other places too, {way_on}"),
        ),
    ]
    .iter()
    .enumerate()
    {
        let said = &found[row]["hgvs_note"];
        let (place, note) = note;
        assert!(said.ends_with(note), "{said}");
        assert_eq!(said.matches(place).count(), 1, "{said}");
    }
    assert_eq!(found[1]["hgvs_g"], "NC_000017.11:g.43093958C>T");
    for row in &found[3..] {
        assert!(!row["hgvs_note"].contains("another place"), "{row:?}");
    }
}

/// The service compares, so no name goes out on a transcript that the table doesn't have.
#[test]
fn no_name_is_asked_on_another_transcript() {
    let (out, calls) = ask(recorded, &["-"], NO_TRANSCRIPT.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let paths: Vec<_> = calls.iter().map(|call| call.path.as_str()).collect();
    assert_eq!(paths, ["/info", "/search", "/annotate"]);
    let names = NO_TRANSCRIPT.lines().skip(1);
    let names: Vec<_> = names.map(|row| row.trim_end().replace('\t', " ")).collect();
    assert_eq!(sent(&calls), names);
}

#[test]
fn a_service_that_did_not_compare_leaves_the_name_to_check() {
    let service = |call: &hgvs_loopback::Call| {
        let (status, body, head) = recorded(call);
        let mut body: serde_json::Value = serde_json::from_str(&body).unwrap();
        let rows = body.get_mut("results").and_then(|rows| rows.as_array_mut());
        for row in rows.into_iter().flatten() {
            if let Some(read) = row.get_mut("read_as").and_then(Value::as_object_mut) {
                read.remove("other_places");
            }
        }
        (status, body.to_string(), head)
    };
    let typed =
        "Gene\tcDNA\tProtein\nKRAS\tc.34G>A\tp.Gly12Ser\nKRAS\tNM_004985.5:c.34G>A\tp.(Gly12Ser)\n";
    let (out, _) = ask(service, &["-"], typed.as_bytes());
    let found = rows(&out, '\t');
    assert_eq!(found[0]["hgvs_status"], "check", "{}", text(&out.stderr));
    let note = "The service doesn't say whether the same name fits another place on another transcript of the gene, so look up which one the table counts on.";
    assert!(found[0]["hgvs_note"].ends_with(note), "{:?}", found[0]);
    // This one names its transcript.
    assert_eq!(
        (&*found[1]["hgvs_status"], &*found[1]["hgvs_note"]),
        ("ok", "")
    );
}

#[test]
fn a_change_without_its_letter_says_which_one_to_write() {
    let typed =
        "Gene\tcDNA\nKRAS\tc.34G>A\nBRAF\t1799T>A\nBRAF\tV600E\nBRAF\tVal600Glu\nBRAF\tIVS2+1G>A\n";
    let found = answered(&[], typed);
    assert_eq!(
        found[4]["hgvs_note"],
        "The cell holds no change such as c.76A>T."
    );
    for (row, letter) in found
        .iter()
        .skip(1)
        .zip(["c.1799T>A", "p.V600E", "p.Val600Glu"])
    {
        assert_eq!(row["hgvs_status"], "not_read");
        let note = &row["hgvs_note"];
        assert!(note.contains(&format!("Write {letter} if")), "{note}");
    }
}

/// Two invented tables that stand below each other, with their columns in another order.
/// The people are made up.
#[test]
fn tables_below_each_other_are_read_one_by_one() {
    let typed = "List of patients\t\t\t\t\nSample ID\tSex\tComment\t\t\nP1\tM\tnew\t\t\n\t\t\t\t\nPathogenic variants\t\t\t\t\nSample ID\tgene\tcoding\tprotein\tn\nP1\tCFTR\tc.1521_1523delCTT\tp.(Phe508del)\t1\nP2\tCFTR\tp.Gly542*\tc.1624G>T\t2\n\t\t\t\t\nVariants to look at\t\t\t\t\nSample ID\tprotein\tcoding\texon\tgene\nP3\tp.Gly12Asp\tc.35G>A\t2\tKRAS\nP3\t\tsee text\t2\tKRAS\nP3\tp.Gly12Ser\tc.34G>A\t2\tKRAS\n\t\t\t\t\nSample ID\tPathway\t\t\t\nP1\tSignaling\t\t\t\n";
    let (out, _) = ask(recorded, &["-"], typed.as_bytes());
    let made: Vec<Vec<_>> = text(&out.stdout)
        .lines()
        .map(|line| line.split('\t').skip(5).collect())
        .collect();
    let status: Vec<_> = made.iter().map(|row| row[0]).collect();
    assert_eq!(
        status,
        [
            "",
            "",
            "",
            "",
            "",
            "hgvs_status",
            "ok",
            "ok",
            "",
            "no_variant",
            "hgvs_status",
            "ok",
            "not_read",
            "ok",
            "",
            "no_variant",
            "no_variant"
        ],
        "{}",
        text(&out.stderr)
    );
    assert!(
        made[7][1].contains("stand in each other's column"),
        "{}",
        made[7][1]
    );
}

#[test]
fn a_title_about_a_protein_stays_a_title() {
    // So does a panel with its genes, one of which reads like a change.
    for title in [
        "KRAS G12D and G12S in 3 families\t",
        "Panel\tKRAS,BRAF,H19S,NRAS",
    ] {
        let typed = format!("{title}\nGene\tcDNA\nKRAS\tc.35G>A\n");
        let (out, _) = ask(recorded, &["-"], typed.as_bytes());
        let told = text(&out.stderr);
        assert!(told.contains("1 row in, 1 row out"), "{told}");
    }
}

/// Nothing says what the cells of a table without headings are, so none of it is looked up.
#[test]
fn a_first_table_without_headings_says_so_in_each_row() {
    let below = "Gene\tcDNA\tProtein\nKRAS\tc.35G>A\t\n";
    for (above, count) in [
        (
            "BRAF\tc.1799T>A\tp.Val600Glu\nKRAS\tc.34G>A\tp.Gly12Ser\nKRAS\t\tnone\n",
            3,
        ),
        ("BRAF\tc.1799T>A\t\n", 1),
        ("p.Val600Glu\tBRAF\tc.1799T>A\n", 1),
        ("BRAF c.1799T>A\t\t\nKRAS c.34G>A\t\t\n", 2),
        (
            "Symbol\tAlteration\tEffect\nBRAF\tc.1799T>A\tp.Val600Glu\n",
            2,
        ),
        ("KRAS\t\tnone\nBRAF\tc.1799T>A\tp.Val600Glu\n", 2),
        ("BRAF V600E c.1799T>A (3 persons)\t\t\n", 1),
        ("BRAF\tV600E\t3\nKRAS\tG12S\t1\n", 2),
        ("BRAF V600E\t\t\nKRAS G12S\t\t\n", 2),
    ] {
        let typed = format!("Table 1. Carriers of c.35G>A\t\t\n{above}\t\t\n{below}");
        let (out, calls) = ask(recorded, &["-"], typed.as_bytes());
        assert_eq!(sent(&calls), ["KRAS c.35G>A"], "{}", text(&out.stderr));
        let lines: Vec<Vec<_>> = text(&out.stdout)
            .lines()
            .map(|line| line.split('\t').collect())
            .collect();
        assert_eq!(lines[0][3], "", "a title is no variant");
        let status: Vec<_> = lines.iter().map(|cells| cells[3]).collect();
        let said = status
            .iter()
            .filter(|status| **status == "not_read" || **status == "no_variant");
        assert_eq!(said.count(), count, "{status:?}");
        let row = lines.iter().find(|cells| cells[3] == "not_read").unwrap();
        assert!(row[4].contains("above the headings"), "{}", row[4]);
        let told = text(&out.stderr);
        assert!(
            told.contains(&format!("{0} rows in, {0} rows out", count + 1)),
            "{told}"
        );
    }
}

#[test]
fn a_row_that_reads_like_headings_begins_no_table() {
    let typed = "Gene\tcDNA\tEffect\tOMIM\nKRAS\tc.34G>A\tmissense variant\tnew gene\nBRAF\t\tsplice variant\tnew gene\nKRAS\tc.35G>A\tmissense variant\tknown gene\n";
    let status: Vec<_> = answered(&[], typed)
        .iter()
        .map(|row| row["hgvs_status"].clone())
        .collect();
    assert_eq!(status, ["check", "no_variant", "check"]);
}

#[test]
fn a_row_with_a_change_in_another_column_is_never_silent() {
    let typed = "Gene\tcDNA\tRemark\nKRAS\tc.34G>A\t\nKRAS\t\tc.35G>A, see text\nKRAS\t\tnone\n";
    let found = answered(&[], typed);
    let status: Vec<_> = found
        .iter()
        .map(|row| row["hgvs_status"].as_str())
        .collect();
    assert_eq!(status, ["check", "not_read", "no_variant"]);
    assert!(
        found[1]["hgvs_note"].contains("'c.35G>A' stands in column 3"),
        "{}",
        found[1]["hgvs_note"]
    );
}

#[test]
fn a_persons_own_notes_stay_and_change_no_answer() {
    let rows = [
        ("Gene\tTranscript\tcDNA change", "hgvs_my_note"),
        (
            "KRAS\tNM_004985.5\tc.34G>A",
            "BRAF c.1799T>A is worse, see hg19",
        ),
        ("BRCA2\tNM_000059.4\tc.68-7T>A", "'=1+1"),
    ];
    let without: String = rows.iter().map(|(row, _)| format!("{row}\n")).collect();
    let with: String = rows
        .iter()
        .map(|(row, note)| format!("{row}\t{note}\n"))
        .collect();
    let plain = answered(&[], &without);
    for (row, (mut found, (_, note))) in plain
        .iter()
        .zip(answered(&[], &with).into_iter().zip(&rows[1..]))
    {
        assert_eq!(found.remove("hgvs_my_note").as_deref(), Some(*note));
        assert_eq!(found, *row);
    }
}

const TUMORS: &str = "ClinVar 12584 for tumors: somatic_clinical_impact: Tier I - Strong (for diagnosis (1); also Tier II - Potential, for diagnosis (1)), oncogenicity: Oncogenic.";

#[test]
fn header_row_transcript_and_class_column_options_and_refusals() {
    let titled = "Gene\tTranscript\tcDNA\nGene\tTranscript\tcDNA\nKRAS\tNM_004985.5\tc.34G>A\n";
    let (out, calls) = ask(recorded, &["--header-row", "2", "-"], titled.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).starts_with("Headings: row 2."),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(sent(&calls), ["NM_004985.5:c.34G>A"]);
    let stdout = text(&out.stdout);
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{stdout}");
    let title_cells: Vec<_> = lines[0].split('\t').collect();
    assert_eq!(title_cells[..3], ["Gene", "Transcript", "cDNA"]);
    assert!(
        title_cells[3..].iter().all(|c| c.is_empty()),
        "title row must leave new columns empty: {title_cells:?}"
    );
    let heads: Vec<_> = lines[1].split('\t').collect();
    let want_heads: Vec<_> = ["Gene", "Transcript", "cDNA"]
        .into_iter()
        .chain(*super::TABLE_HEADS)
        .collect();
    assert_eq!(heads, want_heads, "row 2 headings mismatch");
    let cells: Vec<_> = lines[2].split('\t').collect();
    let want_row: Vec<_> = ["KRAS", "NM_004985.5", "c.34G>A", "ok", TUMORS]
        .into_iter()
        .chain(super::KRAS_G12S[2..].iter().copied())
        .collect();
    assert_eq!(cells.len(), 16, "{cells:?}");
    assert_eq!(cells[..15], want_row[..], "row 3 cells mismatch");
    assert!(
        cells[15].starts_with(super::data_prefix()),
        "hgvs_data mismatch: {:?}",
        cells[15]
    );
    for bad in ["0", "99"] {
        let said = refused(&["--header-row", bad, "-"], titled.as_bytes());
        assert!(
            said.to_ascii_lowercase().contains("row"),
            "--header-row {bad}: {said}"
        );
    }

    // Two transcript columns: overruling must send the chosen one (NM_004985.5), not the other.
    let two_tx = "a\tb\tc\td\nKRAS\tNM_033360.4\tNM_004985.5\tc.34G>A\n";
    for col in ["c", "3", "C"] {
        let args = [
            "--gene-column",
            "a",
            "--transcript-column",
            col,
            "--dna-column",
            "d",
        ];
        let found = answered(&args, two_tx);
        assert_eq!(
            (&*found[0]["hgvs_status"], &*found[0]["hgvs_c"]),
            ("ok", "NM_004985.5:c.34G>A"),
            "--transcript-column {col}"
        );
        assert_eq!(names(&args, two_tx), ["NM_004985.5:c.34G>A"]);
    }
    for (args, input, want) in [
        (
            &["--transcript-column", "Nope", "-"][..],
            two_tx.as_bytes(),
            "no column 'Nope'",
        ),
        (
            &["--transcript-column", "99", "-"],
            two_tx.as_bytes(),
            "no column '99'",
        ),
        (
            &["--transcript-column", "x", "-"],
            &b"x\tx\tcDNA\nKRAS\tNM_004985.5\tc.34G>A\n"[..],
            "2 columns",
        ),
    ] {
        let said = refused(args, input);
        assert!(said.contains(want), "{args:?}: {said}");
    }

    check_class_column_option();
}

fn check_class_column_option() {
    // Two classification columns with opposite calls: --class-column must overrule auto-detection.
    let classed = "Gene\tcDNA\tClassification\tMyCall\n\
                   KRAS\tc.34G>A\tPathogenic\tVUS\n\
                   KRAS\tc.34G>A\tVUS\tPathogenic\n";
    for col in ["MyCall", "4", "D"] {
        let found = answered(&["--class-column", col], classed);
        let differs: Vec<_> = found
            .iter()
            .map(|r| r["clinvar_differs"].as_str())
            .collect();
        assert_eq!(differs, ["yes", "no"], "--class-column {col}");
    }
    assert!(refused(&["--class-column", "Nope", "-"], classed.as_bytes()).contains("no column"));
    assert!(
        refused(
            &["--class-column", "x", "-"],
            b"Gene\tcDNA\tx\tx\nKRAS\tc.34G>A\tVUS\tP\n"
        )
        .contains("2 columns")
    );
}

#[test]
fn protein_alternatives_stay_together_only_at_one_site() {
    let typed = b"Gene\tProtein\nBRAF\tV600E/K\nKRAS\tG12C, G12D\nKRAS\tG12C, G13D\nNOTCH1\tp.1472C/W\nNOTCH1\tp.1107R/X\n";
    let (out, _) = ask(recorded, &["--dry-run", "-"], typed);
    let names: Vec<_> = text(&out.stdout)
        .lines()
        .skip(1)
        .map(|line| line.split('\t').nth(1).unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "BRAF p.V600E/K",
            "KRAS p.G12C/D",
            "KRAS p.G12C",
            "KRAS p.G13D",
            "NOTCH1 p.1472C/W",
            "NOTCH1 p.1107R/X"
        ]
    );
}

#[test]
fn a_chosen_protein_column_counts_bare_changes_under_an_unfamiliar_heading() {
    use super::book;
    let excel = book::simple(&book::rows(&[
        &["Title"],
        &["Gene", "Change"],
        &["EGFR", "T790M"],
    ]));
    for (extension, table, row) in [
        ("csv", b"Title,\nGene,Change\nEGFR,T790M\n".as_slice(), 3),
        (
            "csv",
            b"Change,,\nGene,Change,ID\nEGFR,T790M,17-1234-A-T\n".as_slice(),
            3,
        ),
        ("xlsx", excel.as_slice(), 3),
        (
            "jsonl",
            br#"{"Gene":"EGFR","Change":"T790M"}"#.as_slice(),
            2,
        ),
    ] {
        let path = std::env::temp_dir().join(format!("chosen-{}.{extension}", std::process::id()));
        std::fs::write(&path, table).unwrap();
        for given in ["Change", "2", "B"] {
            let (out, calls) = ask(
                recorded,
                &[
                    path.to_str().unwrap(),
                    "--dry-run",
                    "--protein-column",
                    given,
                ],
                b"",
            );
            assert_eq!(
                text(&out.stdout),
                format!("row\tname\tnote\n{row}\tEGFR p.T790M\t\n"),
                "{extension} {given}: {}",
                text(&out.stderr)
            );
            assert!(calls.is_empty());
        }
        std::fs::remove_file(path).unwrap();
    }
    let said = refused(&["-"], b"Gene,Change\nMTHFR,C677T\n");
    assert!(
        said.contains("no column with DNA or protein changes"),
        "{said}"
    );
}

#[test]
fn a_chosen_dna_column_finds_the_headings_below_a_change_in_the_title() {
    let csv = b"c.34G>A,,Title\nOther,Change,Gene\n,c.35G>A,KRAS\n";
    for given in ["Change", "2", "B"] {
        let (out, _) = ask(recorded, &["--dry-run", "--dna-column", given, "-"], csv);
        assert_eq!(
            text(&out.stdout),
            "row\tname\tnote\n1\t\t'c.34G>A' stands above the headings, so nothing says what the cells of this row are. Put a row of headings above it.\n3\tKRAS c.35G>A\t\n",
            "{}",
            text(&out.stderr)
        );
    }
}

#[test]
fn a_chosen_protein_column_can_start_after_the_first_dna_change() {
    let csv = b"Name,cDNA,Change\nKRAS,c.34G>A,-\nEGFR,c.2369C>T,T790M\n";
    for given in ["Change", "3", "C"] {
        let (out, _) = ask(
            recorded,
            &[
                "--dry-run",
                "--gene-column",
                "Name",
                "--protein-column",
                given,
                "-",
            ],
            csv,
        );
        assert_eq!(
            text(&out.stdout),
            "row\tname\tnote\n2\tKRAS c.34G>A\t\n3\tEGFR c.2369C>T p.T790M\t\n",
            "{}",
            text(&out.stderr)
        );
    }
}
