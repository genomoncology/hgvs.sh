use super::{close_after_one_line, command};
use hgvs_loopback::scripted;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const C_TO_P: &str = include_str!("../../../../conformance/map/protein.json");
const G: &str = "NC_000001.11:g.942934A>T";
const P: &str = "NP_004324.2:p.(V600E)";
const P_CANONICAL: &str = "NP_004324.2:p.(Val600Glu)";
const BAD: &str = "NC_000001.11:g.0G>T";

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempFile(PathBuf);

impl TempFile {
    fn write(contents: &[u8]) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("hgvs-cli-pipes-{}-{id}.txt", std::process::id()));
        fs::write(&path, contents)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn run_piped(
    args: &[&str],
    stdin: &[u8],
    replies: &[(u16, &str)],
) -> io::Result<(Output, Vec<hgvs_loopback::Call>)> {
    scripted(replies, |url| {
        let mut child = command()
            .args(["--url", url])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin);
        }
        child.wait_with_output()
    })
}

#[test]
fn pipe_good_bad_good_in_text_and_json() {
    let rows = [
        super::parse_row(G, G),
        super::refusal_row(BAD, "invalid_input", "Invalid position"),
        super::parse_row(P, P_CANONICAL),
    ];
    let body = json!({"results":rows}).to_string();
    let stdin = format!("{G}\n{BAD}\n{P}\n");

    let (text, calls) = run_piped(&["parse", "-"], stdin.as_bytes(), &[(200, &body)]).unwrap();
    assert_eq!(calls.len(), 1, "expected one batch request");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":[G, BAD, P]}),
        "wrong variants sent from pipe"
    );
    assert_eq!(text.status.code(), Some(0), "completed batch should exit 0");
    assert_eq!(
        String::from_utf8(text.stdout).unwrap(),
        format!("{G}\n{P_CANONICAL}\n"),
        "refusal must stay off stdout in text mode"
    );
    assert_eq!(
        String::from_utf8(text.stderr).unwrap(),
        format!("input 2 '{BAD}': invalid_input: Invalid position\n"),
        "text mode must emit one numbered refusal line with input on stderr"
    );

    let (strict, _) = run_piped(
        &["parse", "-", "--fail-on-item-error"],
        stdin.as_bytes(),
        &[(200, &body)],
    )
    .unwrap();
    assert_eq!(
        strict.status.code(),
        Some(1),
        "strict text batch with refusal should exit 1"
    );

    let (json_out, calls) =
        run_piped(&["--json", "parse", "-"], stdin.as_bytes(), &[(200, &body)]).unwrap();
    assert_eq!(calls.len(), 1, "expected one batch request in JSON mode");
    assert_eq!(json_out.status.code(), Some(0), "JSON batch should exit 0");
    let lines: Vec<Value> = String::from_utf8(json_out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines, rows, "JSON mode must keep all outcomes in order");
    assert_eq!(
        serde_json::from_slice::<Value>(&json_out.stderr).unwrap(),
        json!({"failed":1}),
        "JSON mode must keep failed count on stderr"
    );
}

#[test]
fn explicit_dash_and_implicit_stdin_match() {
    let rows = [super::parse_row(G, G), super::parse_row(P, P_CANONICAL)];
    let body = json!({"results":rows}).to_string();
    let stdin = format!("{G}\n{P}\n");

    let (explicit, explicit_calls) =
        run_piped(&["parse", "-"], stdin.as_bytes(), &[(200, &body)]).unwrap();
    let (implicit, implicit_calls) =
        run_piped(&["parse"], stdin.as_bytes(), &[(200, &body)]).unwrap();

    assert_eq!(explicit.status.code(), Some(0), "explicit '-' failed");
    assert_eq!(implicit.status.code(), Some(0), "implicit stdin failed");
    assert_eq!(explicit.stdout, implicit.stdout, "stdout differed");
    assert_eq!(explicit.stderr, implicit.stderr, "stderr differed");
    assert_eq!(explicit_calls.len(), 1, "expected one explicit call");
    assert_eq!(implicit_calls.len(), 1, "expected one implicit call");
    assert_eq!(
        explicit_calls[0].body, implicit_calls[0].body,
        "request body differed"
    );
}

#[test]
fn file_trims_line_ends_and_spaces_skips_blank_lines_and_keeps_other_content_literal() {
    let spaced = format!(" {P} ");
    let hash_line = "# keep literal";
    let file = TempFile::write(
        format!("\r\n{G}\r\n\r\n   \t \r\n{hash_line}\n{spaced}\r\n{P}").as_bytes(),
    )
    .unwrap();
    let expected_inputs = [G, hash_line, P, P];
    let rows = [
        super::parse_row(G, G),
        super::refusal_row(hash_line, "invalid_input", "Not a variant"),
        super::parse_row(P, P_CANONICAL),
        super::parse_row(P, P_CANONICAL),
    ];
    let body = json!({"results":rows}).to_string();

    let (out, calls) = scripted(&[(200, &body)], |url| {
        command()
            .args(["--url", url, "parse", "-f"])
            .arg(file.path())
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();

    assert_eq!(calls.len(), 1, "expected one batch request for file");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":expected_inputs}),
        "file lines were not normalized per spec"
    );
    assert_eq!(out.status.code(), Some(0), "file batch should exit 0");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{G}\n{P_CANONICAL}\n{P_CANONICAL}\n"),
        "expected three good rows on stdout"
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        format!("input 2 '{hash_line}': invalid_input: Not a variant\n"),
        "expected refusal at position 2 with input on stderr"
    );
}

#[test]
fn files_in_order_arguments_first_and_unreadable_file_exits_two_before_request() {
    let first = TempFile::write(format!("{G}\n").as_bytes()).unwrap();
    let second = TempFile::write(format!("{P}\n{G}").as_bytes()).unwrap();
    let body_two = json!({"results":[super::parse_row(G, G), super::parse_row(P, P_CANONICAL), super::parse_row(G, G)]})
        .to_string();

    let (out, calls) = scripted(&[(200, &body_two)], |url| {
        command()
            .args(["--url", url, "parse", "-f"])
            .arg(first.path())
            .arg("--file")
            .arg(second.path())
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "two small files should use one request");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":[G, P, G]}),
        "files must be read in order given"
    );
    assert_eq!(out.status.code(), Some(0), "two files failed");

    let body_mixed =
        json!({"results":[super::parse_row(P, P_CANONICAL), super::parse_row(G, G)]}).to_string();
    let (out, calls) = scripted(&[(200, &body_mixed)], |url| {
        command()
            .args(["--url", url, "parse", "-f"])
            .arg(first.path())
            .arg(P)
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "args + file should use one request");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":[P, G]}),
        "arguments must precede files"
    );
    assert_eq!(out.status.code(), Some(0), "args + file failed");

    let missing = first.path().with_extension("missing");
    for bad_path in [missing.as_path(), std::env::temp_dir().as_path()] {
        let (out, calls) = scripted(&[(200, &body_two)], |url| {
            command()
                .args(["--url", url, "parse", G, "-f"])
                .arg(first.path())
                .arg("-f")
                .arg(bad_path)
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(
            calls.is_empty(),
            "missing or unreadable file must fail before any request"
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "missing or unreadable file must exit 2"
        );
        assert!(out.stdout.is_empty(), "error contaminated stdout");
        assert!(!out.stderr.is_empty(), "missing error message on stderr");
    }
}

#[test]
fn sixty_lines_reports_global_one_based_refusal_position() {
    let inputs: Vec<String> = (1..=60).map(|n| format!("NC_000001.11:g.{n}A>T")).collect();
    let chunk_body = |slice: &[String], offset: usize| {
        let rows: Vec<Value> = slice
            .iter()
            .enumerate()
            .map(|(i, item)| {
                if offset + i + 1 == 31 {
                    super::refusal_row(item, "invalid_input", "Bad base at 31")
                } else {
                    super::parse_row(item, item)
                }
            })
            .collect();
        json!({"results":rows}).to_string()
    };
    let c1 = chunk_body(&inputs[0..25], 0);
    let c2 = chunk_body(&inputs[25..50], 25);
    let c3 = chunk_body(&inputs[50..60], 50);
    let stdin = inputs.join("\n") + "\n";

    let (out, calls) = run_piped(
        &["parse", "--parallel", "1", "--batch-size", "25"],
        stdin.as_bytes(),
        &[(200, &c1), (200, &c2), (200, &c3)],
    )
    .unwrap();

    assert_eq!(calls.len(), 3, "60 lines at batch size 25 need 3 requests");
    assert_eq!(out.status.code(), Some(0), "60-line batch should exit 0");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stdout_lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(stdout_lines.len(), 59, "59 good lines belong on stdout");
    assert!(
        !stdout_lines.contains(&inputs[30].as_str()),
        "refused item 31 must not appear on stdout"
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        format!("input 31 '{}': invalid_input: Bad base at 31\n", inputs[30]),
        "refusal position must be 1-based across all chunks"
    );
}

#[test]
fn early_reader_close_stops_sending_quietly_and_chunks_stream_before_eof() {
    let chunk = |a: &str, b: &str| {
        json!({"results":[super::parse_row(a, a), super::parse_row(b, b)]}).to_string()
    };
    let r1 = chunk("NC_000001.11:g.1A>T", "NC_000001.11:g.2A>T");
    let r2 = chunk("NC_000001.11:g.3A>T", "NC_000001.11:g.4A>T");
    let r3 = chunk("NC_000001.11:g.5A>T", "NC_000001.11:g.6A>T");
    let r4 = chunk("NC_000001.11:g.7A>T", "NC_000001.11:g.8A>T");

    // Only the first chunk goes in before the reader closes, which also proves streaming.
    let ((first_line, stderr), calls) =
        scripted(&[(200, &r1), (200, &r2), (200, &r3), (200, &r4)], |url| {
            close_after_one_line(
                &[
                    "--url",
                    url,
                    "parse",
                    "-",
                    "--parallel",
                    "1",
                    "--batch-size",
                    "2",
                ],
                b"NC_000001.11:g.1A>T\nNC_000001.11:g.2A>T\n",
                b"NC_000001.11:g.3A>T\nNC_000001.11:g.4A>T\n\
                  NC_000001.11:g.5A>T\nNC_000001.11:g.6A>T\n\
                  NC_000001.11:g.7A>T\nNC_000001.11:g.8A>T\n",
            )
        })
        .unwrap();

    assert_eq!(
        first_line, "NC_000001.11:g.1A>T\n",
        "first chunk must stream before stdin closes"
    );
    assert_eq!(
        stderr, "exit 0\n",
        "closed reader pipe must exit 0 and print nothing"
    );
    assert!(
        calls.len() <= 2,
        "must stop sending remaining chunks after pipe closes, sent {}",
        calls.len()
    );
}

#[test]
fn empty_input_and_duplicate_dash_are_usage_errors_without_request() {
    let empty_file = TempFile::write(b"\r\n  \n\t\r\n").unwrap();
    let empty_path = empty_file.path().to_str().unwrap();

    for (args, stdin, json_mode) in [
        (&["parse"][..], &b""[..], false),
        (&["--json", "parse"][..], &b""[..], true),
        (&["parse", "-"][..], &b"  \r\n\n"[..], false),
        (&["parse", "-f", empty_path][..], &b""[..], false),
        (&["parse", "-", "-"][..], G.as_bytes(), false),
        (&["--json", "parse", "-", "-"][..], G.as_bytes(), true),
    ] {
        let (out, calls) = run_piped(args, stdin, &[]).unwrap();
        assert!(
            calls.is_empty(),
            "usage error for {args:?} must send zero requests"
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "usage error for {args:?} must exit 2"
        );
        assert!(
            out.stdout.is_empty(),
            "usage error for {args:?} contaminated stdout"
        );
        if json_mode {
            let err: Value = serde_json::from_slice(&out.stderr).unwrap();
            assert_eq!(err["error"]["code"], "usage", "wrong JSON usage error code");
        } else {
            assert!(
                !out.stderr.is_empty(),
                "missing stderr message for {args:?}"
            );
        }
    }
}

#[test]
fn single_line_from_pipe_or_file_uses_batch_while_single_arg_stays_single() {
    let one_batch = json!({"results":[super::parse_row(G, G)]}).to_string();
    let one_file = TempFile::write(G.as_bytes()).unwrap();
    let file_path = one_file.path().to_str().unwrap();

    for (args, stdin) in [
        (&["parse", "-"][..], format!("{G}\n")),
        (&["parse"][..], format!("{G}\n")),
        (&["parse", "-f", file_path][..], String::new()),
    ] {
        let (out, calls) = run_piped(args, stdin.as_bytes(), &[(200, &one_batch)]).unwrap();
        assert_eq!(calls.len(), 1, "expected one request for {args:?}");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variants":[G]}),
            "{args:?} must send a batch even with one line"
        );
        assert_eq!(out.status.code(), Some(0), "{args:?} failed");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("{G}\n"),
            "wrong stdout for {args:?}"
        );
    }

    let refused = json!({"error":{"code":"invalid_input","message":"Invalid position"}});
    let (out, calls) = run_piped(&["parse", BAD], b"", &[(422, &refused.to_string())]).unwrap();
    assert_eq!(calls.len(), 1, "single arg must send one request");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variant":BAD}),
        "single arg must stay a single lookup"
    );
    assert_eq!(out.status.code(), Some(1), "single refusal must exit 1");
    assert!(
        out.stdout.is_empty(),
        "single refusal must leave stdout empty"
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "invalid_input: Invalid position\n",
        "single text refusal format changed"
    );
}

#[test]
fn quiet_validate_and_mapped_commands_work_from_pipes() {
    let ok = json!({"status":"ok","input":G,"assembly":"GRCh38","valid":true,"syntax_ok":true,"reference_ok":true,"issues":[]});
    let refused = super::refusal_row(BAD, "source_unavailable", "Unavailable");
    let body = super::chunk(&[ok, refused]).to_string();
    let stdin = format!("{G}\n{BAD}\n");

    let (out, calls) = run_piped(&["validate", "-q"], stdin.as_bytes(), &[(200, &body)]).unwrap();
    assert_eq!(calls.len(), 1, "expected one validate batch request");
    assert_eq!(
        out.status.code(),
        Some(1),
        "quiet validate with refusal exits 1"
    );
    assert!(
        out.stdout.is_empty(),
        "quiet validate must print nothing on stdout"
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        format!("input 2 '{BAD}': source_unavailable: Unavailable\n"),
        "quiet validate text refusal must be numbered with input on stderr"
    );

    let c_to_p_reply = super::chunk(&[
        serde_json::from_str(C_TO_P).unwrap(),
        super::refusal_row("NM_004333.6:c.1799A>T", "reference_mismatch", "Mismatch"),
    ])
    .to_string();
    let (out, calls) = run_piped(
        &["c-to-p"],
        b"NM_004333.6:c.1799T>A\nNM_004333.6:c.1799A>T\n",
        &[(200, &c_to_p_reply)],
    )
    .unwrap();
    assert_eq!(calls.len(), 1, "expected one c-to-p batch request");
    assert_eq!(out.status.code(), Some(0), "c-to-p batch should exit 0");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "NP_004324.2:p.(Val600Glu)\n",
        "c-to-p text batch must keep refusal off stdout"
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "input 2 'NM_004333.6:c.1799A>T': reference_mismatch: Mismatch\n",
        "c-to-p refusal must be numbered with input on stderr"
    );
}

#[cfg(unix)]
#[test]
fn closed_stderr_never_changes_exit_code() {
    use hgvs_loopback::{Action, serve_actions};
    use std::{process::Command, sync::mpsc, time::Duration};

    let run_closed_stderr = |args: &[&str], replies: &[(u16, &str)]| -> Option<i32> {
        scripted(replies, |url| {
            let mut child = command()
                .args(["--url", url])
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            drop(child.stderr.take());
            let out = child.wait_with_output()?;
            Ok(out.status.code())
        })
        .unwrap()
        .0
    };

    // Exit 1: mixed batch with --fail-on-item-error (JSON and text) and single refusal.
    let refused_batch = json!({
        "results": [
            super::parse_row(G, G),
            super::refusal_row(BAD, "invalid_input", "Invalid position"),
        ]
    })
    .to_string();
    assert_eq!(
        run_closed_stderr(
            &["--json", "parse", G, BAD, "--fail-on-item-error"],
            &[(200, &refused_batch)],
        ),
        Some(1),
        "closed stderr must not change JSON batch exit 1"
    );
    assert_eq!(
        run_closed_stderr(
            &["parse", G, BAD, "--fail-on-item-error"],
            &[(200, &refused_batch)],
        ),
        Some(1),
        "closed stderr must not change text batch exit 1"
    );
    let single_refusal = json!({"error":{"code":"invalid_input","message":"Invalid position"}});
    assert_eq!(
        run_closed_stderr(&["parse", BAD], &[(422, &single_refusal.to_string())]),
        Some(1),
        "closed stderr must not change single refusal exit 1"
    );

    // Exit 4: batch row with a service fault.
    let fault_batch = json!({
        "results": [
            super::parse_row(G, G),
            super::refusal_row(BAD, "timeout", "Timed out"),
        ]
    })
    .to_string();
    assert_eq!(
        run_closed_stderr(&["--json", "parse", G, BAD], &[(200, &fault_batch)]),
        Some(4),
        "closed stderr must not change batch fault exit 4"
    );

    // Exit 130: Ctrl-C during `hgvs gene` with closed stderr.
    let (arrived, arrivals) = mpsc::channel();
    let (code, _) = serve_actions(
        vec![Action::Stall],
        move |call| {
            let _ = arrived.send(call);
        },
        move |url| {
            let mut child = command()
                .args(["--url", url, "gene", "H3-3A"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            drop(child.stderr.take());
            arrivals
                .recv_timeout(Duration::from_secs(15))
                .map_err(io::Error::other)?;
            let pid = child.id().to_string();
            let sent = Command::new("kill").args(["-INT", &pid]).status()?;
            assert!(sent.success());
            Ok(child.wait_with_output()?.status.code())
        },
    )
    .unwrap();
    assert_eq!(
        code,
        Some(130),
        "closed stderr must not change SIGINT exit 130"
    );
}
