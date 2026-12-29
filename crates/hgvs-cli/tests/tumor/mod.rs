//! What each of ClinVar's tumor tiers is about, in the words of the website.

use super::command;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::sync::LazyLock;

/// Real tiers and uses, as ClinVar had them in May 2026.
pub(super) static TIERS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../conformance/annotate/tumor-tiers.json"
    ))
    .unwrap()
});

/// What the command prints when the service answers with these rows.
fn ask(results: &Value, args: &[&str]) -> String {
    let answer = |_: &Call| {
        let mut reply = TIERS.clone();
        reply["results"] = results.clone();
        (200, reply.to_string(), Vec::new())
    };
    let rows = results.as_array().unwrap().iter();
    let names: Vec<_> = rows.map(|row| row["input"].as_str().unwrap()).collect();
    let (out, _) = serve(answer, |url| {
        command()
            .args(["--url", url])
            .args(args)
            .args(["annotate", "--fields", "clinvar"])
            .args(&names)
            .output()
    })
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Two rows with this tier and these statements, because one alone would be a single request.
fn made_up(statements: &Value) -> Value {
    let row = |input: &str| {
        let mut row = TIERS["results"][2].clone();
        row["input"] = json!(input);
        let entry = &mut row["clinvar"]["records"][0]["classifications"][0];
        entry["statements"] = statements.clone();
        if statements.is_null() {
            entry.as_object_mut().unwrap().remove("statements");
        }
        row
    };
    json!([row("chr11|32392019|C|A"), row("chr11|32392019|C|T")])
}

#[test]
fn text_says_what_each_tier_is_about() {
    let shown = ask(&TIERS["results"], &[]);
    let lines: Vec<_> = shown
        .lines()
        .skip(1)
        .map(|line| line.split('\t').next_back().unwrap())
        .collect();
    let one = "\"criteria provided, single submitter\"";
    let many = "\"criteria provided, multiple submitters\"";
    let oncogenic = format!("oncogenicity: \"Oncogenic\" ({one})");
    assert_eq!(
        lines,
        [
            format!(
                "[somatic_clinical_impact: \"Tier I - Strong\", for diagnosis (7), a better outlook (1); also Tier II - Potential, for diagnosis (3) ({one}), {oncogenic}]"
            ),
            format!(
                "[somatic_clinical_impact: \"Tier I - Strong\", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) ({many}), {oncogenic}]"
            ),
            "[somatic_clinical_impact: \"Tier I - Strong\", for a poorer outlook (1) (\"no assertion criteria provided\")]".to_owned(),
            format!(
                "[somatic_clinical_impact: \"Tier I - Strong\", for response to a drug (3) ({many}), {oncogenic}]"
            ),
            format!("[somatic_clinical_impact: \"Tier I - Strong\", for resistance to a drug (1) ({one})]"),
            format!(
                "[somatic_clinical_impact: \"Tier I - Strong\", for diagnosis (2); also Tier III - Unknown, no use given (1) ({many})]"
            ),
            format!("[{oncogenic}]"),
        ]
    );
}

#[test]
fn json_holds_the_statements_as_the_service_sent_them() {
    let shown = ask(&TIERS["results"], &["--json"]);
    let rows: Vec<Value> = shown
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for (row, sent) in rows.iter().zip(TIERS["results"].as_array().unwrap()) {
        assert_eq!(row["clinvar"], sent["clinvar"]);
    }
    assert_eq!(rows.len(), 7);
}

#[test]
fn a_table_has_a_column_for_it_and_keeps_the_others() {
    let shown = ask(&TIERS["results"], &["--tsv"]);
    let rows: Vec<Vec<_>> = shown
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let cells = |name: &str| -> Vec<_> {
        let place = rows[0].iter().position(|column| *column == name).unwrap();
        rows[1..].iter().map(|row| row[place]).collect()
    };
    assert_eq!(
        cells("clinvar.records.classifications")[0],
        "somatic_clinical_impact:Tier I - Strong&oncogenicity:Oncogenic"
    );
    assert_eq!(
        cells("clinvar.records.classifications.statements"),
        [
            "for diagnosis (7), a better outlook (1); also Tier II - Potential, for diagnosis (3)&",
            "for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)&",
            "for a poorer outlook (1)",
            "for response to a drug (3)&",
            "for resistance to a drug (1)",
            "for diagnosis (2); also Tier III - Unknown, no use given (1)",
            "",
        ]
    );
}

#[test]
fn response_and_resistance_never_add_up_and_a_new_word_is_shown() {
    let tier = "Tier I - Strong";
    let said = |kind: Option<&str>, says: Option<&str>| {
        let mut one = json!({"text": tier, "submissions": 2});
        if let Some(kind) = kind {
            one["assertion_type"] = json!(kind);
        }
        if let Some(says) = says {
            one["clinical_significance"] = json!(says);
        }
        one
    };
    for (statements, about) in [
        (
            json!([
                said(Some("therapeutic"), Some("resistance")),
                said(Some("therapeutic"), Some("sensitivity/response"))
            ]),
            ", for resistance to a drug (2), response to a drug (2)",
        ),
        (
            json!([
                said(Some("therapeutic"), Some("reduced sensitivity")),
                said(Some("therapeutic"), None),
                said(Some("prognostic"), None),
                said(Some("diagnostic"), None)
            ]),
            ", for reduced response to a drug (2), therapy (2), outlook (2), diagnosis (2)",
        ),
        (
            json!([
                said(None, None),
                said(Some("therapeutic"), Some("toxicity")),
                said(Some("prevention"), Some("lower risk")),
                said(Some("diagnostic"), Some("excludes diagnosis"))
            ]),
            ", for therapy, toxicity (2), prevention (2), diagnosis, excludes diagnosis (2), no use given (2)",
        ),
        // A service from before the statements says nothing, so neither does the command.
        (Value::Null, ""),
    ] {
        let shown = ask(&made_up(&statements), &[]);
        let line = shown.lines().nth(1).unwrap();
        let wanted = format!(
            "[somatic_clinical_impact: \"{tier}\"{about} (\"no assertion criteria provided\")]"
        );
        assert!(line.ends_with(&wanted), "{line}\n{wanted}");
    }
}

#[test]
fn a_submission_says_its_own_use() {
    let mut rows = made_up(&Value::Null);
    for row in rows.as_array_mut().unwrap() {
        row["clinvar"]["records"][0] = json!({"variant_id": 3_906_852, "submissions": [{
            "submitter": "A laboratory",
            "classifications": [{"kind": "somatic_clinical_impact", "text": "Tier I - Strong", "review_status": "criteria provided, single submitter", "assertion_type": "therapeutic", "clinical_significance": "resistance"}],
            "origins": ["somatic"],
            "conditions": ["Blast phase chronic myelogenous leukemia, BCR-ABL1 positive"]
        }]});
    }
    let answer = |_: &Call| {
        let mut reply = TIERS.clone();
        reply["results"] = rows.clone();
        (200, reply.to_string(), Vec::new())
    };
    let (out, _) = serve(answer, |url| {
        command()
            .args(["--url", url, "annotate", "--fields"])
            .args(["clinvar.records.submissions", "chr11|32392019|C|A"])
            .arg("chr11|32392019|C|T")
            .output()
    })
    .unwrap();
    let shown = String::from_utf8(out.stdout).unwrap();
    assert!(
        shown.contains("[somatic_clinical_impact: \"Tier I - Strong\", for resistance to a drug (\"criteria provided, single submitter\")]"),
        "{shown}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn a_search_says_it_too() {
    let mut reply = super::search::single("BRAF V600E", "GRCh38")["reply"].clone();
    let statements = &TIERS["results"][1]["clinvar"]["records"][0]["classifications"][0];
    let entry = "/changes/0/clinvar/records/0/classifications/1";
    *reply.pointer_mut(entry).unwrap() = statements.clone();
    let answer = |_: &Call| (200, reply.to_string(), Vec::new());
    let run = |format: &[&str]| {
        let (out, _) = serve(answer, |url| {
            let command = &mut command();
            command.args(["--url", url]).args(format);
            command.args(["search", "BRAF V600E"]).output()
        })
        .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let about = "for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)";
    assert!(run(&[]).contains(&format!(
        "somatic_clinical_impact: \"Tier I - Strong\", {about} ("
    )));
    let table = run(&["--tsv"]);
    let rows: Vec<Vec<_>> = table
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let name = "clinvar.records.classifications.statements";
    let place = rows[0].iter().position(|column| *column == name).unwrap();
    assert_eq!(
        [rows[1][place], rows[2][place]],
        [format!("&{about}&").as_str(), ""]
    );
}
