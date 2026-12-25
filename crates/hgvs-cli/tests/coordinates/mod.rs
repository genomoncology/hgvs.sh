//! Installed mapping commands preserve service decisions, including unresolved choices.

mod protein;

use super::command;
use hgvs_loopback::replay;
use serde_json::{Value, json};
use std::process::Output;

const G: &str = "NC_000007.14:g.140753336A>T";
const C: &str = "NM_004333.6:c.1799T>A";
const ALT: &str = "NM_001374258.1";
const G_N: &str = "NC_000001.11:g.2577208A>T";
const N: &str = "NR_121638.1:n.72-4352A>T";
const PAR: &str = "NM_002186.2:c.27A>T";
const TO_C: &str = include_str!("../../../../conformance/map/to-transcript.json");
const TO_G: &str = include_str!("../../../../conformance/map/to-genome.json");
const SETTINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/retries/settings.toml");

fn call(
    action: &str,
    args: &[&str],
    status: u16,
    body: &Value,
    request: Value,
) -> Result<Output, Box<dyn std::error::Error>> {
    let mut cmd = command();
    cmd.args(["--json", action])
        .args(args)
        .env("HGVS_CONFIG", SETTINGS);
    let (out, calls) = replay(&mut cmd, status, &body.to_string())?;
    let [call] = calls.as_slice() else {
        return Err(format!("expected one request for {action}, got {}", calls.len()).into());
    };
    assert_eq!(call.method, "POST", "wrong mapping method");
    assert_eq!(call.path, format!("/map/{action}"), "wrong mapping route");
    assert_eq!(
        serde_json::from_str::<Value>(&call.body)?,
        request,
        "wrong mapping inputs or options"
    );
    Ok(out)
}

fn mapping(input: &str) -> Value {
    json!({"variant":input,"assembly":"GRCh38","normalize":true})
}
fn noncoding() -> Value {
    json!({"status":"ok","input":G_N,"assembly":"GRCh38","canonical_set":"mane",
        "releases":{"names":"2026-12-23"},"hgvs_g":G_N,"transcript":"NR_121638.1","catalog":"refseq",
        "gene":"LOC100996583","canonical":false,"strand":"+","hgvs_c":N,
        "location":{"region":"intron","number":1,"total":3}})
}
fn genomic(input: &str, hgvs: &str, chrom: &str, pos: u64) -> Value {
    json!({"status":"ok","input":input,"assembly":"GRCh38","releases":{"names":"2026-12-23"},"hgvs_g":hgvs,"allele_key":{"chrom":chrom,"pos":pos,"ref":"A","alt":"T"}})
}

#[test]
fn listed_explicit_and_noncoding() {
    let listed: Value = serde_json::from_str(TO_C).unwrap();
    let mut alternate = listed.clone();
    alternate["transcript"] = ALT.into();
    alternate["canonical"] = false.into();
    for field in ["label", "mane_ensembl"] {
        alternate.as_object_mut().unwrap().remove(field);
    }
    alternate["hgvs_c"] = "NM_001374258.1:c.1919T>A".into();
    alternate["location"]["number"] = 16.into();
    alternate["location"]["total"] = 20.into();
    let mut named = mapping(G);
    named["transcript"] = ALT.into();
    let plus = noncoding();
    let n_reverse = genomic(N, G_N, "1", 2577208);
    for (action, args, body, request) in [
        ("g-to-c", &[G][..], listed, mapping(G)),
        ("g-to-c", &[G, "--transcript", ALT], alternate, named),
        ("g-to-c", &[G_N], plus, mapping(G_N)),
        ("c-to-g", &[N], n_reverse, mapping(N)),
        (
            "c-to-g",
            &[C],
            serde_json::from_str(TO_G).unwrap(),
            mapping(C),
        ),
    ] {
        let out = call(action, args, 200, &body, request).unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), body);
    }
}

#[test]
fn explicit_chromosomes_and_refusals() {
    for (chrom, hgvs, pos) in [
        ("X", "NC_000023.11:g.155997786A>T", 155997786),
        ("Y", "NC_000024.10:g.57184306A>T", 57184306),
    ] {
        let mut request = mapping(PAR);
        request["in_par"] = chrom.into();
        let body = genomic(PAR, hgvs, chrom, pos);
        let out = call("c-to-g", &[PAR, "--in-par", chrom], 200, &body, request).unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), body);
    }
    let y = "NC_000024.10(NM_002186.2):c.27A>T";
    for (action, args, request, code) in [
        ("c-to-g", &[PAR][..], mapping(PAR), "ambiguous_transcript"),
        (
            "c-to-g",
            &[y, "--in-par", "X"],
            json!({"variant":y,"assembly":"GRCh38","normalize":true,"in_par":"X"}),
            "invalid_input",
        ),
        (
            "c-to-g",
            &[C, "--no-normalize", "--assembly", "GRCh37"],
            json!({"variant":C,"assembly":"GRCh37","normalize":false}),
            "source_unavailable",
        ),
        (
            "g-to-c",
            &[G, "--no-normalize"],
            json!({"variant":G,"assembly":"GRCh38","normalize":false}),
            "source_unavailable",
        ),
    ] {
        let error = json!({"error":{"code":code,"message":"Unable to map"}});
        let out = call(action, args, 422, &error, request).unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty(), "refusal produced a coordinate");
        assert_eq!(serde_json::from_slice::<Value>(&out.stderr).unwrap(), error);
    }
}

#[test]
fn mixed_batches_and_duplicate_inputs() {
    for (action, args, reply, other, mut request) in [
        (
            "g-to-c",
            [G, "unknown", G_N, G],
            TO_C,
            noncoding(),
            mapping(G),
        ),
        (
            "c-to-g",
            [C, PAR, N, C],
            TO_G,
            genomic(N, G_N, "1", 2577208),
            mapping(C),
        ),
    ] {
        request.as_object_mut().unwrap().remove("variant");
        request["variants"] = json!(args);
        let first: Value = serde_json::from_str(reply).unwrap();
        let mut rows = vec![
            first.clone(),
            super::refusal_row(args[1], "ambiguous_transcript", "Choose a transcript"),
            other,
            first.clone(),
        ];
        let out = call(action, &args, 200, &super::chunk(&rows), request.clone()).unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(out.stderr, b"{\"failed\":1}\n");
        let actual = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(actual, rows);
        rows.push(first);
        let out = call(action, &args, 200, &super::chunk(&rows), request.clone()).unwrap();
        assert_eq!(out.status.code(), Some(4));
        assert!(out.stdout.is_empty(), "extra row escaped");
        rows.pop();
        let mut bad = super::chunk(&rows);
        bad["assembly"] = "GRCh37".into();
        let out = call(action, &args, 200, &bad, request).unwrap();
        assert_eq!(out.status.code(), Some(4));
        assert!(out.stdout.is_empty(), "bad chunk escaped");
    }
}

#[test]
fn reject_contradictions() {
    for (action, fixture, input, request, changes) in [
        (
            "g-to-c",
            TO_C,
            G,
            mapping(G),
            vec![
                ("input", json!("other")),
                ("canonical", json!("true")),
                ("strand", json!(1)),
                ("label", json!(0)),
                ("hgvs_c", json!(N)),
                ("hgvs_c", json!("NM_004333.5:c.1799T>A")),
                ("hgvs_c", json!("NM_004333.6:n.1T>A")),
                ("number", json!(19)),
                ("total", Value::Null),
                ("region", json!(0)),
                ("catalog", json!("")),
                ("status", json!({"ok":null})),
            ],
        ),
        (
            "c-to-g",
            TO_G,
            C,
            mapping(C),
            vec![
                ("input", json!("other")),
                ("assembly", json!("GRCh37")),
                ("releases", json!({"names":""})),
                ("hgvs_g", json!(C)),
                ("allele_key", json!(["7", 140753336, "A", "T"])),
                (
                    "allele_key",
                    json!({"chrom":"chr7","pos":140753336,"ref":"A","alt":"T"}),
                ),
                (
                    "allele_key",
                    json!({"chrom":"7","pos":0,"ref":"A","alt":"T"}),
                ),
                ("status", json!({"ok":null})),
            ],
        ),
    ] {
        for (field, value) in changes {
            let mut body: Value = serde_json::from_str(fixture).unwrap();
            if matches!(field, "number" | "region" | "total") {
                body["location"][field] = value;
            } else {
                body[field] = value;
            }
            let out = call(action, &[input], 200, &body, request.clone()).unwrap();
            assert_eq!(out.status.code(), Some(4), "{action} {field}");
            assert!(out.stdout.is_empty(), "unverified response escaped");
        }
    }
}

#[test]
fn sdk_returns_original_key_and_normalized_repeat() {
    use hgvs_sh::{Client, GToCBatchRequest};
    let variants = ["NM_198924.4:c.252del", "NM_198924.4:c.253del"];
    let rows = variants.map(|input| json!({
        "status":"ok","input":input,"assembly":"GRCh38","releases":{"names":"2026-12-23"},
        "hgvs_g":"NC_000007.14:g.75399186del","allele_key":{"chrom":"7","pos":75399186,"ref":"G","alt":""}
    }));
    let reply = super::chunk(&rows);
    let mut coding: Value = serde_json::from_str(TO_C).unwrap();
    coding.as_object_mut().unwrap().remove("location");
    let batch = super::chunk(&[noncoding()]);
    let ((coding_answer, genomic_answer, mapped, repeat), calls) = hgvs_loopback::scripted(
        &[
            (200, &coding.to_string()),
            (200, TO_G),
            (200, &batch.to_string()),
            (200, &reply.to_string()),
        ],
        |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let coding_answer = client.g_to_c(G);
            let genomic_answer = client.c_to_g(C);
            let mapped = client
                .g_to_c_batch(GToCBatchRequest::new([G_N]).transcript("NR_121638.1"))
                .collect::<Result<Vec<_>, _>>();
            let repeat = client.c_to_g_batch(variants).collect::<Result<Vec<_>, _>>();
            Ok((coding_answer, genomic_answer, mapped, repeat))
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 4);
    assert_eq!(coding_answer.unwrap().result.hgvs_c, C);
    let key = genomic_answer.unwrap().result;
    assert_eq!(
        (key.chrom(), key.pos(), key.reference(), key.alt()),
        ("7", 140753336, "A", "T")
    );
    assert_eq!(
        serde_json::to_value(mapped.unwrap()).unwrap(),
        json!([noncoding()])
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[2].body).unwrap(),
        json!({"variants":[G_N],"assembly":"GRCh38","normalize":true,"transcript":"NR_121638.1"})
    );
    assert_eq!(serde_json::to_value(repeat.unwrap()).unwrap(), json!(rows));
}

#[test]
fn requested_transcript_and_par_chromosome_must_match() {
    let mut named = mapping(G);
    named["transcript"] = ALT.into();
    let wrong: Value = serde_json::from_str(TO_C).unwrap();
    let out = call("g-to-c", &[G, "--transcript", ALT], 200, &wrong, named).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "wrong transcript escaped");
    let mut par = mapping(PAR);
    par["in_par"] = "Y".into();
    let other = genomic(PAR, "NC_000023.11:g.155997786A>T", "X", 155997786);
    let out = call("c-to-g", &[PAR, "--in-par", "Y"], 200, &other, par).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "wrong chromosome escaped");
}

#[test]
fn text_output_and_saved_request_limits() {
    for (action, input, reply, expected) in [("g-to-c", G, TO_C, C), ("c-to-g", C, TO_G, G)] {
        let (out, calls) = replay(command().args([action, input]), 200, reply).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.stdout, format!("{expected}\n").as_bytes());
        let mut cmd = command();
        cmd.args(["--config", SETTINGS, "--json", action, input]);
        let (out, calls) = replay(&mut cmd, 503, "busy").unwrap();
        assert_eq!(calls.len(), 1, "file disables retries");
        assert_eq!(out.status.code(), Some(4));
        assert!(out.stdout.is_empty(), "request failure leaked a coordinate");
    }
}

#[test]
fn g_to_c_accepts_labels_on_default_and_explicit_requests() {
    use hgvs_sh::Client;
    for reason in [
        "mane_select",
        "mane_plus_clinical",
        "refseq_select",
        "listed",
        "future_label",
    ] {
        let mut body: Value = serde_json::from_str(TO_C).unwrap();
        body["label"] = reason.into();
        let out = call("g-to-c", &[G], 200, &body, mapping(G)).unwrap();
        assert_eq!(out.status.code(), Some(0), "JSON rejected {reason}");
        assert!(out.stderr.is_empty(), "unexpected stderr for {reason}");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), body);

        let (text, calls) = replay(command().args(["g-to-c", G]), 200, &body.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(text.status.code(), Some(0), "text rejected {reason}");
        assert_eq!(text.stdout, format!("{C}\n").as_bytes());

        let mut named = mapping(G);
        named["transcript"] = "NM_004333.6".into();
        let explicit = call(
            "g-to-c",
            &[G, "--transcript", "NM_004333.6"],
            200,
            &body,
            named,
        )
        .unwrap();
        assert_eq!(explicit.status.code(), Some(0));
        assert_eq!(
            serde_json::from_slice::<Value>(&explicit.stdout).unwrap(),
            body
        );
    }

    let mut mane_select: Value = serde_json::from_str(TO_C).unwrap();
    mane_select["label"] = "mane_select".into();
    let mut mane_plus: Value = serde_json::from_str(TO_C).unwrap();
    mane_plus["label"] = "mane_plus_clinical".into();
    let (answers, calls) = hgvs_loopback::scripted(
        &[
            (200, &mane_select.to_string()),
            (200, &mane_plus.to_string()),
        ],
        |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            Ok([client.g_to_c(G), client.g_to_c(G)])
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        answers[0].as_ref().unwrap().result.label.as_deref(),
        Some("mane_select")
    );
    assert_eq!(
        answers[1].as_ref().unwrap().result.label.as_deref(),
        Some("mane_plus_clinical")
    );
}
