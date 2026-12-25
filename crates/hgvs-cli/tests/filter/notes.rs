//! A page sends each row with its file's build too, and its results are the command's.

use super::super::notes::{VCF, VCF_37, older, recorded};
use super::in_a_page::{Page, agrees};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::sync::Mutex;

#[test]
fn a_page_saves_the_commands_own_file() {
    for (vcf, build) in [(VCF, "GRCh38"), (VCF_37, "GRCh37")] {
        for args in [
            &[][..],
            &["--filter", "gene = EIF4A1"],
            &["--columns", "id,gene,hgvs_c"],
        ] {
            let args = &[&["--assembly", build], args].concat();
            assert!(agrees(&recorded, vcf, args), "{args:?}");
            assert!(agrees(&older, vcf, args), "{args:?}");
        }
    }
}

#[test]
fn a_page_asks_about_a_refused_row_again_without_its_build() {
    let sent = Mutex::new(Vec::new());
    let service = |call: &Call| {
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let names = asked["variants"].as_array().unwrap().iter();
        let names = names.map(|name| name.as_str().unwrap().to_owned());
        sent.lock().unwrap().extend(names);
        recorded(call)
    };
    let mut page = Page::open(&service, VCF, &json!({"columns": ["id", "error_message"]})).unwrap();
    let saved = page.save("tsv").unwrap();
    assert!(!saved.contains("|GRCh38"), "{saved}");
    let mut sent = sent.into_inner().unwrap();
    sent.sort();
    assert_eq!(
        sent,
        [
            "chr17|7577538|A|T",
            "chr17|7577538|A|T|GRCh38",
            "chr17|7577538|C|T|GRCh38",
            "chr17|7674220|C|T|GRCh38",
            "chr7|140453136|A|T",
            "chr7|140453136|A|T|GRCh38",
        ]
    );
    // Only the second answer says which build the row fits.
    assert!(saved.contains("GRCh37"), "{saved}");
}
