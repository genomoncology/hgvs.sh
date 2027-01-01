//! An rs number in the cell of a change is compared with it. It goes to the service only where one change
//! and one number stand together or the number stands alone.

use super::super::elsewhere::ask;
use super::files::{by_name, checked, serve_rows};
use serde_json::Value;

#[test]
fn a_number_of_another_change_needs_a_check_and_comes_first() {
    let sentence =
        "ClinVar lists rs334 for NM_000518.5:c.20A>C and NM_000518.5:c.20A>T, not for this change.";
    let typed = "DNA\nNM_004333.6:c.1799T>A rs334\nNM_004333.6:c.1799T>A\nrs334\n";
    let rows = checked("GRCh38", typed, true, by_name);
    assert_eq!(rows[0]["hgvs_status"], "check");
    assert!(rows[0]["hgvs_note"].starts_with(sentence), "{rows:?}");
    assert_eq!(rows[0]["hgvs_c"], "NM_004333.6:c.1799T>A");
    assert_eq!(rows[1]["hgvs_status"], "ok", "{rows:?}");
    assert_eq!(rows[2]["hgvs_status"], "not_read");
    assert!(
        rows[2]["hgvs_note"].contains("NM_000518.5:c.20A>T"),
        "{rows:?}"
    );
}

/// Beside a protein change the number says which DNA change is meant, and one of another gene doesn't.
#[test]
fn a_number_beside_a_protein_change_is_sent_with_it() {
    let typed = "Gene\tProtein\nBRAF\tV600E rs113488022\nBRAF\tV600E rs121913529\n";
    let rows = checked("GRCh38", typed, true, |name| {
        by_name(&name.replace("p.", ""))
    });
    assert_eq!(rows[0]["hgvs_c"], "NM_004333.6:c.1799T>A", "{rows:?}");
    assert_eq!(rows[1]["hgvs_c"], "");
    assert_eq!(rows[1]["hgvs_status"], "check");
    assert!(rows[1]["hgvs_note"].starts_with("ClinVar lists rs121913529 for NM_004985.5"));
}

/// What stands in the request for one cell.
fn sent(typed: &str) -> Vec<String> {
    let service = serve_rows(true, |_, _| by_name("nothing"));
    let args = ["table", "-", "--assembly", "GRCh38"];
    let (_, calls) = ask(service, &args, typed);
    let mut calls = calls.iter().filter(|call| call.path == "/search");
    let asked: Value = serde_json::from_str(&calls.next().unwrap().body).unwrap();
    serde_json::from_value(asked["variants"].clone()).unwrap()
}

const BRAF: &str = "NM_004333.6:c.1799T>A";
const HBB: &str = "NM_000518.5:c.20A>T";

/// The recording has the change of HBB under another name.
fn of_both(name: &str) -> Value {
    by_name(&name.replace(HBB, "HBB c.20A>T p.E6V"))
}

#[test]
fn a_number_is_a_whole_word_and_goes_with_its_change() {
    for (cell, name) in [
        ("BRAF, rs334", "BRAF rs334"),
        ("BRAF (rs334)", "BRAF rs334"),
        ("BRAF [rs334/RS334]; rs334", "BRAF rs334"),
        ("rs334;BRAF", "BRAF rs334"),
        ("BRAF ref_rs987654_x", "BRAF"),
        ("BRAF rs33.4", "BRAF"),
        ("BRAF testRS123", "BRAF"),
        ("BRAF rs334-A", "BRAF"),
    ] {
        let [cell, name] = [cell, name].map(|text| text.replace("BRAF", BRAF));
        assert_eq!(sent(&format!("DNA\tSeen\n{cell}\tyes\n")), [name], "{cell}");
    }
    let gene = "DNA\tSeen\nRS1 c.208G>A\tyes\n";
    assert_eq!(sent(gene), ["RS1 c.208G>A"]);
    // Either cell of the change can hold it.
    for typed in [
        format!("DNA\tProtein\n{BRAF}\tp.V600E rs334\n"),
        format!("DNA\tProtein\n{BRAF} rs334\tp.V600E (RS334)\n"),
    ] {
        assert_eq!(sent(&typed), [format!("{BRAF} p.V600E rs334")], "{typed}");
    }
    let typed = "Gene\tDNA\tProtein\nBRAF\trs113488022\tV600E\nBRAF\tc.1799T>A\t-\n";
    assert_eq!(sent(typed)[0], "BRAF p.V600E rs113488022");
}

/// What reads like a number and is none was still in the cell, and nobody compared it.
#[test]
fn a_part_of_another_word_is_no_number_and_the_row_is_to_check() {
    for word in [
        "ref_rs987654_x",
        "rs33.4",
        "testRS123",
        "rs334-A",
        "dbSNP=rs334",
    ] {
        let typed = format!("DNA\tSeen\n{BRAF} {word}\tyes\n");
        let rows = checked("GRCh38", &typed, true, by_name);
        assert_eq!(rows[0]["hgvs_status"], "check", "{word}: {rows:?}");
        assert!(rows[0]["hgvs_note"].contains("wasn't read"), "{rows:?}");
    }
}

/// None of these numbers can be given to one change, so none is sent, and the row says so.
#[test]
fn a_number_beside_several_changes_or_numbers_is_not_sent() {
    let changes = "wasn't compared, because the row has more than one change.";
    let numbers = "weren't compared, because the row has more than one number.";
    let cells = |dna: &str| dna.replace("BRAF", BRAF).replace("HBB", HBB);
    for (cell, names, text) in [
        (
            "BRAF rs334; HBB rs334",
            &["BRAF", "HBB"][..],
            format!("rs334 {changes}"),
        ),
        (
            "BRAF rs113488022/rs334; HBB",
            &["BRAF", "HBB"],
            format!(
                "rs113488022 and rs334 {}",
                changes.replace("wasn't", "weren't")
            ),
        ),
        ("BRAF; HBB rs2", &["BRAF", "HBB"], format!("rs2 {changes}")),
        (
            "BRAF (rs334/rs12)",
            &["BRAF"],
            format!("rs334 and rs12 {numbers}"),
        ),
    ] {
        let typed = format!("DNA\tSeen\n{}\tyes\n", cells(cell));
        let names: Vec<_> = names.iter().map(|name| cells(name)).collect();
        assert_eq!(sent(&typed), names, "{cell}");
        let rows = checked("GRCh38", &typed, true, of_both);
        let status = vec!["check"; names.len()].join("; ");
        assert_eq!(rows[0]["hgvs_status"], status, "{rows:?}");
        // The cell has the notes on each change.
        let said = rows[0]["hgvs_note"].matches(&text).count();
        assert_eq!(said, names.len(), "{rows:?}");
    }
    // One number is part of the other as a text, and they are two all the same.
    let typed = format!("DNA\tProtein\n{BRAF} rs3340\tp.V600E rs334\n");
    assert_eq!(sent(&typed), [format!("{BRAF} p.V600E")]);
}

/// A number confirms one change at the most, so it must not hide that the cell has several.
#[test]
fn alternatives_stay_whole_beside_a_number() {
    for (gene, cell, name) in [
        ("BRAF", "V600E/K/R rs113488022", "BRAF p.V600E/K/R"),
        ("BRAF", "rs113488022 V600E/K/R", "BRAF p.V600E/K/R"),
        ("BRAF", "V600E/K/R (rs113488022)", "BRAF p.V600E/K/R"),
        ("BRAF", "V600E/K/R/rs113488022", "BRAF p.V600E/K/R"),
        ("BRAF", "V600E, rs113488022, V600K", "BRAF p.V600E/K"),
        ("BRAF", "p.V600E/K rs113488022", "BRAF p.V600E/K"),
        ("KRAS", "G12D/V/S rs121913529", "KRAS p.G12D/V/S"),
        ("HBB", "E6V/K rs334", "HBB p.E6V/K"),
    ] {
        let typed = format!("Gene\tProtein\n{gene}\t{cell}\n");
        assert_eq!(sent(&typed), [name], "{cell}");
        let rows = checked("GRCh38", &typed, true, |_| {
            by_name("BRAF V600E rs113488022")
        });
        assert_eq!(rows[0]["hgvs_status"], "check", "{rows:?}");
        let text = "wasn't compared, because the row has more than one change.";
        assert!(rows[0]["hgvs_note"].contains(text), "{rows:?}");
    }
    // Nobody read `K` and `R` here, and the number must not make the first one sure.
    let typed = "Gene\tProtein\nBRAF\tV600E/K/R in dbSNP: rs113488022\n";
    assert_eq!(sent(typed), ["BRAF p.V600E"]);
    let rows = checked("GRCh38", typed, true, |_| by_name("BRAF V600E rs113488022"));
    assert_eq!(rows[0]["hgvs_status"], "check", "{rows:?}");
    // Two bases for one place are two changes as well.
    let typed = format!("DNA\tSeen\n{BRAF}/G rs334\tyes\n");
    assert_eq!(sent(&typed), [format!("{BRAF}/G")]);
}

/// The service takes a printed address only as it stands.
#[test]
fn a_number_beside_an_address_is_not_lost() {
    let address = "GRCh38-7-140753336-A-T";
    let typed = format!("DNA\tSeen\n{address} rs334\tyes\n{address}\tyes\n");
    assert_eq!(sent(&typed), [address]);
    let rows = checked("GRCh38", &typed, true, |_| by_name(BRAF));
    assert_eq!(rows[0]["hgvs_status"], "check", "{rows:?}");
    assert!(
        rows[0]["hgvs_note"]
            .contains("rs334 wasn't compared, because it can't go with an address.")
    );
}

#[test]
fn lone_numbers_go_in_one_batch_and_keep_the_service_answers() {
    let typed = "rsID\tSeen\nrs113488022\tyes\nRS334\tyes\nrs999\tno\n";
    assert_eq!(sent(typed), ["rs113488022", "rs334", "rs999"]);
    let rows = checked("GRCh38", typed, true, |name| match name {
        "rs113488022" => by_name(BRAF),
        _ => by_name(name),
    });
    assert_eq!(rows[0]["hgvs_c"], BRAF, "{rows:?}");
    assert_eq!(rows[1]["hgvs_c"], "");
    for change in ["NM_000518.5:c.20A>C", "NM_000518.5:c.20A>T"] {
        assert!(rows[1]["hgvs_note"].contains(change), "{rows:?}");
    }
    assert_ne!(rows[1]["hgvs_status"], "ok");
    assert!(rows[2]["hgvs_note"].contains("No."), "{rows:?}");
    assert_ne!(rows[2]["hgvs_status"], "ok");
}

#[test]
fn lone_numbers_in_protein_cells_still_check_the_gene() {
    let typed = "Gene\tProtein\nBRAF\tV600E rs113488022\nHBB\trs113488022\n";
    let rows = checked("GRCh38", typed, true, |_| by_name(BRAF));
    assert_eq!(rows[1]["hgvs_status"], "check", "{rows:?}");
    assert!(rows[1]["hgvs_note"].contains("HBB"), "{rows:?}");
}

/// Before anything is sent, a person sees how many numbers go along.
#[test]
fn the_command_says_how_many_numbers_go_out() {
    for (typed, said) in [
        (
            "rsID\tSeen\nrs334\tyes\n".to_owned(),
            Some("1 rs number goes to the service."),
        ),
        (
            format!("DNA\tSeen\n{BRAF} rs334\tyes\n"),
            Some("1 rs number goes to the service with its change."),
        ),
        (
            format!("DNA\tSeen\n{BRAF} rs334\tyes\n{HBB} rs334\tyes\n{HBB} rs12\tyes\n"),
            Some("2 rs numbers go to the service with their changes."),
        ),
        (format!("DNA\tSeen\n{BRAF}; {HBB} rs334\tyes\n"), None),
    ] {
        for more in [&["--dry-run"][..], &[]] {
            let args = [&["table", "-", "--assembly", "GRCh38"], more].concat();
            let (out, calls) = ask(serve_rows(true, |_, _| by_name("nothing")), &args, &typed);
            let told = String::from_utf8(out.stderr).unwrap();
            assert_eq!(told.contains("rs number"), said.is_some(), "{told}");
            assert!(told.contains(said.unwrap_or_default()), "{told}");
            assert_eq!(calls.is_empty(), !more.is_empty());
        }
    }
}

#[test]
fn a_lone_number_has_to_be_visible_and_in_a_variant_column() {
    let typed = "Sample\trsID\nrs112\trs334\nrs223\trs3\u{200b}35\nrs445\t\n";
    assert_eq!(sent(typed), ["rs334"]);
}

#[test]
fn a_separate_number_checks_a_change_or_stands_alone() {
    let typed = format!("DNA\trsID\tSample\n{BRAF}\tRS334\trs223\n\trs334\trs445\n");
    assert_eq!(sent(&typed), [format!("{BRAF} rs334"), "rs334".into()]);
    let rows = checked("GRCh38", &typed, true, by_name);
    assert_eq!(rows[0]["hgvs_c"], BRAF);
    assert_eq!(rows[0]["hgvs_status"], "check");
    assert!(rows[0]["hgvs_note"].starts_with("ClinVar lists rs334 for NM_000518.5"));
    assert_eq!(rows[1]["rsID"], "rs334");
    assert!(
        rows[1]["hgvs_note"].contains("NM_000518.5:c.20A>T"),
        "{rows:?}"
    );
}

fn leiden(_: &str) -> Value {
    let mut answer = by_name("F5 R506Q (p.Arg534Gln) rs6025");
    answer["read_as"] = serde_json::json!({"name":"NC_000001.11:g.169549811C>T","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false,"number":"rs6025","variant_id":642});
    answer
}

#[test]
fn a_number_cannot_confirm_its_own_answer() {
    let rows = checked("GRCh38", "rsID\nrs1003887\n", true, |_| {
        let mut row = leiden("");
        row["hgvs_g"] = "NC_000019.10:g.17816591C>T".into();
        row["read_as"]["name"] = row["hgvs_g"].clone();
        row["read_as"]["number"] = "rs1003887".into();
        row
    });
    assert_eq!(rows[0]["hgvs_g"], "NC_000019.10:g.17816591C>T");
    assert_eq!(rows[0]["hgvs_status"], "check");
    assert!(
        rows[0]["hgvs_note"]
            .contains("Read from the rs number alone. It can stand for other changes too."),
        "{rows:?}"
    );
}

#[test]
fn a_full_position_asks_about_the_written_bases() {
    for prefix in ["", "DNA\t"] {
        let blank = if prefix.is_empty() { "" } else { "\t" };
        let typed = format!(
            "{prefix}Chr\tPos\tRef\tAlt\trsID\n{blank}1\t169549811\tC\tG\trs6025\n{blank}14\t22836440\tT\tA\trs1004030\n"
        );
        assert_eq!(
            sent(&typed),
            ["1-169549811-C-G rs6025", "14-22836440-T-A rs1004030"]
        );
        let rows = checked("GRCh38", &typed, true, leiden);
        for row in rows {
            assert_ne!(row["hgvs_status"], "ok");
            assert!(!row["hgvs_note"].is_empty());
        }
    }
}

#[test]
fn a_number_must_fit_both_bases_on_the_same_strand() {
    for (columns, bases, agrees) in [
        ("Ref\tAlt", "C\tG", false),
        ("Ref\tAlt", "T\tC", false),
        ("Ref\tAlt", "C\tT", true),
        ("Effect allele\tOther allele", "C\tG", false),
        ("Effect allele\tOther allele", "T\tC", true),
        ("Effect allele\tOther allele", "G\tA", false),
    ] {
        let typed = format!("SNP\t{columns}\nrs6025\t{bases}\n");
        let rows = checked("GRCh38", &typed, true, leiden);
        assert_eq!(rows[0]["hgvs_g"], "NC_000001.11:g.169549811C>T");
        assert_eq!(
            rows[0]["hgvs_status"],
            if agrees { "ok" } else { "check" },
            "{typed}: {rows:?}"
        );
        if !agrees {
            assert!(
                rows[0]["hgvs_note"].contains("allele") || rows[0]["hgvs_note"].contains("Alt"),
                "{rows:?}"
            );
        }
    }
}

#[test]
fn a_number_under_its_usual_headings_is_asked_and_named() {
    for heading in [
        "rs_id",
        "SNP ID",
        "snp_id",
        "dbSNP RS ID",
        "refSNP",
        "rs#",
        "rs-id",
    ] {
        assert_eq!(sent(&format!("{heading}\nrs6025\n")), ["rs6025"]);
        let typed = format!("DNA\t{heading}\tdbSNP\n{BRAF}\t\t\n\trs6025\trs334\n");
        assert_eq!(sent(&typed), [BRAF, "rs6025"]);
        let (out, _) = ask(
            serve_rows(true, |_, _| leiden("")),
            &["table", "-", "--assembly", "GRCh38", "--dry-run"],
            &typed,
        );
        let told = String::from_utf8_lossy(&out.stderr);
        assert!(told.contains(&format!("'{heading}' (2)")), "{told}");
    }
    assert_eq!(
        sent(&format!("DNA\trsID\tdbSNP\n{BRAF}\t\t\n\t\trs6025\n")),
        [BRAF, "rs6025"]
    );
}

#[test]
fn a_sample_heading_excludes_even_an_apparent_variant() {
    for column in [
        "Protein sample",
        "Sample Variant ID",
        "Patient rsID",
        "Protein subject",
        "Person DNA",
        "People protein",
        "Specimen ID",
    ] {
        for name in ["rs112", "p.Val600Glu", "NM_004333.6:c.1799T>A"] {
            let typed = format!("{column}\n{name}\n");
            let (_, calls) = ask(
                serve_rows(true, |_, _| leiden("")),
                &["table", "-", "--assembly", "GRCh38"],
                &typed,
            );
            assert!(calls.iter().all(|c| c.path == "/info"), "{typed}");
        }
    }
}

#[test]
fn a_place_sent_with_a_number_is_named_once_and_must_agree() {
    let typed = "Chr\tPos\tRef\tAlt\trsID\n1\t169549811\tC\tT\trs6025\n";
    for agreement in [Some(true), Some(false), None] {
        let (out, _) = ask(
            serve_rows(true, |part, name| {
                if part == "annotate" {
                    return serde_json::json!({"assembly":"GRCh38","status":"ok","hgvs_g":name,"gnomad":{"status":"not_seen"}});
                }
                let mut row = leiden("");
                if let Some(agrees) = agreement {
                    row["read_as"]["rsid_agrees"] = agrees.into();
                }
                row
            }),
            &["table", "-", "--assembly", "GRCh38"],
            typed,
        );
        let text = String::from_utf8(out.stdout).unwrap();
        let notice = String::from_utf8(out.stderr).unwrap();
        for heading in ["Chr", "Pos", "Ref", "Alt", "rsID"] {
            assert!(notice.contains(&format!("'{heading}'")), "{notice}");
        }
        assert!(!notice.contains("weren't looked up"), "{notice}");
        let status = if agreement == Some(true) {
            "ok"
        } else {
            "check"
        };
        assert_eq!(
            text.lines().nth(1).unwrap().split('\t').nth(5),
            Some(status),
            "{text}"
        );
    }
}

#[test]
fn a_matching_pair_cannot_override_a_wrong_gene_or_place() {
    for (heading, value) in [
        ("Gene", "BRAF"),
        ("Chr", "2"),
        ("Pos", "169549810"),
        ("Alt", "G"),
    ] {
        let typed = format!("SNP\tEffect allele\tOther allele\t{heading}\nrs6025\tT\tC\t{value}\n");
        let rows = checked("GRCh38", &typed, true, leiden);
        assert_eq!(rows[0]["hgvs_status"], "check", "{typed} {rows:?}");
    }
}

#[test]
fn a_separate_number_needs_evidence_of_agreement_or_an_explicit_empty_list() {
    let typed = format!(
        "DNA\trs_id\n{BRAF}\trs113488022\n{BRAF}\trs9999999999\n{BRAF}\t\n{BRAF}\trs112\n{BRAF}\trs113\n"
    );
    let rows = checked("GRCh38", &typed, true, |name| {
        let mut row = by_name(BRAF);
        let read = &mut row["read_as"];
        if name.ends_with(" rs113488022") {
            read["rsid_agrees"] = true.into();
        } else if name.ends_with(" rs9999999999") {
            read["rsid_agrees"] = false.into();
            read["numbers_beside"] = serde_json::json!([{"number":"rs9999999999","listed_for":[]}]);
        } else if name.ends_with(" rs113") {
            read["rsid_agrees"] = false.into();
            read["numbers_beside"] = serde_json::json!([{"number":"rs113"}]);
        }
        row
    });
    for row in &rows[..3] {
        assert_eq!(row["hgvs_status"], "ok");
        assert_eq!(row["hgvs_note"], rows[2]["hgvs_note"]);
        assert_eq!(row["hgvs_c"], BRAF);
    }
    for row in &rows[3..] {
        assert_eq!(row["hgvs_status"], "check");
        assert!(row["hgvs_note"].contains("didn't say whether"), "{row:?}");
    }
}

#[test]
fn joined_names_reach_search_whole_only_under_change_headings() {
    let names = [
        "KRASG12D",
        "BRAF-V600E",
        "TP53R175H",
        "HFE gene region rs1800562",
        "CYP2C9*2",
        "COVID19A",
        "Plate7B",
    ];
    for heading in ["Variant", "Protein", "DNA", "Change"] {
        let mut typed = format!("{heading}\tSample\n");
        for name in names {
            typed.push_str(&format!("{name}\tSample9A\n"));
        }
        let expected: Vec<_> = names
            .into_iter()
            .filter(|name| *name != "CYP2C9*2")
            .collect();
        assert_eq!(sent(&typed), expected, "{heading}");
        let rows = checked("GRCh38", &typed, true, by_name);
        for (row, name) in rows.iter().zip(names) {
            let why = if name == "CYP2C9*2" {
                "The star name stayed on your computer"
            } else {
                "No."
            };
            assert!(row["hgvs_note"].contains(why), "{row:?}");
        }
    }
    for heading in ["Sample", "Protein sample", "ID", "Notes"] {
        let typed = format!("DNA\t{heading}\n{BRAF}\tKRASG12D\n\tPlate7B\n");
        assert_eq!(sent(&typed), [BRAF]);
    }
}

#[test]
fn a_number_can_select_a_protein_change_only_with_its_own_record() {
    let typed =
        "Gene\tProtein\tSNP ID\nBRAF\tV600E\trs113488022\nBRAF\tV600E\trs112\nBRAF\tV600E\trs113\n";
    let rows = checked("GRCh38", typed, true, |name| {
        let mut reply = by_name("BRAF V600E rs113488022");
        if name.ends_with(" rs112") {
            reply["read_as"]["number"] = "rs112".into();
            reply["read_as"]["variant_id"] = 642.into();
        }
        reply
    });
    assert_eq!(rows[0]["hgvs_c"], BRAF);
    assert_eq!(rows[0]["hgvs_status"], "ok", "{rows:?}");
    for row in &rows[1..] {
        assert_eq!(row["hgvs_status"], "check");
        assert!(row["hgvs_note"].contains("didn't say whether"));
    }
}

#[test]
fn an_unlisted_number_leaves_the_protein_alternatives_alone() {
    let typed = "Gene\tProtein\tSNP ID\nBRAF\tV600E\trs9999999999\nBRAF\tV600E\t\n";
    let rows = checked("GRCh38", typed, true, |name| {
        let mut reply = by_name("BRAF V600E rs999999999999");
        if name.ends_with(" rs9999999999") {
            reply["numbers_beside"][0]["number"] = "rs9999999999".into();
        } else {
            reply.as_object_mut().unwrap().remove("numbers_beside");
        }
        reply
    });
    assert_eq!(rows[0]["hgvs_status"], "check");
    assert!(rows[0]["hgvs_note"].contains(BRAF));
    assert_eq!(rows[0]["hgvs_note"], rows[1]["hgvs_note"]);
}

#[test]
fn joined_names_do_not_carry_a_change_heading_into_the_next_table() {
    let typed = format!("Gene\tVariant\nKRAS\tKRASG12D\nDNA\tGene\n{BRAF}\tPlate7B\n");
    assert_eq!(sent(&typed), ["KRASG12D", BRAF]);
}

#[test]
fn a_region_name_does_not_acquire_a_second_number() {
    let typed =
        "Variant\trs_id\nHFE gene region rs1800562\trs1800562\nHFE gene region rs1800562\trs6025\n";
    assert_eq!(sent(typed), ["HFE gene region rs1800562"]);
    let rows = checked("GRCh38", typed, true, by_name);
    assert!(
        rows[1]["hgvs_note"].contains("more than one number"),
        "{rows:?}"
    );
}

#[test]
fn an_explicitly_unlisted_number_leaves_other_doubts_in_place() {
    let typed = format!("DNA\trs_id\n{BRAF}\trs9999999999\n{BRAF}\trs9999999998\n{BRAF}\t\n");
    let rows = checked("GRCh38", &typed, true, |name| {
        let mut row = by_name(BRAF);
        if let Some((_, number)) = name.split_once(' ') {
            let read = &mut row["read_as"];
            read["numbers_beside"] = serde_json::json!([{"number":number,"listed_for":[]}]);
            read["not_compared"] = if number == "rs9999999999" {
                serde_json::json!([number])
            } else {
                serde_json::json!([number, "p.V600E"])
            };
        }
        row
    });
    assert_eq!(rows[0]["hgvs_status"], "ok", "{rows:?}");
    assert_eq!(rows[0]["hgvs_note"], rows[2]["hgvs_note"]);
    assert_eq!(rows[1]["hgvs_status"], "check");
    assert!(rows[1]["hgvs_note"].contains("p.V600E"));
}

/// Answer single-variant rs113488022, multi-variant rs334, and missing rs999 as the service does.
fn rs_answer(name: &str) -> Value {
    match name {
        "rs113488022" => by_name(BRAF),
        _ => by_name(name),
    }
}

/// Run `hgvs table` with extra flags and assert a refusal with zero variant requests.
fn refused_table(args: &[&str], typed: &str) -> String {
    let args = [&["table", "-", "--assembly", "GRCh38"], args].concat();
    let (out, calls) = ask(serve_rows(true, |_, _| by_name("nothing")), &args, typed);
    assert_eq!(
        out.status.code(),
        Some(2),
        "expected refusal for {typed:?}, got stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(calls.is_empty(), "refused table sent requests: {calls:?}");
    String::from_utf8(out.stderr).unwrap()
}

/// What `hgvs table` sends when given custom arguments.
fn sent_with(args: &[&str], typed: &str) -> (Vec<String>, String) {
    let service = serve_rows(true, |_, _| by_name("nothing"));
    let args = [&["table", "-", "--assembly", "GRCh38"], args].concat();
    let (out, calls) = ask(service, &args, typed);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stderr}");
    let names = calls
        .iter()
        .filter(|call| call.path == "/search")
        .flat_map(|call| {
            let asked: Value = serde_json::from_str(&call.body).unwrap();
            serde_json::from_value::<Vec<String>>(asked["variants"].clone()).unwrap()
        })
        .collect();
    (names, stderr)
}

#[test]
fn an_rs_only_table_is_read_under_any_heading_or_dna_column() {
    for heading in [
        "rsID", "SNP", "dbSNP", "Variant", "Marker", "Col1", "Locus", "ID",
    ] {
        // Single-row table, also with surrounding spaces.
        assert_eq!(sent(&format!("{heading}\nrs334\n")), ["rs334"], "{heading}");
        assert_eq!(
            sent(&format!("{heading}\tNote\n rs334 \thit\n")),
            ["rs334"],
            "{heading}"
        );
    }

    // Empty cells, `.`, `NA` and `-` before and after the rs numbers must stay data rows.
    let sparse =
        "Marker\tNote\nNA\tone\n-\ttwo\n.\tthree\n\tfour\n rs334 \tfive\nrs113488022\tsix\n";
    let (names, stderr) = sent_with(&[], sparse);
    assert_eq!(names, ["rs334", "rs113488022"]);
    assert!(
        stderr.contains("Headings: row 1. rs number: 'Marker' (1)."),
        "{stderr}"
    );
    assert!(!stderr.contains("DNA change:"), "{stderr}");
    let rows = checked("GRCh38", sparse, true, rs_answer);
    assert_eq!(rows.len(), 6, "{rows:?}");
    for row in &rows[..4] {
        assert_eq!(row["hgvs_status"], "no_variant", "{row:?}");
    }
    assert_eq!(rows[4]["Marker"], " rs334 ");
    assert_eq!(rows[4]["hgvs_status"], "not_read");
    assert_eq!(rows[5]["hgvs_c"], BRAF);
    assert_eq!(rows[5]["hgvs_status"], "check");

    // A title mentioning "Variants" above `rsID` must not displace the actual header row.
    let titled = "Table 1. Variants in our study\t\nrsID\tP\nrs113488022\t0.01\n";
    let (names, stderr) = sent_with(&[], titled);
    assert_eq!(names, ["rs113488022"]);
    assert!(stderr.contains("Headings: row 2."), "{stderr}");

    // `--dna-column` works by heading, number and letter, and its label follows what it holds.
    let mixed_notes = "Col1\tNote\nrs113488022\ta\nsee text\tb\nother\tc\n";
    for col in ["Col1", "1", "A"] {
        let (names, stderr) = sent_with(&["--dna-column", col], mixed_notes);
        assert_eq!(names, ["rs113488022"], "--dna-column {col}");
        assert!(
            stderr.contains("rs number: 'Col1' (1).") && !stderr.contains("DNA change:"),
            "--dna-column {col}: {stderr}"
        );
    }
    let mixed_col = format!("Gene\tCol1\nBRAF\t{BRAF}\nBRAF\trs334\n");
    let (_, stderr) = sent_with(&["--dna-column", "Col1"], &mixed_col);
    assert!(
        stderr.contains("DNA change: 'Col1' (2).") && !stderr.contains("rs number:"),
        "{stderr}"
    );

    // Two columns of rs numbers: take one, never mix both, prefer a headed one, allow `--dna-column`.
    let (names, stderr) = sent_with(&[], "rsID\tdbSNP\nrs334\trs6025\n\trs6025\n");
    assert_eq!(names, ["rs334"]);
    assert!(
        stderr.contains("rs number: 'rsID' (1).") && !stderr.contains("'dbSNP'"),
        "{stderr}"
    );

    let (names, stderr) = sent_with(&[], "Variant\tdbSNP\nrs334\trs6025\n\trs6025\n");
    assert_eq!(names, ["rs334"]);
    assert!(
        stderr.contains("rs number: 'Variant' (1).") && !stderr.contains("'dbSNP'"),
        "{stderr}"
    );

    let (names, stderr) = sent_with(&[], "Marker\trsID\nrs334\trs6025\n");
    assert_eq!(names, ["rs6025"]);
    assert!(
        stderr.contains("rs number: 'rsID' (2).") && !stderr.contains("DNA change:"),
        "{stderr}"
    );

    let (names, stderr) = sent_with(&[], "Col1\tCol2\nrs334\trs6025\n");
    assert_eq!(names, ["rs334"]);
    assert!(
        stderr.contains("rs number: 'Col1' (1).") && !stderr.contains("DNA change:"),
        "{stderr}"
    );
    let (names, stderr) = sent_with(&["--dna-column", "Col2"], "Col1\tCol2\nrs334\trs6025\n");
    assert_eq!(names, ["rs6025"]);
    assert!(
        stderr.contains("rs number: 'Col2' (2).") && !stderr.contains("DNA change:"),
        "{stderr}"
    );
}

/// A list from dbSNP alone is as little an answer for a row as one from ClinVar.
#[test]
fn a_number_that_only_dbsnp_lists_names_its_changes() {
    let typed = "Marker\tNote\nrs2210\tone\nrs11510589\ttwo\n";
    let rows = checked("GRCh38", typed, true, |name| {
        let file = match name {
            "rs2210" => "search/number-dbsnp.json",
            _ => "search/number-merged.json",
        };
        let mut row = crate::annotate::load_fixture(file);
        for shared in ["assembly", "releases", "canonical_set"] {
            row.as_object_mut().unwrap().remove(shared);
        }
        row
    });
    for (row, text) in rows.iter().zip([
        "rs2210 names several changes: NR_120307.1:n.252+87922G>C, NR_120307.1:n.252+87922G>A. Check which change was meant.",
        "rs11510589 names several changes: ",
    ]) {
        assert_eq!(row["hgvs_status"], "not_read", "{row:?}");
        assert!(row["hgvs_note"].contains(text), "{row:?}");
        assert_eq!(row["hgvs_c"], "");
    }
}

#[test]
fn an_rs_only_table_matches_a_lone_number_in_a_mixed_table() {
    let mixed = format!("DNA\tNote\n{BRAF}\tchange\nrs113488022\tone\nrs334\tmany\nrs999\tnone\n");
    let only = "Marker\tNote\nrs113488022\tone\nrs334\tmany\nrs999\tnone\n";
    let mixed_rows = checked("GRCh38", &mixed, true, rs_answer);
    let only_rows = checked("GRCh38", only, true, rs_answer);
    assert_eq!(only_rows.len(), 3);
    for (mixed_row, only_row) in mixed_rows[1..].iter().zip(&only_rows) {
        for heading in hgvs_sh::table::HEADINGS {
            assert_eq!(
                only_row[heading], mixed_row[heading],
                "column {heading} differs for {:?}",
                only_row["Note"]
            );
        }
    }
    // Single variant: check with the lone-number sentence.
    assert_eq!(only_rows[0]["hgvs_status"], "check");
    assert_eq!(only_rows[0]["hgvs_c"], BRAF);
    assert!(
        only_rows[0]["hgvs_note"]
            .contains("Read from the rs number alone. It can stand for other changes too."),
        "{:?}",
        only_rows[0]
    );
    // Several changes: not_read, lists both changes, picks neither.
    assert_eq!(only_rows[1]["hgvs_status"], "not_read");
    assert_eq!(only_rows[1]["hgvs_c"], "");
    assert_eq!(only_rows[1]["hgvs_g"], "");
    assert!(
        only_rows[1]["hgvs_note"].contains("rs334 names several changes:")
            && only_rows[1]["hgvs_note"].contains("NM_000518.5:c.20A>C")
            && only_rows[1]["hgvs_note"].contains("NM_000518.5:c.20A>T"),
        "{:?}",
        only_rows[1]
    );
    // None found: not_read with service reason.
    assert_eq!(only_rows[2]["hgvs_status"], "not_read");
    assert_eq!(only_rows[2]["hgvs_c"], "");
    assert!(
        only_rows[2]["hgvs_note"].contains("No."),
        "{:?}",
        only_rows[2]
    );

    // Count before sending matches both live and dry-run, deduplicating repeats.
    for (typed, expected) in [
        ("Marker\nrs334\n", "1 rs number goes to the service."),
        (
            "Marker\nrs334\nrs334\nrs113488022\n",
            "2 rs numbers go to the service.",
        ),
        (only, "3 rs numbers go to the service."),
    ] {
        for flag in [&["--dry-run"][..], &[]] {
            let args = [&["table", "-", "--assembly", "GRCh38"], flag].concat();
            let (out, calls) = ask(serve_rows(true, |_, name| rs_answer(name)), &args, typed);
            let told = String::from_utf8(out.stderr).unwrap();
            assert!(out.status.success(), "{told}");
            assert!(
                told.contains("rs number: 'Marker' (1).") && !told.contains("DNA change:"),
                "{typed}: {told}"
            );
            assert!(told.contains(expected), "{typed}: {told}");
            assert_eq!(calls.is_empty(), !flag.is_empty());
        }
    }
}

#[test]
fn an_rs_only_table_checks_a_gene_column_beside_it() {
    let mixed = format!(
        "Gene\tDNA\nBRAF\t{BRAF}\nBRAF\trs113488022\nHBB\trs113488022\nRS1\trs113488022\nHBB\trs334\n"
    );
    let only = "Gene\tMarker\nBRAF\trs113488022\nHBB\trs113488022\nRS1\trs113488022\nHBB\trs334\n";
    let (names, stderr) = sent_with(&[], only);
    assert_eq!(names, ["rs113488022", "rs334"]);
    assert!(
        stderr.contains("Gene: 'Gene' (1). rs number: 'Marker' (2).")
            && !stderr.contains("DNA change:"),
        "{stderr}"
    );
    assert!(
        stderr.contains("2 rs numbers go to the service."),
        "{stderr}"
    );

    let mixed_rows = checked("GRCh38", &mixed, true, rs_answer);
    let only_rows = checked("GRCh38", only, true, rs_answer);
    for (mixed_row, only_row) in mixed_rows[1..].iter().zip(&only_rows) {
        for heading in hgvs_sh::table::HEADINGS {
            assert_eq!(
                only_row[heading], mixed_row[heading],
                "column {heading} differs for gene {}",
                only_row["Gene"]
            );
        }
    }
    // Matching gene has no contradiction; wrong genes (including RS1) do.
    assert!(!only_rows[0]["hgvs_note"].contains("The table says"));
    assert!(
        only_rows[1]["hgvs_note"].contains("The table says HBB, but this is in BRAF."),
        "{:?}",
        only_rows[1]
    );
    assert!(
        only_rows[2]["hgvs_note"].contains("The table says RS1, but this is in BRAF."),
        "{:?}",
        only_rows[2]
    );
}

#[test]
fn non_rs_columns_are_refused_with_an_rs_example() {
    let want = "The table has no column with DNA or protein changes, such as c.76A>T, p.Gly12Ser or rs334.";
    for (args, typed) in [
        (&[][..], "Gene\tNote\nKRAS\tnew\n"),
        (&[], "ID\n12345\n67890\n"),
        (&[], "rsID\n12345\n67890\n"),
        (&[], "Col1\nRS1\nRS1\n"),
        (&[], "rsID\nRS1\n"),
        (&[], "Gene\nRS1\nBRAF\n"),
        (&[], "Status\nrs-negative\nrs-positive\n"),
        (&[], "rsID\nrs-negative\n"),
        (&[], "Notes\nrs334\nrs-negative\n"),
        (&[], "Notes\nrs334\nsee text\nconfirmed\n"),
        (&[], "Marker\nNA\n-\n.\n\n"),
        (&["--dna-column", "Num"], "Num\n12345\n"),
        (&["--dna-column", "Gene"], "Gene\nRS1\n"),
    ] {
        let said = refused_table(args, typed);
        assert!(said.contains(want), "{args:?} {typed:?}: {said}");
    }
    let said = refused_table(&[], "Sample\nrs112\nrs223\n");
    assert!(said.contains(want), "{said}");
    let said = refused_table(&["--dna-column", "Sample"], "Sample\nrs112\nrs223\n");
    assert!(said.contains("about people or samples"), "{said}");
    let said = refused_table(&[], "rs334\nrs6025\n");
    assert!(said.contains("no headings"), "{said}");
}

fn run_rs_file(
    folder: &std::path::Path,
    name: &str,
    bytes: &[u8],
    out_name: Option<&str>,
) -> (Vec<u8>, String, Vec<String>) {
    let input = folder.join(name);
    std::fs::write(&input, bytes).unwrap();
    let output = out_name.map(|o| folder.join(o));
    let mut args = vec!["table", input.to_str().unwrap(), "--assembly", "GRCh38"];
    if let Some(ref out_path) = output {
        args.extend(["-o", out_path.to_str().unwrap()]);
    }
    let service = serve_rows(true, |part, variant| {
        if part == "search" {
            rs_answer(variant)
        } else {
            serde_json::json!({
                "status": "ok",
                "assembly": "GRCh38",
                "hgvs_g": variant,
                "gnomad": {"status": "not_seen"}
            })
        }
    });
    let (out, calls) = ask(service, &args, "");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{name}: {stderr}");
    let sent_names = calls
        .iter()
        .filter(|call| call.path == "/search")
        .flat_map(|call| {
            let asked: Value = serde_json::from_str(&call.body).unwrap();
            serde_json::from_value::<Vec<String>>(asked["variants"].clone()).unwrap()
        })
        .collect();
    let written = match output {
        Some(path) => std::fs::read(path).unwrap(),
        None => out.stdout,
    };
    (written, stderr, sent_names)
}

#[test]
fn an_rs_only_table_works_in_csv_tsv_jsonl_and_pipes_while_mixed_tables_stay() {
    let folder = std::env::temp_dir().join(format!("hgvs-rs-text-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();

    let csv = "Marker,Note\nrs113488022,melanoma\nrs334,sickle\n";
    let tsv = csv.replace(',', "\t");
    let jsonl = "{\"marker\":\"rs113488022\",\"note\":\"melanoma\"}\n{\"marker\":\"rs334\",\"note\":\"sickle\"}\n";

    // CSV file and CSV via pipe.
    let (csv_out, csv_err, csv_sent) = run_rs_file(&folder, "in.csv", csv.as_bytes(), None);
    assert_eq!(csv_sent, ["rs113488022", "rs334"]);
    assert!(
        csv_err.contains("rs number: 'Marker' (1).")
            && csv_err.contains("2 rs numbers go to the service."),
        "{csv_err}"
    );
    let csv_text = String::from_utf8(csv_out).unwrap();
    assert!(
        csv_text.contains(BRAF) && csv_text.contains("rs334 names several changes:"),
        "{csv_text}"
    );
    assert_eq!(sent(csv), ["rs113488022", "rs334"]);

    // TSV file and TSV via pipe.
    let (tsv_out, _, tsv_sent) = run_rs_file(&folder, "in.tsv", tsv.as_bytes(), None);
    assert_eq!(tsv_sent, ["rs113488022", "rs334"]);
    let tsv_text = String::from_utf8(tsv_out).unwrap();
    assert!(
        tsv_text.contains(BRAF) && tsv_text.contains("rs334 names several changes:"),
        "{tsv_text}"
    );
    assert_eq!(sent(&tsv), ["rs113488022", "rs334"]);

    // JSON Lines file.
    let (jsonl_out, jsonl_err, jsonl_sent) =
        run_rs_file(&folder, "in.jsonl", jsonl.as_bytes(), None);
    assert_eq!(jsonl_sent, ["rs113488022", "rs334"]);
    assert!(
        jsonl_err.contains("rs number: 'marker' (1).")
            && jsonl_err.contains("2 rs numbers go to the service."),
        "{jsonl_err}"
    );
    let jsonl_lines: Vec<Value> = String::from_utf8(jsonl_out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(jsonl_lines[0]["hgvs_status"], "check");
    assert_eq!(jsonl_lines[0]["hgvs_c"], BRAF);
    assert_eq!(jsonl_lines[1]["hgvs_status"], "not_read");
    assert!(
        jsonl_lines[1]["hgvs_note"]
            .as_str()
            .unwrap()
            .contains("NM_000518.5:c.20A>T")
    );

    // Mixed tables stay unchanged: DNA leads, an unnamed rs column beside DNA isn't sent.
    let mixed_unnamed = format!("DNA\tMarker\n{BRAF}\trs334\n\trs6025\n");
    assert_eq!(sent(&mixed_unnamed), [BRAF]);
    let mixed_named = format!("DNA\trsID\n{BRAF}\tRS334\n\trs334\n");
    let (names, stderr) = sent_with(&[], &mixed_named);
    assert_eq!(names, [format!("{BRAF} rs334"), "rs334".into()]);
    assert!(
        stderr.contains("DNA change: 'DNA' (1). rs number: 'rsID' (2)."),
        "{stderr}"
    );

    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_rs_only_excel_workbook_picks_the_rs_sheet() {
    use crate::check_table::book;
    let folder = std::env::temp_dir().join(format!("hgvs-rs-xlsx-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();

    let rs_rows = book::rows(&[
        &["Marker", "Note"],
        &["rs113488022", "melanoma"],
        &["rs334", "sickle"],
    ]);
    let single_xlsx = book::simple(&rs_rows);
    let multi_xlsx = book::zipped(&book::parts(
        &[
            ("README", &book::rows(&[&["About"], &["Study summary"]])),
            ("SNPs", &rs_rows),
        ],
        "",
        "",
    ));
    let cell_at = |xml: &str, place: &str| {
        book::cells(xml)
            .into_iter()
            .find(|(at, _, _)| at == place)
            .map(|(_, _, text)| text)
    };

    // Single-sheet Excel file.
    let (xlsx_out, _, xlsx_sent) =
        run_rs_file(&folder, "one.xlsx", &single_xlsx, Some("one-out.xlsx"));
    assert_eq!(xlsx_sent, ["rs113488022", "rs334"]);
    let parts = book::unzipped(&xlsx_out);
    let xml = book::text_of(&parts, "xl/worksheets/sheet1.xml");
    assert_eq!(cell_at(&xml, "C2").as_deref(), Some("check"), "{xml}");
    assert_eq!(cell_at(&xml, "G2").as_deref(), Some(BRAF), "{xml}");
    assert_eq!(cell_at(&xml, "C3").as_deref(), Some("not_read"), "{xml}");
    assert!(
        cell_at(&xml, "D3")
            .unwrap()
            .contains("rs334 names several changes:"),
        "{xml}"
    );

    // Multi-sheet Excel workbook: README sheet first, rs-only SNPs sheet second.
    let (multi_out, multi_err, multi_sent) =
        run_rs_file(&folder, "multi.xlsx", &multi_xlsx, Some("multi-out.xlsx"));
    assert_eq!(multi_sent, ["rs113488022", "rs334"]);
    assert!(
        multi_err.starts_with("Sheet: 'SNPs'. Headings: row 1. rs number: 'Marker' (A)."),
        "{multi_err}"
    );
    assert!(!multi_err.contains("also holds"), "{multi_err}");
    let parts = book::unzipped(&multi_out);
    assert!(cell_at(&book::text_of(&parts, "xl/worksheets/sheet1.xml"), "B1").is_none());
    let snps = book::text_of(&parts, "xl/worksheets/sheet2.xml");
    assert_eq!(cell_at(&snps, "C2").as_deref(), Some("check"), "{snps}");
    assert_eq!(cell_at(&snps, "G2").as_deref(), Some(BRAF), "{snps}");
    assert_eq!(cell_at(&snps, "C3").as_deref(), Some("not_read"), "{snps}");
    assert!(
        cell_at(&snps, "D3")
            .unwrap()
            .contains("rs334 names several changes:"),
        "{snps}"
    );

    // A second rs-only sheet is reported truthfully as variants, not DNA changes.
    let two_rs = book::zipped(&book::parts(
        &[
            ("Small", &book::rows(&[&["rsID"], &["rs334"]])),
            ("Big", &rs_rows),
        ],
        "",
        "",
    ));
    let (_, two_err, two_sent) = run_rs_file(&folder, "two-rs.xlsx", &two_rs, None);
    assert_eq!(two_sent, ["rs113488022", "rs334"]);
    assert!(
        two_err.starts_with("Sheet: 'Big'. Headings: row 1. rs number: 'Marker' (A)."),
        "{two_err}"
    );
    assert!(
        two_err
            .contains("Sheet 'Small' also holds variants, in 1 cell. Take it with --sheet Small.")
            && !two_err.contains("DNA changes"),
        "{two_err}"
    );

    let _ = std::fs::remove_dir_all(&folder);
}
