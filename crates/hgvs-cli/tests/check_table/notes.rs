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

// Recorded replies with the misses and their explanations adapted as in conformance/README.md.
fn at_place(call: &hgvs_loopback::Call) -> super::Reply {
    static DATA: std::sync::LazyLock<serde_json::Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../../conformance/at-place.json")).unwrap()
    });
    super::super::notes::answer(&DATA, call)
}

const F5: &str = "Variant\nNM_000130.5:c.1600_1601delinsTA\nNM_000130.5:c.1600C>T\n";
const MESSAGE: &str =
    "ClinVar has a record at this place for NM_000130.5:c.1600C>T, a different change.";

#[test]
fn at_place_f5_on_both_builds() {
    for build in ["GRCh37", "GRCh38"] {
        let (out, calls) = ask(at_place, &["--assembly", build, "-"], F5.as_bytes());
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let found = rows(&out, '\t');
        assert_eq!(found[0]["clinvar_id"], "");
        assert_eq!(found[1]["clinvar_id"], "1452773");
        assert_eq!(found[1]["clinvar_class"], "Pathogenic");
        assert!(!found[1]["hgvs_note"].contains(MESSAGE));
        if build == "GRCh37" {
            assert_eq!(found[0]["hgvs_note"].matches(MESSAGE).count(), 1);
            assert_eq!(found[0]["gnomad_frequency"], "not available");
            assert_eq!(found[1]["gnomad_frequency"], "not available");
        } else {
            assert!(!found[0]["hgvs_note"].contains(MESSAGE));
            assert_eq!(found[0]["gnomad_frequency"], "not covered");
            assert_eq!(found[1]["gnomad_frequency"], "0.00000821577");
            assert!(
                found[0]["hgvs_note"]
                    .contains("gnomAD doesn't list changes of several bases together")
            );
            assert_eq!(
                calls.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
                ["/info", "/search", "/annotate"]
            );
            let body =
                |i: usize| serde_json::from_str::<serde_json::Value>(&calls[i].body).unwrap();
            assert_eq!(
                body(1),
                serde_json::json!({"assembly":build,"variants":["NM_000130.5:c.1600_1601delinsTA","NM_000130.5:c.1600C>T"]})
            );
            assert_eq!(
                body(2),
                serde_json::json!({"assembly":build,"transcripts":"canonical","fields":["gnomad"],"variants":["NC_000001.11:g.169549811_169549812delinsTA","NC_000001.11:g.169549812G>A"]})
            );
        }
    }
}

#[test]
fn at_place_counts_stay_with_the_typed_change() {
    let typed = "Variant\nNM_001330214.1:c.782_783delinsAT\nNM_001330214.1:c.782T>A\nNM_001330214.1:c.782_783delinsAT p.Leu261His\nNC_000002.12:g.219248519T>A\n";
    let (out, calls) = ask(at_place, &["--assembly", "GRCh38", "-"], typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let found = rows(&out, '\t');
    assert_eq!(found[0]["gnomad_frequency"], "not covered");
    assert_eq!(found[1]["gnomad_frequency"], "0.0000116307");
    assert!(found[0]["hgvs_note"].contains(
        "gnomAD's count at this place is for NM_001330214.1:c.782T>A, a different change"
    ));
    assert_eq!(found[1]["clinvar_id"], "3963304");
    assert_eq!(found[2]["gnomad_frequency"], "not covered");
    assert_eq!(found[2]["hgvs_read_as"], "NM_001330214.1:c.782_783delinsAT");
    assert_eq!(found[3]["gnomad_frequency"], "0.0000116307");
    let asked: serde_json::Value = serde_json::from_str(&calls[2].body).unwrap();
    assert_eq!(
        asked["variants"],
        serde_json::json!([
            "NC_000002.12:g.219248519T>A",
            "NM_001330214.1:c.782T>A",
            "NM_001330214.1:c.782_783delinsAT"
        ])
    );
}

#[test]
fn at_place_in_text() {
    for mut args in [
        vec!["search"],
        vec!["annotate", "--fields", "clinvar"],
        vec!["--tsv", "search"],
        vec!["--tsv", "annotate", "--fields", "clinvar"],
    ] {
        args.extend(["--assembly", "GRCh37", "NM_000130.5:c.1600_1601delinsTA"]);
        let (out, _) = super::super::elsewhere::ask(at_place, &args, "");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(
            text(&out.stdout).matches(MESSAGE).count(),
            1,
            "{}",
            text(&out.stdout)
        );
    }
}

#[test]
fn at_place_in_the_rust_reply() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../../../conformance/at-place.json")).unwrap();
    let mut miss = data["clinvar"]["GRCh37"]["results"][0]["clinvar"].clone();
    miss["at_place"]["extra"] = serde_json::json!(true);
    for known in [true, false] {
        if !known {
            miss["at_place"].as_object_mut().unwrap().remove("hgvs_c");
        }
        let reply: hgvs_sh::ClinVar = serde_json::from_value(miss.clone()).unwrap();
        assert_eq!(serde_json::to_value(&reply).unwrap(), miss);
        let hgvs_sh::ClinVar::Empty {
            at_place: Some(place),
            ..
        } = reply
        else {
            panic!("missing at_place")
        };
        assert_eq!(
            place.hgvs_c.as_deref(),
            known.then_some("NM_000130.5:c.1600C>T")
        );
        assert_eq!(place.address, "/variant/GRCh37-1-169519050-G-A");
        assert_eq!(place.message, MESSAGE);
        assert_eq!(place.more["extra"], true);
    }
}

/// Use the recorded changes at one place as if the service had chosen the transcript.
#[test]
fn other_bases_on_the_default_transcript_keep_the_two_frequencies_apart() {
    let mut data: serde_json::Value =
        serde_json::from_str(include_str!("../../../../conformance/at-place.json")).unwrap();
    for row in data["search"]["GRCh38"]["results"].as_array_mut().unwrap() {
        let input = row["input"].as_str().unwrap();
        if let Some(change) = input.strip_prefix("NM_001330214.1:") {
            row["input"] = serde_json::json!(format!("STK16 {change}"));
            row["read_as"]["chose_default_transcript"] = true.into();
        }
    }
    let typed = b"Gene\tcDNA\nSTK16\tc.782_783delinsAT\nSTK16\tc.782T>A\n";
    let service = |call: &hgvs_loopback::Call| super::super::notes::answer(&data, call);
    let (out, calls) = ask(service, &["--assembly", "GRCh38", "-"], typed);
    let call = calls.iter().find(|call| call.path == "/annotate").unwrap();
    let asked: serde_json::Value = serde_json::from_str(&call.body).unwrap();
    assert_eq!(
        asked["variants"],
        serde_json::json!([
            "NM_001330214.1:c.782T>A",
            "NM_001330214.1:c.782_783delinsAT"
        ])
    );
    let found = rows(&out, '\t');
    assert_eq!(found[0]["gnomad_frequency"], "not covered");
    assert_eq!(found[1]["gnomad_frequency"], "0.0000116307");
}
