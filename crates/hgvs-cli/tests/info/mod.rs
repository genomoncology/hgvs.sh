//! Only an explicit info request should inspect the deployment.

use super::command;
use hgvs_loopback::{Call, scripted};
use serde_json::{Value, json};
use std::process::Output;

const ONE_BUILD: &str = include_str!("../../../../conformance/info/one-build.json");
const MAX_TRANSCRIPTS: &str = include_str!("../../../../conformance/info/max-transcripts.json");
const TWO_EQUAL: &str = include_str!("../../../../conformance/info/two-equal-builds.json");
const TWO_BUILDS: &str = include_str!("../../../../conformance/info/two-builds.json");

fn deployment() -> Value {
    json!({
        "version": "0.1.7-preview",
        "assemblies": [
            {
                "name": "GRCh38",
                "sources": ["names", "clinvar"],
                "fields": [
                    "names.protein.hgvs_p",
        "names.mane_ensembl",
                    "clinvar.records.classifications",
                    "clinvar.records.variant_id"
                ],
                "releases": {"names": "catalog-9", "clinvar": "2026_May"},
                "catalogs": ["refseq"],
                "transcript_ranking": true
            },
            {
                "name": "GRCh37",
                "sources": ["names"],
                "fields": ["names.protein.hgvs_p"],
                "releases": {"names": "catalog-9"},
                "catalogs": ["refseq"],
                "transcript_ranking": false
            }
        ],
        "transports": ["json"],
        "limits": {
            "max_batch_size": 4,
            "max_hgvs_len": 2048,
            "max_indel_span": 50000,
            "max_literal_insert_len": 1000,
            "max_body_bytes": 524288
        }
    })
}

fn old_flat_deployment() -> Value {
    json!({
        "version": "0.1.7-preview",
        "assemblies": ["GRCh38", "GRCh37"],
        "sources": ["names", "clinvar"],
        "fields": ["names.protein.hgvs_p", "clinvar.records.variant_id"],
        "releases": {"names": "catalog-9", "clinvar": "2026_May"},
        "catalogs": ["refseq"],
        "transcript_ranking": false,
        "transports": ["json"],
        "limits": {
            "max_batch_size": 4,
            "max_hgvs_len": 2048,
            "max_indel_span": 50000,
            "max_literal_insert_len": 1000,
            "max_body_bytes": 524288
        }
    })
}

fn check_get(call: &Call) {
    assert_eq!(call.method, "GET", "wrong method");
    assert_eq!(
        call.path, "/lab/hgvs/info",
        "wrong endpoint or unexpected query"
    );
    assert!(call.body.is_empty(), "unexpected request body");
    assert!(!call.authorized, "unexpected credential");
}

fn info(args: &[&str], replies: &[(u16, &str)]) -> std::io::Result<Output> {
    let (out, calls) = scripted(replies, |base| {
        command()
            .env("HGVS_URL", format!("{base}/lab/hgvs/"))
            .args(args)
            .output()
    })?;
    assert_eq!(calls.len(), replies.len(), "wrong number of requests");
    for call in &calls {
        check_get(call);
    }
    Ok(out)
}

#[test]
fn explicit_info_in_text_and_json() {
    let expected = deployment();
    let response = expected.to_string();
    let out = info(&["info"], &[(200, &response)]).unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty(), "unexpected diagnostic");
    let text = String::from_utf8(out.stdout).unwrap();
    for label in [
        "0.1.7-preview",
        "GRCh38",
        "GRCh37",
        "names",
        "catalog-9",
        "clinvar",
        "2026_May",
        "names.protein.hgvs_p",
        "names.mane_ensembl",
        "clinvar.records.classifications",
        "clinvar.records.variant_id",
        "refseq",
        "json",
        "max_batch_size",
        "4",
        "2048",
        "50000",
        "1000",
        "524288",
    ] {
        assert!(text.contains(label), "missing {label} in {text}");
    }
    for replies in [
        vec![(200, response.as_str())],
        vec![(503, "busy"), (200, response.as_str())],
    ] {
        let out = info(&["--json", "info"], &replies).unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            expected
        );
    }
}

fn invalid_per_build_replies() -> [(&'static str, String); 4] {
    let mut repeated: Value = serde_json::from_str(TWO_EQUAL).unwrap();
    repeated["assemblies"][1]["name"] = json!("GRCh38");

    let mut empty_list: Value = serde_json::from_str(ONE_BUILD).unwrap();
    empty_list["assemblies"] = json!([]);

    let mut missing_source: Value = serde_json::from_str(TWO_BUILDS).unwrap();
    missing_source["assemblies"][1]["fields"] =
        json!(["names.protein.hgvs_p", "clinvar.records.variant_id"]);

    [
        ("old_flat_shape", old_flat_deployment().to_string()),
        ("repeated_build_name", repeated.to_string()),
        ("empty_assemblies", empty_list.to_string()),
        ("field_without_source", missing_source.to_string()),
    ]
}

#[test]
fn cli_prints_and_validates_per_build_info_fixtures() {
    for (label, raw) in [
        ("one-build", ONE_BUILD),
        ("two-equal-builds", TWO_EQUAL),
        ("two-builds", TWO_BUILDS),
        ("max-transcripts", MAX_TRANSCRIPTS),
    ] {
        let expected: Value = serde_json::from_str(raw).unwrap();
        let out = info(&["--json", "info"], &[(200, raw)]).unwrap();
        assert_eq!(out.status.code(), Some(0), "{label} json exit");
        assert!(out.stderr.is_empty(), "{label} unexpected stderr");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            expected,
            "{label} json round-trip"
        );
        let text_out = info(&["info"], &[(200, raw)]).unwrap();
        assert_eq!(text_out.status.code(), Some(0), "{label} text exit");
        assert!(text_out.stderr.is_empty(), "{label} text stderr");
        let text = String::from_utf8(text_out.stdout).unwrap();
        if label == "one-build" {
            assert_eq!(
                text.lines().count(),
                15,
                "one build should stay as short as before:\n{text}"
            );
        }
        assert_eq!(
            text.contains("  max_transcripts         100\n"),
            label == "max-transcripts",
            "{label} transcript limit:\n{text}"
        );
        let tsv_out = info(&["--tsv", "info"], &[(200, raw)]).unwrap();
        let tsv = String::from_utf8(tsv_out.stdout).unwrap();
        let rows: Vec<Vec<&str>> = tsv.lines().map(|l| l.split('\t').collect()).collect();
        let limit = rows[0].iter().position(|c| *c == "max_transcripts");
        let limit = limit.expect("max_transcripts column missing");
        let shown = if label == "max-transcripts" {
            "100"
        } else {
            ""
        };
        assert!(rows[1..].iter().all(|row| row[limit] == shown), "{tsv}");
        if label == "two-builds" {
            let grch38 = text.find("\nGRCh38\n").expect("GRCh38 section missing");
            let grch37 = text.find("\nGRCh37\n").expect("GRCh37 section missing");
            assert!(grch38 < grch37, "default build GRCh38 must appear first");
            let first_section = &text[grch38..grch37];
            let second_section = &text[grch37..];
            assert!(first_section.contains("clinvar"));
            assert!(first_section.contains("Ranking         enabled"));
            assert!(!second_section.contains("clinvar"));
            assert!(second_section.contains("Ranking         unavailable"));
        }
    }

    for (case, bad) in invalid_per_build_replies() {
        let out = info(&["--json", "info"], &[(200, &bad)]).unwrap();
        assert_eq!(out.status.code(), Some(4), "{case} must fail");
        assert!(out.stdout.is_empty(), "{case} leaked to stdout");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
            "invalid_response",
            "{case} error code"
        );
    }
}

#[test]
fn sdk_parses_and_validates_per_build_info_fixtures() {
    let invalid = invalid_per_build_replies();
    let replies = [
        (200, ONE_BUILD),
        (200, TWO_EQUAL),
        (200, TWO_BUILDS),
        (200, invalid[0].1.as_str()),
        (200, invalid[1].1.as_str()),
        (200, invalid[2].1.as_str()),
        (200, invalid[3].1.as_str()),
    ];
    let (results, calls) = scripted(&replies, |base| {
        let client =
            hgvs_sh::Client::new(&format!("{base}/lab/hgvs")).map_err(std::io::Error::other)?;
        Ok([
            client.info(),
            client.info(),
            client.info(),
            client.info(),
            client.info(),
            client.info(),
            client.info(),
        ])
    })
    .unwrap();
    assert_eq!(calls.len(), 7);
    for call in &calls {
        check_get(call);
    }
    let [one, equal, differing, old, dup, empty, orphan] = results;
    let one = one.unwrap();
    assert_eq!(one.assemblies.len(), 1);
    assert_eq!(one.assemblies[0].name, "GRCh38");
    assert!(one.assemblies[0].transcript_ranking);

    let equal = equal.unwrap();
    assert_eq!(equal.assemblies.len(), 2);
    assert_eq!(equal.assemblies[0].name, "GRCh38");
    assert_eq!(equal.assemblies[1].name, "GRCh37");
    assert_eq!(equal.assemblies[0].sources, equal.assemblies[1].sources);
    assert_eq!(
        equal.assemblies[0].transcript_ranking,
        equal.assemblies[1].transcript_ranking
    );

    let differing = differing.unwrap();
    assert_eq!(differing.assemblies.len(), 2);
    assert_eq!(differing.assemblies[0].name, "GRCh38");
    assert_eq!(differing.assemblies[0].sources, ["names", "clinvar"]);
    assert!(differing.assemblies[0].transcript_ranking);
    assert_eq!(differing.assemblies[1].name, "GRCh37");
    assert_eq!(differing.assemblies[1].sources, ["names"]);
    assert!(!differing.assemblies[1].transcript_ranking);

    for (label, err) in [
        (invalid[0].0, old),
        (invalid[1].0, dup),
        (invalid[2].0, empty),
        (invalid[3].0, orphan),
    ] {
        assert_eq!(
            err.unwrap_err().body.error.code,
            "invalid_response",
            "SDK must refuse {label}"
        );
    }
}

#[test]
fn malformed_info_is_never_printed_or_retried() {
    let mut bad_limit = deployment()["limits"].clone();
    bad_limit["max_batch_size"] = json!(0);

    let top_level_cases: Vec<(&str, Value)> = vec![
        ("version", json!("unsafe-sentinel\nline")),
        ("assemblies", json!([])),
        (
            "assemblies",
            json!([["GRCh38", ["names"], ["names.protein.hgvs_p"], {"names": "x"}, ["refseq"], false]]),
        ),
        ("transports", json!([""])),
        ("limits", bad_limit),
        ("limits", json!([4, 2048, 50000, 1000, 524288])),
        ("limits", json!({"max_batch_size": 4})),
    ];
    for (key, value) in top_level_cases {
        let mut bad = deployment();
        bad[key] = value;
        let out = info(&["--json", "info"], &[(200, &bad.to_string())]).unwrap();
        assert_eq!(out.status.code(), Some(4), "top-level {key}");
        assert!(out.stdout.is_empty(), "invalid info escaped");
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(!error.contains("unsafe-sentinel"), "raw response leaked");
        assert_eq!(
            serde_json::from_str::<Value>(&error).unwrap()["error"]["code"],
            "invalid_response"
        );
    }

    let assembly_cases: Vec<(&str, Value)> = vec![
        ("name", json!("GRCh\u{200f}38")),
        ("name", json!("GRCh 38")),
        ("fields", json!(["names."])),
        (
            "fields",
            json!(["clinvar.records.variant_id", "clinvar.records.variant_id"]),
        ),
        ("fields", json!(["other.id"])),
        ("releases", json!({"clinvar": "", "names": "x"})),
        (
            "releases",
            json!({"clinvar": "x", "names": "unsafe-sentinel\u{1b}[2J"}),
        ),
        ("sources", json!(["clinvar", "clinvar"])),
        ("releases", json!({"clinvar": "unsafe-sentinel"})),
        (
            "releases",
            json!({"clinvar": "unsafe-sentinel", "names": "x", "other": "x"}),
        ),
    ];
    for (key, value) in assembly_cases {
        let mut bad = deployment();
        bad["assemblies"][0][key] = value;
        let out = info(&["--json", "info"], &[(200, &bad.to_string())]).unwrap();
        assert_eq!(out.status.code(), Some(4), "assembly {key}");
        assert!(out.stdout.is_empty(), "invalid info escaped");
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(!error.contains("unsafe-sentinel"), "raw response leaked");
        assert_eq!(
            serde_json::from_str::<Value>(&error).unwrap()["error"]["code"],
            "invalid_response"
        );
    }
}

#[test]
fn reject_conflicting_releases_for_one_source() {
    // Build the duplicate on the wire. A JSON value would collapse the two labels.
    let reply = deployment().to_string().replace(
        r#""releases":{"clinvar":"2026_May","#,
        r#""releases":{"clinvar":"earlier-release","clinvar":"2026_May","#,
    );
    assert!(
        reply.contains("earlier-release"),
        "wire duplicate setup failed"
    );
    let out = info(&["--json", "info"], &[(200, &reply)]).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "ambiguous release escaped");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
        "invalid_response"
    );
}

#[test]
fn info_refuses_a_key_before_connecting() {
    let (out, calls) = scripted(&[], |base| {
        command()
            .args(["--url", base, "--json", "info"])
            .env("HGVS_API_KEY", "private-sentinel")
            .output()
    })
    .unwrap();
    assert!(calls.is_empty(), "credential went on the wire");
    assert_eq!(out.status.code(), Some(5));
    assert!(out.stdout.is_empty(), "credential error escaped");
    assert!(
        !String::from_utf8(out.stderr)
            .unwrap()
            .contains("private-sentinel"),
        "credential leaked"
    );
}

#[test]
fn sdk_reports_actual_sources_without_turning_discovery_into_a_profile() {
    let mut answer = deployment();
    answer["assemblies"] = json!([
        {
            "name": "GRCh38",
            "sources": ["example"],
            "fields": ["example.summary"],
            "releases": {"example": "Spring 2027"},
            "catalogs": [],
            "transcript_ranking": false
        }
    ]);
    let mut impossible = answer.clone();
    impossible["assemblies"][0]["transcript_ranking"] = json!(true);
    let ranked = deployment();
    let (actual, calls) = scripted(
        &[
            (200, &answer.to_string()),
            (200, &impossible.to_string()),
            (200, &ranked.to_string()),
        ],
        |base| {
            let client =
                hgvs_sh::Client::new(&format!("{base}/lab/hgvs")).map_err(std::io::Error::other)?;
            Ok([client.info(), client.info(), client.info()])
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 3);
    for call in &calls {
        check_get(call);
    }
    let [unranked, bad, ranked] = actual;
    assert_eq!(serde_json::to_value(unranked.unwrap()).unwrap(), answer);
    assert_eq!(bad.unwrap_err().body.error.code, "invalid_response");
    let enabled = ranked.unwrap();
    assert!(
        enabled.assemblies[0].transcript_ranking,
        "lost ranking flag"
    );
    assert!(
        !enabled.assemblies[1].transcript_ranking,
        "blurred ranking across builds"
    );
    assert_eq!(enabled.limits.max_batch_size.get(), 4);
}

#[test]
fn get_uses_the_same_limits_and_redirect_policy() {
    let out = info(&["info", "--json", "--max-retries", "0"], &[(503, "busy")]).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "503 contaminated stdout");
    let out = info(&["--json", "info"], &[(307, "unsafe-sentinel")]).unwrap();
    assert!(out.stdout.is_empty(), "redirect contaminated stdout");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
        "redirect"
    );
    let oversized = format!("{}{}", deployment(), " ".repeat(1024 * 1024));
    let out = info(&["info"], &[(200, &oversized)]).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "oversized body escaped");
}
