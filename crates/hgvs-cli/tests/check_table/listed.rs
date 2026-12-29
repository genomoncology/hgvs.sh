//! What a row says when ClinVar lists its name for another change.

use super::super::listed::{BTD, COL18A1, COL18A1_PLACE, older, on_the_page, recorded};
use super::{ask, rows, text};
use std::collections::BTreeMap;

fn checked(typed: &str, is_older: bool) -> Vec<BTreeMap<String, String>> {
    let service = if is_older { older } else { recorded };
    let (out, _) = ask(service, &["-"], typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    rows(&out, '\t')
}

#[test]
fn a_row_with_clinvars_name_is_asked_which_change_it_means() {
    let typed = format!("Variant\tACMG\n{COL18A1}\tPathogenic\n{COL18A1_PLACE}\tPathogenic\n");
    let found = checked(&typed, false);
    let said = &on_the_page("GRCh38", COL18A1)[0];
    assert_eq!(found[0]["hgvs_status"], "check");
    assert_eq!(
        found[0]["hgvs_note"],
        format!("{said}. Check which one the table means.")
    );
    // Nobody knows whether the paper's word is about this change, so nothing says that it differs.
    assert_eq!(found[0]["clinvar_differs"], "");
    assert_eq!(found[0]["clinvar_id"], "3340102");
    // The row names the place, so there is only one change that it can mean.
    assert_eq!(found[1]["hgvs_status"], "ok");
    assert_eq!(found[1]["hgvs_note"], format!("{said}."));
    assert_eq!(found[1]["clinvar_differs"], "yes");
}

#[test]
fn a_record_without_a_place_is_only_said() {
    let found = checked(&format!("Variant\tACMG\n{BTD}\tBenign\n"), false);
    assert_eq!(
        found[0]["hgvs_note"],
        format!("{}.", on_the_page("GRCh38", BTD)[0])
    );
    let before = checked(&format!("Variant\tACMG\n{BTD}\tBenign\n"), true);
    for column in ["hgvs_status", "clinvar_differs", "clinvar_id", "hgvs_g"] {
        assert_eq!(found[0][column], before[0][column], "{column}");
    }
    assert_eq!(found[0]["hgvs_status"], "ok");
    assert_eq!(found[0]["clinvar_differs"], "yes");
}

#[test]
fn an_older_service_gives_the_row_of_before() {
    let typed = format!("Variant\tACMG\n{COL18A1}\tPathogenic\n");
    let found = checked(&typed, true);
    assert_eq!(found[0]["hgvs_status"], "ok");
    assert_eq!(found[0]["hgvs_note"], "");
    assert_eq!(found[0]["clinvar_differs"], "yes");
}
