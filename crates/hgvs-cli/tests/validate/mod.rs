use super::command;
use hgvs_loopback::{replay, scripted};
use serde_json::{Value, json};
use std::process::Command;

const MATCH: &str = "NC_000001.11:g.942934G>T";
const WRONG: &str = "NC_000001.11:g.942934A>T";
const ZERO: &str = "NC_000001.11:g.0G>T";

fn validate(args: &[&str]) -> Command {
    let mut cmd = command();
    cmd.args(["--json", "validate"]).args(args);
    cmd
}

fn positive(input: &str, reference: Option<bool>) -> Value {
    json!({"input":input,"assembly":"GRCh38","valid":true,"syntax_ok":true,"reference_ok":reference,"issues":[]})
}

fn invalid() -> Value {
    json!({"input":ZERO,"assembly":"GRCh38","valid":false,"syntax_ok":false,"reference_ok":null,"issues":[{"code":"invalid_input","message":"Check the variant syntax."}]})
}

fn mismatch() -> Value {
    serde_json::from_str(include_str!(
        "../../../../conformance/validate/mismatch.json"
    ))
    .unwrap_or_default()
}

fn single(mut result: Value) -> Value {
    if let Some(fields) = result.as_object_mut() {
        fields.insert("status".into(), "ok".into());
    }
    result
}

#[test]
fn completed_checks() {
    for (input, flags, check, result, code) in [
        (MATCH, &[][..], true, positive(MATCH, Some(true)), 0),
        (WRONG, &["--check-ref"], true, mismatch(), 1),
        (WRONG, &["--no-check-ref"], false, positive(WRONG, None), 0),
        (ZERO, &[], true, invalid(), 1),
    ] {
        let response = single(result);
        let (out, calls) =
            replay(validate(&[input]).args(flags), 200, &response.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].path, "/validate");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variant":input,"check_ref":check})
        );
        assert_eq!(out.status.code(), Some(code));
        assert!(out.stderr.is_empty(), "diagnostic on a completed check");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            response
        );
    }
}

#[test]
fn the_screen_names_the_other_build_only_where_the_service_does() {
    let mut older = mismatch();
    let fields = older.as_object_mut().unwrap();
    fields.remove("matching_assembly");
    fields.remove("matching_name");
    let plain = format!("{WRONG}\tinvalid (reference mismatch)");
    for (result, wanted) in [
        (
            mismatch(),
            format!("{plain}\tthe bases fit GRCh37, perhaps by chance: NC_000001.10:g.942934A>T\n"),
        ),
        (older, format!("{plain}\n")),
    ] {
        let (out, _) = replay(
            command().args(["validate", WRONG]),
            200,
            &single(result).to_string(),
        )
        .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(String::from_utf8(out.stdout).unwrap(), wanted);
    }
}

#[test]
fn quiet_and_refusal() {
    for (input, result, code) in [
        (MATCH, positive(MATCH, Some(true)), 0),
        (WRONG, mismatch(), 1),
    ] {
        let (out, calls) = replay(
            command().args(["validate", input, "-q"]),
            200,
            &single(result).to_string(),
        )
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(code));
        assert!(
            out.stderr.is_empty() && out.stdout.is_empty(),
            "quiet check wrote output"
        );
    }
    let error = json!({"error":{"code":"source_unavailable","message":"Unavailable"}});
    let input = "NC_000001.10:g.942934G>T";
    let (out, calls) = replay(
        &mut validate(&[input, "--assembly", "GRCh37", "--quiet"]),
        422,
        &error.to_string(),
    )
    .unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variant":input,"assembly":"GRCh37","check_ref":true})
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(
        out.stdout.is_empty(),
        "unavailable reference produced an answer"
    );
    assert_eq!(serde_json::from_slice::<Value>(&out.stderr).unwrap(), error);
}

#[test]
fn conflicting_flags_fail_before_network() {
    let (out, calls) = replay(
        &mut validate(&[MATCH, "--check-ref", "--no-check-ref"]),
        200,
        "{}",
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(calls.is_empty(), "conflicting flags made a request");
}

#[test]
fn negatives_are_results_even_in_strict_batches() {
    let inputs = [MATCH, ZERO, WRONG, MATCH];
    let mut rows = [
        positive(MATCH, Some(true)),
        invalid(),
        mismatch(),
        positive(MATCH, Some(true)),
    ]
    .map(single);
    for refused in [false, true] {
        if refused {
            rows[1] = json!({"status":"error","input":ZERO,"error":{"code":"source_unavailable","message":"Unavailable"}});
        }
        let (out, calls) = replay(
            validate(&inputs).arg("--fail-on-item-error"),
            200,
            &super::chunk(&rows).to_string(),
        )
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].path, "/validate");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variants":inputs,"check_ref":true})
        );
        assert_eq!(out.status.code(), Some(i32::from(refused)));
        assert_eq!(
            out.stderr,
            if refused {
                b"{\"failed\":1}\n".as_slice()
            } else {
                b""
            }
        );
        let actual = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(actual, rows);
    }
    rows[1] = json!(["error", {"code":"source_unavailable","message":"Unavailable"}]);
    let (out, _) = replay(
        &mut validate(&inputs),
        200,
        &super::chunk(&rows).to_string(),
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(4));
    rows[1] = crate::damaged(ZERO);
    crate::assert_rows(&out, &rows);
    rows[1] = single(invalid());
    rows.swap(0, 2);
    let (out, _) = replay(
        &mut validate(&inputs),
        200,
        &super::chunk(&rows).to_string(),
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(4));
    rows[0] = crate::damaged(inputs[0]);
    rows[2] = crate::damaged(inputs[2]);
    crate::assert_rows(&out, &rows);
}

#[test]
fn reference_state_is_required_and_consistent() {
    let unchecked = positive(WRONG, None);
    let mut absent = unchecked.clone();
    absent.as_object_mut().unwrap().remove("reference_ok");
    for (mut body, key, value) in [
        (absent, "valid", json!(true)),
        (unchecked.clone(), "reference_ok", json!(true)),
        (unchecked, "syntax_ok", json!(false)),
        (mismatch(), "valid", json!(true)),
        (mismatch(), "observed_ref", json!("A")),
        (mismatch(), "expected_ref", Value::Null),
        (mismatch(), "assembly", json!("GRCh37")),
        (mismatch(), "issues", json!([])),
        (
            mismatch(),
            "issues",
            json!([["reference_mismatch", "Unexpected"]]),
        ),
    ] {
        body[key] = value;
        let mut cmd = validate(&[WRONG]);
        if body["valid"] == true && body["issues"] == json!([]) {
            cmd.arg("--no-check-ref");
        }
        let (out, _) = replay(&mut cmd, 200, &single(body).to_string()).unwrap();
        assert_eq!(out.status.code(), Some(4), "{key}");
        assert!(out.stdout.is_empty(), "contradictory answer escaped");
    }
}

#[test]
fn issue_codes_must_be_strings_in_singles_and_batches() {
    for (input, result, index) in [(ZERO, invalid(), 0), (WRONG, mismatch(), 1)] {
        let code = result["issues"][0]["code"].as_str().unwrap();
        for value in [json!(index), json!({(code): null})] {
            let mut bad = result.clone();
            bad["issues"][0]["code"] = value;
            let batch = super::chunk(&[single(positive(MATCH, Some(true))), single(bad.clone())]);
            for (mut cmd, body) in [
                (validate(&[input]), single(bad)),
                (validate(&[MATCH, input]), batch),
            ] {
                let (out, calls) = replay(&mut cmd, 200, &body.to_string()).unwrap();
                assert_eq!(calls.len(), 1);
                assert_eq!(out.status.code(), Some(4));
                if body.get("results").is_some() {
                    crate::assert_rows(
                        &out,
                        &[single(positive(MATCH, Some(true))), crate::damaged(input)],
                    );
                    continue;
                }
                assert!(out.stdout.is_empty(), "unverified check escaped");
                assert_eq!(
                    serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
                    "invalid_response"
                );
            }
        }
    }
}

#[test]
fn retries_without_an_annotation_profile() {
    let reply = single(positive(MATCH, Some(true))).to_string();
    let mut cmd = validate(&[MATCH]);
    cmd.env("HGVS_MAX_RETRIES", "1");
    let (out, calls) = scripted(&[(503, "busy"), (200, &reply)], |url| {
        cmd.args(["--url", url]).output()
    })
    .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].body, calls[1].body);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn quiet_batch_retains_refusals_and_prioritizes_request_failures() {
    let first = super::chunk(&[single(mismatch())]).to_string();
    let error = json!({"status":"error","input":MATCH,"error":{"code":"source_unavailable","message":"Unavailable"}});
    let refused = json!({"assembly":"GRCh38","results":[error]}).to_string();
    let passed = super::chunk(&[single(positive(MATCH, Some(true)))]).to_string();
    for (status, second, code) in [
        (200, passed.as_str(), 1),
        (200, refused.as_str(), 1),
        (503, "busy", 4),
    ] {
        let mut cmd = validate(&[
            WRONG,
            MATCH,
            "-q",
            "--parallel",
            "1",
            "--batch-size",
            "1",
            "--max-retries",
            "0",
        ]);
        let (out, calls) = scripted(&[(200, &first), (status, second)], |url| {
            cmd.args(["--url", url]).output()
        })
        .unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(out.status.code(), Some(code));
        assert!(out.stdout.is_empty(), "quiet batch emitted a row");
        if second == refused {
            assert_eq!(serde_json::from_slice::<Value>(&out.stderr).unwrap(), error);
        } else if status == 200 {
            assert!(out.stderr.is_empty(), "unexpected diagnostic");
        } else {
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
                "invalid_response"
            );
        }
    }
}

#[test]
fn sdk_distinguishes_unchecked_from_mismatch() {
    use hgvs_sh::{BatchItem, Client, ReferenceCheck, ValidationBatchRequest, ValidationIssue};
    let first = single(mismatch()).to_string();
    let second = super::chunk(&[single(positive(WRONG, None))]).to_string();
    let ((answer, rows), calls) = scripted(&[(200, &first), (200, &second)], |url| {
        let client = Client::new(url).map_err(std::io::Error::other)?;
        let single = client.validate(WRONG);
        let rows = client
            .validate_batch(ValidationBatchRequest::new([WRONG]).check_ref(false))
            .collect::<Result<Vec<_>, _>>();
        Ok((single, rows))
    })
    .unwrap();
    let result = answer.unwrap().result;
    assert_eq!(result.reference_ok, ReferenceCheck::Checked(false));
    assert!(
        matches!(
            result.issues.as_slice(),
            [ValidationIssue::ReferenceMismatch { .. }]
        ),
        "missing mismatch"
    );
    assert!(
        matches!(rows.unwrap().as_slice(),[BatchItem::Ok{result}] if result.reference_ok==ReferenceCheck::Unchecked && result.valid),
        "unchecked result changed"
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({"variants":[WRONG],"check_ref":false})
    );
}
