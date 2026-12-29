use super::command;
use flate2::{Compression, write::GzEncoder};
use hgvs_loopback::{Action, replay, serve_calls};
use serde_json::{Value, json};
use std::{io::Write, process::Command};

fn batch(variants: &[&str]) -> Command {
    let mut cmd = command();
    cmd.args(["--json", "annotate"])
        .args(variants)
        .args(["--fields", "clinvar.records.variant_id"]);
    cmd
}

fn request(variants: &[&str]) -> Value {
    json!({"variants":variants,"transcripts":"canonical","fields":["clinvar.records.variant_id"]})
}

fn wire_ok(input: &str) -> Value {
    json!({
        "status": "ok",
        "input": input,
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "clinvar": {"records": [{"variant_id": 123}]}
    })
}

fn emitted_ok(input: &str) -> Value {
    json!({
        "status": "ok",
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "input": input,
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "clinvar": {"records": [{"variant_id": 123}]}
    })
}

fn envelope(rows: Vec<Value>) -> String {
    json!({
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "results": rows
    })
    .to_string()
}

#[test]
fn mixed_batch_keeps_duplicate_and_refusal() {
    let inputs = ["first", "refused", "first"];
    let rejected = json!({
        "status": "error",
        "input": "refused",
        "error": {"code": "invalid_input", "message": "Invalid position", "details": {"position": 0}}
    });
    let body = envelope(vec![
        wire_ok(inputs[0]),
        rejected.clone(),
        wire_ok(inputs[2]),
    ]);
    let expected_lines = vec![emitted_ok(inputs[0]), rejected, emitted_ok(inputs[2])];
    for strict in [false, true] {
        let mut cmd = batch(&inputs);
        if strict {
            cmd.arg("--fail-on-item-error");
        }
        let (output, calls) = replay(&mut cmd, 200, &body).unwrap();
        assert_eq!(calls.len(), 1, "one mixed batch must use a single request");
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].path, "/annotate");
        assert!(!calls[0].authorized, "anonymous batch sent credentials");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            request(&inputs)
        );
        assert_eq!(output.status.code(), Some(i32::from(strict)));
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.ends_with('\n'), "missing final newline");
        let actual = stdout
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(actual, expected_lines);
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stderr).unwrap(),
            json!({"failed": 1})
        );
    }
}

#[test]
fn quiet_silences_counts_on_stderr_for_all_batch_commands() {
    let inputs = ["first", "refused", "first"];
    let rejected = json!({
        "status": "error",
        "input": "refused",
        "error": {"code": "invalid_input", "message": "Invalid position"}
    });
    let faulted = json!({
        "status": "error",
        "input": "refused",
        "error": {"code": "timeout", "message": "Timed out"}
    });
    let annotate_refused = envelope(vec![wire_ok("first"), rejected.clone(), wire_ok("first")]);
    let annotate_fault = envelope(vec![wire_ok("first"), faulted, wire_ok("first")]);
    let parse_refused = json!({
        "results": [super::parse_row("first", "first"), rejected, super::parse_row("first", "first")]
    })
    .to_string();

    let annotate_args = [
        "annotate",
        "first",
        "refused",
        "first",
        "--fields",
        "clinvar.records.variant_id",
    ];
    let fail_args = [
        "annotate",
        "first",
        "refused",
        "first",
        "--fields",
        "clinvar.records.variant_id",
        "--fail-on-item-error",
    ];
    let parse_args = ["parse", "first", "refused", "first"];
    let cases: &[(&[&str], &str, i32)] = &[
        (&annotate_args, annotate_refused.as_str(), 0),
        (&fail_args, annotate_refused.as_str(), 1),
        (&annotate_args, annotate_fault.as_str(), 4),
        (&parse_args, parse_refused.as_str(), 0),
    ];

    // With -q, --json and --tsv must not write {"failed":...} counts on stderr,
    // while keeping stdout rows and exit codes unchanged.
    for format in ["--json", "--tsv"] {
        for &(sub_args, body, expected_exit) in cases {
            let mut cmd = command();
            cmd.args([format, "-q"]).args(sub_args);
            let (output, _) = replay(&mut cmd, 200, body).unwrap();
            assert_eq!(
                output.status.code(),
                Some(expected_exit),
                "wrong exit for {format} {sub_args:?}: stderr={}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                !output.stdout.is_empty(),
                "-q must keep stdout rows for {format} {sub_args:?}"
            );
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                "",
                "-q must silence stderr counts for {format} {sub_args:?}"
            );
        }
    }

    // Without -q, --json still writes {"failed":1} on stderr.
    let (loud, _) = replay(&mut batch(&inputs), 200, &annotate_refused).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&loud.stderr).unwrap(),
        json!({"failed": 1})
    );
    // With -q in text mode, item refusals are errors and still go to stderr.
    let mut text_cmd = command();
    text_cmd.args(["-q", "parse", "first", "refused", "first"]);
    let (text_out, _) = replay(&mut text_cmd, 200, &parse_refused).unwrap();
    assert_eq!(text_out.status.code(), Some(0));
    assert!(
        String::from_utf8(text_out.stderr)
            .unwrap()
            .contains("input 2 'refused': invalid_input: Invalid position")
    );
}

#[test]
fn a_packed_batch_gives_the_same_bytes_as_a_plain_one() {
    let inputs = ["first", "second"];
    let body = envelope(inputs.map(wire_ok).to_vec());
    let (plain, _) = replay(&mut batch(&inputs), 200, &body).unwrap();
    assert_eq!(plain.status.code(), Some(0));
    let mut packer = GzEncoder::new(Vec::new(), Compression::default());
    packer.write_all(body.as_bytes()).unwrap();
    let packed = packer.finish().unwrap();
    let (out, calls) = serve_calls(
        |_, _| Action::Packed {
            body: packed.clone(),
        },
        |url| batch(&inputs).args(["--url", url]).output(),
    )
    .unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(out, plain);
}

#[test]
fn wrong_count_rejects_the_entire_chunk() {
    let inputs = ["one", "two"];
    for rows in [
        vec![wire_ok("one")],
        vec![wire_ok("one"), wire_ok("two"), wire_ok("three")],
    ] {
        let reply = envelope(rows);
        let (output, calls) = replay(&mut batch(&inputs), 200, &reply).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(output.status.code(), Some(4));
        assert!(output.stdout.is_empty(), "unverified rows were written");
        let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
        assert_eq!(error["error"]["code"], "invalid_response");
    }
}

#[test]
fn swapped_replies_fail_both_positions_without_mislabeling_answers() {
    let inputs = ["one", "two", "three"];
    let reply = envelope(vec![wire_ok("two"), wire_ok("one"), wire_ok("three")]);
    let (out, _) = replay(&mut batch(&inputs), 200, &reply).unwrap();
    assert_eq!(out.status.code(), Some(4));
    crate::assert_rows(
        &out,
        &[
            crate::damaged("one"),
            crate::damaged("two"),
            emitted_ok("three"),
        ],
    );
}

#[test]
fn request_failure_preserves_completed_rows_and_stops() {
    let first = envelope(vec![wire_ok("one"), wire_ok("two")]);
    let expected = vec![emitted_ok("one"), emitted_ok("two")];
    let failure = json!({"error": {"code": "service_unavailable", "message": "Unavailable"}});
    let mut cmd = batch(&["one", "two", "three", "four", "five"]);
    cmd.args(["--parallel", "1", "--batch-size", "2", "--max-retries", "0"]);
    let (output, calls) =
        hgvs_loopback::scripted(&[(200, &first), (503, &failure.to_string())], |url| {
            cmd.args(["--url", url]).output()
        })
        .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        request(&["one", "two"])
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        request(&["three", "four"])
    );
    assert_eq!(output.status.code(), Some(4));
    let lines = String::from_utf8(output.stdout).unwrap();
    let rows = lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows, expected);
    let mut expected_failure = failure;
    expected_failure["first_unfinished"] = json!(3);
    expected_failure["failed"] = json!(0);
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stderr).unwrap(),
        expected_failure
    );
}

#[test]
fn sdk_splits_at_25_and_keeps_the_last_singleton_in_batch_format() {
    use hgvs_sh::{BatchItem, BatchRequest, Client};
    let first = envelope(vec![wire_ok("duplicate"); 25]);
    let last = envelope(vec![wire_ok("last")]);
    let mut variants = vec!["duplicate".to_owned(); 25];
    variants.push("last".to_owned());
    let (outcomes, calls) = hgvs_loopback::scripted(&[(200, &first), (200, &last)], |url| {
        let client = Client::new(url)
            .and_then(|c| c.with_parallel(std::num::NonZeroUsize::MIN))
            .map_err(std::io::Error::other)?;
        let request = BatchRequest::new(&variants).fields(["clinvar.records.variant_id"]);
        Ok(client
            .annotate_batch(request)
            .collect::<Result<Vec<_>, _>>())
    })
    .unwrap();
    let outcomes = outcomes.unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        request(&["duplicate"; 25])
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        request(&["last"])
    );
    assert_eq!(outcomes.len(), 26);
    assert!(matches!(
        outcomes.last(),
        Some(BatchItem::Ok { result }) if result.input == "last"
    ));
}

mod limits;
mod refusals;
mod resilience;

// Rules 2, 3 and 7 of `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.
// Synthetic rows use the same envelope as
// sdk_splits_at_25. Rc also proves neither the input nor its items need Send.
#[test]
fn stopping_after_ten_rows_bounds_input_and_cancels_stalled_requests() {
    use hgvs_loopback::{Action, serve_matching};
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };
    for parallel in [1usize, 4] {
        let body = envelope(vec![wire_ok("duplicate"); 25]);
        let (_, calls) = serve_matching(
            |_, payload| {
                if payload.contains("duplicate") {
                    Action::Delayed {
                        delay: Duration::from_millis(100),
                        status: 200,
                        body: body.clone(),
                    }
                } else {
                    Action::Stall
                }
            },
            |url| {
                let client = hgvs_sh::Client::new(url)
                    .unwrap()
                    .with_parallel(parallel.try_into().unwrap())
                    .unwrap();
                let read = Cell::new(0);
                let input = std::iter::repeat_with(|| {
                    read.set(read.get() + 1);
                    Rc::<str>::from(if read.get() <= 25 {
                        "duplicate"
                    } else {
                        "stall"
                    })
                });
                let request =
                    hgvs_sh::BatchRequest::new(input).fields(["clinvar.records.variant_id"]);
                let mut rows = client.annotate_batch(request);
                assert_eq!(read.get(), 0);
                for _ in 0..10 {
                    assert!(rows.next().unwrap().is_ok(), "expected an ordered row");
                }
                assert_eq!(read.get(), parallel * 25);
                let start = Instant::now();
                drop(rows);
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "drop waited for HTTP timeout"
                );
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(calls.len(), parallel);
    }
}

// Rule 7 of the same decision. Even the last occupied slot must close its socket
// on drop, so cancellation never waits for a stalled HTTP reply.
#[test]
fn cancel_the_only_in_flight_chunk() {
    use hgvs_loopback::{Action, serve_actions};
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };
    let flag = Arc::new(AtomicBool::new(false));
    let (_, calls) = serve_actions(
        vec![Action::Stall],
        |_| flag.store(true, Ordering::Release),
        |url| {
            let client = hgvs_sh::Client::new(url).unwrap().with_cancel(flag.clone());
            let start = Instant::now();
            let mut rows = client.parse_batch(["stall"]);
            assert_eq!(rows.next().unwrap().unwrap_err().code(), "cancelled");
            assert!(rows.next().is_none(), "cancellation must end the iterator");
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "waited for the stalled response"
            );
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 1);
}
