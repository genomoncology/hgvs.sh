//! Rows that a service refuses because the others in their request left no room or time.
//! The rules are in `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.
use super::limits::{Reply, info, inputs, look_up, plain, sent, sizes};
use crate::{command, parse_ok_row, refusal_row};
use hgvs_loopback::{Action, Call, serve, serve_actions};
use hgvs_sh::{BatchItem, Client, RetryPolicy};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Read},
    num::NonZeroUsize,
    process::{Child, Command, Stdio},
    sync::{Mutex, mpsc},
    time::Duration,
};

const DIMENSIONS: [&str; 2] = ["max_reply_bytes", "max_request_ms"];

fn no_room(input: &str, dimension: &str) -> Value {
    let mut row = refusal_row(input, "limit_exceeded", "Ask again in a smaller request.");
    row["error"]["details"] = json!({"dimension": dimension, "limit": 8_000_000});
    row
}

/// Answers the first `room` rows of a request.
fn answer_first(room: usize, dimension: &str, call: &Call) -> Reply {
    let rows = sent(call).into_iter().enumerate().map(|(n, input)| {
        if n < room {
            parse_ok_row(&input)
        } else {
            no_room(&input, dimension)
        }
    });
    plain(200, &json!({"results": rows.collect::<Vec<_>>()}))
}

/// How often each input was sent.
fn times_sent(calls: &[Call]) -> HashMap<String, usize> {
    let mut times = HashMap::new();
    for input in calls.iter().flat_map(sent) {
        *times.entry(input).or_default() += 1;
    }
    times
}

#[test]
fn rows_that_had_no_room_are_sent_again_in_smaller_requests() {
    for dimension in DIMENSIONS {
        for (room, limit, most) in [(3, 25, 270), (26, 500, 40), (1, 500, 420)] {
            let answered = Mutex::new(Vec::new());
            let calls = look_up(
                400,
                |client| client,
                |call| {
                    if call.path == "/info" {
                        return info(&json!({"max_batch_size": limit}));
                    }
                    answered
                        .lock()
                        .unwrap()
                        .extend(sent(call).into_iter().take(room));
                    answer_first(room, dimension, call)
                },
            );
            // `look_up` checks that each came back once and in order.
            let mut answered = answered.into_inner().unwrap();
            answered.sort_unstable();
            let mut expected = inputs(400);
            expected.sort_unstable();
            assert_eq!(answered, expected, "no answer is asked for twice");
            assert!(
                calls.len() <= most,
                "room for {room}: {} requests",
                calls.len()
            );
            // The end of the job goes out in requests that fit.
            assert!(times_sent(&calls)["v399"] <= 2, "room for {room}");
        }
    }
}

#[test]
fn a_variant_that_never_fits_keeps_its_refusal_and_slows_nothing() {
    let expected = inputs(501);
    let (rows, calls) = serve(
        |call| {
            if call.path == "/info" {
                return info(&json!({"max_batch_size": 100}));
            }
            let rows = sent(call).into_iter().map(|input| match input.as_str() {
                "v250" => no_room(&input, "max_reply_bytes"),
                _ => parse_ok_row(&input),
            });
            plain(200, &json!({"results": rows.collect::<Vec<_>>()}))
        },
        |url| {
            let client = Client::new(url).map_err(io::Error::other)?;
            // One request at a time, so that the later ones start after the refusal.
            let client = client.with_parallel(NonZeroUsize::MIN).unwrap();
            let rows = client.parse_batch(&expected);
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(io::Error::other)
        },
    )
    .unwrap();
    for (n, (row, input)) in rows.iter().zip(&expected).enumerate() {
        match row {
            BatchItem::Ok { result } => assert!(n != 250 && result.input == *input),
            BatchItem::Error {
                input: seen, error, ..
            } => {
                assert!(n == 250 && seen == input && error.code == "limit_exceeded");
            }
        }
    }
    assert_eq!(rows.len(), 501);
    assert_eq!(
        times_sent(&calls)["v250"],
        2,
        "once with the others, once alone"
    );
    let sizes: Vec<_> = calls.iter().map(|call| sent(call).len()).collect();
    assert_eq!(sizes, [25, 0, 100, 100, 100, 1, 100, 76]);
}

#[test]
fn without_retries_the_refusals_stay_as_they_are() {
    let (rows, calls) = serve(
        |call| answer_first(3, "max_reply_bytes", call),
        |url| {
            let client = Client::new(url).map_err(io::Error::other)?;
            let client = client.with_retry_policy(RetryPolicy {
                max_retries: 0,
                ..RetryPolicy::default()
            });
            let rows = client.parse_batch(inputs(50));
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(io::Error::other)
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2);
    for (n, row) in rows.iter().enumerate() {
        assert_eq!(matches!(row, BatchItem::Ok { .. }), n % 25 < 3, "row {n}");
    }
}

#[test]
fn a_callers_own_batch_size_still_sends_the_refused_rows_again() {
    let size = NonZeroUsize::new(40).unwrap();
    let calls = look_up(
        80,
        move |client| client.with_batch_size(size),
        |call| answer_first(30, "max_reply_bytes", call),
    );
    assert_eq!(sizes(&calls), [40, 10, 40, 10]);
}

/// Three rows whose second had no room, then what the service does with that one.
fn second_try(then: Action, stop: impl Fn(&Child) + Send) -> (Option<i32>, String, String, usize) {
    let first = json!({"results": [
        parse_ok_row("a"), no_room("b", "max_request_ms"), parse_ok_row("c")]});
    let reply = Action::Reply {
        status: 200,
        body: first.to_string(),
    };
    let (arrived, arrivals) = mpsc::channel();
    let ((status, stdout, stderr), calls) = serve_actions(
        vec![reply, then],
        move |call| arrived.send(call).unwrap(),
        move |url| {
            let mut child = command()
                .args(["--url", url, "--json", "parse", "a", "b", "c"])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut out = BufReader::new(child.stdout.take().unwrap());
            let mut stdout = String::new();
            out.read_line(&mut stdout)?;
            for call in 0..2 {
                let seen = arrivals.recv_timeout(Duration::from_secs(15));
                assert_eq!(seen.unwrap(), call);
            }
            stop(&child);
            out.read_to_string(&mut stdout)?;
            let mut stderr = String::new();
            child.stderr.take().unwrap().read_to_string(&mut stderr)?;
            Ok((child.wait()?.code(), stdout, stderr))
        },
    )
    .unwrap();
    (status, stdout, stderr, calls.len())
}

#[test]
fn a_failure_on_the_second_try_follows_the_rows_before_it() {
    let refused = json!({"error": {"code": "forbidden", "message": "No"}});
    let then = Action::Reply {
        status: 403,
        body: refused.to_string(),
    };
    let (code, stdout, stderr, calls) = second_try(then, |_| {});
    assert_eq!((code, calls), (Some(3), 2));
    // The third row has its answer, but comes after the failure.
    let row: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(row["input"], "a");
    let error: Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(error["error"]["code"], "forbidden");
    assert_eq!(error["first_unfinished"], 2);
}

#[cfg(unix)]
#[test]
fn ctrl_c_during_the_second_try_stops_at_once() {
    let (code, stdout, stderr, calls) = second_try(Action::Stall, |child| {
        let pid = child.id().to_string();
        let sent = Command::new("kill").args(["-INT", &pid]).status();
        assert!(sent.unwrap().success());
    });
    assert_eq!((code, calls), (Some(130), 2));
    let row: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(row["input"], "a");
    let error: Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(error["first_unfinished"], 2);
}

#[test]
fn a_vcf_gets_every_answer_on_its_own_row() {
    let rows: String = (1..=120)
        .map(|pos| format!("chr1\t{pos}\t.\tG\tT\t.\t.\t.\n"))
        .collect();
    let vcf =
        format!("##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{rows}");
    let path = std::env::temp_dir().join(format!("hgvs-refusals-{}.vcf", std::process::id()));
    std::fs::write(&path, vcf).unwrap();
    let position = |input: &str| input.split('|').nth(1).unwrap().parse::<u64>().unwrap();
    let (out, _) = serve(
        |call| {
            if call.path == "/info" {
                return info(&json!({"max_batch_size": 500}));
            }
            let rows = sent(call).into_iter().enumerate().map(|(n, input)| {
                if n >= 10 {
                    return no_room(&input, "max_reply_bytes");
                }
                json!({"status": "ok", "input": input, "hgvs_g": "NC_000001.11:g.1G>T",
                    "clinvar": {"records": [{"variant_id": position(&input), "classifications": []}]}})
            });
            plain(200, &json!({"assembly": "GRCh38", "releases": {"clinvar": "2026-01"},
                "results": rows.collect::<Vec<_>>()}))
        },
        |url| {
            let mut vcf = command();
            vcf.args(["--url", url, "vcf", "--assembly", "GRCh38", "--fields", "clinvar"]).arg(&path);
            vcf.output()
        },
    )
    .unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = String::from_utf8(out.stdout).unwrap();
    assert_eq!(lines.lines().count(), 120);
    for (n, line) in lines.lines().enumerate() {
        let row: Value = serde_json::from_str(line).unwrap();
        let answer = &row["alts"][0]["result"]["clinvar"]["records"][0]["variant_id"];
        assert_eq!(
            (&row["row"], answer),
            (&json!(n + 1), &json!(n + 1)),
            "{line}"
        );
    }
}
