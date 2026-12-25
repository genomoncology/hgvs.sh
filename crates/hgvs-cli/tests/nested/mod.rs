use super::{REQUEST, RESPONSE, command, run};
use hgvs_loopback::{replay, scripted};
use hgvs_sh::{AnnotationRequest, BatchRequest, Client, NamePrediction};
use serde_json::{Value, json};

fn sample_name(protein: Value) -> Value {
    json!({
        "transcript": "NM_999999999.1",
        "catalog": "refseq",
        "gene": "SYNGENE",
        "strand": "+",
        "canonical": true,
        "label": "mane_select",
        "hgvs_c": "NM_999999999.1:c.4G>A",
        "protein": protein,
        "location": {"region": "exon", "number": 1, "total": 1}
    })
}

fn nested_replies(
    example: &Value,
    variant: &str,
    field: &str,
    key: &str,
    value: &Value,
) -> (Value, Value) {
    let make_row = |v: &Value| {
        let mut row = json!({
            "status": "ok",
            "input": variant,
            "hgvs_g": example["hgvs_g"],
            (key): v
        });
        if key == "names" {
            row["names_available"] = json!(1);
        }
        row
    };
    let mut single = make_row(value);
    single["assembly"] = json!("GRCh38");
    single["releases"] = json!({(field): "synthetic"});
    let mut batch = json!({
        "assembly": "GRCh38",
        "releases": {(field): "synthetic"},
        "results": [make_row(&example[key]), make_row(value)]
    });
    if key == "names" {
        single["canonical_set"] = json!("mane");
        batch["canonical_set"] = json!("mane");
    }
    (single, batch)
}

#[test]
fn verify_nested_shapes_before_releasing_single_or_batch_annotations() {
    let example: Value = serde_json::from_str(RESPONSE).unwrap();
    let variant = example["input"].as_str().unwrap();
    let good_name = example["names"][0].clone();
    let bad_protein_array = sample_name(json!(["known", "NP_999999999.1:p.(Ala2Thr)"]));
    for (field, key, value, valid) in [
        ("names", "names", json!([good_name.clone()]), true),
        ("clinvar", "clinvar", json!({"status": "no_match"}), true),
        ("names", "names", json!([bad_protein_array]), false),
        (
            "clinvar",
            "clinvar",
            json!({"status": {"no_match": null}}),
            false,
        ),
    ] {
        let request = AnnotationRequest::new(variant)
            .assembly("GRCh38")
            .fields([field]);
        let (single_reply, batch_reply) = nested_replies(&example, variant, field, key, &value);
        let single = single_reply.to_string();
        let batch = batch_reply.to_string();
        let out = run(&serde_json::to_value(&request).unwrap(), 200, &single).unwrap();
        let mut cmd = command();
        cmd.args(["--json", "annotate", variant, variant, "--fields", field]);
        let (many, calls) = replay(&mut cmd, 200, &batch).unwrap();
        assert_eq!(calls.len(), 1);
        let ((one, items), calls) = scripted(&[(200, &single), (200, &batch)], |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let one = client.annotate(request.clone());
            let items = client
                .annotate_batch(BatchRequest::new([variant, variant]).fields([field]))
                .collect::<Vec<_>>();
            Ok((one, items))
        })
        .unwrap();
        assert_eq!(calls.len(), 2);
        if valid {
            assert!(
                out.status.success() && many.status.success(),
                "valid {field} rejected"
            );
            assert_eq!(serde_json::to_value(one.unwrap()).unwrap(), single_reply);
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stdout).unwrap(),
                single_reply
            );
            assert_eq!(
                items
                    .into_iter()
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap()
                    .len(),
                2
            );
        } else {
            assert_eq!((out.status.code(), many.status.code()), (Some(4), Some(4)));
            for output in [out, many] {
                assert!(
                    output.stdout.is_empty(),
                    "unverified annotation was printed"
                );
                assert_eq!(
                    serde_json::from_slice::<Value>(&output.stderr).unwrap()["error"]["code"],
                    "invalid_response"
                );
            }
            assert_eq!(one.unwrap_err().body.error.code, "invalid_response");
            assert_eq!(
                items.len(),
                1,
                "a malformed chunk must yield only the failure"
            );
            assert_eq!(
                items[0].as_ref().unwrap_err().body.error.code,
                "invalid_response"
            );
        }
    }
}

#[test]
fn three_way_protein_prediction_beside_clinvar_in_text_and_json() {
    let variant = "NM_999999999.1:c.4G>A";
    let expected: Value = serde_json::from_str(REQUEST).unwrap();
    let cases = [
        (
            json!({"prediction": "known", "hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}),
            "NP_999999999.1:p.(Ala2Thr)",
        ),
        (
            json!({"prediction": "unknown", "hgvs_p": "NP_999999999.1:p.?"}),
            "NP_999999999.1:p.?",
        ),
        (
            json!({"prediction": "unknown", "hgvs_p": "NP_999999999.1:p.(Met1?)"}),
            "NP_999999999.1:p.(Met1?)",
        ),
        (json!({"prediction": "absent"}), "no protein prediction"),
    ];
    for (protein, text_protein) in &cases {
        let reply = json!({
            "status": "ok",
            "assembly": "GRCh38",
            "canonical_set": "mane",
            "releases": {"names": "synthetic", "clinvar": "synthetic"},
            "input": variant,
            "hgvs_g": "NC_000007.14:g.140753336A>T",
            "names": [sample_name(protein.clone())],
            "names_available": 1,
            "clinvar": {"records": [{"variant_id": 900000001, "classifications": []}]}
        });
        let out = run(&expected, 200, &reply.to_string()).unwrap();
        assert_eq!(out.status.code(), Some(0), "JSON failed for {protein}");
        assert!(out.stderr.is_empty(), "unexpected JSON stderr");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);

        let mut cmd = command();
        cmd.args(["annotate", variant]);
        let (text_out, calls) = replay(&mut cmd, 200, &reply.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(text_out.status.code(), Some(0));
        let text = String::from_utf8(text_out.stdout).unwrap();
        assert!(!text.contains("no protein effect"));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!((lines.len(), lines[0]), (3, "ClinVar synthetic"));
        assert!(lines[1].contains(text_protein));
        assert!(lines[2].contains("ClinVar 900000001"));
    }
}

#[test]
fn reject_malformed_protein_predictions() {
    let variant = "NM_999999999.1:c.4G>A";
    let expected: Value = serde_json::from_str(REQUEST).unwrap();
    let valid_row = json!({
        "status": "ok",
        "input": variant,
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "names": [sample_name(json!({"prediction": "known", "hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}))],
        "names_available": 1,
        "clinvar": {"records": [{"variant_id": 900000001, "classifications": []}]}
    });
    for bad_protein in [
        json!({"hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}),
        json!({"prediction": "absent", "hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}),
        json!({"prediction": "absent", "hgvs_p": null}),
        json!({"prediction": "known"}),
        json!({"prediction": "known", "hgvs_p": null}),
        json!({"prediction": "known", "hgvs_p": "NP_999999999.1:p.?"}),
        json!({"prediction": "known", "hgvs_p": "p.(Ala2Thr)"}),
        json!({"prediction": "known", "hgvs_p": "NP_999999999.1:p.(Ala2Thr\u{1b})"}),
        json!({"prediction": "unknown"}),
        json!({"prediction": "unknown", "hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}),
        json!({"prediction": "unknown", "hgvs_p": "NP_999999999.1:p.(Met1Val)"}),
        json!(["known", "NP_999999999.1:p.(Ala2Thr)"]),
        json!({"prediction": 0, "hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}),
    ] {
        let single = json!({
            "status": "ok",
            "assembly": "GRCh38",
            "canonical_set": "mane",
            "releases": {"names": "synthetic", "clinvar": "synthetic"},
            "input": variant,
            "hgvs_g": "NC_000007.14:g.140753336A>T",
            "names": [sample_name(bad_protein.clone())],
            "names_available": 1,
            "clinvar": {"records": [{"variant_id": 900000001, "classifications": []}]}
        });
        let out = run(&expected, 200, &single.to_string()).unwrap();
        assert_eq!(out.status.code(), Some(4), "accepted {bad_protein}");
        assert!(out.stdout.is_empty(), "malformed protein escaped stdout");

        let batch = json!({
            "assembly": "GRCh38",
            "canonical_set": "mane",
            "releases": {"names": "synthetic", "clinvar": "synthetic"},
            "results": [
                valid_row,
                {
                    "status": "ok",
                    "input": variant,
                    "hgvs_g": "NC_000007.14:g.140753336A>T",
                    "names": [sample_name(bad_protein.clone())],
                    "names_available": 1,
                    "clinvar": {"records": [{"variant_id": 900000001, "classifications": []}]}
                }
            ]
        });
        let mut cmd = command();
        cmd.args(["--json", "annotate", variant, variant]);
        let (many, calls) = replay(&mut cmd, 200, &batch.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(many.status.code(), Some(4), "batch accepted {bad_protein}");
        assert!(
            many.stdout.is_empty(),
            "malformed batch chunk escaped stdout"
        );
    }
}

#[test]
fn sdk_exposes_three_way_protein_predictions_and_canonical_helper() {
    let variant = "NM_999999999.1:c.4G>A";
    let request = AnnotationRequest::new(variant);
    let make = |protein: Value| {
        json!({
            "status": "ok",
            "assembly": "GRCh38",
            "canonical_set": "mane",
            "releases": {"names": "synthetic", "clinvar": "synthetic"},
            "input": variant,
            "hgvs_g": "NC_000007.14:g.140753336A>T",
            "names": [sample_name(protein)],
            "names_available": 1,
            "clinvar": {"records": [{"variant_id": 900000001, "classifications": []}]}
        })
        .to_string()
    };
    let known = make(json!({"prediction": "known", "hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}));
    let unknown = make(json!({"prediction": "unknown", "hgvs_p": "NP_999999999.1:p.?"}));
    let absent = make(json!({"prediction": "absent"}));
    let (answers, calls) = scripted(&[(200, &known), (200, &unknown), (200, &absent)], |url| {
        let client = Client::new(url).map_err(std::io::Error::other)?;
        Ok([
            client.annotate(request.clone()),
            client.annotate(request.clone()),
            client.annotate(request.clone()),
        ])
    })
    .unwrap();
    assert_eq!(calls.len(), 3);
    let predictions: Vec<_> = answers
        .into_iter()
        .map(|reply| {
            let answer = reply.unwrap();
            let protein = answer.canonical().unwrap().protein.as_ref().unwrap();
            (protein.prediction, protein.hgvs_p.clone())
        })
        .collect();
    assert_eq!(
        predictions,
        vec![
            (
                NamePrediction::Known,
                Some("NP_999999999.1:p.(Ala2Thr)".to_owned())
            ),
            (
                NamePrediction::Unknown,
                Some("NP_999999999.1:p.?".to_owned())
            ),
            (NamePrediction::Absent, None),
        ]
    );
}
