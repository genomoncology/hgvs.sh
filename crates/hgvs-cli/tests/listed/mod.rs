//! Names that ClinVar lists in another record than the one of the change that they mean. The replies
//! are a real service's.

use super::elsewhere::{ask, info_without_gnomad, table};
use super::notes::answer;
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::sync::LazyLock;

static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/listed/replies.json")).unwrap()
});

type Reply = (u16, String, Vec<(String, String)>);

/// The service has no protein for this transcript, so it answers only a request for ClinVar alone.
const HTT: &str = "NM_001388492.1:c.86A>C";
/// The change has a record of its own, and ClinVar gives the name to another one.
pub(super) const COL18A1: &str = "NM_001379500.1:c.2832A>C";
/// The same change by its place, so nobody typed ClinVar's name.
pub(super) const COL18A1_PLACE: &str = "NC_000021.9:g.45504520A>C";
/// The change has a record of its own, and the other record has no place.
pub(super) const BTD: &str = "NM_000060.4:c.1330G>C";
/// ClinVar has no record of this change, and lists the name for another one.
const NO_RECORD: &str = "NM_005045.4:c.6523+43_6523+44insTACATTG";
const NO_CHANGE: &str = "NM_000426.4:c.1609-41=";

pub(super) fn recorded(call: &Call) -> Reply {
    if call.path == "/info" {
        return info_without_gnomad(&RECORDED);
    }
    answer(&RECORDED, call)
}

/// The same service with one entry changed.
fn changed(change: impl Fn(&mut Value) + Sync) -> impl Fn(&Call) -> Reply + Sync {
    move |call| {
        let (status, body, headers) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        let mut rows = match reply["results"].as_array_mut() {
            Some(rows) => rows.iter_mut().collect(),
            None => vec![&mut reply],
        };
        for row in &mut rows {
            if row["clinvar"]["listed_by_name"].is_array() {
                change(&mut row["clinvar"]);
            }
        }
        (status, reply.to_string(), headers)
    }
}

/// The service before it had the field.
pub(super) fn older(call: &Call) -> Reply {
    changed(|clinvar| drop(clinvar.as_object_mut().unwrap().remove("listed_by_name")))(call)
}

fn told(service: impl Fn(&Call) -> Reply + Send + Sync, args: &[&str]) -> String {
    let (out, _) = ask(service, args, "");
    let noted = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{noted}");
    String::from_utf8(out.stdout).unwrap()
}

/// What a text says about ClinVar, without the name in front.
fn about_clinvar(told: &str) -> Vec<&str> {
    let lines = told.lines().filter_map(|line| line.split_once('\t'));
    let lines = lines.map(|(_, said)| said);
    lines.filter(|said| said.starts_with("ClinVar")).collect()
}

/// The sentences on the service's own page about a name, with the address of each record behind it.
pub(super) fn on_the_page(build: &str, name: &str) -> Vec<String> {
    let page = RECORDED["pages"][build][name].as_str().unwrap();
    let page = page.replace(['`', '\\'], "");
    let mut lines = page.lines().filter(|line| !line.is_empty()).peekable();
    let mut said = Vec::new();
    while let Some(line) = lines.next() {
        if !line.starts_with("ClinVar lists ") {
            continue;
        }
        let link = lines.next().unwrap().strip_prefix('[').unwrap();
        let (record, rest) = link.split_once("](").unwrap();
        let (address, rest) = rest.split_once(')').unwrap();
        assert_eq!(rest, " for that name");
        said.push(format!("{line} {record}{rest}: {address}"));
    }
    said
}

#[test]
fn every_recorded_name_says_what_the_page_of_the_service_says() {
    let mut kinds = std::collections::BTreeSet::new();
    for build in ["GRCh38", "GRCh37"] {
        for row in RECORDED["clinvar"][build]["results"].as_array().unwrap() {
            let entries = row["clinvar"]["listed_by_name"].as_array();
            for one in entries.into_iter().flatten() {
                kinds.insert(one["place"].as_str().unwrap_or("another change"));
            }
            if row["status"] == "error" {
                continue;
            }
            let name = row["input"].as_str().unwrap();
            let on_page = on_the_page(build, name);
            assert_eq!(on_page.is_empty(), entries.is_none(), "{build} {name}");
            let text = told(
                recorded,
                &["annotate", name, "--assembly", build, "--fields", "clinvar"],
            );
            let said = about_clinvar(&text);
            let listed = said.iter().filter(|said| said.starts_with("ClinVar lists"));
            assert!(listed.eq(&on_page), "{build} {name}\n{on_page:#?}\n{text}");
        }
    }
    let wanted = [
        "another change",
        "no_change",
        "none",
        "not_compared",
        "not_exact",
        "other_build",
    ];
    assert!(kinds.into_iter().eq(wanted));
}

#[test]
fn the_other_record_stands_above_the_classification_and_in_place_of_no_match() {
    for command in ["annotate", "search"] {
        for (name, id) in [(COL18A1, 3_340_102), (BTD, 1_900)] {
            let text = told(recorded, &[command, name]);
            let said = about_clinvar(&text);
            assert_eq!(said[0], on_the_page("GRCh38", name)[0]);
            let own = format!("ClinVar {id}\t");
            assert!(said[1].starts_with(&own), "{text}");
        }
        let text = told(recorded, &[command, NO_RECORD]);
        assert_eq!(about_clinvar(&text), on_the_page("GRCh38", NO_RECORD));
        let before = told(older, &[command, NO_RECORD]);
        assert_eq!(about_clinvar(&before), ["ClinVar no match"]);
    }
}

#[test]
fn json_has_the_field_as_the_service_sent_it() {
    for name in [COL18A1, BTD, NO_RECORD, NO_CHANGE] {
        for command in ["annotate", "search"] {
            let text = told(recorded, &["--json", command, name]);
            let found: Value = serde_json::from_str(&text).unwrap();
            let mut sent = RECORDED[command]["GRCh38"]["results"]
                .as_array()
                .unwrap()
                .iter();
            let sent = sent.find(|row| row["input"] == name).unwrap();
            assert_eq!(found["clinvar"], sent["clinvar"], "{command} {name}");
            assert!(found["clinvar"]["listed_by_name"].is_array());
        }
    }
    let text = told(
        recorded,
        &["--json", "annotate", HTT, "--fields", "clinvar"],
    );
    let found: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(found["clinvar"]["records"][0]["variant_id"], 2_345_798);
    let entry =
        json!([{"variant_id": 2_265_259, "name": HTT, "change": "NC_000004.12:g.3074905A>C"}]);
    assert_eq!(found["clinvar"]["listed_by_name"], entry);
}

#[test]
fn a_table_has_the_sentence_beside_a_record_and_a_few_words_without_one() {
    for command in ["annotate", "search"] {
        let text = told(recorded, &["--tsv", command, COL18A1]);
        let rows = table(&text);
        assert_eq!(
            rows[0]["note"],
            on_the_page("GRCh38", COL18A1)[0],
            "{command}"
        );
        assert_eq!(rows[0]["clinvar.records.variant_id"], "3340102");
        assert_eq!(rows[0]["clinvar.status"], "");
        let text = told(recorded, &["--tsv", command, NO_RECORD]);
        let rows = table(&text);
        assert_eq!(rows[0]["note"], on_the_page("GRCh38", NO_RECORD)[0]);
        assert_eq!(rows[0]["clinvar.status"], "Name listed for another change");
        let text = told(older, &["--tsv", command, NO_RECORD]);
        let rows = table(&text);
        assert_eq!(
            [rows[0]["note"], rows[0]["clinvar.status"]],
            ["", "no_match"]
        );
    }
}

#[test]
fn a_reason_that_is_new_to_the_command_still_names_the_record() {
    let newer = changed(|clinvar| {
        clinvar["listed_by_name"] =
            json!([{"variant_id": 7, "name": NO_RECORD, "place": "on_the_moon", "phase": "full"}]);
    });
    let text = told(&newer, &["annotate", NO_RECORD]);
    let said = format!(
        "ClinVar lists {NO_RECORD} in record 7: https://www.ncbi.nlm.nih.gov/clinvar/variation/7/"
    );
    assert_eq!(about_clinvar(&text), [&said]);
    let text = told(&newer, &["--tsv", "annotate", NO_RECORD]);
    let rows = table(&text);
    assert_eq!(rows[0]["clinvar.status"], "Name listed");
    let found = told(&newer, &["--json", "annotate", NO_RECORD]);
    let found: Value = serde_json::from_str(&found).unwrap();
    let place = &found["clinvar"]["listed_by_name"][0]["place"];
    assert_eq!(place, "on_the_moon");
}

#[test]
fn many_records_are_counted_after_the_third() {
    let many = changed(|clinvar| {
        let one = clinvar["listed_by_name"][0].clone();
        clinvar["listed_by_name"] = vec![one; 5].into();
    });
    let text = told(many, &["annotate", NO_RECORD]);
    let said = about_clinvar(&text);
    assert_eq!(said.len(), 3, "{text}");
    assert!(
        text.ends_with("\t2 more records under a name of this change.\n"),
        "{text}"
    );
}

#[test]
fn a_filtered_vcf_doesnt_count_it() {
    let vcf = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr7\t140753336\t.\tA\tT\t.\t.\t.\n";
    let service = |call: &Call| {
        if call.path == "/info" {
            return recorded(call);
        }
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let mut reply = RECORDED["annotate"]["GRCh38"].clone();
        let mut rows = reply["results"].as_array().unwrap().iter();
        let row = rows.find(|row| row["input"] == NO_RECORD).unwrap().clone();
        let named = |name: &Value| {
            let mut row = row.clone();
            row["input"] = name.clone();
            row
        };
        reply["results"] = asked["variants"]
            .as_array()
            .unwrap()
            .iter()
            .map(named)
            .collect();
        (200, reply.to_string(), Vec::new())
    };
    let args = [
        "vcf",
        "-",
        "--out-format",
        "vcf",
        "--filter",
        "clinvar has \"Pathogenic\"",
    ];
    let (out, _) = ask(service, &args, vcf);
    let noted = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{noted}");
    assert!(noted.contains("1 left out"), "{noted}");
    assert!(!noted.contains("ClinVar"), "{noted}");
    let (out, _) = ask(service, &["vcf", "-", "--out-format", "vcf"], vcf);
    let told = String::from_utf8_lossy(&out.stdout);
    assert!(
        told.contains("HGVS_clinvar_status=Name%20listed%20for%20another%20change"),
        "{told}"
    );
}
