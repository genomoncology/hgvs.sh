use super::{batch, command, emitted_ok, envelope, request, wire_ok};
use hgvs_loopback::{Action, replay, scripted, serve, serve_calls};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, Write},
    process::{Command, Output, Stdio},
    thread,
};

const LARGE_NORMALIZE_INPUT: &str = "NC_000001.11:g.100001_155000del";

fn refusal(input: &str, code: &str, message: &str) -> Value {
    json!({"status": "error", "input": input, "error": {"code": code, "message": message}})
}

fn text_batch(variants: &[&str]) -> Command {
    let mut cmd = command();
    cmd.args(["annotate"])
        .args(variants)
        .args(["--fields", "clinvar.records.variant_id"]);
    cmd
}

fn json_lines(bytes: &[u8]) -> io::Result<Vec<Value>> {
    std::str::from_utf8(bytes)
        .map_err(io::Error::other)?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(io::Error::other))
        .collect()
}

fn large_deletion_row(reference: &str) -> Value {
    json!({
        "status": "ok",
        "input": LARGE_NORMALIZE_INPUT,
        "assembly": "GRCh38",
        "hgvs_g": LARGE_NORMALIZE_INPUT,
        "shift": "3prime",
        "allele_key": {
            "chrom": "1",
            "pos": 100001,
            "ref": reference,
            "alt": ""
        },
        "edit_kind": "del",
        "moved_by": 0,
        "left_bound": 100001,
        "right_bound": 100001
    })
}

use crate::unwritable_stdout;

fn closed_pipe_stdout() -> io::Result<Stdio> {
    let (read, write) = io::pipe()?;
    drop(read);
    Ok(Stdio::from(write))
}

#[test]
fn later_chunk_failure_reports_stop_position_and_earlier_refusals() {
    let err_row = refusal("bad", "invalid_input", "Bad input");
    let chunk1 = envelope(vec![wire_ok("one"), err_row.clone()]);
    let expected_emitted = vec![emitted_ok("one"), err_row];
    let inputs = ["one", "bad", "three", "four", "five"];

    for (status, failure, expected_exit) in [
        (
            503,
            json!({"error": {"code": "service_unavailable", "message": "Unavailable"}}),
            4,
        ),
        (
            429,
            json!({"error": {"code": "rate_limited", "message": "Too many requests"}}),
            3,
        ),
    ] {
        let replies = [(200, chunk1.as_str()), (status, &failure.to_string())];
        let mut text_cmd = text_batch(&inputs);
        text_cmd.args(["--parallel", "1", "--batch-size", "2", "--max-retries", "0"]);
        let (text_out, text_calls) =
            scripted(&replies, |url| text_cmd.args(["--url", url]).output()).unwrap();
        assert_eq!(text_calls.len(), 2, "must stop after failed chunk");
        assert_eq!(text_out.status.code(), Some(expected_exit));
        assert_eq!(
            String::from_utf8(text_out.stdout).unwrap(),
            "ClinVar example\none\tClinVar 123\n"
        );
        let text_err = String::from_utf8(text_out.stderr).unwrap();
        assert!(
            text_err.contains("input 2 'bad': invalid_input: Bad input\n"),
            "missing earlier refusal diagnostic in {text_err:?}"
        );
        assert!(
            text_err.ends_with("stopped before input 3: 1 refused earlier\n"),
            "text stderr must end with stop position and earlier refusal count, got {text_err:?}"
        );

        let mut json_cmd = batch(&inputs);
        json_cmd.args(["--parallel", "1", "--batch-size", "2", "--max-retries", "0"]);
        let (json_out, json_calls) =
            scripted(&replies, |url| json_cmd.args(["--url", url]).output()).unwrap();
        assert_eq!(json_calls.len(), 2, "must stop after failed chunk in JSON");
        assert_eq!(
            serde_json::from_str::<Value>(&json_calls[0].body).unwrap(),
            request(&["one", "bad"])
        );
        assert_eq!(
            serde_json::from_str::<Value>(&json_calls[1].body).unwrap(),
            request(&["three", "four"])
        );
        assert_eq!(json_out.status.code(), Some(expected_exit));
        assert_eq!(json_lines(&json_out.stdout).unwrap(), expected_emitted);
        let mut expected_err = failure;
        expected_err["first_unfinished"] = json!(3);
        expected_err["failed"] = json!(1);
        assert_eq!(
            serde_json::from_slice::<Value>(&json_out.stderr).unwrap(),
            expected_err
        );
    }
}

#[test]
fn row_service_faults_print_every_row_count_apart_and_exit_four() {
    let inputs = ["one", "faulted", "refused", "four"];
    for fault_code in [
        "internal_error",
        "service_unavailable",
        "timeout",
        "invalid_response",
    ] {
        let f_row = refusal("faulted", fault_code, "Backend fault");
        let r_row = refusal("refused", "source_unavailable", "Catalog unavailable");
        let c1 = envelope(vec![wire_ok("one"), f_row.clone()]);
        let c2 = envelope(vec![r_row.clone(), wire_ok("four")]);
        let expected_rows = vec![emitted_ok("one"), f_row, r_row, emitted_ok("four")];
        let replies = [(200, c1.as_str()), (200, c2.as_str())];

        let mut json_cmd = batch(&inputs);
        json_cmd.args(["--parallel", "1", "--batch-size", "2"]);
        let (json_out, calls) =
            scripted(&replies, |url| json_cmd.args(["--url", url]).output()).unwrap();
        assert_eq!(calls.len(), 2, "batch must finish all chunks");
        assert_eq!(json_out.status.code(), Some(4));
        assert_eq!(json_lines(&json_out.stdout).unwrap(), expected_rows);
        assert_eq!(
            serde_json::from_slice::<Value>(&json_out.stderr).unwrap(),
            json!({"failed": 1, "faults": 1})
        );

        let mut text_cmd = text_batch(&inputs);
        text_cmd.args(["--parallel", "1", "--batch-size", "2"]);
        let (text_out, calls) =
            scripted(&replies, |url| text_cmd.args(["--url", url]).output()).unwrap();
        assert_eq!(calls.len(), 2, "text batch must finish all chunks");
        assert_eq!(text_out.status.code(), Some(4));
        assert_eq!(
            String::from_utf8(text_out.stdout).unwrap(),
            "ClinVar example\none\tClinVar 123\nfour\tClinVar 123\n"
        );
        assert_eq!(
            String::from_utf8(text_out.stderr).unwrap(),
            format!(
                "input 2 'faulted': {fault_code}: Backend fault\ninput 3 'refused': source_unavailable: Catalog unavailable\n"
            )
        );
    }

    let only_fault = envelope(vec![wire_ok("one"), refusal("two", "timeout", "Timed out")]);
    let (out, _) = replay(&mut batch(&["one", "two"]), 200, &only_fault).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 0, "faults": 1})
    );

    let only_unavailable = envelope(vec![
        wire_ok("one"),
        refusal("two", "source_unavailable", "Catalog unavailable"),
    ]);
    let (out, _) = replay(&mut batch(&["one", "two"]), 200, &only_unavailable).unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 1})
    );
}

#[test]
fn valid_full_batch_over_one_point_three_megabytes_succeeds() {
    let deleted = "A".repeat(55_000);
    let row = large_deletion_row(&deleted);
    let body = crate::chunk(&vec![row; 25]).to_string();
    assert!(
        body.len() > 1_350_000,
        "scripted reply must exceed 1.3 MB, got {} bytes",
        body.len()
    );
    let inputs = vec![LARGE_NORMALIZE_INPUT; 25];
    let mut cmd = command();
    cmd.args(["--json", "normalize"]).args(&inputs);
    let (out, calls) = replay(&mut cmd, 200, &body).unwrap();
    assert_eq!(calls.len(), 1, "full default batch must use one request");
    assert_eq!(
        out.status.code(),
        Some(0),
        "valid >1.3 MB full batch must succeed, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty(), "unexpected stderr on valid batch");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 25);
}

#[test]
fn reply_past_size_limit_names_batch_size_and_exits_four() {
    let oversized = format!(
        "{}{}",
        envelope(vec![wire_ok("one"), wire_ok("two")]),
        " ".repeat(8 * 1024 * 1024 + 1024)
    );

    for json_mode in [false, true] {
        let mut cmd = if json_mode {
            batch(&["one", "two"])
        } else {
            text_batch(&["one", "two"])
        };
        cmd.args(["--batch-size", "2"]);
        let (out, calls) = replay(&mut cmd, 200, &oversized).unwrap();
        assert_eq!(calls.len(), 1, "oversized reply must not be retried");
        assert_eq!(out.status.code(), Some(4));
        assert!(
            out.stdout.is_empty(),
            "oversized reply must not write to stdout (json={json_mode})"
        );
        let stderr = String::from_utf8(out.stderr).unwrap();
        let message = if json_mode {
            serde_json::from_str::<Value>(&stderr).unwrap()["error"]["message"]
                .as_str()
                .unwrap()
                .to_owned()
        } else {
            stderr
        };
        assert!(
            message.contains("Send fewer variants at once"),
            "oversized error must advise sending fewer variants: {message:?}"
        );
        assert!(
            message.contains("--batch-size"),
            "oversized error must name --batch-size: {message:?}"
        );
        assert!(
            message.to_ascii_lowercase().contains("lower"),
            "oversized error must tell caller to lower --batch-size: {message:?}"
        );
    }

    // Rust SDK must name its own setter, not the command's --batch-size flag.
    let (sdk_err, _) = scripted(&[(200, &oversized)], |url| {
        let client = hgvs_sh::Client::new(url)
            .unwrap()
            .with_batch_size(std::num::NonZeroUsize::new(2).unwrap());
        let first = client.parse_batch(["one", "two"]).next().unwrap();
        Ok(first.unwrap_err())
    })
    .unwrap();
    assert_eq!(sdk_err.code(), "response_too_large");
    assert!(
        sdk_err.message().contains("Send fewer variants at once"),
        "Rust SDK error must advise sending fewer variants: {:?}",
        sdk_err.message()
    );
    assert!(
        sdk_err.message().contains("with_batch_size"),
        "Rust SDK error must name with_batch_size: {:?}",
        sdk_err.message()
    );
    assert!(
        !sdk_err.message().contains("--batch-size"),
        "Rust SDK error must not mention --batch-size: {:?}",
        sdk_err.message()
    );
}

#[test]
fn stdout_write_failure_other_than_broken_pipe_reports_one_line_and_exits_five() {
    let parse_reply = include_str!("../../../../conformance/parse/genomic.json");

    for json_mode in [false, true] {
        let (out, calls) = scripted(&[(200, parse_reply)], |url| {
            let mut cmd = command();
            if json_mode {
                cmd.arg("--json");
            }
            cmd.args(["--url", url, "parse", "NC_000001.11:g.942934A>T"])
                .stdout(unwritable_stdout()?)
                .stderr(Stdio::piped());
            cmd.output()
        })
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(5));
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(
            stderr.ends_with('\n') && stderr.lines().count() == 1,
            "non-pipe stdout failure must emit one stderr line (json={json_mode}), got {stderr:?}"
        );
        if json_mode {
            let err: Value = serde_json::from_str(&stderr).unwrap();
            assert_eq!(err["error"]["code"], "io_error");
        }
    }

    let offline_out = command()
        .args(["completions", "bash"])
        .stdout(unwritable_stdout().unwrap())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(offline_out.status.code(), Some(5));
    let offline_err = String::from_utf8(offline_out.stderr).unwrap();
    assert!(
        offline_err.ends_with('\n') && offline_err.lines().count() == 1,
        "offline non-pipe stdout failure must emit one stderr line, got {offline_err:?}"
    );
}

const ONE_VCF: &[u8] = b"##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr7\t140753336\t.\tA\tT\t99\tPASS\t.\n";
const ONE_TABLE: &[u8] = b"Gene\tcDNA\nKRAS\tc.34G>A\n";
const ONE_VAR: &str = "NC_000001.11:g.942934G>T";
const ONE_COD: &str = "NM_004333.6:c.1799T>A";

type Inv<'a> = (&'a [&'a str], &'a [u8]);
/// Every subcommand in `hgvs --help`: (name, service calls, large-output calls).
const COMMANDS: &[(&str, &[Inv<'_>], &[Inv<'_>])] = &[
    ("completions", &[], &[(&["completions", "bash"], b"")]),
    ("man", &[], &[(&["man"], b"")]),
    ("filter-fields", &[], &[(&["filter-fields"], b"")]),
    ("config", &[], &[]),
    ("shell", &[], &[]),
    // It asks no service. Its codes are tested in a real terminal.
    ("view", &[], &[]),
    ("info", &[(&["info"], b"")], &[]),
    (
        "parse",
        &[(&["parse", ONE_VAR], b"")],
        &[(&["parse", "-"], b"")],
    ),
    (
        "validate",
        &[(&["validate", ONE_VAR], b"")],
        &[(&["validate", "-"], b"")],
    ),
    (
        "normalize",
        &[(&["normalize", ONE_VAR], b"")],
        &[(&["normalize", "-"], b"")],
    ),
    (
        "c-to-p",
        &[(&["c-to-p", ONE_COD], b"")],
        &[(&["c-to-p", "-"], b"")],
    ),
    (
        "g-to-c",
        &[(&["g-to-c", ONE_VAR], b"")],
        &[(&["g-to-c", "-"], b"")],
    ),
    (
        "c-to-g",
        &[(&["c-to-g", ONE_COD], b"")],
        &[(&["c-to-g", "-"], b"")],
    ),
    (
        "transcripts",
        &[(&["transcripts", ONE_VAR], b"")],
        &[(&["transcripts", "-"], b"")],
    ),
    (
        "search",
        &[(&["search", "BRAF V600E"], b"")],
        &[(&["search", "-"], b"")],
    ),
    (
        "annotate",
        &[(&["annotate", ONE_COD], b"")],
        &[(&["annotate", "-"], b"")],
    ),
    (
        "gene",
        &[
            (&["gene", "H3-3A"], b""),
            (&["gene", "H3-3A", "--all"], b""),
        ],
        &[(&["gene", "H3-3A", "--all"], b"")],
    ),
    (
        "vcf",
        &[(&["vcf", "-"], ONE_VCF)],
        &[
            (&["vcf", "-q", "-"], ONE_VCF),
            (&["vcf", "-q", "--tsv", "-"], ONE_VCF),
            (&["vcf", "-q", "--out-format", "vcf", "-"], ONE_VCF),
        ],
    ),
    (
        "table",
        &[(&["table", "-"], ONE_TABLE)],
        &[(&["table", "-q", "-"], ONE_TABLE)],
    ),
];

fn run_with(
    url: Option<&str>,
    extra: &[&str],
    args: &[&str],
    stdin: &[u8],
    stdout: Stdio,
) -> Output {
    let mut cmd = command();
    if let Some(u) = url {
        cmd.args(["--url", u]);
    }
    let mut child = cmd
        .args(extra)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(stdout)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

const SERVICE_REFUSALS: &[(u16, &str, &str)] = &[
    (
        401,
        r#"{"error":{"code":"auth_required","message":"Denied"}}"#,
        "denied",
    ),
    (
        403,
        r#"{"error":{"code":"forbidden","message":"Forbidden"}}"#,
        "forbidden",
    ),
    (
        413,
        r#"{"error":{"code":"body_too_large","message":"Too large"}}"#,
        "too large",
    ),
    (
        429,
        r#"{"error":{"code":"rate_limited","message":"Busy"}}"#,
        "busy",
    ),
    (
        422,
        r#"{"error":{"code":"limit_exceeded","message":"Too long"}}"#,
        "too long",
    ),
    (
        422,
        r#"{"error":{"code":"limit.indel_span","message":"Span too large"}}"#,
        "span too large",
    ),
];

#[test]
fn exit_codes_for_every_service_command() {
    let help = String::from_utf8(command().arg("--help").output().unwrap().stdout).unwrap();
    let listed: BTreeSet<_> = help
        .split_once("\nCommands:\n")
        .unwrap()
        .1
        .lines()
        .take_while(|l| !l.trim().is_empty())
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| *n != "help")
        .collect();
    let tabled: BTreeSet<_> = COMMANDS.iter().map(|c| c.0).collect();
    assert_eq!(
        listed, tabled,
        "COMMANDS must cover every subcommand in `hgvs --help`"
    );

    let calls: Vec<Inv<'_>> = COMMANDS.iter().flat_map(|c| c.1.iter().copied()).collect();
    let check_all = |url: &str, extra: &[&str], want: i32, why: &str, needle: &str| {
        thread::scope(|s| {
            let jobs: Vec<_> = calls
                .iter()
                .map(|&(a, i)| {
                    s.spawn(move || (a, run_with(Some(url), extra, a, i, Stdio::piped())))
                })
                .collect();
            for (args, out) in jobs.into_iter().map(|j| j.join().unwrap()) {
                let err = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(want), "{args:?} ({why}): {err}");
                assert!(out.stdout.is_empty(), "{args:?} ({why}) wrote stdout");
                assert!(
                    err.to_ascii_lowercase().contains(needle),
                    "{args:?} ({why}) stderr missing {needle:?}: {err}"
                );
            }
        });
    };
    for &(status, body, needle) in SERVICE_REFUSALS {
        let ((), seen) = serve(
            move |_| (status, body.to_owned(), Vec::new()),
            |url| {
                check_all(url, &["--max-retries", "0"], 3, body, needle);
                Ok(())
            },
        )
        .unwrap();
        assert!(
            seen.len() >= calls.len(),
            "expected every service command to ask server for {body}: got {}",
            seen.len()
        );
    }
    let dead = scripted(&[], |url| Ok(url.to_owned())).unwrap().0;
    // A short deadline can expire during Winsock's own connection retries.
    check_all(
        &dead,
        &["--max-retries", "0"],
        4,
        "no connection",
        "connect",
    );
    serve_calls(
        |_, _| Action::Stall,
        |url| {
            check_all(
                url,
                &["--max-retries", "0", "--timeout", "150"],
                4,
                "timeout",
                "timed out",
            );
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn closed_pipe_and_full_disk_for_every_large_writer() {
    let check = |url: Option<&str>, args: &[&str], stdin: &[u8]| {
        let closed = run_with(url, &[], args, stdin, closed_pipe_stdout().unwrap());
        assert_eq!(
            closed.status.code(),
            Some(0),
            "closed pipe {args:?}: {}",
            String::from_utf8_lossy(&closed.stderr)
        );
        assert!(
            closed.stderr.is_empty(),
            "closed pipe {args:?}: {}",
            String::from_utf8_lossy(&closed.stderr)
        );
        let full = run_with(url, &[], args, stdin, unwritable_stdout().unwrap());
        assert_eq!(
            full.status.code(),
            Some(5),
            "full disk {args:?}: {}",
            String::from_utf8_lossy(&full.stderr)
        );
        let err = String::from_utf8(full.stderr).unwrap();
        assert!(
            err.ends_with('\n') && err.lines().count() == 1 && err.contains("write"),
            "full disk {args:?}: {err:?}"
        );
    };
    let batch = |name: &str| match name {
        "c-to-p" | "c-to-g" | "annotate" => ONE_COD,
        "search" => "BRAF V600E",
        _ => ONE_VAR,
    };
    for is_table in [false, true] {
        let srv: fn(&hgvs_loopback::Call) -> _ = if is_table {
            crate::check_table::recorded
        } else {
            crate::readme::conformance_reply
        };
        let (expected_svc, seen) = serve(srv, |url| {
            let mut svc_writers = 0usize;
            for &(name, svc, writes) in COMMANDS.iter().filter(|c| (c.0 == "table") == is_table) {
                for &(args, stdin) in writes {
                    let owned = if stdin.is_empty() && !svc.is_empty() && name != "gene" {
                        format!("{}\n", batch(name)).repeat(60).into_bytes()
                    } else {
                        stdin.to_vec()
                    };
                    if !svc.is_empty() {
                        svc_writers += 1;
                    }
                    check((!svc.is_empty()).then_some(url), args, &owned);
                }
            }
            Ok(svc_writers)
        })
        .unwrap();
        assert!(
            seen.len() >= expected_svc * 2,
            "each service writer must contact server for closed pipe and full disk (is_table={is_table})"
        );
    }
    #[cfg(unix)]
    check_full_disk_output_files();
}

#[cfg(unix)]
fn check_full_disk_output_files() {
    use std::fs;
    let bin = command().get_program().to_os_string();
    let dir = std::env::temp_dir().join(format!("hgvs-disk-full-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    for (is_table, args, stdin, name) in [
        (false, &["vcf", "-q", "-"][..], ONE_VCF, "vcf.ndjson"),
        (
            false,
            &["vcf", "-q", "--out-format", "vcf", "-"],
            ONE_VCF,
            "vcf.vcf.gz",
        ),
        (true, &["table", "-q", "-"], ONE_TABLE, "table.tsv"),
    ] {
        let srv: fn(&hgvs_loopback::Call) -> _ = if is_table {
            crate::check_table::recorded
        } else {
            crate::readme::conformance_reply
        };
        let path = dir.join(name);
        serve(srv, |url| {
            let mut child = Command::new("/bin/sh")
                .args(["-c", r#"trap '' XFSZ; ulimit -f 0; exec "$@""#, "sh"])
                .arg(&bin)
                .args(["--url", url])
                .args(args)
                .args(["-o", path.to_str().unwrap()])
                .env_clear()
                .env("HGVS_API_KEY", "")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let _ = child.stdin.take().unwrap().write_all(stdin);
            let out = child.wait_with_output()?;
            assert_eq!(
                out.status.code(),
                Some(5),
                "full disk -o {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                !out.stderr.is_empty() && !path.exists(),
                "full disk -o {args:?}"
            );
            Ok(())
        })
        .unwrap();
    }
    let leftovers: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).collect();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        leftovers.is_empty(),
        "full disk -o left temp files: {leftovers:?}"
    );
}
