//! A page must say about a change in another record of ClinVar's what the command says.

use super::super::elsewhere::{VCF, older, recorded};
use super::in_a_page::{Page, agrees};
use serde_json::json;

#[test]
fn a_page_saves_the_commands_own_file() {
    for args in [
        &[][..],
        &["--filter", "clinvar = missing"],
        &["--filter", "clinvar has \"Pathogenic\""],
        &["--columns", "id,clinvar,clinvar_id"],
    ] {
        assert!(agrees(&recorded, VCF, args));
        assert!(agrees(&older, VCF, args));
    }
}

#[test]
fn a_page_shows_the_short_words_in_place_of_no_record() {
    let shown = |service| {
        let ask = json!({"columns": ["clinvar", "clinvar.status"]});
        Page::open(service, VCF, &ask).unwrap().cells()
    };
    let none = json!({"state": "none"});
    let together = "Only together with others";
    let haplotype = "As the haplotype CYP2C19*10";
    let found = shown(&recorded);
    assert_eq!(
        found[0],
        json!([{"state": "none", "reason": together}, together])
    );
    assert_eq!(found[1], json!([none, "no_match"]));
    assert_eq!(
        found[3],
        json!([{"state": "none", "reason": haplotype}, haplotype])
    );
    assert_eq!(shown(&older)[0], json!([none, "no_match"]));
}
