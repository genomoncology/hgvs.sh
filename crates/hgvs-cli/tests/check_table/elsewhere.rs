//! What a row says when ClinVar has the variant only in another record, and when the protein change
//! is that of another transcript than the gene's default one.

use super::super::elsewhere::{older, recorded};
use super::{Reply, ask, rows, text};
use hgvs_loopback::Call;
use std::collections::BTreeMap;

const LIST: &str = "Variant\tProtein change\tACMG
NM_020919.4:c.3529G>T\t\tPathogenic
NM_020919.4:c.3529G>C\t\tPathogenic
NM_000769.4:c.680C>T\t\t
chr7:g.140753336A>T\tp.V640E\t
chr7:g.140753336A>T\tp.V600E\t
";

fn answers(
    service: impl Fn(&Call) -> Reply + Send + Sync,
    args: &[&str],
    typed: &str,
) -> Vec<BTreeMap<String, String>> {
    let args: Vec<_> = args.iter().copied().chain(["-"]).collect();
    let (out, _) = ask(service, &args, typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    rows(&out, '\t')
}

fn cells<'a>(rows: &'a [BTreeMap<String, String>], name: &str) -> Vec<&'a str> {
    rows.iter().map(|row| row[name].as_str()).collect()
}

#[test]
fn a_row_says_where_clinvar_has_the_variant_and_on_which_transcript_the_protein_agrees() {
    let found = answers(recorded, &[], LIST);
    assert_eq!(cells(&found, "hgvs_status"), ["ok"; 5]);
    assert_eq!(
        cells(&found, "hgvs_note"),
        [
            "ClinVar May 2026 has this change only together with NM_020919.4:c.1821_1825dup, and no classification of its own. ClinVar record 208553 for this change, record 42138 for both together.",
            "",
            "ClinVar May 2026 has this change as the haplotype CYP2C19*10, classified for drug response. ClinVar record 39353 for the haplotype.",
            "p.V640E is what this change gives on NM_001374244.1.",
            "",
        ]
    );
    assert_eq!(
        cells(&found, "clinvar_class")[..3],
        [
            "Only together with others",
            "not in ClinVar",
            "As the haplotype CYP2C19*10"
        ]
    );
    // How ClinVar classifies a combination isn't compared with the table.
    assert_eq!(cells(&found, "clinvar_differs")[..3], [""; 3]);
    assert_eq!(cells(&found, "clinvar_id")[..3], [""; 3]);
}

#[test]
fn an_older_service_gives_the_rows_of_before() {
    let found = answers(older, &[], LIST);
    assert_eq!(cells(&found, "hgvs_note"), [""; 5]);
    assert_eq!(cells(&found, "clinvar_class")[..3], ["not in ClinVar"; 3]);
}

#[test]
fn an_older_number_with_its_protein_change_is_found_by_clinvars_name() {
    let found = answers(
        recorded,
        &[],
        "Gene\tcDNA\tProtein\nMTHFR\tc.677C>T\tp.A222V\n",
    );
    assert_eq!(cells(&found, "hgvs_g"), ["NC_000001.11:g.11796321G>A"]);
    assert_eq!(cells(&found, "hgvs_status"), ["ok"]);
}

#[test]
fn a_protein_change_that_the_service_withholds_is_to_be_checked() {
    let typed = "Variant\tProtein change\nchr8:g.145738770del\tp.Leu765fs\n";
    let found = answers(recorded, &["--assembly", "GRCh37"], typed);
    assert_eq!(cells(&found, "hgvs_status"), ["check"]);
    let note = cells(&found, "hgvs_note")[0];
    assert!(
        note.contains("p.Leu765fs in the table couldn't be compared."),
        "{note}"
    );
}
