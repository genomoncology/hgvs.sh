//! A record can lack classifications. A classification can have null text.

use super::{REQUEST, RESPONSE, command, run, single};
use hgvs_loopback::{replay, scripted};
use hgvs_sh::{AnnotationRequest, BatchRequest, Client};
use serde_json::{Value, json};

const FIELD: &str = "clinvar.records.classifications";
const CONFIG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/profiles/hgvs/config.toml"
);

fn records() -> Value {
    json!({"records":[
        {
            "variant_id": 123,
            "classifications": [
                {"kind": "germline", "text": "one; two", "review_status": "criteria provided"},
                {"kind": "oncogenicity", "text": null},
                {"kind": "somatic_clinical_impact", "text": "three"}
            ]
        },
        {"variant_id": 125, "classifications": []}
    ]})
}

fn request() -> Value {
    json!({"variant":"test","assembly":"GRCh38","transcripts":"canonical","fields":[FIELD]})
}

fn single_result(input: &str, record: Value) -> Value {
    json!({
        "status": "ok",
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "input": input,
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "clinvar": record
    })
}

fn batch_row(input: &str, record: Value) -> Value {
    json!({
        "status": "ok",
        "input": input,
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "clinvar": record
    })
}

#[test]
fn explicit_fields_keep_provenance_once() {
    let mut req: Value = serde_json::from_str(REQUEST).unwrap();
    let answer: Value = serde_json::from_str(RESPONSE).unwrap();
    for fields in [
        json!(["names", FIELD]),
        json!(["names", "clinvar.records.variant_id", FIELD]),
    ] {
        req["fields"] = fields;
        let out = run(&req, 200, &answer.to_string()).unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            answer
        );
    }
}

#[test]
fn saved_profile_and_sdk_keep_order_through_a_refusal() {
    let inputs = ["test", "bad", "none", "test"];
    let hit_row = batch_row("test", records());
    let none_row = batch_row("none", json!({"status": "no_match"}));
    let batch_reply = json!({
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "results": [
            hit_row,
            {"status": "error", "input": "bad", "error": {"code": "invalid_input", "message": "Invalid position"}},
            none_row,
            hit_row
        ]
    });
    let batch = batch_reply.to_string();
    let expected = json!({
        "variants": inputs,
        "transcripts": "canonical",
        "fields": [FIELD]
    });
    let mut cmd = command();
    cmd.args([
        "--config",
        CONFIG,
        "--profile",
        "germline",
        "--json",
        "annotate",
    ])
    .args(inputs);
    let (out, calls) = replay(&mut cmd, 200, &batch).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        expected
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stderr, b"{\"failed\":1}\n");
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        lines,
        vec![
            single_result("test", records()),
            json!({"status": "error", "input": "bad", "error": {"code": "invalid_input", "message": "Invalid position"}}),
            single_result("none", json!({"status": "no_match"})),
            single_result("test", records()),
        ]
    );

    let single_reply = single_result("test", records());
    let ((one, many), calls) =
        scripted(&[(200, &single_reply.to_string()), (200, &batch)], |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let one = client.annotate(AnnotationRequest::new("test").fields([FIELD]));
            let many = client
                .annotate_batch(BatchRequest::new(inputs).fields([FIELD]))
                .collect::<Result<Vec<_>, _>>();
            Ok((one, many))
        })
        .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variant":"test","transcripts":"canonical","fields":[FIELD]})
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        expected
    );
    assert_eq!(serde_json::to_value(one.unwrap()).unwrap(), single_reply);
    assert_eq!(serde_json::to_value(many.unwrap()).unwrap(), json!(lines));
}

#[test]
fn refuse_wrong_shape_selection_and_identity() {
    let entry = json!({"variant_id": 123, "classifications": []});
    let mut wrong_assembly = single_result("test", records());
    wrong_assembly["assembly"] = "GRCh37".into();
    let mut extra = single_result("test", records());
    extra["names"] = Value::Null;
    let mut cases = vec![
        (request(), wrong_assembly),
        (request(), extra),
        (single(), single_result("test", records())),
    ];
    for value in [
        json!({"variant_id": 123}),
        json!({"records": []}),
        json!({"records": [entry, entry]}),
        json!({"records": [entry, {"variant_id": 122, "classifications": []}]}),
        json!({"records": [{"variant_id": 0, "classifications": []}]}),
        json!({"records": [{"variant_id": 123}]}),
        json!({"records": [{"variant_id": 123, "classifications": null}]}),
        json!({"records": [{"variant_id": 123, "classifications": [2]}]}),
        json!({"records": [[123, []]]}),
        json!([[entry]]),
    ] {
        cases.push((request(), single_result("test", value)));
    }
    for (req, answer) in cases {
        let out = run(&req, 200, &answer.to_string()).unwrap();
        assert_eq!(out.status.code(), Some(4), "{answer}");
        assert!(out.stdout.is_empty(), "unverified record escaped");
    }
}

#[test]
fn terminal_escapes_controls_and_json_preserves_text() {
    let mut answer = single_result("test", records());
    answer["clinvar"]["records"][0]["classifications"][0]["kind"] = "germ\u{1b}[31mline".into();
    answer["clinvar"]["records"][0]["classifications"][0]["text"] = "line\n\u{1b}[2J\u{9b}".into();
    let out = run(&request(), 200, &answer.to_string()).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        answer
    );
    let mut cmd = command();
    cmd.args(["annotate", "test", "--fields", FIELD]);
    let (out, calls) = replay(&mut cmd, 200, &answer.to_string()).unwrap();
    assert_eq!(calls.len(), 1);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        text,
        concat!(
            "ClinVar example\n",
            "test\tClinVar 123\t[germ\\u{1b}[31mline: \"line\\n\\u{1b}[2J\\u{9b}\" (\"criteria provided\"), oncogenicity: null, somatic_clinical_impact: \"three\"]\n",
            "test\tClinVar 125\t[]\n",
        )
    );
}

#[test]
fn raw_sdk_rejects_invalid_fields_before_sending_any_input() {
    for fields in [
        vec!["clinvar.unknown"],
        vec![FIELD, FIELD],
        vec![""],
        vec![],
    ] {
        let ((one, many), calls) = scripted(&[(200, "{}"), (200, "{}")], |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let one = client.annotate(AnnotationRequest::new("test").fields(&fields));
            let many = client
                .annotate_batch(BatchRequest::new(["test", "other"]).fields(&fields))
                .collect::<Result<Vec<_>, _>>();
            Ok((one, many))
        })
        .unwrap();

        assert_eq!(one.unwrap_err().code(), "invalid_config");
        assert_eq!(many.unwrap_err().code(), "invalid_config");
        assert_eq!(
            calls.len(),
            2 * usize::from(fields.contains(&"clinvar.unknown"))
        );
        assert!(calls.iter().all(|call| call.path == "/info"));
    }
}

#[test]
fn refuse_only_the_hit_lacking_requested_classifications() {
    let body = json!({
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "results": [
            batch_row("one", records()),
            batch_row("two", json!({"records": [{"variant_id": 123}]}))
        ]
    });
    let mut cmd = command();
    cmd.args(["--json", "annotate", "one", "two", "--fields", FIELD]);
    let (out, calls) = replay(&mut cmd, 200, &body.to_string()).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(out.status.code(), Some(4));
    crate::assert_rows(&out, &[crate::first_answer(&body), crate::damaged("two")]);
}
