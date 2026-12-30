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
        ("BRAF, RS334", "BRAF rs334"),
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
            format!("DNA\tSeen\n{BRAF} rs334\tyes\n{HBB} rs334\tyes\n{HBB} RS12\tyes\n"),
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
        assert_eq!(sent(&typed), names, "{heading}");
        let rows = checked("GRCh38", &typed, true, by_name);
        for row in rows {
            assert!(row["hgvs_note"].contains("No."), "{row:?}");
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
