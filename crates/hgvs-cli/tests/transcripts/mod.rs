//! Catalog order and per-transcript mapping outcomes survive the installed command.

mod selection;

use super::{chunk, command};
use hgvs_loopback::replay;
use serde_json::{Value, json};
use std::process::Command;

const OVERLAP: &str = "NC_000001.11:g.2000000C>T";
const NONCODING: &str = "NC_000001.11:g.2577208A>T";
const EMPTY: &str = "NC_000001.11:g.110001A>T";
const WRONG: &str = "NC_000001.11:g.2000000A>T";

fn transcripts(args: &[&str]) -> Command {
    let mut cmd = command();
    cmd.args(["--json", "transcripts"]).args(args);
    cmd
}

fn overlap() -> Value {
    serde_json::from_str(include_str!(
        "../../../../conformance/transcripts/overlap.json"
    ))
    .unwrap()
}

fn empty() -> Value {
    json!({"status":"ok","input":EMPTY,"assembly":"GRCh38","canonical_set":"mane","releases":{"names":"2026-12-23"},
    "hgvs_g":EMPTY,"names_available":0,"names":[]})
}

fn noncoding() -> Value {
    let mut record: Value = serde_json::from_str(include_str!(
        "../../../../conformance/annotate/non-overlapping-list.json"
    ))
    .unwrap();
    record["names"].as_array_mut().unwrap().truncate(1);
    let name = record["names"][0].as_object_mut().unwrap();
    // This operation doesn't say what a change does.
    for field in ["protein", "consequence", "so_terms"] {
        name.remove(field);
    }
    record
}

fn refuse_placement(name: &mut Value) {
    let fields = name.as_object_mut().unwrap();
    fields.remove("hgvs_c");
    fields.remove("location");
    name["error"] = json!({"code":"mapping_failed","message":"Could not place the input.","details":{"reason":"unmapped"}});
}

#[test]
fn catalog_order_and_empty_answer() {
    let mut partial = overlap();
    refuse_placement(&mut partial["names"][0]);
    partial["names"][1]
        .as_object_mut()
        .unwrap()
        .remove("location");
    for (input, reply) in [
        (OVERLAP, overlap()),
        (NONCODING, noncoding()),
        (EMPTY, empty()),
        (OVERLAP, partial),
    ] {
        let (out, calls) = replay(&mut transcripts(&[input]), 200, &reply.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].path, "/transcripts");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variant":input})
        );
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
    }
}

#[test]
fn unavailable_catalog_is_a_refusal() {
    let error = json!({"error":{"code":"source_unavailable","message":"Catalog unavailable."}});
    for assembly in ["GRCh38", "GRCh37"] {
        let (out, calls) = replay(
            &mut transcripts(&[OVERLAP, "--assembly", assembly]),
            422,
            &error.to_string(),
        )
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variant":OVERLAP,"assembly":assembly})
        );
        assert_eq!(out.status.code(), Some(1));
        assert!(
            out.stdout.is_empty(),
            "missing source became an empty result"
        );
        assert_eq!(serde_json::from_slice::<Value>(&out.stderr).unwrap(), error);
    }
}

#[test]
fn duplicate_and_empty_across_a_refusal() {
    let inputs = [NONCODING, WRONG, EMPTY, NONCODING];
    let mut rows = [
        noncoding(),
        json!({"status":"error","input":WRONG,"error":{"code":"reference_mismatch","message":"Wrong base","details":{"expected_ref":"A","observed_ref":"C"}}}),
        empty(),
        noncoding(),
    ];
    let (out, calls) = replay(&mut transcripts(&inputs), 200, &chunk(&rows).to_string()).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].path, "/transcripts");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":inputs})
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
    let (out, _) = replay(&mut transcripts(&inputs), 200, &chunk(&rows).to_string()).unwrap();
    assert_eq!(out.status.code(), Some(4));
    rows[0] = crate::damaged(inputs[0]);
    rows[2] = crate::damaged(inputs[2]);
    crate::assert_rows(&out, &rows);
}

#[test]
fn rejects_inconsistent_or_positional_fields() {
    for (pointer, bad) in [
        ("/input", json!(EMPTY)),
        ("/assembly", json!("GRCh37")),
        ("/canonical_set", json!("")),
        ("/releases/names", json!("")),
        ("/names/0/catalog", json!("")),
        ("/names/0/strand", json!(1)),
        ("/names/0/mane_ensembl", Value::Null),
        (
            "/names/0",
            json!(["NM_001304360.1", "refseq", "CFAP74", "-", false]),
        ),
        ("/names/0/location", json!(["intron", 1, 38])),
        ("/names/0/location", json!({"number":1})),
        ("/names/1/hgvs_c", json!("NM_001304360.2:c.-20+3701G>A")),
        ("/names/0/location/region", json!(1)),
        ("/names/0/location/number", json!(0)),
        ("/names/0/location/number", json!(39)),
        ("/names/1/canonical", json!(true)),
        ("/names/0/label", json!(0)),
        ("/names/0/label", Value::Null),
        ("/names/1/transcript", json!("NM_001304360")),
        ("/names/1/transcript", json!(0)),
        ("/names/1/transcript", json!(["NM_001304360.2"])),
        ("/names/0/error", json!(["unmapped", "Unknown"])),
    ] {
        let mut reply = overlap();
        if pointer.ends_with("/error") {
            refuse_placement(&mut reply["names"][0]);
        }
        *reply.pointer_mut(pointer).unwrap() = bad;
        let (out, calls) = replay(&mut transcripts(&[OVERLAP]), 200, &reply.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(4), "{pointer}");
        assert!(out.stdout.is_empty(), "malformed transcript escaped");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
            "invalid_response"
        );
    }
}

#[test]
fn sdk_keeps_individual_failures_and_catalog_metadata() {
    use hgvs_sh::{Client, Region, Strand};
    let mut single = overlap();
    refuse_placement(&mut single["names"][0]);
    let batch = chunk(&[noncoding()]);
    let ((one, rows), calls) = hgvs_loopback::scripted(
        &[(200, &single.to_string()), (200, &batch.to_string())],
        |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let answer = client.transcripts(OVERLAP);
            let rows = client
                .transcripts_batch([NONCODING])
                .collect::<Result<Vec<_>, _>>();
            Ok((answer, rows))
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2);
    let hits = one.unwrap().result.names.unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].error.as_ref().unwrap().code, "mapping_failed");
    assert_eq!(hits[1].strand, Some(Strand::Minus));
    assert_eq!(
        hits[1].location.as_ref().unwrap().region,
        Some(Region::Intron)
    );
    assert_eq!(
        serde_json::to_value(rows.unwrap()).unwrap(),
        json!([noncoding()])
    );
}
