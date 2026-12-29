//! One HTTP call per chunk. Changing placement leaves the service's canonical key intact.

use super::command;
use hgvs_loopback::replay;
use serde_json::{Value, json};
use std::process::Command;

const START: &str = "NC_000001.11:g.12722688_12722689delTT";
const LEFT: &str = "NC_000001.11:g.12722683_12722684del";
const RIGHT: &str = "NC_000001.11:g.12722695_12722696del";
const WRONG: &str = "NC_000001.11:g.12722683_12722684delAA";

fn normalize(args: &[&str]) -> Command {
    let mut cmd = command();
    cmd.args(["--json", "normalize"]).args(args);
    cmd
}

fn deletion(input: &str, hgvs_g: &str, shift: &str, moved: i64) -> Value {
    json!({"status":"ok","input":input,"assembly":"GRCh38","hgvs_g":hgvs_g,"shift":shift,
 "allele_key":{"chrom":"1","pos":12722695,"ref":"TT","alt":""},"edit_kind":"del",
 "moved_by":moved,"left_bound":12722683,"right_bound":12722695})
}

fn mismatch() -> Value {
    json!({"code":"reference_mismatch","message":"Reference mismatch","details":{"expected_ref":"AA","observed_ref":"TT"}})
}

#[test]
fn directional_placements() {
    for (input, flags, shift, hgvs_g, movement) in [
        (START, &[][..], "3prime", RIGHT, 7),
        (START, &["--shift", "5prime"], "5prime", LEFT, -5),
        (RIGHT, &["--shift", "3prime"], "3prime", RIGHT, 0),
        (LEFT, &["--shift", "5prime"], "5prime", LEFT, 0),
    ] {
        let answer = deletion(input, hgvs_g, shift, movement);
        let (out, calls) =
            replay(normalize(&[input]).args(flags), 200, &answer.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].path, "/normalize");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variant":input,"shift":shift})
        );
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            answer
        );
    }
    let reply = deletion(START, RIGHT, "3prime", 7);
    let (out, _) = replay(
        command().args(["normalize", START]),
        200,
        &reply.to_string(),
    )
    .unwrap();
    assert_eq!(out.stdout, format!("{RIGHT}\n").as_bytes());
}

#[test]
fn invalid_shift_and_refusals() {
    let (out, calls) = replay(&mut normalize(&[START, "--shift", "left"]), 200, "{}").unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(calls.is_empty(), "sent invalid shift");
    for (input, assembly, error) in [
        (WRONG, "GRCh38", mismatch()),
        (
            START,
            "GRCh37",
            json!({"code":"source_unavailable","message":"No assembly"}),
        ),
    ] {
        let response = json!({"error":error});
        let (out, calls) = replay(
            &mut normalize(&[input, "--assembly", assembly]),
            422,
            &response.to_string(),
        )
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variant":input,"assembly":assembly,"shift":"3prime"})
        );
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty(), "refused input produced an answer");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap(),
            response
        );
    }
}

#[test]
fn duplicate_around_refusal() {
    let inputs = [START, WRONG, LEFT, START];
    let ok = |input, moved| deletion(input, RIGHT, "3prime", moved);
    let mut rows = [
        ok(START, 7),
        json!({"status":"error","input":WRONG,"error":mismatch()}),
        ok(LEFT, 12),
        ok(START, 7),
    ];
    let (out, calls) = replay(
        &mut normalize(&inputs),
        200,
        &super::chunk(&rows).to_string(),
    )
    .unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].path, "/normalize");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":inputs,"shift":"3prime"})
    );
    assert_eq!(out.status.code(), Some(0));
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
    rows.swap(0, 2);
    let (out, _) = replay(
        &mut normalize(&inputs),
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
fn reject_malformed_responses() {
    for (field, value) in [
        ("input", json!(LEFT)),
        ("assembly", json!("GRCh37")),
        ("shift", json!("5prime")),
        ("shift", json!(0)),
        ("shift", json!({"3prime":null})),
        ("edit_kind", json!(1)),
        ("edit_kind", json!("Del")),
        ("hgvs_g", json!("")),
        ("moved_by", json!(-1)),
        ("moved_by", json!(13)),
        ("left_bound", json!(12722696)),
        ("allele_key", json!(["1", 12722695, "TT", ""])),
        (
            "allele_key",
            json!({"chrom":"1","pos":12722683,"ref":"TT","alt":""}),
        ),
        (
            "allele_key",
            json!({"chrom":"chr1","pos":12722695,"ref":"TT","alt":""}),
        ),
    ] {
        let mut body = deletion(START, RIGHT, "3prime", 7);
        body[field] = value;
        let (out, calls) = replay(&mut normalize(&[START]), 200, &body.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(4), "{field}");
        assert!(out.stdout.is_empty(), "malformed response escaped");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
            "invalid_response"
        );
    }
}

#[test]
fn reject_inconsistent_keys_before_emitting_a_chunk() {
    let good = deletion(START, RIGHT, "3prime", 7);
    for (kind, chrom, reference, alt) in [
        ("del", "1", "", ""),
        ("del", "1", "", "TT"),
        ("del", " 1 ", "TT", ""),
        ("ins", "1", "TT", ""),
        ("dup", "1", "TT", ""),
        ("sub", "1", "G", "T"),
    ] {
        let mut bad = good.clone();
        bad["edit_kind"] = json!(kind);
        bad["allele_key"] = json!({"chrom":chrom,"pos":12722695,"ref":reference,"alt":alt});
        let reply = super::chunk(&[good.clone(), bad]);
        let (out, calls) =
            replay(&mut normalize(&[START, START]), 200, &reply.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(4), "{kind}");
        crate::assert_rows(&out, &[good.clone(), crate::damaged(START)]);
    }
}

#[test]
fn fixed_edits_and_insertion_keys_keep_their_spelling() {
    for (input, kind, reference, alt, left) in [
        ("NC_000001.11:g.942934G>T", "sub", "G", "T", 942934),
        ("NC_000001.11:g.942934=", "identity", "G", "G", 942934),
        ("NC_000001.11:g.942934dup", "dup", "", "G", 942933),
        ("NC_000001.11:g.942934_942935insT", "ins", "", "T", 942934),
    ] {
        let reply = json!({"status":"ok","input":input,"assembly":"GRCh38",
            "hgvs_g":input,"shift":"3prime","edit_kind":kind,
            "allele_key":{"chrom":"1","pos":942934,"ref":reference,"alt":alt},
            "left_bound":left,"right_bound":942934,"moved_by":0});
        let (out, calls) = replay(&mut normalize(&[input]), 200, &reply.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(0), "{kind}");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
    }
}

#[test]
fn sdk_preserves_insertions_and_signed_movement() {
    use hgvs_sh::{BatchItem, Client, EditKind, NormalizeBatchRequest, NormalizeRequest, Shift};
    let input = "NC_000001.11:g.1_2insT";
    let inserted = json!({"status":"ok","input":input,"assembly":"GRCh38","hgvs_g":input,"shift":"5prime","edit_kind":"ins",
        "allele_key":{"chrom":"1","pos":1,"ref":"","alt":"T"},"left_bound":1,"right_bound":1,"moved_by":0});
    let first = deletion(RIGHT, LEFT, "5prime", -12);
    let batch = super::chunk(&[inserted]);
    let ((one, rows), calls) = hgvs_loopback::scripted(
        &[(200, &first.to_string()), (200, &batch.to_string())],
        |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let single = client.normalize(NormalizeRequest::new(RIGHT).shift(Shift::FivePrime));
            let rows = client
                .normalize_batch(NormalizeBatchRequest::new([input]).shift(Shift::FivePrime))
                .collect::<Result<Vec<_>, _>>();
            Ok((single, rows))
        },
    )
    .unwrap();
    let result = one.unwrap().result;
    assert_eq!(result.edit_kind, EditKind::Deletion);
    assert_eq!(result.moved_by, -12);
    assert_eq!(result.allele_key.alt, "");
    assert!(
        matches!(rows.unwrap().as_slice(),[BatchItem::Ok{result}] if result.allele_key.reference.is_empty() && result.edit_kind==EditKind::Insertion),
        "insertion was lost"
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({"variants":[input],"shift":"5prime"})
    );
}

#[test]
fn buffered_batch_requires_literal_tags_and_named_keys() {
    for (field, value) in [
        ("shift", json!(0)),
        ("edit_kind", json!(1)),
        ("allele_key", json!(["1", 12722695, "TT", ""])),
    ] {
        let good = deletion(START, RIGHT, "3prime", 7);
        let mut bad = good.clone();
        bad[field] = value;
        let reply = super::chunk(&[good.clone(), bad]);
        let (out, _) = replay(&mut normalize(&[START, START]), 200, &reply.to_string()).unwrap();
        assert_eq!(out.status.code(), Some(4), "{field}");
        crate::assert_rows(&out, &[good.clone(), crate::damaged(START)]);
    }
}
