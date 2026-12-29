//! An rs number in the cell of a change is compared with it. It goes to the service only where one change
//! and one number stand together, because nobody can tell from outside whose it is otherwise.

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
    assert_eq!(
        rows[2]["hgvs_note"],
        "An rs number can stand for several changes, so a table doesn't look one up. Write the change beside it, such as c.76A>T."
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

/// A number alone is no answer, whichever column holds it and whatever gene stands beside it.
#[test]
fn a_number_alone_says_why_it_was_not_looked_up() {
    let typed = "Gene\tProtein\nBRAF\tV600E rs113488022\nHBB\trs334\n";
    let rows = checked("GRCh38", typed, true, |name| {
        by_name(&name.replace("p.", ""))
    });
    assert_eq!(rows[1]["hgvs_status"], "not_read", "{rows:?}");
    assert!(rows[1]["hgvs_note"].starts_with("An rs number can stand for several changes"));
}

/// Before anything is sent, a person sees how many numbers go along.
#[test]
fn the_command_says_how_many_numbers_go_out() {
    for (typed, said) in [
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
