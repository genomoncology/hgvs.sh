//! Outside-in tests for CLI usability, error messages, exit codes and write errors.

use super::command;
use hgvs_loopback::{Action, replay, scripted, serve_actions};
use serde_json::{Value, json};
#[cfg(unix)]
use std::os::{fd::OwnedFd, unix::net::UnixDatagram};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

const G1: &str = "NC_000001.11:g.942934A>T";
const G2: &str = "NC_000007.14:g.140753336A>T";
const BAD: &str = "NC_000001.11:g.0G>T";
const CODING: &str = "NM_004333.6:c.1799T>A";

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hgvs-cli-usability-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn write(&self, rel: &str, content: &str) -> io::Result<PathBuf> {
        let path = self.0.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, content)?;
        Ok(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Nobody listens there, and the system never gives this port to a test server.
const CLOSED: &str = "127.0.0.1:1";

#[cfg(unix)]
const PTY_DRIVER: &str = r#"
import fcntl, json, os, pty, select, struct, subprocess, sys, termios, time

spec = json.loads(sys.argv[1])
stdin_pty = spec.get("stdin_pty", False)
stderr_pty = spec.get("stderr_pty", False)
env = {
    "PATH": os.environ.get("PATH", ""),
    "TERM": "xterm-256color",
    "HGVS_API_KEY": "",
}
env.update(spec.get("env", {}))

in_master = in_slave = None
err_master = err_slave = None
if stdin_pty:
    in_master, in_slave = pty.openpty()
    fcntl.ioctl(in_slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
if stderr_pty:
    err_master, err_slave = pty.openpty()
    fcntl.ioctl(err_slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))

proc = subprocess.Popen(
    spec["cmd"],
    stdin=in_slave if stdin_pty else subprocess.DEVNULL,
    stdout=subprocess.PIPE,
    stderr=err_slave if stderr_pty else subprocess.PIPE,
    env=env,
    close_fds=True,
)
if in_slave is not None:
    os.close(in_slave)
if err_slave is not None:
    os.close(err_slave)

if stdin_pty and spec.get("stdin_text") is not None:
    time.sleep(0.15)
    os.write(in_master, spec["stdin_text"].encode("utf-8"))
    time.sleep(0.1)
    os.write(in_master, b"\x04")

out_buf = bytearray()
err_buf = bytearray()
err_fd = err_master if stderr_pty else proc.stderr.fileno()

def pump(timeout=0.1):
    fds = [proc.stdout.fileno(), err_fd]
    r, _, _ = select.select(fds, [], [], timeout)
    got = False
    if proc.stdout.fileno() in r:
        chunk = os.read(proc.stdout.fileno(), 4096)
        if chunk:
            out_buf.extend(chunk)
            got = True
    if err_fd in r:
        try:
            chunk = os.read(err_fd, 4096)
        except OSError:
            chunk = b""
        if chunk:
            err_buf.extend(chunk)
            got = True
    return got

deadline = time.monotonic() + 20.0
while proc.poll() is None:
    rem = deadline - time.monotonic()
    if rem <= 0:
        proc.kill()
        raise RuntimeError(f"timed out; out={bytes(out_buf)!r} err={bytes(err_buf)!r}")
    pump(min(rem, 0.1))

for _ in range(5):
    if not pump(0.05):
        break
out_buf.extend(proc.stdout.read() or b"")
if not stderr_pty:
    err_buf.extend(proc.stderr.read() or b"")
if in_master is not None:
    os.close(in_master)
if err_master is not None:
    os.close(err_master)

print(json.dumps({
    "code": proc.returncode,
    "stdout": out_buf.decode("utf-8", errors="replace"),
    "stderr": err_buf.decode("utf-8", errors="replace"),
}))
"#;

#[cfg(unix)]
struct PtyOptions<'a> {
    stdin_pty: bool,
    stderr_pty: bool,
    stdin_text: Option<&'a str>,
    extra_env: &'a [(&'a str, &'a str)],
}

#[cfg(unix)]
fn run_pty(args: &[&str], opts: &PtyOptions<'_>) -> io::Result<(i64, String, String)> {
    let binary =
        std::env::var_os("HGVS_TEST_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_hgvs").into());
    let mut cmd_vec = vec![binary.to_string_lossy().into_owned()];
    cmd_vec.extend(args.iter().map(|s| (*s).to_owned()));
    let mut env_map = serde_json::Map::new();
    for &(k, v) in opts.extra_env {
        env_map.insert(k.to_owned(), json!(v));
    }
    let spec = json!({
        "cmd": cmd_vec,
        "stdin_pty": opts.stdin_pty,
        "stderr_pty": opts.stderr_pty,
        "stdin_text": opts.stdin_text,
        "env": env_map,
    })
    .to_string();
    let out = Command::new("python3")
        .args(["-c", PTY_DRIVER, &spec])
        .output()?;
    assert!(
        out.status.success(),
        "PTY driver failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let result: Value = serde_json::from_slice(&out.stdout).map_err(io::Error::other)?;
    Ok((
        result["code"].as_i64().unwrap(),
        result["stdout"].as_str().unwrap().to_owned(),
        result["stderr"].as_str().unwrap().to_owned(),
    ))
}

#[cfg(unix)]
fn unwritable_stdout() -> io::Result<Stdio> {
    Ok(Stdio::from(OwnedFd::from(UnixDatagram::unbound()?)))
}

#[cfg(unix)]
#[test]
fn help_and_version_failed_write_exits_five_and_closed_pipe_stays_quiet() {
    let cases: &[&[&str]] = &[
        &["--help"],
        &["--version"],
        &["parse", "--help"],
        &["help", "parse"],
    ];

    for &args in cases {
        let out = command()
            .args(args)
            .stdout(unwritable_stdout().unwrap())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(5),
            "failed stdout write for {args:?} must exit 5, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("io_error"),
            "failed stdout write for {args:?} must report io_error, got: {stderr:?}"
        );

        if Path::new("/dev/full").exists() {
            let full = fs::OpenOptions::new()
                .write(true)
                .open("/dev/full")
                .unwrap();
            let out = command()
                .args(args)
                .stdout(Stdio::from(full))
                .stderr(Stdio::piped())
                .output()
                .unwrap();
            assert_eq!(
                out.status.code(),
                Some(5),
                "/dev/full write for {args:?} must exit 5, stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.contains("io_error"),
                "/dev/full write for {args:?} must report io_error, got: {stderr:?}"
            );
        }

        let mut child = command()
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let out = child.wait_with_output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "closed pipe for {args:?} must exit 0, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stderr.is_empty(),
            "closed pipe for {args:?} must stay quiet, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn positional_existing_file_is_usage_error_and_sends_nothing() {
    let dir = TempDir::new("pos-file").unwrap();
    dir.write("a.txt", &format!("{G1}\n")).unwrap();
    dir.write("b.txt", &format!("{G2}\n")).unwrap();

    let long = format!("{}.txt", "long".repeat(25));
    dir.write(&long, &format!("{G1}\n")).unwrap();

    for (args, name) in [
        (&["parse", G1, "b.txt"][..], "b.txt"),
        (&["parse", "--", "b.txt"], "b.txt"),
        (&["parse", &long], &long),
    ] {
        let (out, calls) = scripted(&[], |url| {
            command()
                .current_dir(dir.path())
                .args(["--url", url])
                .args(args)
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(
            calls.is_empty(),
            "existing file argument {args:?} must send zero requests"
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "existing file argument {args:?} must exit 2"
        );
        assert!(out.stdout.is_empty(), "error must stay off stdout");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(&format!("'{name}' is a file. Use -f {name}.")),
            "unexpected message for {args:?}: {stderr:?}"
        );
    }
}

#[test]
fn empty_positional_argument_names_position_and_sends_nothing() {
    for (args, expected_pos) in [(&["parse", ""][..], "1"), (&["parse", G1, ""][..], "2")] {
        let (out, calls) = scripted(&[], |url| {
            command()
                .args(["--url", url])
                .args(args)
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(
            calls.is_empty(),
            "empty argument {args:?} must send zero requests"
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "empty argument {args:?} must exit 2"
        );
        assert!(out.stdout.is_empty(), "error must stay off stdout");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_pos) && stderr.to_ascii_lowercase().contains("variable"),
            "empty argument message for {args:?} must name position {expected_pos} and unset shell variable, got: {stderr:?}"
        );
    }
}

fn check_multi_file_json_and_tsv(dir: &TempDir, batch_reply: &str) {
    let (out, calls) = scripted(&[(200, batch_reply)], |url| {
        command()
            .current_dir(dir.path())
            .args([
                "--url", url, "--json", "parse", "-f", "a.txt", "-f", "b.txt",
            ])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "two small files must use one batch request");
    assert_eq!(out.status.code(), Some(0), "two-file JSON parse failed");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let raw_lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(raw_lines.len(), 4, "expected 4 JSON lines: {stdout}");
    for (idx, ((line, expected_file), second_key)) in raw_lines
        .iter()
        .zip(["a.txt", "a.txt", "b.txt", "b.txt"])
        .zip(["\"hgvs\":", "\"error\":", "\"hgvs\":", "\"error\":"])
        .enumerate()
    {
        let parsed: Value = serde_json::from_str(line).unwrap();
        assert_eq!(
            parsed["source_file"], expected_file,
            "row {idx} missing source_file: {line}"
        );
        let status_pos = line.find("\"status\":").unwrap();
        let second_pos = line.find(second_key).unwrap();
        let source_pos = line.find("\"source_file\":").unwrap();
        assert!(
            status_pos < second_pos && second_pos < source_pos,
            "row {idx} JSON key order wrong: {line}"
        );
    }

    let (out, _) = scripted(&[(200, batch_reply)], |url| {
        command()
            .current_dir(dir.path())
            .args(["--url", url, "--tsv", "parse", "-f", "a.txt", "-f", "b.txt"])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "two-file TSV parse failed");
    let tsv = String::from_utf8(out.stdout).unwrap();
    let rows: Vec<Vec<&str>> = tsv.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(rows.len(), 5, "header + 4 rows: {tsv}");
    assert_eq!(rows[0][0], "input", "TSV col 0 must be input");
    assert_eq!(rows[0][1], "status", "TSV col 1 must be status");
    assert_eq!(
        rows[0][2], "source_file",
        "TSV col 2 must be source_file after status"
    );
    for (row, expected_file) in rows[1..].iter().zip(["a.txt", "a.txt", "b.txt", "b.txt"]) {
        assert_eq!(row.len(), rows[0].len(), "TSV column count mismatch: {tsv}");
        assert_eq!(row[2], expected_file, "wrong TSV source_file cell: {row:?}");
    }
}

fn check_multi_file_text_and_stdin(dir: &TempDir, batch_reply: &str) {
    let (out, _) = scripted(&[(200, batch_reply)], |url| {
        command()
            .current_dir(dir.path())
            .args(["--url", url, "parse", "-f", "a.txt", "-f", "b.txt"])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "two-file text parse failed");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("a.txt:{G1}\nb.txt:{G2}\n"),
        "multi-file text stdout must start with FILE:"
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        format!(
            "a.txt: input 2 '{BAD}': invalid_input: Bad in a\nb.txt: input 4 '{BAD}': invalid_input: Bad in b\n"
        ),
        "multi-file text refusals must start with FILE: input N 'INPUT': counting across all files"
    );

    let stdin_reply = json!({
        "results": [
            super::parse_ok_row(G2),
            super::parse_ok_row(G1),
            super::refusal_row(BAD,"invalid_input", "Bad in a"),
        ]
    })
    .to_string();
    let (out, _) = scripted(&[(200, &stdin_reply)], |url| {
        let mut child = command()
            .current_dir(dir.path())
            .args(["--url", url, "--json", "parse", "-", "-f", "a.txt"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(format!("{G2}\n").as_bytes());
        }
        child.wait_with_output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "stdin + file parse failed");
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["source_file"], "-", "stdin must be named '-'");
    assert_eq!(lines[1]["source_file"], "a.txt", "second row from a.txt");
    assert_eq!(lines[2]["source_file"], "a.txt", "third row from a.txt");
}

#[test]
fn multi_file_attribution_in_json_tsv_and_text_with_single_file_unchanged() {
    let dir = TempDir::new("multi-file").unwrap();
    dir.write("a.txt", &format!("{G1}\n{BAD}\n")).unwrap();
    dir.write("b.txt", &format!("{G2}\n{BAD}\n")).unwrap();

    let batch_reply = json!({
        "results": [
            super::parse_ok_row(G1),
            super::refusal_row(BAD,"invalid_input", "Bad in a"),
            super::parse_ok_row(G2),
            super::refusal_row(BAD,"invalid_input", "Bad in b"),
        ]
    })
    .to_string();

    check_multi_file_json_and_tsv(&dir, &batch_reply);
    check_multi_file_text_and_stdin(&dir, &batch_reply);

    let single_file_reply = json!({
        "results": [
            super::parse_ok_row(G1),
            super::refusal_row(BAD,"invalid_input", "Bad in a"),
        ]
    })
    .to_string();
    let (out_json, _) = scripted(&[(200, &single_file_reply)], |url| {
        command()
            .current_dir(dir.path())
            .args(["--url", url, "--json", "parse", "-f", "a.txt"])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    for line in String::from_utf8(out_json.stdout).unwrap().lines() {
        let parsed: Value = serde_json::from_str(line).unwrap();
        assert!(
            parsed.get("source_file").is_none(),
            "single file JSON must not include source_file: {line}"
        );
    }
    let (out_text, _) = scripted(&[(200, &single_file_reply)], |url| {
        command()
            .current_dir(dir.path())
            .args(["--url", url, "parse", "-f", "a.txt"])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(
        String::from_utf8(out_text.stdout).unwrap(),
        format!("{G1}\n"),
        "single file text stdout must stay unprefixed"
    );
    assert_eq!(
        String::from_utf8(out_text.stderr).unwrap(),
        format!("input 2 '{BAD}': invalid_input: Bad in a\n"),
        "single file text refusal must stay unprefixed"
    );
}

fn assert_selection_error(
    args: &[&str],
    envs: &[(&str, &str)],
    expected_exit: i32,
    bad_value: &str,
    suggestion: &str,
) {
    let mut cmd = command();
    cmd.args(args).envs(envs.iter().copied());
    let (out, calls) = replay(&mut cmd, 200, "").unwrap();
    assert!(calls.is_empty(), "invalid selection must send zero calls");
    assert_eq!(
        out.status.code(),
        Some(expected_exit),
        "unexpected exit code for {args:?} {envs:?}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let err: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(
        err["error"]["code"], "invalid_config",
        "SDK error code must stay invalid_config"
    );
    let msg = err["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains(bad_value) && msg.contains(suggestion),
        "message must name {bad_value:?} and suggest {suggestion:?}, got: {msg:?}"
    );
}

#[test]
fn invalid_flag_values_exit_two_and_suggest_nearest_while_env_and_file_exit_five() {
    let dir = TempDir::new("bad-sel").unwrap();
    let cfg = dir.write("cfg.toml", "fields = [\"clnvar\"]\n").unwrap();

    assert_selection_error(
        &["--json", "annotate", CODING, "--fields", "clnvar"],
        &[],
        2,
        "clnvar",
        "clinvar",
    );
    assert_selection_error(
        &[
            "--json",
            "annotate",
            CODING,
            "--fields",
            "clinvar.records.varint_id",
        ],
        &[],
        2,
        "clinvar.records.varint_id",
        "clinvar.records.variant_id",
    );
    assert_selection_error(
        &["--json", "annotate", CODING],
        &[("HGVS_FIELDS", "clnvar")],
        5,
        "clnvar",
        "clinvar",
    );
    assert_selection_error(
        &[
            "--json",
            "--config",
            cfg.to_str().unwrap(),
            "annotate",
            CODING,
        ],
        &[],
        5,
        "clnvar",
        "clinvar",
    );
}

#[test]
fn config_profile_and_connection_errors_name_targets_without_leaking_url_secrets() {
    let dir = TempDir::new("targets").unwrap();
    let missing = dir.path().join("no-such-config.toml");
    let cfg = dir
        .write("valid.toml", "[profiles.clinvar]\nfields = [\"clinvar\"]\n")
        .unwrap();

    let out = command()
        .args(["--config", missing.to_str().unwrap(), "parse", G1])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "missing config must exit 5");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("no-such-config.toml"),
        "missing config error must name path: {stderr:?}"
    );

    let out = command()
        .args([
            "--config",
            cfg.to_str().unwrap(),
            "--profile",
            "staging",
            "parse",
            G1,
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "unknown --profile flag must exit 2"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("staging"),
        "unknown profile error must name profile: {stderr:?}"
    );

    let host_port = CLOSED;
    let url_with_path = format!("http://{host_port}/secret-base-path");
    let out = command()
        .args(["--url", &url_with_path, "--max-retries", "0", "parse", G1])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "refused connection must exit 4");
    assert!(
        out.stdout.is_empty(),
        "refused connection must leave stdout empty"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(host_port),
        "refused connection must name host and port {host_port}: {stderr:?}"
    );
    assert!(
        stderr.contains("url setting") && stderr.contains("HGVS_URL"),
        "refused connection must say to check the url setting or HGVS_URL: {stderr:?}"
    );
    assert!(
        !stderr.contains("secret-base-path"),
        "URL path must not appear in output: {stderr:?}"
    );

    let secret_url =
        format!("http://alice:secret-password@{host_port}/secret-path?token=secret-query");
    for (args, envs) in [
        (&["--url", secret_url.as_str(), "parse", G1][..], &[][..]),
        (&["parse", G1][..], &[("HGVS_URL", secret_url.as_str())][..]),
    ] {
        let out = command()
            .args(args)
            .envs(envs.iter().copied())
            .output()
            .unwrap();
        assert!(out.stdout.is_empty(), "bad URL must leave stdout empty");
        let stderr = String::from_utf8_lossy(&out.stderr);
        for forbidden in ["alice", "secret-password", "secret-path", "secret-query"] {
            assert!(
                !stderr.contains(forbidden),
                "URL secret component {forbidden:?} leaked in stderr: {stderr:?}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn no_input_on_terminal_prints_example_and_help_pointer() {
    let (code, stdout, stderr) = run_pty(
        &["parse"],
        &PtyOptions {
            stdin_pty: true,
            stderr_pty: false,
            stdin_text: None,
            extra_env: &[],
        },
    )
    .unwrap();
    assert_eq!(code, 2, "parse with no input on tty must exit 2");
    assert!(stdout.is_empty(), "error must stay off stdout");
    assert!(
        stderr.contains("hgvs parse '") && stderr.contains("Try 'hgvs parse --help'"),
        "no-input message must give an example and help pointer, got: {stderr:?}"
    );
}

#[cfg(unix)]
#[test]
fn stdin_dash_on_terminal_prints_keyboard_notice_unless_quiet_or_piped() {
    let reply = json!({"results": [super::parse_ok_row(G1)]}).to_string();
    let expected_notice =
        "Reading variants from the keyboard, one per line. Press Ctrl-D to finish.";
    let input = format!("{G1}\n");

    let ((code, stdout, stderr), calls) = scripted(&[(200, &reply)], |url| {
        run_pty(
            &["--url", url, "parse", "-"],
            &PtyOptions {
                stdin_pty: true,
                stderr_pty: false,
                stdin_text: Some(&input),
                extra_env: &[],
            },
        )
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "tty parse - must send 1 request");
    assert_eq!(code, 0, "parse - on tty failed: {stderr:?}");
    assert_eq!(stdout, format!("{G1}\n"), "wrong stdout for tty parse -");
    assert!(
        stderr.contains(expected_notice),
        "expected keyboard notice on stderr, got: {stderr:?}"
    );

    let ((code, stdout, stderr), calls) = scripted(&[(200, &reply)], |url| {
        run_pty(
            &["--url", url, "-q", "parse", "-"],
            &PtyOptions {
                stdin_pty: true,
                stderr_pty: false,
                stdin_text: Some(&input),
                extra_env: &[],
            },
        )
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "-q tty parse - must send 1 request");
    assert_eq!(code, 0, "-q parse - on tty failed: {stderr:?}");
    assert_eq!(stdout, format!("{G1}\n"), "wrong stdout for -q tty parse -");
    assert!(
        !stderr.contains(expected_notice),
        "-q must suppress keyboard notice, got: {stderr:?}"
    );

    let (out, calls) = scripted(&[(200, &reply)], |url| {
        let mut child = command()
            .args(["--url", url, "parse", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(input.as_bytes());
        }
        child.wait_with_output()
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "piped parse - must send 1 request");
    assert_eq!(out.status.code(), Some(0), "piped parse - failed");
    assert!(
        out.stderr.is_empty(),
        "piped stdin must not print keyboard notice, got: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn single_slow_lookup_shows_host_progress_after_one_second_and_clears() {
    let reply = super::parse_ok_row(G1).to_string();
    let mut observed_host = String::new();
    let ((code, stdout, stderr), calls) = serve_actions(
        vec![Action::Delayed {
            delay: Duration::from_millis(1250),
            status: 200,
            body: reply.clone(),
        }],
        |_| {},
        |url| {
            observed_host = url.trim_start_matches("http://").to_owned();
            run_pty(
                &["--url", url, "parse", G1],
                &PtyOptions {
                    stdin_pty: false,
                    stderr_pty: true,
                    stdin_text: None,
                    extra_env: &[("NO_COLOR", "1")],
                },
            )
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 1, "slow single lookup must send 1 request");
    assert_eq!(code, 0, "slow single lookup failed: {stderr:?}");
    assert_eq!(stdout, format!("{G1}\n"), "stdout must remain clean");
    assert!(
        stderr.contains('\r') && stderr.contains(&observed_host),
        "slow single lookup must show host {observed_host:?} on stderr TTY even with NO_COLOR=1, got: {stderr:?}"
    );
    assert!(
        stderr.ends_with('\r'),
        "progress line must clear before exiting, got: {stderr:?}"
    );

    let ((code, stdout, stderr), calls) = serve_actions(
        vec![Action::Reply {
            status: 200,
            body: reply,
        }],
        |_| {},
        |url| {
            run_pty(
                &["--url", url, "parse", G1],
                &PtyOptions {
                    stdin_pty: false,
                    stderr_pty: true,
                    stdin_text: None,
                    extra_env: &[],
                },
            )
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 1, "fast single lookup must send 1 request");
    assert_eq!(code, 0, "fast single lookup failed");
    assert_eq!(stdout, format!("{G1}\n"), "fast stdout mismatch");
    assert!(
        stderr.is_empty(),
        "fast single lookup must show no progress, got: {stderr:?}"
    );
}

fn check_file_dash_stdin_and_duplicates(dir: &TempDir) {
    let reply_one = json!({"results": [super::parse_ok_row(G2)]}).to_string();
    let (out, calls) = scripted(&[(200, &reply_one)], |url| {
        let mut child = command()
            .args(["--url", url, "parse", "-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(format!("{G2}\n").as_bytes());
        }
        child.wait_with_output()
    })
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "-f - must read stdin, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(calls.len(), 1, "-f - must send one batch request");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{G2}\n"),
        "-f - stdout mismatch"
    );

    let reply_ab =
        json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string();
    let (out, calls) = scripted(&[(200, &reply_ab)], |url| {
        let mut child = command()
            .current_dir(dir.path())
            .args(["--url", url, "--json", "parse", "-f", "a.txt", "-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(format!("{G2}\n").as_bytes());
        }
        child.wait_with_output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "-f a.txt -f - must succeed");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants": [G1, G2]}),
        "-f a.txt -f - request order mismatch"
    );
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["source_file"], "a.txt", "first row from a.txt");
    assert_eq!(lines[1]["source_file"], "-", "second row from stdin");

    for dup_args in [
        &["parse", "-", "-f", "-"][..],
        &["parse", "-f", "-", "-"],
        &["parse", "-f", "-", "-f", "-"],
    ] {
        let (out, calls) = scripted(&[], |url| {
            command()
                .args(["--url", url])
                .args(dup_args)
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(calls.is_empty(), "duplicate stdin must send nothing");
        assert_eq!(
            out.status.code(),
            Some(2),
            "duplicate stdin {dup_args:?} must exit 2"
        );
        assert!(
            out.stdout.is_empty(),
            "duplicate stdin must leave stdout empty"
        );
    }
}

#[test]
fn glob_files_in_order_and_file_dash_stdin_with_duplicate_dash_refused() {
    let dir = TempDir::new("glob-files").unwrap();
    dir.write("a.txt", &format!("{G1}\n")).unwrap();
    dir.write("b.txt", &format!("{G2}\n")).unwrap();
    dir.write("c.txt", &format!("{CODING}\n")).unwrap();

    // Shell glob expansion: `hgvs parse -f *.txt` becomes `-f a.txt b.txt c.txt`.
    let reply_ab =
        json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string();
    let (out, calls) = scripted(&[(200, &reply_ab)], |url| {
        command()
            .current_dir(dir.path())
            .args(["--url", url, "--json", "parse", "-f", "a.txt", "b.txt"])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "globbed -f a.txt b.txt must succeed, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(calls.len(), 1, "expected one batch request");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants": [G1, G2]}),
        "globbed files must be read in order written"
    );
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["source_file"], "a.txt", "row 0 source_file");
    assert_eq!(lines[1]["source_file"], "b.txt", "row 1 source_file");

    // Interleaved order: `-f a.txt c.txt -f b.txt` must read a.txt, c.txt, b.txt.
    let reply_acb = json!({
        "results": [super::parse_ok_row(G1), super::parse_ok_row(CODING), super::parse_ok_row(G2)]
    })
    .to_string();
    let (out, calls) = scripted(&[(200, &reply_acb)], |url| {
        command()
            .current_dir(dir.path())
            .args(["--url", url, "parse", "-f", "a.txt", "c.txt", "-f", "b.txt"])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "interleaved -f and file args must succeed, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants": [G1, CODING, G2]}),
        "files must preserve exact command-line order"
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("a.txt:{G1}\nc.txt:{CODING}\nb.txt:{G2}\n"),
        "interleaved text stdout mismatch"
    );

    check_file_dash_stdin_and_duplicates(&dir);
}

#[test]
fn tsv_batch_holds_header_until_first_batch_succeeds() {
    let closed_url = format!("http://{CLOSED}");
    let out = command()
        .args([
            "--url",
            &closed_url,
            "--max-retries",
            "0",
            "--tsv",
            "parse",
            G1,
            G2,
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "refused TSV batch must exit 4");
    assert!(
        out.stdout.is_empty(),
        "refused TSV batch must not print a header, got: {}",
        String::from_utf8_lossy(&out.stdout)
    );

    let err_500 = json!({"error": {"code": "internal_error", "message": "Boom"}}).to_string();
    for (status, body) in [(500, err_500.as_str()), (200, "not-json")] {
        let (out, _) = scripted(&[(status, body)], |url| {
            command()
                .args(["--url", url, "--max-retries", "0", "--tsv", "parse", G1, G2])
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert_eq!(out.status.code(), Some(4), "failed TSV batch must exit 4");
        assert!(
            out.stdout.is_empty(),
            "failed TSV batch (status {status}) must not print a header, got: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

#[test]
fn invalid_toml_names_file_line_col_without_secret_and_vcf_output_error_names_path() {
    let dir = TempDir::new("toml-and-vcf-path").unwrap();
    let secret = "super-secret-toml-token-9911";
    let broken = dir
        .write(
            "broken.toml",
            &format!("url = \"https://hgvs.sh\"\napi_key = \"{secret}\" = invalid\n"),
        )
        .unwrap();

    for extra in [&[][..], &["--json"][..]] {
        let (out, calls) = scripted(&[], |url| {
            command()
                .args(["--url", url, "--config", broken.to_str().unwrap()])
                .args(extra)
                .args(["parse", G1])
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(calls.is_empty(), "invalid TOML must send zero requests");
        assert_eq!(out.status.code(), Some(5), "invalid TOML must exit 5");
        assert!(out.stdout.is_empty(), "invalid TOML must stay off stdout");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("broken.toml"),
            "invalid TOML must name file: {stderr:?}"
        );
        assert!(
            stderr.contains("line 2") && stderr.contains("column "),
            "invalid TOML must name line 2 and column: {stderr:?}"
        );
        assert!(
            !stderr.contains(secret),
            "invalid TOML must never echo line content or secrets: {stderr:?}"
        );
    }

    let vcf = dir
        .write(
            "sample.vcf",
            "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr1\t942934\t.\tG\tT\t.\tPASS\t.\n",
        )
        .unwrap();
    let bad_out = dir.path().join("no-such-dir").join("annotated.vcf");
    let (out, calls) = scripted(&[], |url| {
        command()
            .args([
                "--url",
                url,
                "vcf",
                vcf.to_str().unwrap(),
                "--out-format",
                "vcf",
                "-o",
                bad_out.to_str().unwrap(),
            ])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert!(calls.is_empty(), "unwritable -o must send zero requests");
    assert_eq!(out.status.code(), Some(5), "unwritable -o must exit 5");
    assert!(out.stdout.is_empty(), "unwritable -o must stay off stdout");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("annotated.vcf") && stderr.contains("no-such-dir"),
        "failed vcf -o must name the output path: {stderr:?}"
    );
}

#[test]
fn text_batch_refusal_shows_sanitized_truncated_input_while_json_and_tsv_unchanged() {
    let long_bad = "X".repeat(100);
    let ctrl_bad = "bad\x1b[31m\t\x07val";
    let reply = json!({
        "results": [
            super::parse_ok_row(G1),
            super::refusal_row("not-hgvs","invalid_input", "Not valid"),
            super::refusal_row(&long_bad,"invalid_input", "Too long"),
            super::refusal_row(ctrl_bad,"invalid_input", "Control chars"),
        ]
    })
    .to_string();

    let (text_out, calls) = scripted(&[(200, &reply)], |url| {
        command()
            .args(["--url", url, "parse", G1, "not-hgvs", &long_bad, ctrl_bad])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "expected one batch request");
    assert_eq!(
        text_out.status.code(),
        Some(0),
        "text batch should complete with exit 0"
    );
    assert_eq!(
        String::from_utf8(text_out.stdout).unwrap(),
        format!("{G1}\n"),
        "text batch stdout must hold only ok row"
    );
    let stderr = String::from_utf8(text_out.stderr).unwrap();
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 3, "expected 3 refusal lines: {stderr:?}");
    assert_eq!(
        lines[0], "input 2 'not-hgvs': invalid_input: Not valid",
        "refused row must show input"
    );
    assert_eq!(
        lines[1],
        format!("input 3 '{}...': invalid_input: Too long", "X".repeat(80)),
        "long refused input must cut after 80 characters"
    );
    assert!(
        !lines[2].chars().any(char::is_control),
        "control characters must be replaced: {:?}",
        lines[2]
    );
    assert_eq!(
        lines[2], "input 4 'bad [31m  val': invalid_input: Control chars",
        "control characters must be replaced with spaces"
    );

    // JSON and TSV errors do not change.
    let (json_out, _) = scripted(&[(200, &reply)], |url| {
        command()
            .args([
                "--url", url, "--json", "parse", G1, "not-hgvs", &long_bad, ctrl_bad,
            ])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    let json_rows: Vec<Value> = String::from_utf8(json_out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        json_rows[1],
        super::refusal_row("not-hgvs", "invalid_input", "Not valid"),
        "JSON refusal row must not change"
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&json_out.stderr).unwrap(),
        json!({"failed": 3}),
        "JSON stderr summary must not change"
    );

    let (tsv_out, _) = scripted(&[(200, &reply)], |url| {
        command()
            .args([
                "--url", url, "--tsv", "parse", G1, "not-hgvs", &long_bad, ctrl_bad,
            ])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    let tsv_text = String::from_utf8(tsv_out.stdout).unwrap();
    let tsv_rows: Vec<Vec<&str>> = tsv_text.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(tsv_rows[2][0], "not-hgvs", "TSV input cell");
    assert_eq!(tsv_rows[2][1], "error", "TSV status cell");
    assert_eq!(tsv_rows[2][9], "invalid_input", "TSV error_code cell");
    assert_eq!(tsv_rows[2][10], "Not valid", "TSV error_message cell");
}

#[test]
fn exit_codes_table_appears_in_help_man_and_details_with_correct_profile_exit() {
    let help = command().args(["--help"]).output().unwrap();
    assert!(help.status.success(), "hgvs --help failed");
    let help_text = String::from_utf8(help.stdout).unwrap();

    let man = command().args(["man"]).output().unwrap();
    assert!(man.status.success(), "hgvs man failed");
    let man_text = String::from_utf8(man.stdout).unwrap();

    let details =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/details.md"))
            .unwrap();

    assert!(
        help_text.contains("Exit codes"),
        "hgvs --help missing Exit codes section"
    );
    assert!(
        man_text.contains("EXIT STATUS"),
        "hgvs man missing EXIT STATUS section"
    );
    assert!(
        details.contains("## Exit codes"),
        "docs/details.md missing ## Exit codes section"
    );
    for code in ["0", "1", "2", "3", "4", "5", "130"] {
        assert!(
            help_text.contains(code),
            "hgvs --help missing exit code {code}"
        );
        assert!(man_text.contains(code), "hgvs man missing exit code {code}");
        assert!(
            details.contains(&format!("| {code} |")),
            "docs/details.md exit code table missing code {code}"
        );
    }
    assert!(
        !details.contains("unknown profile or invalid selection fails locally with exit 5"),
        "docs/details.md must not claim unknown --profile flag exits 5"
    );
}

#[test]
fn man_prints_subcommand_pages_and_top_page_lists_them() {
    let top = command().args(["man"]).output().unwrap();
    assert!(top.status.success(), "hgvs man failed");
    let top_text = String::from_utf8(top.stdout).unwrap();
    for page in ["hgvs\\-parse(1)", "hgvs\\-annotate(1)", "hgvs\\-vcf(1)"] {
        assert!(
            top_text.contains(page),
            "top man page must list {page}: {top_text}"
        );
    }

    let parse_man = command().args(["man", "parse"]).output().unwrap();
    assert!(
        parse_man.status.success(),
        "hgvs man parse failed: {}",
        String::from_utf8_lossy(&parse_man.stderr)
    );
    assert!(parse_man.stderr.is_empty(), "hgvs man parse wrote stderr");
    let parse_text = String::from_utf8(parse_man.stdout).unwrap();
    assert!(
        parse_text.contains(".TH") && parse_text.contains("parse"),
        "hgvs man parse missing man header: {parse_text}"
    );
    for needle in [
        "file",
        "batch",
        "NP_004324.2:p.(V600E)",
        "NM_004333.6:c.1799T>A",
    ] {
        assert!(
            parse_text.contains(needle),
            "hgvs man parse missing {needle}: {parse_text}"
        );
    }

    let cfg_show = command().args(["man", "config", "show"]).output().unwrap();
    assert!(
        cfg_show.status.success(),
        "hgvs man config show failed: {}",
        String::from_utf8_lossy(&cfg_show.stderr)
    );
    let cfg_text = String::from_utf8(cfg_show.stdout).unwrap();
    assert!(
        cfg_text.contains(".TH") && cfg_text.contains("assembly"),
        "hgvs man config show missing flags: {cfg_text}"
    );

    let unknown = command().args(["man", "nonexistent"]).output().unwrap();
    assert_eq!(
        unknown.status.code(),
        Some(2),
        "unknown man page must exit 2"
    );
    assert!(
        unknown.stdout.is_empty(),
        "unknown man page must stay off stdout"
    );
    let err = String::from_utf8_lossy(&unknown.stderr);
    assert!(
        err.contains("nonexistent"),
        "unknown man page error must name command: {err:?}"
    );
}

#[test]
fn empty_piped_input_prints_same_usage_and_example_as_terminal() {
    for (args, expected_example, help_cmd) in [
        (
            &["parse"][..],
            "hgvs parse 'NM_004333.6:c.1799T>A'",
            "Try 'hgvs parse --help'",
        ),
        (
            &["parse", "-"],
            "hgvs parse 'NM_004333.6:c.1799T>A'",
            "Try 'hgvs parse --help'",
        ),
        (
            &["annotate"],
            "hgvs annotate 'chr7|140753336|A|T'",
            "Try 'hgvs annotate --help'",
        ),
    ] {
        let (out, calls) = scripted(&[], |url| {
            command()
                .args(["--url", url])
                .args(args)
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(calls.is_empty(), "empty pipe must send zero requests");
        assert_eq!(out.status.code(), Some(2), "empty pipe must exit 2");
        assert!(
            out.stdout.is_empty(),
            "empty pipe error must stay off stdout"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("No variants given")
                && stderr.contains(expected_example)
                && stderr.contains(help_cmd),
            "empty pipe for {args:?} must print terminal usage line and example, got: {stderr:?}"
        );
    }
}

#[test]
fn help_names_issues_page_and_the_details_name_cargo_uninstall() {
    for args in [&["--help"][..], &["parse", "--help"]] {
        let out = command().args(args).output().unwrap();
        assert!(out.status.success(), "{args:?} failed");
        let help = String::from_utf8(out.stdout).unwrap();
        assert!(
            help.contains("https://github.com/genomoncology/hgvs.sh/issues"),
            "{args:?} missing repository issues page: {help}"
        );
    }

    let details =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/details.md"))
            .unwrap();
    assert!(
        details.contains("cargo uninstall hgvs-cli"),
        "docs/details.md missing uninstall command"
    );
}
