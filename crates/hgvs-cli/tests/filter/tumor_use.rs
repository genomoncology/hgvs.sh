//! What a tumor tier is about, as a column of a VCF's table and in a filter.

use super::super::tumor::TIERS;
use super::{Value, asked, in_a_page, json, pipe, row_of};
use hgvs_loopback::Call;

const HEADER: &str =
    "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
const GENES: [&str; 7] = ["kras", "braf", "wt1", "egfr", "abl1", "dicer1", "apc"];

/// A file with the seven variants.
fn vcf() -> String {
    let mut vcf = HEADER.to_owned();
    for (row, gene) in TIERS["results"].as_array().unwrap().iter().zip(GENES) {
        let parts: Vec<_> = row["input"].as_str().unwrap().split('|').collect();
        let [chromosome, position, reference, other] = parts[..] else {
            panic!("{row}")
        };
        vcf += &format!("{chromosome}\t{position}\t{gene}\t{reference}\t{other}\t.\tPASS\t.\n");
    }
    vcf
}

fn answer(call: &Call, change: impl Fn(&mut Value)) -> (u16, String, Vec<(String, String)>) {
    // The command asks first what the service allows, and that has no body.
    let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let known = TIERS["results"].as_array().unwrap();
    let mut reply = TIERS.clone();
    let asked = body["variants"].as_array().into_iter().flatten();
    let rows = asked.map(|name| {
        let row = row_of(name.as_str().unwrap());
        let mut found = known
            .iter()
            .find(|known| known["input"] == row)
            .unwrap()
            .clone();
        found["input"] = name.clone();
        found
    });
    reply["results"] = rows
        .map(|mut row| {
            change(&mut row);
            row
        })
        .collect();
    (200, reply.to_string(), Vec::new())
}

/// Asked for the text alone, it gives the text alone.
fn service(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let whole = ["\"clinvar\"", "\"clinvar.records.classifications\""];
    let is_whole = whole.iter().any(|name| call.body.contains(name));
    answer(call, |row| {
        for entry in entries(row).iter_mut().filter(|_| !is_whole) {
            *entry = json!({"kind": entry["kind"], "text": entry["text"]});
        }
    })
}

fn entries(row: &mut Value) -> &mut Vec<Value> {
    let entries = row.pointer_mut("/clinvar/records/0/classifications");
    entries.and_then(Value::as_array_mut).unwrap()
}

/// From before the statements.
fn older(call: &Call) -> (u16, String, Vec<(String, String)>) {
    answer(call, |row| {
        for entry in entries(row) {
            entry.as_object_mut().unwrap().remove("statements");
        }
    })
}

fn table(args: &[&str]) -> Vec<String> {
    let out = pipe(service, &vcf(), &[&["--tsv", "vcf", "-"], args].concat()).0;
    let text = String::from_utf8(out.stdout).unwrap();
    text.lines().skip(1).map(str::to_owned).collect()
}

#[test]
fn a_column_says_what_the_tier_beside_it_is_about() {
    assert_eq!(
        table(&["--columns", "id,clinvar_tumor,clinvar_tumor_use"]),
        [
            "kras\tTier I - Strong&Oncogenic\tdiagnosis, a better outlook",
            "braf\tTier I - Strong&Oncogenic\tdiagnosis, a poorer outlook, response to a drug",
            "wt1\tTier I - Strong\ta poorer outlook",
            "egfr\tTier I - Strong&Oncogenic\tresponse to a drug",
            "abl1\tTier I - Strong\tresistance to a drug",
            "dicer1\tTier I - Strong\tdiagnosis",
            "apc\tOncogenic\t",
        ]
    );
}

#[test]
fn a_filter_finds_any_use_of_the_tier_and_none_of_a_lower_one() {
    for (line, wanted) in [
        ("clinvar_tumor_use = \"resistance to a drug\"", "abl1"),
        ("clinvar_tumor_use = resistance", "abl1"),
        (
            "clinvar_tumor_use in (response, resistance)",
            "braf egfr abl1",
        ),
        ("clinvar_tumor_use = \"response to a drug\"", "braf egfr"),
        ("clinvar_tumor_use = \"a poorer outlook\"", "braf wt1"),
        ("clinvar_tumor_use = \"better outlook\"", "kras"),
        ("clinvar_tumor_use = diagnosis", "kras braf dicer1"),
        // The kind alone finds every use of that kind.
        ("clinvar_tumor_use = therapy", "braf egfr abl1"),
        ("clinvar_tumor_use = therapeutic", "braf egfr abl1"),
        ("clinvar_tumor_use = outlook", "kras braf wt1"),
        ("clinvar_tumor_use = prognosis", "kras braf wt1"),
        ("clinvar_tumor_use = missing", "apc"),
        (
            "clinvar_tumor = \"Tier I - Strong\" and not clinvar_tumor_use = diagnosis",
            "wt1 egfr abl1",
        ),
        // As somebody saved it before there was a use.
        (
            "clinvar_tumor = \"Tier I - Strong\"",
            "kras braf wt1 egfr abl1 dicer1",
        ),
        ("clinvar_tumor = Oncogenic", "kras braf egfr apc"),
    ] {
        assert!(
            in_a_page::agrees(&service, &vcf(), &["--filter", line]),
            "{line}"
        );
        assert_eq!(
            table(&["--filter", line, "--columns", "id"]).join(" "),
            wanted,
            "{line}"
        );
    }
}

#[test]
fn an_older_service_leaves_the_use_unknown() {
    let columns = ["--tsv", "vcf", "-", "--columns", "id,clinvar_tumor_use"];
    let (out, calls) = pipe(older, &vcf(), &columns);
    let text = String::from_utf8(out.stdout).unwrap();
    for line in text.lines().skip(1) {
        let (id, cell) = line.split_once('\t').unwrap();
        // Only one has no tier.
        let said = if id == "apc" {
            ""
        } else {
            "the service doesn't say"
        };
        assert_eq!(cell, said, "{id}");
    }
    assert_eq!(asked(&calls).len(), 1);
    let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(sent["fields"], json!(["clinvar.records.classifications"]));
    // Nobody may read this as "not about a drug".
    let line = "not clinvar_tumor_use = \"resistance to a drug\"";
    let args = [
        "--json", "vcf", "-", "--fields", "clinvar", "--filter", line,
    ];
    let (out, _) = pipe(older, &vcf(), &args);
    assert_eq!(super::ids(&out), ["apc"]);
    assert_eq!(super::summary(&out)["rows_unknown"], 6);
}

/// ClinVar can add a word. The variant then has a use, although no filter can name it yet.
#[test]
fn a_new_word_of_clinvars_is_shown_and_is_not_missing() {
    let service = |call: &Call| {
        answer(call, |row| {
            for entry in entries(row) {
                let statements = entry.get_mut("statements").and_then(Value::as_array_mut);
                for one in statements.into_iter().flatten() {
                    if one["clinical_significance"] == "resistance" {
                        one["clinical_significance"] = json!("toxicity");
                    }
                }
            }
        })
    };
    let ids = |line: &str| {
        let columns = "id,clinvar_tumor_use";
        let args = ["--tsv", "vcf", "-", "--filter", line, "--columns", columns];
        let (out, _) = pipe(service, &vcf(), &args);
        String::from_utf8(out.stdout).unwrap()
    };
    let head = "id\tclinvar_tumor_use\n";
    assert_eq!(ids("clinvar_tumor_use = missing"), format!("{head}apc\t\n"));
    let abl1 = format!("{head}abl1\ttherapy, toxicity\n");
    for line in [
        "id = abl1 and not clinvar_tumor_use = response",
        "id = abl1 and clinvar_tumor_use = therapy",
    ] {
        assert_eq!(ids(line), abl1, "{line}");
    }
}

#[test]
fn a_tier_without_a_use_says_so_and_is_not_missing() {
    let service = |call: &Call| {
        answer(call, |row| {
            for entry in entries(row) {
                let statements = entry.get_mut("statements").and_then(Value::as_array_mut);
                let Some(statements) = statements else {
                    continue;
                };
                if statements[0]["submissions"] == 2 {
                    let nothing_more = json!({"text": "Tier I - Strong", "submissions": 1});
                    statements.insert(0, nothing_more);
                } else if statements[0]["clinical_significance"] == "resistance" {
                    *statements = vec![json!({"text": "Tier I - Strong", "submissions": 1})];
                }
            }
        })
    };
    let table = |line: &str| {
        let columns = "id,clinvar_tumor_use";
        let args = ["--tsv", "vcf", "-", "--filter", line, "--columns", columns];
        let (out, _) = pipe(service, &vcf(), &args);
        let text = String::from_utf8(out.stdout).unwrap();
        text.lines().skip(1).map(str::to_owned).collect::<Vec<_>>()
    };
    let both = ["abl1\tno use given", "dicer1\tdiagnosis, no use given"];
    assert_eq!(
        table("id in (abl1, dicer1) and clinvar_tumor = \"Tier I - Strong\""),
        both
    );
    assert_eq!(table("clinvar_tumor_use = \"no use given\""), both);
    assert_eq!(table("clinvar_tumor_use = missing"), ["apc\t"]);
}

#[test]
fn an_unknown_use_in_a_filter_is_refused_with_the_known_ones() {
    let args = [
        "--filter",
        "clinvar_tumor_use = resistence",
        "--columns",
        "id",
    ];
    let (out, _) = pipe(
        service,
        &vcf(),
        &[&["--json", "vcf", "-"], &args[..2]].concat(),
    );
    let error = super::summary(&out)["error"].clone();
    assert_eq!(error["code"], "invalid_filter");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("resistance to a drug"),
        "{error}"
    );
}
