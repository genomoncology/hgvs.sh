//! What a row says where the genome has other bases than its transcript. A table's own check decides
//! about its genome build, so a row never says that its number is another place on the other one.

use super::super::notes::{ATM, RECQL4, older, recorded};
use super::{ask, rows, text};

const LIST: &str = "Variant\tProtein change
chr8:g.145738770del\tp.Leu765fs
NC_000011.9:g.108183167dup\t
";

#[test]
fn a_row_says_that_the_genome_has_other_bases_there() {
    let (out, _) = ask(recorded, &["--assembly", "GRCh37", "-"], LIST.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let found = rows(&out, '\t');
    let noted = |row: usize| found[row]["hgvs_note"].as_str();
    assert_eq!(noted(0).matches(RECQL4).count(), 1, "{}", noted(0));
    assert_eq!(noted(1).matches(ATM).count(), 1, "{}", noted(1));
    let (out, _) = ask(older, &["--assembly", "GRCh37", "-"], LIST.as_bytes());
    let before = rows(&out, '\t');
    for (row, before) in found.iter().zip(&before) {
        assert_eq!(row["hgvs_status"], before["hgvs_status"]);
        assert_eq!(row["hgvs_c"], before["hgvs_c"]);
    }
}

#[test]
fn a_row_never_names_the_same_number_on_the_other_build() {
    let typed = "Variant\nchr17:g.7577538C>T\nchr17:g.7577538C>T\n";
    let (out, _) = ask(recorded, &["-"], typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let found = rows(&out, '\t');
    assert_eq!(found[0]["hgvs_g"], "NC_000017.11:g.7577538C>T");
    assert!(!text(&out.stdout).contains("same number"));
    let (before, _) = ask(older, &["-"], typed.as_bytes());
    assert_eq!(out.stdout, before.stdout);
    assert_eq!(out.stderr, before.stderr);
}
