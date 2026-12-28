//! Retry only when a captured request can be repeated safely.

use super::command;
use hgvs_loopback::{Call, Reply, with_headers};
use serde_json::{Value, json};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

const ANSWER: &str = r#"{"status":"ok","assembly":"GRCh38","releases":{"clinvar":"example"},"input":"test","hgvs_g":"NC_000007.14:g.140753336A>T","clinvar":{"records":[{"variant_id":123}]}}"#;
const LIMIT: &str = r#"{"error":{"code":"rate_limited","message":"Wait"}}"#;
const LIMITED: Reply<'_> = (
    429,
    LIMIT,
    &[("Retry-After", "0"), ("X-Request-Id", "first")],
);
const SUCCESS: Reply<'_> = (200, ANSWER, &[]);
const CONFIG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/retries/settings.toml");

fn lookup() -> Command {
    let mut cmd = command();
    cmd.args([
        "--json",
        "annotate",
        "test",
        "--fields",
        "clinvar.records.variant_id",
    ]);
    cmd
}

fn invoke(cmd: &mut Command, replies: &[Reply<'_>]) -> std::io::Result<(Output, Vec<Call>)> {
    with_headers(replies, |url| cmd.args(["--url", url]).output())
}

#[test]
fn retries_only_transient_statuses_and_reuses_exact_body() {
    for status in [429, 502, 503, 504] {
        let failure = if status == 429 {
            LIMITED
        } else {
            (status, "<html>private error</html>", &[][..])
        };
        let (output, calls) = invoke(&mut lookup(), &[failure, SUCCESS]).unwrap();
        assert_eq!(calls.len(), 2, "transient HTTP {status}");
        for call in calls {
            assert_eq!(call.path, "/annotate");
            assert_eq!(
                serde_json::from_str::<Value>(&call.body).unwrap(),
                json!({"variant":"test","transcripts":"canonical","fields":["clinvar.records.variant_id"]})
            );
        }
        assert!(output.status.success(), "did not recover from {status}");
        assert!(output.stderr.is_empty(), "intermediate failure leaked");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            serde_json::from_str::<Value>(ANSWER).unwrap()
        );
    }
}

#[test]
fn last_limit_keeps_request_id_and_delay() {
    let last = (
        429,
        r#"{"error":{"code":"rate_limited","message":"Wait","request_id":"stale"}}"#,
        &[("Retry-After", "0"), ("X-Request-Id", "third")][..],
    );
    let (output, calls) = invoke(&mut lookup(), &[LIMITED, LIMITED, last, SUCCESS]).unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty(), "no success expected");
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["request_id"], "third");
    assert_eq!(error["error"]["details"]["retry_after_seconds"], 0);
}

/// The time for a request. The service asks for three minutes, which can never fit. A command
/// that gives up at once is back long before, on a machine of any speed.
const BUDGET: Duration = Duration::from_secs(120);

/// Run a command that should give up at once. One that waits all the same ends by itself after
/// two or three minutes, so it never holds up a run for long.
fn gives_up_at_once<T>(run: impl FnOnce([&str; 2]) -> T) -> T {
    let start = Instant::now();
    let answer = run(["--timeout", &BUDGET.as_millis().to_string()]);
    assert!(
        start.elapsed() < BUDGET,
        "the command waited for {:?}; it should have given up at once",
        start.elapsed()
    );
    answer
}

#[test]
fn a_stalled_body_cannot_delay_an_over_budget_rate_limit() {
    use hgvs_loopback::{Fault, interrupt};
    let (output, attempts) = gives_up_at_once(|budget| {
        interrupt(lookup().args(budget), Fault::StalledLimit, ANSWER).unwrap()
    });
    assert_eq!(attempts, 1);
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty(), "rate limit contaminated stdout");
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "rate_limited");
    assert_eq!(error["error"]["request_id"], "busy");
    assert_eq!(error["error"]["details"]["retry_after_seconds"], 180);
}

#[test]
fn a_stalled_success_times_out_without_replay() {
    use hgvs_loopback::{Fault, interrupt};
    let (output, attempts) = interrupt(
        lookup().args(["--timeout", "200"]),
        Fault::StalledSuccess,
        ANSWER,
    )
    .unwrap();
    assert_eq!(attempts, 1);
    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty(), "partial bytes escaped");
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "timeout");
    assert_eq!(error["error"]["request_id"], "slow");
}

#[test]
fn a_delay_outside_the_budget_returns_the_refusal_immediately() {
    let long = (429, LIMIT, &[("Retry-After", "180")][..]);
    let (output, calls) =
        gives_up_at_once(|budget| invoke(lookup().args(budget), &[long, SUCCESS]).unwrap());
    assert_eq!(calls.len(), 1);
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty(), "rate limit contaminated stdout");
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "rate_limited");
    assert_eq!(error["error"]["details"]["retry_after_seconds"], 180);
}

#[test]
fn retry_count_respects_the_highest_priority_setting() {
    for (profile, env, flag, attempts) in [
        (false, None, None, 1),
        (true, None, None, 2),
        (true, Some("2"), None, 3),
        (true, Some("2"), Some("0"), 1),
    ] {
        let mut cmd = lookup();
        cmd.args(["--config", CONFIG]);
        if profile {
            cmd.args(["--profile", "once"]);
        }
        if let Some(n) = env {
            cmd.env("HGVS_MAX_RETRIES", n);
        }
        if let Some(n) = flag {
            cmd.args(["--max-retries", n]);
        }
        let (output, calls) = invoke(&mut cmd, &[LIMITED; 4]).unwrap();
        assert_eq!(calls.len(), attempts);
        assert_eq!(output.status.code(), Some(3));
        assert!(output.stdout.is_empty(), "rate limit contaminated stdout");
    }
}

#[test]
fn a_retry_applies_only_to_the_current_chunk() {
    let wire = json!({
        "status": "ok",
        "input": "test",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "clinvar": {"records": [{"variant_id": 123}]}
    });
    let pair = json!({
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "results": [wire.clone(), wire]
    })
    .to_string();
    let expected: Value = serde_json::from_str(ANSWER).unwrap();
    let cmd = &mut command();
    cmd.args([
        "--json",
        "annotate",
        "test",
        "test",
        "test",
        "--fields",
        "clinvar.records.variant_id",
        "--parallel",
        "1",
        "--batch-size",
        "2",
    ]);
    let (output, calls) =
        invoke(cmd, &[(200, &pair, &[]), LIMITED, (200, "{", &[]), SUCCESS]).unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[1].body, calls[2].body);
    assert_ne!(calls[0].body, calls[1].body);
    assert_eq!(output.status.code(), Some(4));
    let actual = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter::<Value>()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(actual, vec![expected.clone(), expected]);
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "invalid_response");
}

#[test]
fn only_the_reset_before_a_response_is_replayed() {
    use hgvs_loopback::{Fault, interrupt};
    let (output, attempts) = interrupt(&mut lookup(), Fault::Reset, ANSWER).unwrap();
    assert_eq!(attempts, 2);
    assert!(output.status.success(), "reset was not recovered");
    let (output, attempts) = interrupt(&mut lookup(), Fault::Truncated, ANSWER).unwrap();
    assert_eq!(attempts, 1);
    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty(), "partial bytes escaped");
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "invalid_response");
    assert_eq!(error["error"]["request_id"], "cut");
}

#[test]
fn timeout_stops_an_unresponsive_connection() {
    let mut cmd = lookup();
    cmd.env("HGVS_TIMEOUT_MS", "30000")
        .args(["--timeout", "200"]);
    let (output, attempts) =
        hgvs_loopback::interrupt(&mut cmd, hgvs_loopback::Fault::Timeout, ANSWER).unwrap();
    assert_eq!(attempts, 1);
    assert_eq!(output.status.code(), Some(4));
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "timeout");
}

#[test]
fn sdk_uses_one_deadline_for_all_waits() {
    use hgvs_sh::{AnnotationRequest, Client, RetryPolicy};
    let delay = (429, LIMIT, &[("Retry-After", "1")][..]);
    let start = Instant::now();
    let (outcome, calls) = with_headers(&[delay, delay, SUCCESS], |url| {
        let client = Client::new(url)
            .map_err(std::io::Error::other)?
            .with_retry_policy(RetryPolicy {
                max_retries: 2,
                timeout: Duration::from_millis(1750),
            });
        Ok(client.annotate(AnnotationRequest::new("test").fields(["clinvar.records.variant_id"])))
    })
    .unwrap();
    assert_eq!(calls.len(), 2);
    assert!(
        start.elapsed() >= Duration::from_secs(1),
        "ignored the server wait"
    );
    assert_eq!(outcome.unwrap_err().status(), Some(429));
}

#[test]
fn final_proxy_error_hides_the_body_and_keeps_its_request_id() {
    let proxy = (
        502,
        "<html>private error</html>",
        &[("X-Request-Id", "last"), ("Retry-After", "0")][..],
    );
    let (output, calls) = invoke(&mut lookup(), &[proxy; 3]).unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty(), "proxy error contaminated stdout");
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["request_id"], "last");
    assert!(
        !error.to_string().contains("private"),
        "raw proxy response leaked"
    );
    assert!(
        error.to_string().contains("502"),
        "missing final HTTP status"
    );
}

#[test]
fn sdk_transport_cases_match_shared_table() {
    use flate2::{Compression, write::GzEncoder};
    use hgvs_loopback::{Action, scripted, serve_calls};
    use hgvs_sh::{Client, RetryPolicy};
    use std::io::Write;

    let gzip = |bytes: &[u8]| {
        let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    };
    let table: Value =
        serde_json::from_str(include_str!("../../../../conformance/transport/cases.json")).unwrap();
    let input = table["input"].as_str().unwrap();
    let genomic = include_str!("../../../../conformance/parse/genomic.json");
    let run_client = |url: &str, timeout_ms: u64| {
        Client::new(url)
            .unwrap()
            .with_retry_policy(RetryPolicy {
                max_retries: 0,
                timeout: Duration::from_millis(timeout_ms),
            })
            .parse(input)
    };
    for case in table["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let kind = case["kind"].as_str().unwrap();
        let timeout = case["timeout_ms"].as_u64().unwrap_or(5_000);
        let (outcome, calls) = if kind == "no_connection" {
            let dead = scripted(&[], |url| Ok(url.to_owned())).unwrap().0;
            (run_client(&dead, timeout), Vec::new())
        } else {
            let rid = case["request_id_sent"].as_str().map(str::to_owned);
            let pad = case["pad_bytes"].as_u64().unwrap_or(0) as usize;
            let raw = case["raw_http"].as_str().map(str::to_owned);
            let status = case["status_sent"].as_u64().unwrap_or(200) as u16;
            serve_calls(
                move |_, _| match kind {
                    "timeout" => Action::Stall,
                    "too_large" => Action::ReplyWith {
                        status: 200,
                        headers: rid
                            .clone()
                            .into_iter()
                            .map(|v| ("X-Request-Id".into(), v))
                            .collect(),
                        body: format!("{{\"status\":\"ok\"}}{}", " ".repeat(pad)).into_bytes(),
                    },
                    "raw_http" => Action::Raw(raw.clone().unwrap().into_bytes()),
                    "redirect" => Action::ReplyWith {
                        status,
                        headers: [
                            ("Location".into(), "{url}/other".into()),
                            ("X-Request-Id".into(), rid.clone().unwrap()),
                        ]
                        .into(),
                        body: Vec::new(),
                    },
                    "gzip" => Action::Packed {
                        body: gzip(genomic.as_bytes()),
                    },
                    "gzip_too_large" => Action::ReplyWith {
                        status: 200,
                        headers: [
                            ("Content-Encoding".into(), "gzip".into()),
                            ("X-Request-Id".into(), rid.clone().unwrap()),
                        ]
                        .into(),
                        body: gzip(format!("{{\"status\":\"ok\"}}{}", " ".repeat(pad)).as_bytes()),
                    },
                    other => panic!("unknown transport case kind: {other}"),
                },
                |url| Ok(run_client(url, timeout)),
            )
            .unwrap()
        };
        if case.get("fixture").is_some() {
            let got = serde_json::to_value(&outcome.unwrap().result).unwrap();
            let mut want: Value = serde_json::from_str(genomic).unwrap();
            want.as_object_mut().unwrap().remove("status");
            assert_eq!(got, want, "{name}");
        } else {
            let err = outcome.unwrap_err();
            assert_eq!(err.code(), case["code"].as_str().unwrap(), "{name}");
            assert_eq!(
                err.status(),
                case["status"].as_u64().map(|s| s as u16),
                "{name}"
            );
            assert_eq!(err.request_id(), case["request_id"].as_str(), "{name}");
            if matches!(kind, "raw_http" | "redirect") {
                assert_eq!(calls.len(), 1, "{name} must not retry or follow");
            }
        }
    }
}
