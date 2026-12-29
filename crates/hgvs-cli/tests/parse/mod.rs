use super::command;
use hgvs_loopback::{replay, scripted};
use serde_json::{Value, json};
use std::process::Command;

const PROTEIN: &str = include_str!("../../../../conformance/parse/protein.json");
const GENOMIC: &str = include_str!("../../../../conformance/parse/genomic.json");
const P: &str = "NP_004324.2:p.(V600E)";
const G: &str = "NC_000001.11:g.942934A>T";
const ZERO: &str = "NC_000001.11:g.0G>T";

fn parse(inputs: &[&str]) -> Command {
    let mut cmd = command();
    cmd.args(["--json", "parse"]).args(inputs);
    cmd
}

fn refusal() -> Value {
    json!({"error":{"code":"invalid_input","message":"Invalid position","details":{"parser_code":"hgvs.position.invalid","span":{"start":15,"end":16}}}})
}

#[test]
fn single() {
    for (input, body) in [(P, PROTEIN), (G, GENOMIC)] {
        let (out, calls) = replay(parse(&[input]).env("HGVS_FIELDS", "names"), 200, body).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].path, "/parse");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variant":input})
        );
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            serde_json::from_str::<Value>(body).unwrap()
        );
    }
    let mut bare: Value = serde_json::from_str(PROTEIN).unwrap();
    bare.as_object_mut().unwrap().remove("accession");
    bare["input"] = json!("p.(V600E)");
    bare["hgvs"] = json!("p.(Val600Glu)");
    let (out, _) = replay(&mut parse(&["p.(V600E)"]), 200, &bare.to_string()).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), bare);
    let (out, _) = replay(command().args(["parse", P]), 200, PROTEIN).unwrap();
    assert_eq!(out.stdout, b"NP_004324.2:p.(Val600Glu)\n");
}

#[test]
fn refusals_keep_parser_code_and_span() {
    let unsupported = json!({"error":{"code":"unsupported_syntax","message":"Unsupported conversion","details":{"parser_code":"hgvs.conversion.unsupported","span":{"start":3,"end":6}}}});
    let arrow = json!({"error":{"code":"invalid_input","message":"Invalid edit","details":{"parser_code":"hgvs.edit.invalid","span":{"start":4,"end":7}}}});
    for (input, body) in [
        (ZERO, refusal()),
        ("g.1con2_3", unsupported),
        ("g.1A→T", arrow),
    ] {
        let (out, calls) = replay(&mut parse(&[input]), 422, &body.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty(), "refusal contaminated stdout");
        assert_eq!(serde_json::from_slice::<Value>(&out.stderr).unwrap(), body);
    }
}

fn row(body: &str) -> Value {
    serde_json::from_str(body).unwrap()
}

#[test]
fn mixed_batch() {
    let inputs = [G, ZERO, P, G];
    let mut error = refusal();
    error["input"] = ZERO.into();
    error["status"] = "error".into();
    let rows = [row(GENOMIC), error, row(PROTEIN), row(GENOMIC)];
    for strict in [false, true] {
        let mut cmd = parse(&inputs);
        if strict {
            cmd.arg("--fail-on-item-error");
        }
        let (out, calls) = replay(&mut cmd, 200, &json!({"results":rows}).to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].path, "/parse");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variants":inputs})
        );
        assert_eq!(out.status.code(), Some(i32::from(strict)));
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap(),
            json!({"failed":1})
        );
        let actual = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(actual, rows);
    }
}

#[test]
fn reject_unverified_results() {
    let reversed = json!({"results":[row(PROTEIN),row(GENOMIC)]}).to_string();
    let (out, _) = replay(&mut parse(&[G]), 200, PROTEIN).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
        "invalid_response"
    );
    let (out, _) = replay(&mut parse(&[G, P]), 200, &reversed).unwrap();
    assert_eq!(out.status.code(), Some(4));
    crate::assert_rows(&out, &[crate::damaged(G), crate::damaged(P)]);
}

#[test]
fn reject_noncanonical_wire_shapes_at_their_own_level() {
    let mut status: Value = serde_json::from_str(GENOMIC).unwrap();
    status["status"] = json!({"ok":null});
    let result = row(GENOMIC);
    let positional = json!([
        result["status"],
        result["input"],
        result["syntax"],
        result["hgvs"],
        result["accession"],
        result["molecule"],
        result["location"],
        result["edit"],
        result["predicted"]
    ]);
    let error =
        json!({"status":"error","input":ZERO,"error":["invalid_input","bad",null,null,null]});
    for (mut cmd, body) in [
        (parse(&[G]), status),
        (parse(&[P, G]), json!([[row(PROTEIN), row(GENOMIC)]])),
        (parse(&[P, G]), json!({"results":[row(PROTEIN),positional]})),
        (parse(&[P, ZERO]), json!({"results":[row(PROTEIN),error]})),
    ] {
        let (out, calls) = replay(&mut cmd, 200, &body.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(4));
        if let Some(rows) = body.get("results") {
            let second = if rows[1].is_array() { G } else { ZERO };
            crate::assert_rows(&out, &[row(PROTEIN), crate::damaged(second)]);
            continue;
        }
        assert!(out.stdout.is_empty(), "malformed chunk escaped");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
            "invalid_response"
        );
    }
}

#[test]
fn stop_after_interrupted_chunk() {
    let initial = json!({"results":[row(PROTEIN)]}).to_string();
    let mut cmd = parse(&[P, G, P]);
    cmd.args(["--parallel", "1", "--batch-size", "1", "--max-retries", "0"]);
    let (out, calls) = scripted(&[(200, &initial), (503, "down")], |url| {
        cmd.args(["--url", url]).output()
    })
    .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        row(PROTEIN)
    );
}

#[test]
fn sdk_preserves_structure_and_rejects_missing_or_malformed_fields() {
    use hgvs_sh::Client;
    let batch = json!({"results":[row(PROTEIN),row(GENOMIC)]}).to_string();
    let ((single, rows), calls) = scripted(&[(200, PROTEIN), (200, &batch)], |url| {
        let client = Client::new(url).map_err(std::io::Error::other)?;
        let one = client.parse(P);
        let many = client.parse_batch([P, G]).collect::<Result<Vec<_>, _>>();
        Ok((one, many))
    })
    .unwrap();
    assert_eq!(calls.len(), 2);
    let result = single.unwrap().result;
    assert!(
        result.location.is_none(),
        "protein site belongs in the edit"
    );
    assert_eq!(result.edit["substitution"]["site"]["position"], 600);
    assert_eq!(
        serde_json::to_value(rows.unwrap()).unwrap(),
        json!([row(PROTEIN), row(GENOMIC)])
    );

    for (key, value) in [
        ("status", json!("error")),
        ("edit", json!({})),
        ("location", json!(1)),
        ("predicted", Value::Null),
    ] {
        let mut bad: Value = serde_json::from_str(GENOMIC).unwrap();
        bad[key] = value;
        let (reply, calls) = scripted(&[(200, &bad.to_string())], |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            Ok(client.parse(G))
        })
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(reply.unwrap_err().code(), "invalid_response");
    }
}
