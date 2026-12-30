//! Outside-in tests of the interactive `hgvs shell` prompt.

use super::command;
use hgvs_loopback::{Call, scripted};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const CONFIG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/profiles/hgvs/config.toml"
);
const PROTEIN_MAP: &str = include_str!("../../../../conformance/map/protein.json");

const CODING: &str = "NM_004333.6:c.1799T>A";
#[cfg(unix)]
const CODING_TYPO: &str = "XM_004333.6:c.1799T>A";
const CODING_TWO: &str = "NM_004333.6:c.1798G>A";
const CODING_THREE: &str = "NM_004333.6:c.1797A>G";
const GENOMIC: &str = "NC_000001.11:g.942934G>T";
const PROTEIN_IN: &str = "NP_004324.2:p.(V600E)";
const PROTEIN_OUT: &str = "NP_004324.2:p.(Val600Glu)";
#[cfg(unix)]
const PTY_DRIVER: &str = r#"
import fcntl, json, os, pty, re, select, struct, subprocess, sys, termios, time

spec = json.loads(sys.argv[1])
master, slave = pty.openpty()
cols = spec.get("cols", 40)
rows = spec.get("rows", 24)
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

env = {
    "PATH": os.environ.get("PATH", ""),
    "TERM": "xterm-256color",
    "XDG_STATE_HOME": spec["state_dir"],
    "HGVS_API_KEY": "",
}

stdout_file_path = spec.get("stdout_file")
stdout_handle = open(stdout_file_path, "wb") if stdout_file_path else None
stderr_to_pipe = spec.get("stderr_pipe", False)

def attach_ctty():
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)

proc = subprocess.Popen(
    spec["cmd"],
    stdin=slave,
    stdout=stdout_handle if stdout_handle else subprocess.PIPE,
    stderr=subprocess.PIPE if stderr_to_pipe else slave,
    env=env,
    preexec_fn=attach_ctty,
    close_fds=True,
)
os.close(slave)
if stdout_handle:
    stdout_handle.close()

pty_buf = bytearray()
out_buf = bytearray()
err_buf = bytearray()
prompt_marker = spec["prompt_marker"].encode("utf-8")
csi_re = re.compile(rb"\x1b\[[0-9;?]*[A-Za-z]")

def pump(timeout=0.2):
    fds = [master]
    if proc.stdout is not None:
        fds.append(proc.stdout.fileno())
    if proc.stderr is not None:
        fds.append(proc.stderr.fileno())
    r, _, _ = select.select(fds, [], [], timeout)
    got = False
    if master in r:
        try:
            chunk = os.read(master, 4096)
        except OSError:
            chunk = b""
        if chunk:
            pty_buf.extend(chunk)
            got = True
    if proc.stdout is not None and proc.stdout.fileno() in r:
        chunk = os.read(proc.stdout.fileno(), 4096)
        if chunk:
            out_buf.extend(chunk)
            got = True
    if proc.stderr is not None and proc.stderr.fileno() in r:
        chunk = os.read(proc.stderr.fileno(), 4096)
        if chunk:
            err_buf.extend(chunk)
            got = True
    return got

def current_prompt_ready():
    tail = pty_buf.rsplit(b"\n", 1)[-1]
    plain = csi_re.sub(b"", tail)
    segments = [seg for seg in plain.split(b"\r") if seg]
    return bool(segments) and prompt_marker in segments[-1] and segments[-1].endswith(b"] > ")

def stdout_bytes_now():
    if stdout_file_path:
        with open(stdout_file_path, "rb") as f:
            return f.read()
    return bytes(out_buf)

def wait_until(pred, desc, timeout=20.0):
    deadline = time.monotonic() + timeout
    while not pred():
        rem = deadline - time.monotonic()
        if rem <= 0:
            raise RuntimeError(
                f"timed out waiting for {desc}; rc={proc.poll()} pty={bytes(pty_buf)!r} "
                f"out={stdout_bytes_now()!r} err={bytes(err_buf)!r}"
            )
        pump(min(rem, 0.2))

wait_until(current_prompt_ready, "initial prompt")
pty_mark = len(pty_buf)

for step in spec["steps"]:
    kind = step["kind"]
    if kind == "send":
        pty_mark = len(pty_buf)
        os.write(master, step["data"].encode("latin1"))
    elif kind == "wait_pty":
        needle = step["contains"].encode("utf-8")
        wait_until(
            lambda: needle in csi_re.sub(b"", pty_buf[pty_mark:]).replace(b"\r", b"").replace(b"\n", b""),
            f"pty contains {needle!r}",
        )
    elif kind == "wait_stdout_lines":
        target = step["count"]
        wait_until(
            lambda: stdout_bytes_now().count(b"\n") >= target,
            f"stdout lines >= {target}",
        )
    elif kind == "wait_stderr":
        needle = step["contains"].encode("utf-8")
        count = step.get("count", 1)
        source = err_buf if stderr_to_pipe else pty_buf
        wait_until(lambda: source.count(needle) >= count, f"stderr contains {needle!r} x{count}")
    elif kind == "wait_prompt":
        wait_until(
            lambda: b"\n" in pty_buf[pty_mark:] and current_prompt_ready(),
            "ready prompt",
        )

deadline = time.monotonic() + 20.0
while proc.poll() is None:
    rem = deadline - time.monotonic()
    if rem <= 0:
        proc.kill()
        raise RuntimeError(
            f"timed out waiting for exit; pty={bytes(pty_buf)!r} "
            f"out={stdout_bytes_now()!r} err={bytes(err_buf)!r}"
        )
    pump(min(rem, 0.2))

# Drain remaining output after process exit.
for _ in range(5):
    if not pump(0.05):
        break
if proc.stdout is not None:
    out_buf.extend(proc.stdout.read() or b"")
if proc.stderr is not None:
    err_buf.extend(proc.stderr.read() or b"")
os.close(master)

print(json.dumps({
    "code": proc.returncode,
    "stdout": stdout_bytes_now().decode("utf-8", errors="replace"),
    "stderr": err_buf.decode("utf-8", errors="replace"),
    "pty": pty_buf.decode("utf-8", errors="replace"),
}))
"#;

const BAD: &str = "NC_000001.11:g.0G>T";

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("hgvs-cli-shell-{tag}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample_name(hgvs_c: &str, hgvs_p: &str) -> Value {
    json!({
        "transcript": "NM_004333.6",
        "catalog": "refseq",
        "gene": "BRAF",
        "strand": "-",
        "canonical": true,
        "label": "mane_select",
        "hgvs_c": hgvs_c,
        "protein": {"prediction": "known", "hgvs_p": hgvs_p},
        "location": {"region": "exon", "number": 15, "total": 18}
    })
}

fn annotate_both_reply(variant: &str, assembly: &str, hgvs_p: &str, variant_id: u64) -> String {
    json!({
        "status": "ok",
        "assembly": assembly,
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "input": variant,
        "hgvs_g": GENOMIC,
        "names": [sample_name(CODING, hgvs_p)],
        "names_available": 17,
        "clinvar": {"records": [{"variant_id": variant_id, "classifications": []}]}
    })
    .to_string()
}

fn annotate_clinvar_reply(variant: &str, assembly: &str, variant_id: u64) -> String {
    json!({
        "status": "ok",
        "assembly": assembly,
        "releases": {"clinvar": "2026_May"},
        "input": variant,
        "hgvs_g": GENOMIC,
        "clinvar": {"records": [{"variant_id": variant_id}]}
    })
    .to_string()
}

fn annotate_germline_reply(variant: &str, assembly: &str, variant_id: u64) -> String {
    json!({
        "status": "ok",
        "assembly": assembly,
        "releases": {"clinvar": "2026_May"},
        "input": variant,
        "hgvs_g": GENOMIC,
        "clinvar": {"records": [{"variant_id": variant_id, "classifications": [{"kind": "germline", "text": "Pathogenic"}]}]}
    })
    .to_string()
}

fn annotate_protein_reply(variant: &str, assembly: &str, hgvs_p: &str) -> String {
    json!({
        "status": "ok",
        "assembly": assembly,
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23"},
        "input": variant,
        "hgvs_g": GENOMIC,
        "names": [{
            "transcript": "NM_004333.6",
            "gene": "BRAF",
            "canonical": true,
            "hgvs_c": CODING,
            "protein": {"prediction": "known", "hgvs_p": hgvs_p}
        }],
        "names_available": 17
    })
    .to_string()
}

fn c_to_p_reply(assembly: &str, hgvs_p: &str) -> String {
    let mut value: Value = serde_json::from_str(PROTEIN_MAP).unwrap();
    value["assembly"] = json!(assembly);
    value["protein"]["hgvs_p"] = json!(hgvs_p);
    value.to_string()
}

fn info_reply() -> String {
    json!({
        "version": "0.1.7-preview",
        "assemblies": [
            {
                "name": "GRCh38",
                "sources": ["names", "clinvar"],
                "fields": ["names.protein.hgvs_p", "clinvar.records.classifications", "clinvar.records.variant_id"],
                "releases": {"names": "catalog-9", "clinvar": "2026_May"},
                "catalogs": ["refseq"],
                "transcript_ranking": false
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
            "max_batch_size": 25,
            "max_hgvs_len": 2048,
            "max_indel_span": 50000,
            "max_literal_insert_len": 1000,
            "max_body_bytes": 524288
        }
    })
    .to_string()
}

fn run_shell(
    args: &[&str],
    envs: &[(&str, &str)],
    stdin: &str,
    replies: &[(u16, &str)],
) -> io::Result<(Output, Vec<Call>)> {
    scripted(replies, |url| {
        let mut child = command()
            .args(["--url", url])
            .args(args)
            .envs(envs.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin.as_bytes());
        }
        child.wait_with_output()
    })
}

#[test]
fn refuses_non_terminal_stdin_with_exit_two_and_keeps_bare_hgvs() {
    let (out, calls) = run_shell(&["shell"], &[], "NM_004333.6:c.1799T>A\n", &[]).unwrap();
    assert!(calls.is_empty(), "piped shell must send zero requests");
    assert_eq!(out.status.code(), Some(2), "piped shell must exit 2");
    assert!(out.stdout.is_empty(), "refusal must not write to stdout");
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("hgvs annotate -"),
        "piped shell refusal must tell user to pipe to `hgvs annotate -`: {err}"
    );

    let (json_out, json_calls) = run_shell(&["--json", "shell"], &[], "", &[]).unwrap();
    assert!(
        json_calls.is_empty(),
        "json piped shell must send zero requests"
    );
    assert_eq!(
        json_out.status.code(),
        Some(2),
        "json piped shell must exit 2"
    );
    assert!(
        json_out.stdout.is_empty(),
        "json refusal must not write to stdout"
    );
    let err_json: Value = serde_json::from_slice(&json_out.stderr).unwrap();
    assert_eq!(
        err_json["error"]["code"], "usage",
        "wrong JSON refusal code"
    );

    let bare = command().stdin(Stdio::null()).output().unwrap();
    assert_eq!(bare.status.code(), Some(2), "bare hgvs must still exit 2");
    assert!(
        bare.stdout.is_empty(),
        "bare hgvs must keep usage off stdout"
    );
}

#[test]
fn startup_notice_and_prompt_default_vs_custom_url_send_no_requests() {
    let mut default_child = command()
        .args(["shell", "--force-interactive"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    default_child
        .stdin
        .take()
        .unwrap()
        .write_all(b":quit\n")
        .unwrap();
    let default_out = default_child.wait_with_output().unwrap();
    assert_eq!(
        default_out.status.code(),
        Some(0),
        "default shell quit must exit 0"
    );
    assert!(
        default_out.stdout.is_empty(),
        "startup and quit must leave stdout empty"
    );
    let default_err = String::from_utf8(default_out.stderr).unwrap();
    let first_line = default_err.lines().next().unwrap_or("");
    for token in ["https://hgvs.sh", "GRCh38", "names", "clinvar", ":help"] {
        assert!(
            first_line.contains(token),
            "first stderr notice missing {token}: {first_line}"
        );
    }
    assert!(
        default_err.contains("hgvs [GRCh38] > "),
        "default URL prompt must omit @ HOST: {default_err}"
    );

    let (custom_out, calls) =
        run_shell(&["shell", "--force-interactive"], &[], ":quit\n", &[]).unwrap();
    assert!(calls.is_empty(), "startup and :quit must send no requests");
    assert_eq!(
        custom_out.status.code(),
        Some(0),
        "custom shell quit must exit 0"
    );
    assert!(
        custom_out.stdout.is_empty(),
        "custom startup must leave stdout empty"
    );
    let custom_err = String::from_utf8(custom_out.stderr).unwrap();
    assert!(
        custom_err.contains("hgvs [GRCh38 @ 127.0.0.1:"),
        "non-default URL prompt must include @ HOST: {custom_err}"
    );
}

#[test]
fn default_selection_coding_and_genomic_and_connection_reuse() {
    let r1 = annotate_both_reply(CODING, "GRCh38", PROTEIN_OUT, 13961);
    let r2 = annotate_both_reply(GENOMIC, "GRCh38", PROTEIN_OUT, 1120563);
    let stdin = format!("{CODING}\n{GENOMIC}\n:quit\n");
    let (out, calls) = run_shell(
        &["shell", "--force-interactive"],
        &[],
        &stdin,
        &[(200, &r1), (200, &r2)],
    )
    .unwrap();

    assert_eq!(out.status.code(), Some(0), "default lookups must exit 0");
    assert_eq!(calls.len(), 2, "expected exactly two POST requests");
    assert_eq!(calls[0].method, "POST", "coding lookup method");
    assert_eq!(calls[0].path, "/annotate", "coding lookup path");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variant": CODING,
            "transcripts": "canonical"
        }),
        "coding default selection mismatch"
    );
    assert_eq!(calls[1].method, "POST", "genomic lookup method");
    assert_eq!(calls[1].path, "/annotate", "genomic lookup path");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({
            "variant": GENOMIC,
            "transcripts": "canonical"
        }),
        "genomic default selection mismatch"
    );
    assert!(
        calls[0].peer_port.is_some() && calls[0].peer_port == calls[1].peer_port,
        "two shell lookups must reuse one TCP connection: {:?} vs {:?}",
        calls[0].peer_port,
        calls[1].peer_port
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.lines().count(),
        5,
        "ClinVar's month once + 2 variants * (1 name + 1 clinvar): {stdout}"
    );
    assert!(stdout.contains("ClinVar 13961") && stdout.contains("ClinVar 1120563"));
}

#[test]
fn explicit_lookup_command_inherits_session_and_per_line_flags_stay_local() {
    let r1 = c_to_p_reply("GRCh37", "NP_004324.2:p.V600E");
    let r2 = c_to_p_reply("GRCh38", PROTEIN_OUT);
    let r3 = c_to_p_reply("GRCh37", PROTEIN_OUT);
    let r4 = annotate_germline_reply(GENOMIC, "GRCh37", 1120563);
    let r5 = annotate_both_reply(GENOMIC, "GRCh37", PROTEIN_OUT, 1120563);
    let stdin = format!(
        ":assembly GRCh37\n\
         c-to-p {CODING} --one-letter --no-predicted\n\
         c-to-p {CODING} --assembly GRCh38\n\
         c-to-p {CODING}\n\
         annotate {GENOMIC} --fields clinvar.records.classifications --json\n\
         {GENOMIC}\n\
         :quit\n"
    );
    let (out, calls) = run_shell(
        &["shell", "--force-interactive"],
        &[],
        &stdin,
        &[(200, &r1), (200, &r2), (200, &r3), (200, &r4), (200, &r5)],
    )
    .unwrap();

    assert_eq!(
        out.status.code(),
        Some(0),
        "session with explicit commands must exit 0"
    );
    assert_eq!(calls.len(), 5, "expected five requests");
    assert_eq!(calls[0].path, "/map/c-to-p", "first explicit command path");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variant": CODING, "assembly": "GRCh37", "three_letter": false, "predicted": false}),
        "first c-to-p must inherit session assembly and apply line flags"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({"variant": CODING, "assembly": "GRCh38", "three_letter": true, "predicted": true}),
        "second c-to-p must override assembly for that line only and reset line flags"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[2].body).unwrap(),
        json!({"variant": CODING, "assembly": "GRCh37", "three_letter": true, "predicted": true}),
        "third c-to-p must remain on session assembly GRCh37"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[3].body).unwrap(),
        json!({
            "variant": GENOMIC,
            "assembly": "GRCh37",
            "transcripts": "canonical",
            "fields": ["clinvar.records.classifications"]
        }),
        "line annotate flags must apply to that line"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[4].body).unwrap(),
        json!({
            "variant": GENOMIC,
            "assembly": "GRCh37",
            "transcripts": "canonical"
        }),
        "bare variant after line flags must return to session defaults"
    );

    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        7,
        "stdout must contain only the answers: {stdout}"
    );
    assert_eq!(lines[0], "NP_004324.2:p.V600E", "line 1 answer");
    assert_eq!(lines[1], PROTEIN_OUT, "line 2 answer");
    assert_eq!(lines[2], PROTEIN_OUT, "line 3 answer");
    assert_eq!(
        serde_json::from_str::<Value>(lines[3]).unwrap(),
        serde_json::from_str::<Value>(&r4).unwrap(),
        "line 4 must be JSON on stdout"
    );
    assert_eq!(lines[4], "ClinVar May 2026");
    assert!(lines[5].contains(PROTEIN_OUT));
    assert!(lines[6].contains("ClinVar 1120563"));
}

#[test]
fn several_variants_on_one_line_run_as_one_batch_and_eof_exits_zero() {
    let b1 = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [
            annotate_batch_ok(CODING, PROTEIN_OUT, 13961),
            annotate_batch_ok(CODING_TWO, "NP_004324.2:p.(Val600Met)", 13962)
        ]
    })
    .to_string();
    let b2 = json!({
        "results": [super::parse_row(GENOMIC, GENOMIC), super::parse_row(PROTEIN_IN, PROTEIN_OUT)]
    })
    .to_string();
    let stdin = format!("{CODING} {CODING_TWO}\nparse {GENOMIC} {PROTEIN_IN}\n");
    let (out, calls) = run_shell(
        &["shell", "--force-interactive"],
        &[],
        &stdin,
        &[(200, &b1), (200, &b2)],
    )
    .unwrap();

    assert_eq!(out.status.code(), Some(0), "EOF must exit 0");
    assert_eq!(
        calls.len(),
        2,
        "two multi-variant lines must make two batch requests"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variants": [CODING, CODING_TWO],
            "transcripts": "canonical",
            "fields": ["names", "clinvar"]
        }),
        "first batch request body mismatch"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({"variants": [GENOMIC, PROTEIN_IN]}),
        "second batch request body mismatch"
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.lines().count(),
        7,
        "stdout must hold ClinVar's month + 4 annotate lines + 2 parse lines: {stdout}"
    );
}

#[test]
fn error_between_two_good_lookups_costs_neither_and_keeps_going() {
    let r1 = annotate_both_reply(GENOMIC, "GRCh38", PROTEIN_OUT, 1120563);
    let err_reply =
        json!({"status": "error", "error": {"code": "invalid_input", "message": "Invalid position"}})
            .to_string();
    let r2 = annotate_both_reply(CODING, "GRCh38", PROTEIN_OUT, 13961);
    let stdin = format!(
        "{GENOMIC}\n\
         {BAD}\n\
         c-to-p --no-such-flag {CODING}\n\
         {CODING}\n\
         :quit\n"
    );
    let (out, calls) = run_shell(
        &["shell", "--force-interactive"],
        &[],
        &stdin,
        &[(200, &r1), (422, &err_reply), (200, &r2)],
    )
    .unwrap();

    assert_eq!(
        out.status.code(),
        Some(0),
        "session must continue after errors and exit 0"
    );
    assert_eq!(calls.len(), 3, "malformed CLI line must not send a request");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("ClinVar 1120563") && stdout.contains("ClinVar 13961"));
    assert!(!stdout.contains("invalid_input"));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("invalid_input: Invalid position\n"),
        "stderr must report the same refusal message as outside the shell: {stderr}"
    );
}

#[test]
fn session_settings_validate_and_preserve_old_values_on_error() {
    let r_clinvar = annotate_clinvar_reply(CODING, "GRCh37", 13961);
    let r_protein = annotate_protein_reply(CODING, "GRCh37", PROTEIN_OUT);
    let r_parse = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let stdin = format!(
        ":assembly GRCh37\n\
         :assembly bad-asm\n\
         :fields names,clinvar\n\
         :fields clinvar.records.variant_id\n\
         :fields unknown_field\n\
         {CODING}\n\
         :profile protein\n\
         :profile missing-secret-sentinel\n\
         {CODING}\n\
         :verb parse\n\
         :verb nope\n\
         :format json\n\
         :format yaml\n\
         {PROTEIN_IN}\n\
         :format text\n\
         :quit\n"
    );
    let (out, calls) = run_shell(
        &["--config", CONFIG, "shell", "--force-interactive"],
        &[],
        &stdin,
        &[
            (200, "{}"),
            (200, &r_clinvar),
            (200, &r_protein),
            (200, &r_parse),
        ],
    )
    .unwrap();

    assert_eq!(
        out.status.code(),
        Some(0),
        "meta-command session must exit 0"
    );
    assert_eq!(calls[0].path, "/info");
    let calls = &calls[1..];
    assert_eq!(calls.len(), 3, "expected 3 lookups");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variant": CODING,
            "assembly": "GRCh37",
            "transcripts": "canonical",
            "fields": ["clinvar.records.variant_id"]
        }),
        ":fields must survive bad :fields"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({
            "variant": CODING,
            "assembly": "GRCh37",
            "transcripts": "canonical",
            "fields": ["names.protein.hgvs_p"]
        }),
        ":profile protein must apply and survive subsequent bad :profile"
    );
    assert_eq!(
        calls[2].path, "/parse",
        ":verb parse must switch bare variant verb"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[2].body).unwrap(),
        json!({"variant": PROTEIN_IN}),
        ":verb parse body mismatch"
    );

    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        4,
        "stdout must hold only ClinVar's month and the 3 lookup answers: {stdout}"
    );
    assert!(lines[1].contains("ClinVar 13961"));
    assert!(lines[2].contains(PROTEIN_OUT));
    let parsed_json: Value = serde_json::from_str(lines[3]).unwrap();
    assert_eq!(
        parsed_json["hgvs"], PROTEIN_OUT,
        ":format json answer mismatch"
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("missing-secret-sentinel"),
        "unknown profile error must name the profile: {stderr}"
    );
    assert!(
        stderr.contains("hgvs [GRCh37 @ "),
        "prompt must update after :assembly GRCh37: {stderr}"
    );
}

#[test]
fn a_table_in_the_shell_refuses_submissions_before_it_asks() {
    let stdin = ":format tsv\n:fields clinvar.records.submissions\nchr7|140753336|A|T\n";
    let (out, calls) = run_shell(&["shell", "--force-interactive"], &[], stdin, &[]).unwrap();
    assert!(calls.is_empty() && out.stdout.is_empty());
    let message = String::from_utf8(out.stderr).unwrap();
    assert!(
        message.contains("clinvar.records.submissions holds a list") && message.contains("--json"),
        "{message}"
    );
}

#[test]
fn info_matches_hgvs_info_and_help_lists_every_command() {
    let r_info = info_reply();
    let (out, calls) = run_shell(
        &["shell", "--force-interactive"],
        &[],
        ":info\n:format json\n:info\n:help\n:quit\n",
        &[(200, &r_info), (200, &r_info)],
    )
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        ":info and :help session must exit 0"
    );
    assert_eq!(calls.len(), 2, "expected two GET /info calls");
    for call in &calls {
        assert_eq!(call.method, "GET", ":info must send GET");
        assert_eq!(call.path, "/info", ":info must hit /info");
    }
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains("Server version  0.1.7-preview")
            && stdout.contains("max_batch_size          25"),
        ":info text output must match `hgvs info`: {stdout}"
    );
    let last_line = stdout.lines().last().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(last_line).unwrap(),
        serde_json::from_str::<Value>(&r_info).unwrap(),
        ":info json output must match `hgvs --json info`"
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    for cmd_name in [
        ":assembly",
        ":fields",
        ":profile",
        ":url",
        ":verb",
        ":format",
        ":show",
        ":info",
        ":help",
        ":quit",
    ] {
        assert!(
            stderr.contains(cmd_name),
            ":help missing {cmd_name}: {stderr}"
        );
    }
}

#[test]
fn url_meta_command_switches_endpoint_and_never_echoes_credentials() {
    let r_second = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let ((out, second_calls), first_calls) = scripted(&[], |first_url| {
        scripted(&[(200, &r_second)], |second_url| {
            let stdin = format!(
                ":url {second_url}\n\
                 :url https://user:top-secret-token@example.com\n\
                 :url http://example.com\n\
                 parse {PROTEIN_IN}\n\
                 :quit\n"
            );
            let mut child = command()
                .args(["--url", first_url, "shell", "--force-interactive"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            if let Some(mut pipe) = child.stdin.take() {
                let _ = pipe.write_all(stdin.as_bytes());
            }
            child.wait_with_output()
        })
    })
    .unwrap();

    assert_eq!(out.status.code(), Some(0), ":url session must exit 0");
    assert!(
        first_calls.is_empty(),
        "lookup must go to second server after :url"
    );
    assert_eq!(
        second_calls.len(),
        1,
        "expected one lookup on second server"
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{PROTEIN_OUT}\n"),
        "stdout must hold only the parse answer"
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        !stderr.contains("top-secret-token"),
        "refused :url must never echo credentials: {stderr}"
    );
    assert!(
        stderr.contains("invalid_url:"),
        "refused :url must report invalid_url: {stderr}"
    );
}

#[test]
fn show_reports_every_setting_and_all_six_origins() {
    let dir = TempDir::new("show").unwrap();
    let cfg_dir = dir.path().join("hgvs");
    fs::create_dir_all(&cfg_dir).unwrap();
    let file_cfg = cfg_dir.join("config.toml");
    fs::write(&file_cfg, "fields = [\"clinvar.records.variant_id\"]\n").unwrap();

    let (out, calls) = scripted(&[], |url| {
        let stdin = ":show\n:assembly GRCh37\n:verb parse\n:show\n:quit\n";
        let mut child = command()
            .args(["--config", CONFIG, "--json", "shell", "--force-interactive"])
            .env("HGVS_URL", url)
            .env("HGVS_MAX_RETRIES", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin.as_bytes());
        }
        child.wait_with_output()
    })
    .unwrap();
    assert!(calls.is_empty(), ":show must send no requests");
    assert_eq!(out.status.code(), Some(0), ":show session must exit 0");
    assert!(out.stdout.is_empty(), ":show must stay off stdout");
    let stderr = String::from_utf8(out.stderr).unwrap();
    for expected in [
        "flag",
        "session",
        "environment",
        "profile",
        "file",
        "default",
    ] {
        assert!(
            stderr.contains(expected),
            ":show missing origin '{expected}': {stderr}"
        );
    }

    // Also confirm base-file fields report `file`.
    let mut child = command()
        .args(["shell", "--force-interactive"])
        .env("XDG_CONFIG_HOME", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b":show\n:quit\n")
        .unwrap();
    let file_out = child.wait_with_output().unwrap();
    assert_eq!(
        file_out.status.code(),
        Some(0),
        "file-origin :show must exit 0"
    );
    assert!(
        file_out.stdout.is_empty(),
        "file-origin :show must stay off stdout"
    );
    let file_err = String::from_utf8(file_out.stderr).unwrap();
    assert!(
        file_err.contains("clinvar") && file_err.contains("file"),
        "base file selection must report file origin: {file_err}"
    );
}

#[test]
fn history_is_memory_only_without_flag_and_0600_in_0700_dir_with_flag() {
    let state_dir = TempDir::new("state").unwrap();
    let state_str = state_dir.path().to_str().unwrap();
    let history_dir = state_dir.path().join("hgvs");
    let history_file = history_dir.join("history");

    let r1 = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let stdin = format!("parse {PROTEIN_IN}\n:quit\n");

    let (no_save, _) = run_shell(
        &["shell", "--force-interactive"],
        &[("XDG_STATE_HOME", state_str)],
        &stdin,
        &[(200, &r1)],
    )
    .unwrap();
    assert_eq!(no_save.status.code(), Some(0), "no-save shell must exit 0");
    assert!(
        !history_dir.exists() && !history_file.exists(),
        "history directory/file must not be created without --save-history"
    );

    let (saved, _) = run_shell(
        &["shell", "--force-interactive", "--save-history"],
        &[("XDG_STATE_HOME", state_str)],
        &stdin,
        &[(200, &r1)],
    )
    .unwrap();
    assert_eq!(
        saved.status.code(),
        Some(0),
        "save-history shell must exit 0"
    );
    let contents = fs::read_to_string(&history_file).unwrap();
    assert!(
        contents.contains(&format!("parse {PROTEIN_IN}")),
        "saved history must contain entered command: {contents}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(&history_dir).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(&history_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            dir_mode, 0o700,
            "history dir must be 0700, got {dir_mode:o}"
        );
        assert_eq!(
            file_mode, 0o600,
            "history file must be 0600, got {file_mode:o}"
        );
    }

    let help = command().args(["shell", "--help"]).output().unwrap();
    assert!(help.status.success(), "shell --help must succeed");
    let help_text = String::from_utf8(help.stdout).unwrap();
    assert!(
        help_text.contains("--save-history") && help_text.contains("sensitive"),
        "shell help must explain --save-history sensitivity: {help_text}"
    );
}

#[cfg(unix)]
struct PtyOptions<'a> {
    shell_args: &'a [&'a str],
    state_dir: &'a Path,
    stdout_file: Option<&'a Path>,
    stderr_pipe: bool,
    cols: u16,
    steps: Vec<Value>,
}

#[cfg(unix)]
fn run_pty(options: &PtyOptions<'_>, replies: &[(u16, &str)]) -> io::Result<(Value, Vec<Call>)> {
    let binary =
        std::env::var_os("HGVS_TEST_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_hgvs").into());
    let binary_str = binary.to_string_lossy().into_owned();
    let (output, calls) = scripted(replies, |url| {
        let mut cmd = vec![
            binary_str.clone(),
            "--url".into(),
            url.into(),
            "shell".into(),
        ];
        cmd.extend(options.shell_args.iter().map(|arg| (*arg).to_owned()));
        let spec = json!({
            "cmd": cmd,
            "state_dir": options.state_dir.to_string_lossy(),
            "stdout_file": options.stdout_file.map(|p| p.to_string_lossy().into_owned()),
            "stderr_pipe": options.stderr_pipe,
            "cols": options.cols,
            "rows": 24,
            "prompt_marker": "hgvs [GRCh38 @ 127.0.0.1:",
            "steps": options.steps,
        });
        std::process::Command::new("python3")
            .args(["-c", PTY_DRIVER])
            .arg(spec.to_string())
            .output()
    })?;
    assert!(
        output.status.success(),
        "PTY driver failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).map_err(io::Error::other)?;
    Ok((report, calls))
}

#[cfg(unix)]
fn pty_send(data: &str) -> Value {
    json!({"kind": "send", "data": data})
}

#[cfg(unix)]
fn pty_wait_pty(contains: &str) -> Value {
    json!({"kind": "wait_pty", "contains": contains})
}

#[cfg(unix)]
fn pty_wait_stdout_lines(count: usize) -> Value {
    json!({"kind": "wait_stdout_lines", "count": count})
}

#[cfg(unix)]
fn pty_wait_stderr(contains: &str, count: usize) -> Value {
    json!({"kind": "wait_stderr", "contains": contains, "count": count})
}

#[cfg(unix)]
fn pty_wait_prompt() -> Value {
    json!({"kind": "wait_prompt"})
}

fn annotate_batch_ok(variant: &str, hgvs_p: &str, variant_id: u64) -> Value {
    json!({
        "status": "ok",
        "input": variant,
        "hgvs_g": GENOMIC,
        "names": [sample_name(CODING, hgvs_p)],
        "names_available": 17,
        "clinvar": {"records": [{"variant_id": variant_id, "classifications": []}]}
    })
}

#[test]
fn credential_urls_stay_out_of_history_file() {
    let state_dir = TempDir::new("cred-history").unwrap();
    let state_str = state_dir.path().to_str().unwrap();
    let history_file = state_dir.path().join("hgvs/history");
    let r1 = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let stdin = format!(
        "parse {PROTEIN_IN}\n\
         annotate --url https://user:secret-flag@example.com {CODING}\n\
         annotate --url=https://user:secret-eq@example.com {CODING}\n\
         :ur1 https://user:secret-typo@example.com\n\
         :url https://user:secret-meta@example.com\n\
         :quit\n"
    );
    let (out, calls) = run_shell(
        &["shell", "--force-interactive", "--save-history"],
        &[("XDG_STATE_HOME", state_str)],
        &stdin,
        &[(200, &r1)],
    )
    .unwrap();

    assert_eq!(
        out.status.code(),
        Some(0),
        "session with refused credential URLs must exit 0"
    );
    assert_eq!(calls.len(), 1, "only the valid parse must hit the server");
    let stderr = String::from_utf8(out.stderr).unwrap();
    let history = fs::read_to_string(&history_file).unwrap();
    assert!(
        history.contains(&format!("parse {PROTEIN_IN}")),
        "valid command must still be saved to history: {history}"
    );
    for secret in [
        "secret-flag",
        "secret-eq",
        "secret-typo",
        "secret-meta",
        "user:",
    ] {
        assert!(
            !history.contains(secret),
            "credential '{secret}' must never be written to history file: {history}"
        );
        assert!(
            !stderr.contains(secret),
            "credential '{secret}' must never be echoed to stderr: {stderr}"
        );
    }
}

#[test]
fn mixed_coding_and_genomic_line_runs_one_batch_with_default_fields() {
    let refusal = json!({
        "status": "error",
        "input": BAD,
        "error": {
            "code": "invalid_input",
            "message": "Invalid position."
        }
    });
    let coding_ok = annotate_batch_ok(CODING, PROTEIN_OUT, 13961);
    let default_batch = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [refusal, coding_ok]
    })
    .to_string();

    let stdin = format!(
        "{BAD} {CODING}\n\
         :format json\n\
         {BAD} {CODING}\n\
         :quit\n"
    );
    let (out, calls) = run_shell(
        &["shell", "--force-interactive"],
        &[],
        &stdin,
        &[(200, &default_batch), (200, &default_batch)],
    )
    .unwrap();

    assert_eq!(out.status.code(), Some(0), "mixed line session must exit 0");
    assert_eq!(calls.len(), 2, "expected two mixed batch calls");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variants": [BAD, CODING],
            "transcripts": "canonical",
            "fields": ["names", "clinvar"]
        }),
        "mixed line under default selection must ask for names and clinvar"
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        5,
        "stdout must have ClinVar's month + 2 text lines (name + clinvar) + 2 JSON batch items: {stdout}"
    );
    let err_json: Value = serde_json::from_str(lines[3]).unwrap();
    assert_eq!(err_json["status"], "error");
    assert_eq!(err_json["input"], BAD);
}

#[cfg(unix)]
#[test]
fn pty_interactive_prompt_arrow_history_and_ctrl_c() {
    let state_dir = TempDir::new("pty").unwrap();
    let r1 = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let r2 = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let (report, calls) = run_pty(
        &PtyOptions {
            shell_args: &[],
            state_dir: state_dir.path(),
            stdout_file: None,
            stderr_pipe: false,
            cols: 40,
            steps: vec![
                pty_send(&format!("parse {PROTEIN_IN}\r")),
                pty_wait_stdout_lines(1),
                pty_wait_prompt(),
                pty_send("should-not-run"),
                pty_wait_pty("should-not-run"),
                pty_send("\x03"),
                pty_wait_prompt(),
                pty_send("\x1b[A\r"),
                pty_wait_stdout_lines(2),
                pty_wait_prompt(),
                pty_send("\x04"),
            ],
        },
        &[(200, &r1), (200, &r2)],
    )
    .unwrap();

    assert_eq!(
        report["code"], 0,
        "PTY shell must exit 0 on Ctrl-D: {report}"
    );
    assert_eq!(
        report["stdout"],
        format!("{PROTEIN_OUT}\n{PROTEIN_OUT}\n"),
        "PTY stdout must hold only the two answers: {report}"
    );
    assert!(
        report["pty"]
            .as_str()
            .unwrap()
            .contains("hgvs [GRCh38 @ 127.0.0.1:"),
        "PTY missing prompt: {report}"
    );
    assert_eq!(
        calls.len(),
        2,
        "Ctrl-C must cancel line and Up-arrow must replay command"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variant": PROTEIN_IN}),
        "first PTY request body mismatch"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({"variant": PROTEIN_IN}),
        "recalled PTY request body mismatch"
    );
    assert!(
        calls[0].peer_port.is_some() && calls[0].peer_port == calls[1].peer_port,
        "PTY shell lookups must reuse one TCP connection"
    );
    assert!(
        !state_dir.path().join("hgvs/history").exists(),
        "PTY shell must not write history without --save-history"
    );
}

#[cfg(unix)]
#[test]
fn pty_narrow_terminal_recall_edit_at_start() {
    let state_dir = TempDir::new("pty-narrow").unwrap();
    let b1 = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [
            annotate_batch_ok(CODING_TYPO, PROTEIN_OUT, 13961),
            annotate_batch_ok(CODING_TWO, "NP_004324.2:p.(Val600Met)", 13962)
        ]
    })
    .to_string();
    let b2 = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [
            annotate_batch_ok(CODING, PROTEIN_OUT, 13961),
            annotate_batch_ok(CODING_TWO, "NP_004324.2:p.(Val600Met)", 13962)
        ]
    })
    .to_string();
    let (report, calls) = run_pty(
        &PtyOptions {
            shell_args: &[],
            state_dir: state_dir.path(),
            stdout_file: None,
            stderr_pipe: false,
            cols: 40,
            steps: vec![
                pty_send(&format!("{CODING_TYPO} {CODING_TWO}\r")),
                pty_wait_stdout_lines(4),
                pty_wait_prompt(),
                pty_send("\x1b[A"),
                pty_wait_pty("c.1798G>A"),
                pty_send("\x01\x1b[3~N\r"),
                pty_wait_stdout_lines(8),
                pty_wait_prompt(),
                pty_send("\x04"),
            ],
        },
        &[(200, &b1), (200, &b2)],
    )
    .unwrap();

    assert_eq!(
        report["code"], 0,
        "40-column PTY edit session must exit 0: {report}"
    );
    assert_eq!(
        calls.len(),
        2,
        "expected initial and edited batch calls: {report}"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variants": [CODING_TYPO, CODING_TWO],
            "transcripts": "canonical",
            "fields": ["names", "clinvar"]
        }),
        "initial two-variant request body mismatch"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({
            "variants": [CODING, CODING_TWO],
            "transcripts": "canonical",
            "fields": ["names", "clinvar"]
        }),
        "recalled and edited request body mismatch"
    );
    let pty_output = report["pty"].as_str().unwrap();
    let invalid_col = pty_output.split("\x1b[").skip(1).find_map(|seq| {
        let digits: String = seq.chars().take_while(char::is_ascii_digit).collect();
        let rest = &seq[digits.len()..];
        (rest.starts_with('G') && digits.parse::<u16>().is_ok_and(|col| col > 40)).then_some(digits)
    });
    assert!(
        invalid_col.is_none(),
        "40-column terminal must not emit out-of-range absolute column cursor move: {invalid_col:?}"
    );
}

#[cfg(unix)]
#[test]
fn pty_bracketed_paste_three_lines_runs_as_one_batch() {
    let state_dir = TempDir::new("pty-paste").unwrap();
    let batch = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [
            annotate_batch_ok(CODING, PROTEIN_OUT, 13961),
            annotate_batch_ok(CODING_TWO, "NP_004324.2:p.(Val600Met)", 13962),
            annotate_batch_ok(CODING_THREE, "NP_004324.2:p.(Val600Gly)", 13963)
        ]
    })
    .to_string();
    let pasted = format!("\x1b[200~{CODING}\n{CODING_TWO}\n{CODING_THREE}\x1b[201~");
    let (report, calls) = run_pty(
        &PtyOptions {
            shell_args: &[],
            state_dir: state_dir.path(),
            stdout_file: None,
            stderr_pipe: false,
            cols: 40,
            steps: vec![
                pty_send(&pasted),
                pty_wait_pty("c.1797A>G"),
                pty_send("\r"),
                pty_wait_stdout_lines(6),
                pty_wait_prompt(),
                pty_send("\x04"),
            ],
        },
        &[(200, &batch)],
    )
    .unwrap();

    assert_eq!(
        report["code"], 0,
        "bracketed-paste PTY session must exit 0: {report}"
    );
    assert_eq!(
        calls.len(),
        1,
        "pasting three variants on three lines must run as one batch of three"
    );
    assert_eq!(calls[0].path, "/annotate", "pasted batch path mismatch");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variants": [CODING, CODING_TWO, CODING_THREE],
            "transcripts": "canonical",
            "fields": ["names", "clinvar"]
        }),
        "pasted three-line batch request body mismatch"
    );
    let stdout = report["stdout"].as_str().unwrap();
    assert_eq!(
        stdout.lines().count(),
        7,
        "stdout must hold ClinVar's month and 6 lines (name + clinvar for 3 variants): {stdout}"
    );
}

#[cfg(unix)]
#[test]
fn pty_stdout_redirected_to_file_keeps_prompt_on_terminal() {
    let dir = TempDir::new("pty-redirect").unwrap();
    let answers_path = dir.path().join("answers.txt");
    let r1 = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let (report, calls) = run_pty(
        &PtyOptions {
            shell_args: &[],
            state_dir: dir.path(),
            stdout_file: Some(&answers_path),
            stderr_pipe: true,
            cols: 40,
            steps: vec![
                pty_send(&format!("parse {PROTEIN_IN}\r")),
                pty_wait_stdout_lines(1),
                pty_wait_prompt(),
                pty_send("\x04"),
            ],
        },
        &[(200, &r1)],
    )
    .unwrap();

    assert_eq!(
        report["code"], 0,
        "redirected-stdout PTY session must exit 0: {report}"
    );
    assert_eq!(calls.len(), 1, "expected one parse request");
    let pty_output = report["pty"].as_str().unwrap();
    assert!(
        pty_output.contains("hgvs [GRCh38 @ 127.0.0.1:"),
        "prompt must reach the terminal when stdout is redirected to a file: {report}"
    );
    let answers = fs::read_to_string(&answers_path).unwrap();
    assert_eq!(
        answers,
        format!("{PROTEIN_OUT}\n"),
        "redirected stdout file must hold only answers: {answers:?}"
    );
    let stderr = report["stderr"].as_str().unwrap();
    assert!(
        !stderr.contains("hgvs [GRCh38 @ 127.0.0.1:"),
        "terminal prompt must go to the terminal rather than stderr: {stderr:?}"
    );
}

#[cfg(unix)]
#[test]
fn pty_credential_urls_stay_out_of_memory_and_disk_history() {
    let state_dir = TempDir::new("pty-cred").unwrap();
    let history_file = state_dir.path().join("hgvs/history");
    let r1 = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let r2 = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let (report, calls) = run_pty(
        &PtyOptions {
            shell_args: &["--save-history"],
            state_dir: state_dir.path(),
            stdout_file: None,
            stderr_pipe: true,
            cols: 40,
            steps: vec![
                pty_send(&format!("parse {PROTEIN_IN}\r")),
                pty_wait_stdout_lines(1),
                pty_wait_prompt(),
                pty_send(&format!(
                    "annotate --url https://user:secret-mem-1@example.com {CODING}\r"
                )),
                pty_wait_stderr("invalid_url:", 1),
                pty_wait_prompt(),
                pty_send(":ur1 https://user:secret-mem-2@example.com\r"),
                pty_wait_stderr("Unknown shell command", 1),
                pty_wait_prompt(),
                pty_send("\x1b[A\r"),
                pty_wait_stdout_lines(2),
                pty_wait_prompt(),
                pty_send("\x04"),
            ],
        },
        &[(200, &r1), (200, &r2)],
    )
    .unwrap();

    assert_eq!(
        report["code"], 0,
        "credential-hygiene PTY session must exit 0: {report}"
    );
    assert_eq!(
        calls.len(),
        2,
        "Up arrow must skip credential lines and replay the earlier parse"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({"variant": PROTEIN_IN}),
        "Up arrow must recall the non-credential parse command"
    );
    let history = fs::read_to_string(&history_file).unwrap();
    assert!(
        history.contains(&format!("parse {PROTEIN_IN}")),
        "history file must retain the safe command: {history}"
    );
    for secret in ["secret-mem-1", "secret-mem-2", "user:"] {
        assert!(
            !history.contains(secret),
            "credential '{secret}' must stay out of history file: {history}"
        );
    }
}

fn format_from_show(text: &str) -> String {
    text.lines()
        .find(|line| line.starts_with("format "))
        .unwrap_or_else(|| panic!("missing format line in:\n{text}"))
        .trim()
        .to_owned()
}

fn format_from_config_show(out: &Output) -> (String, String) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    if let Ok(json) = serde_json::from_str::<Value>(&stdout) {
        return (
            json["format"]["value"].as_str().unwrap().to_owned(),
            json["format"]["origin"].as_str().unwrap().to_owned(),
        );
    }
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("format\t") {
            let mut parts = rest.split('\t');
            return (
                parts.next().unwrap().to_owned(),
                parts.next().unwrap().to_owned(),
            );
        }
        if line.starts_with("format ") {
            let parts: Vec<_> = line.split_whitespace().collect();
            let origin = parts[2].trim_matches(['(', ')']).to_owned();
            return (parts[1].to_owned(), origin);
        }
    }
    panic!("could not parse format from config show:\n{stdout}");
}

struct FormatRow<'a> {
    file_fmt: Option<&'a str>,
    startup_fmt: Option<&'a str>,
    session_fmt: Option<&'a str>,
    line_fmt: Option<&'a str>,
    env_fmt: Option<&'a str>,
    profile: Option<&'a str>,
    want_fmt: &'a str,
    want_origin: &'a str,
}

fn check_command_and_startup_format(cfg: &str, row: &FormatRow<'_>) {
    let mut cmd = command();
    cmd.args(["--config", cfg]);
    if let Some(p) = row.profile {
        cmd.args(["--profile", p]);
    }
    if let Some(f) = row.startup_fmt {
        cmd.args(["--format", f]);
    }
    cmd.args(["config", "show"]);
    if let Some(f) = row.env_fmt {
        cmd.env("HGVS_FORMAT", f);
    }
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        format_from_config_show(&out),
        (row.want_fmt.to_owned(), row.want_origin.to_owned()),
        "command mismatch for startup={:?} env={:?} profile={:?} file={:?}",
        row.startup_fmt,
        row.env_fmt,
        row.profile,
        row.file_fmt
    );

    let mut shell_args = vec!["--config", cfg];
    if let Some(p) = row.profile {
        shell_args.extend(["--profile", p]);
    }
    if let Some(f) = row.startup_fmt {
        shell_args.extend(["--format", f]);
    }
    shell_args.extend(["shell", "--force-interactive"]);
    let envs: Vec<_> = row
        .env_fmt
        .map(|f| ("HGVS_FORMAT", f))
        .into_iter()
        .collect();
    let (shell_out, _) = run_shell(&shell_args, &envs, ":show\n:quit\n", &[]).unwrap();
    assert_eq!(shell_out.status.code(), Some(0));
    assert_eq!(
        format_from_show(&String::from_utf8(shell_out.stderr).unwrap()),
        format!("format          {} ({})", row.want_fmt, row.want_origin),
        "shell startup mismatch for startup={:?} env={:?} profile={:?}",
        row.startup_fmt,
        row.env_fmt,
        row.profile
    );
}

fn check_later_profile_row(cfg: &str, row: &FormatRow<'_>, parse_reply: &str) {
    let prof = row.profile.unwrap();
    let mut args = vec!["--config", cfg];
    if let Some(f) = row.startup_fmt {
        args.extend(["--format", f]);
    }
    args.extend(["shell", "--force-interactive"]);
    let envs: Vec<_> = row
        .env_fmt
        .map(|f| ("HGVS_FORMAT", f))
        .into_iter()
        .collect();
    let session_prefix = row
        .session_fmt
        .map(|f| format!(":format {f}\n"))
        .unwrap_or_default();
    let ctx = format!(
        "file={:?} startup={:?} session={:?} line={:?} env={:?} prof={prof}",
        row.file_fmt, row.startup_fmt, row.session_fmt, row.line_fmt, row.env_fmt
    );

    // 1. Choosing the profile later via :profile (only when no per-line --format override).
    if row.line_fmt.is_none() {
        let meta_in =
            format!("{session_prefix}:profile {prof}\n:show\nparse {PROTEIN_IN}\n:quit\n");
        let (out, calls) = run_shell(&args, &envs, &meta_in, &[(200, parse_reply)]).unwrap();
        assert_eq!(out.status.code(), Some(0), "failed :profile {ctx}");
        assert_eq!(calls.len(), 1, "calls mismatch for :profile {ctx}");
        assert_parse_output_format(&String::from_utf8(out.stdout).unwrap(), row.want_fmt, &ctx);
        assert_eq!(
            format_from_show(&String::from_utf8(out.stderr).unwrap()),
            format!("format          {} ({})", row.want_fmt, row.want_origin),
            ":show mismatch for :profile {ctx}"
        );
    }

    // 2. Choosing the profile for one line via --profile (with optional per-line --format).
    let line_flag = row
        .line_fmt
        .map(|f| format!("--format {f} "))
        .unwrap_or_default();
    let line_in =
        format!("{session_prefix}--profile {prof} {line_flag}parse {PROTEIN_IN}\n:show\n:quit\n");
    let (out, calls) = run_shell(&args, &envs, &line_in, &[(200, parse_reply)]).unwrap();
    assert_eq!(out.status.code(), Some(0), "failed --profile line {ctx}");
    assert_eq!(calls.len(), 1, "calls mismatch for --profile line {ctx}");
    assert_parse_output_format(&String::from_utf8(out.stdout).unwrap(), row.want_fmt, &ctx);
    let (after_fmt, after_origin) =
        match (row.session_fmt, row.startup_fmt, row.env_fmt, row.file_fmt) {
            (Some(f), _, _, _) => (f, "session"),
            (None, Some(f), _, _) => (f, "flag"),
            (None, None, Some(f), _) => (f, "environment"),
            (None, None, None, Some(f)) => (f, "file"),
            (None, None, None, None) => ("text", "default"),
        };
    assert_eq!(
        format_from_show(&String::from_utf8(out.stderr).unwrap()),
        format!("format          {after_fmt} ({after_origin})"),
        ":show after --profile line mismatch for {ctx}"
    );
}

// One table for the whole precedence ladder: line > session > startup > HGVS_FORMAT > profile > file > default.
// Competing sources use distinct formats so no layer can mask another.
const FORMAT_ROWS: &[FormatRow<'static>] = &[
    // Startup precedence (checked on both `config show` and `shell` startup).
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("text"),
        session_fmt: None,
        line_fmt: None,
        env_fmt: Some("json"),
        profile: Some("t"),
        want_fmt: "text",
        want_origin: "flag",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("text"),
        session_fmt: None,
        line_fmt: None,
        env_fmt: Some("json"),
        profile: None,
        want_fmt: "text",
        want_origin: "flag",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("text"),
        session_fmt: None,
        line_fmt: None,
        env_fmt: None,
        profile: Some("t"),
        want_fmt: "text",
        want_origin: "flag",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("json"),
        session_fmt: None,
        line_fmt: None,
        env_fmt: None,
        profile: None,
        want_fmt: "json",
        want_origin: "flag",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: None,
        session_fmt: None,
        line_fmt: None,
        env_fmt: Some("json"),
        profile: Some("t"),
        want_fmt: "json",
        want_origin: "environment",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: None,
        session_fmt: None,
        line_fmt: None,
        env_fmt: Some("json"),
        profile: None,
        want_fmt: "json",
        want_origin: "environment",
    },
    FormatRow {
        file_fmt: Some("json"),
        startup_fmt: None,
        session_fmt: None,
        line_fmt: None,
        env_fmt: None,
        profile: Some("t"),
        want_fmt: "tsv",
        want_origin: "profile",
    },
    FormatRow {
        file_fmt: Some("json"),
        startup_fmt: None,
        session_fmt: None,
        line_fmt: None,
        env_fmt: None,
        profile: Some("p"),
        want_fmt: "json",
        want_origin: "file",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: None,
        session_fmt: None,
        line_fmt: None,
        env_fmt: None,
        profile: Some("p"),
        want_fmt: "text",
        want_origin: "default",
    },
    // Later profile (:profile and --profile line) with distinct startup vs session vs env vs profile formats.
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("json"),
        session_fmt: Some("text"),
        line_fmt: None,
        env_fmt: None,
        profile: Some("t"),
        want_fmt: "text",
        want_origin: "session",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("text"),
        session_fmt: Some("json"),
        line_fmt: None,
        env_fmt: None,
        profile: Some("t"),
        want_fmt: "json",
        want_origin: "session",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("json"),
        session_fmt: Some("text"),
        line_fmt: None,
        env_fmt: Some("tsv"),
        profile: Some("t"),
        want_fmt: "text",
        want_origin: "session",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: None,
        session_fmt: Some("text"),
        line_fmt: None,
        env_fmt: None,
        profile: Some("t"),
        want_fmt: "text",
        want_origin: "session",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: None,
        session_fmt: Some("text"),
        line_fmt: None,
        env_fmt: Some("json"),
        profile: Some("t"),
        want_fmt: "text",
        want_origin: "session",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("json"),
        session_fmt: None,
        line_fmt: None,
        env_fmt: Some("tsv"),
        profile: Some("t"),
        want_fmt: "json",
        want_origin: "flag",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("json"),
        session_fmt: Some("text"),
        line_fmt: Some("tsv"),
        env_fmt: None,
        profile: Some("t"),
        want_fmt: "tsv",
        want_origin: "flag",
    },
    FormatRow {
        file_fmt: None,
        startup_fmt: Some("tsv"),
        session_fmt: Some("json"),
        line_fmt: Some("text"),
        env_fmt: Some("tsv"),
        profile: Some("t"),
        want_fmt: "text",
        want_origin: "flag",
    },
];

#[test]
fn format_precedence_table_matches_between_command_and_shell() {
    let dir = TempDir::new("format-table").unwrap();
    let cfg_plain = dir.path().join("plain.toml");
    fs::write(
        &cfg_plain,
        "[profiles.t]\nformat = \"tsv\"\n[profiles.p]\nassembly = \"GRCh37\"\n",
    )
    .unwrap();
    let cfg_file = dir.path().join("with-file.toml");
    fs::write(
        &cfg_file,
        "format = \"json\"\n[profiles.t]\nformat = \"tsv\"\n[profiles.p]\nassembly = \"GRCh37\"\n",
    )
    .unwrap();
    let parse_reply = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let cfg_for = |file_fmt: Option<&str>| {
        if file_fmt.is_some() {
            cfg_file.to_str().unwrap()
        } else {
            cfg_plain.to_str().unwrap()
        }
    };

    for row in FORMAT_ROWS {
        let cfg = cfg_for(row.file_fmt);
        if row.session_fmt.is_none() && row.line_fmt.is_none() {
            check_command_and_startup_format(cfg, row);
        }
        if row.profile.is_some() {
            check_later_profile_row(cfg, row, &parse_reply);
        }
    }
}

fn assert_parse_output_format(stdout: &str, expected_fmt: &str, context: &str) {
    match expected_fmt {
        "text" => assert_eq!(
            stdout.trim(),
            PROTEIN_OUT,
            "expected text stdout for {context}, got {stdout:?}"
        ),
        "json" => {
            let parsed: Value = serde_json::from_str(stdout.trim())
                .unwrap_or_else(|e| panic!("expected JSON stdout for {context}: {e}: {stdout:?}"));
            assert_eq!(parsed["hgvs"], PROTEIN_OUT, "wrong JSON for {context}");
        }
        "tsv" => {
            let lines: Vec<_> = stdout.lines().collect();
            assert_eq!(
                lines.len(),
                2,
                "expected 2 TSV lines for {context}: {stdout:?}"
            );
            assert!(
                lines[0].contains('\t'),
                "missing TSV header for {context}: {stdout:?}"
            );
            assert!(
                lines[1].contains(PROTEIN_OUT),
                "missing TSV value for {context}: {stdout:?}"
            );
        }
        other => panic!("unexpected format {other}"),
    }
}

#[test]
fn shell_startup_options_from_docs_take_effect() {
    let dir = TempDir::new("shell-opts").unwrap();
    let cfg = dir.path().join("config.toml");
    fs::write(
        &cfg,
        "[profiles.p]\nassembly = \"GRCh38\"\nfields = [\"names\"]\n",
    )
    .unwrap();
    let cfg_s = cfg.to_str().unwrap();

    // --assembly, --batch-size, --fields, --profile, --parallel, --max-retries, --timeout, --tsv.
    let batch = |rows: &[(&str, u64)]| {
        let results: Vec<_> = rows
            .iter()
            .map(|(v, id)| {
                json!({"status": "ok", "input": v, "hgvs_g": GENOMIC, "clinvar": {"records": [{"variant_id": id}]}})
            })
            .collect();
        json!({"assembly": "GRCh37", "releases": {"clinvar": "2026_May"}, "results": results})
            .to_string()
    };
    let b1 = batch(&[(CODING, 13961), (CODING_TWO, 13962)]);
    let b2 = batch(&[(CODING_THREE, 13963)]);
    let limited: hgvs_loopback::Reply<'_> = (
        429,
        r#"{"error":{"code":"rate_limited","message":"Wait"}}"#,
        &[("Retry-After", "0")],
    );
    let stdin = format!(":show\n{CODING} {CODING_TWO} {CODING_THREE}\n:quit\n");
    let (out, calls) = hgvs_loopback::with_headers(
        &[limited, (200, b1.as_str(), &[]), (200, b2.as_str(), &[])],
        |url| {
            let mut child = command()
                .args([
                    "--url",
                    url,
                    "--config",
                    cfg_s,
                    "--profile",
                    "p",
                    "--parallel",
                    "1",
                    "--max-retries",
                    "1",
                    "--timeout",
                    "4321",
                    "--tsv",
                    "shell",
                    "--force-interactive",
                    "--assembly",
                    "GRCh37",
                    "--batch-size",
                    "2",
                    "--fields",
                    "clinvar.records.variant_id",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            child.stdin.take().unwrap().write_all(stdin.as_bytes())?;
            child.wait_with_output()
        },
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stderr = String::from_utf8(out.stderr).unwrap();
    for expected in [
        "assembly        GRCh37 (flag)",
        "batch_size      2 (flag)",
        "parallel        1 (flag)",
        "format          tsv (flag)",
        "profile         p (flag)",
        "fields          clinvar.records.variant_id (flag)",
        "max_retries     1 (flag)",
        "timeout_ms      4321 (flag)",
    ] {
        assert!(
            stderr.contains(expected),
            "missing {expected:?} in:\n{stderr}"
        );
    }
    assert_eq!(
        calls.len(),
        3,
        "expected 1 retry + 2 chunks of sizes 2 and 1"
    );
    let first: Value = serde_json::from_str(&calls[1].body).unwrap();
    assert_eq!(first["assembly"], "GRCh37");
    assert_eq!(first["fields"], json!(["clinvar.records.variant_id"]));
    assert_eq!(first["variants"].as_array().unwrap().len(), 2);
    let second: Value = serde_json::from_str(&calls[2].body).unwrap();
    assert_eq!(second["variants"].as_array().unwrap().len(), 1);
    assert_startup_tsv_rows(&String::from_utf8(out.stdout).unwrap());
    assert_shell_allow_insecure_http_and_quiet();
}

fn assert_startup_tsv_rows(stdout: &str) {
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 4, "expected TSV header + 3 rows:\n{stdout}");
    assert_eq!(
        lines[0],
        "input\tstatus\tassembly\tcanonical_set\thgvs_g\tclinvar.status\tclinvar.records.variant_id\tclinvar.records.classifications\tclinvar.records.classifications.review_status\tclinvar.records.classifications.statements\tnote\treleases\terror_code\terror_message"
    );
    for (row, (variant, vid)) in lines[1..].iter().zip([
        (CODING, "13961"),
        (CODING_TWO, "13962"),
        (CODING_THREE, "13963"),
    ]) {
        assert_eq!(
            *row,
            format!("{variant}\tok\tGRCh37\t\t{GENOMIC}\t\t{vid}\t\t\t\t\tclinvar=2026_May\t\t"),
            "TSV row mismatch:\n{stdout}"
        );
    }
}

fn assert_shell_allow_insecure_http_and_quiet() {
    // --allow-insecure-http permits non-local http:// URLs; without it the shell refuses.
    let refused = command()
        .args([
            "--url",
            "http://internal.example",
            "shell",
            "--force-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(2));
    let mut allowed_child = command()
        .args([
            "--allow-insecure-http",
            "--url",
            "http://internal.example",
            "shell",
            "--force-interactive",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    allowed_child
        .stdin
        .take()
        .unwrap()
        .write_all(b":show\n:quit\n")
        .unwrap();
    let allowed = allowed_child.wait_with_output().unwrap();
    assert_eq!(allowed.status.code(), Some(0));
    let allowed_err = String::from_utf8(allowed.stderr).unwrap();
    assert!(
        allowed_err.contains("allow_insecure_http true (flag)"),
        "{allowed_err}"
    );
    assert!(
        allowed_err.contains("url             http://internal.example (flag)"),
        "{allowed_err}"
    );

    // -q suppresses completed validation results on stdout while keeping other lookups and errors.
    let valid_reply = json!({
        "status": "ok",
        "input": GENOMIC,
        "assembly": "GRCh38",
        "valid": true,
        "syntax_ok": true,
        "reference_ok": true,
        "issues": []
    })
    .to_string();
    let parse_reply = super::parse_row(PROTEIN_IN, PROTEIN_OUT).to_string();
    let refusal = json!({"status": "error", "error": {"code": "invalid_input", "message": "Bad"}})
        .to_string();
    let (quiet_out, quiet_calls) = run_shell(
        &["-q", "shell", "--force-interactive"],
        &[],
        &format!("validate {GENOMIC}\nparse {PROTEIN_IN}\nvalidate {BAD}\n:quit\n"),
        &[(200, &valid_reply), (200, &parse_reply), (422, &refusal)],
    )
    .unwrap();
    assert_eq!(quiet_out.status.code(), Some(0));
    assert_eq!(quiet_calls.len(), 3);
    assert_eq!(
        String::from_utf8(quiet_out.stdout).unwrap(),
        format!("{PROTEIN_OUT}\n"),
        "-q shell must suppress completed validate stdout while printing parse"
    );
    assert!(
        String::from_utf8(quiet_out.stderr)
            .unwrap()
            .contains("invalid_input: Bad"),
        "-q shell must keep refusal diagnostics on stderr"
    );
}

#[cfg(unix)]
#[test]
fn terminal_recall_skips_unsafe_commands_without_rewriting_the_file() {
    let dir = TempDir::new("recall").unwrap();
    let file = dir.path().join("hgvs/history");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let saved = ":help\n:quit\u{200b}\n:quit\u{9b}31m\n:quit\rEND\n";
    fs::write(&file, saved).unwrap();
    let (report, _) = run_pty(
        &PtyOptions {
            shell_args: &["--save-history"],
            state_dir: dir.path(),
            stdout_file: None,
            stderr_pipe: true,
            cols: 80,
            steps: vec![
                pty_send("\x1b[A"),
                pty_wait_pty(":"),
                pty_send("\x03"),
                pty_wait_prompt(),
                pty_send("\x04"),
            ],
        },
        &[],
    )
    .unwrap();
    let screen = report["pty"].as_str().unwrap();
    assert!(
        screen.contains(":help") && !screen.contains(":quit"),
        "{screen:?}"
    );
    assert_eq!(fs::read_to_string(file).unwrap(), saved);
}

#[test]
fn info_after_a_busy_reply_makes_a_new_field_available_in_this_shell() {
    let mut info: Value = serde_json::from_str(&info_reply()).unwrap();
    info["fields"] = json!({"clingen": "Evidence"});
    let busy =
        json!({"status":"error","error":{"code":"unavailable","message":"Try again later."}});
    let reply = json!({"input":CODING,"assembly":"GRCh38","status":"ok",
        "hgvs_g":"NC_000007.14:g.140753336A>T","releases":{"clingen":"May"},
        "clingen":{"first_seen":7}});
    let ask = format!("annotate {CODING} --fields clingen --json");
    let (out, calls) = run_shell(
        &["shell", "--force-interactive"],
        &[],
        &format!("{ask}\n:info\n{ask}\n:quit\n"),
        &[
            (503, &busy.to_string()),
            (200, &info.to_string()),
            (200, &reply.to_string()),
        ],
    )
    .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Try again later.") && !stderr.contains("Unknown field"),
        "{stderr}"
    );
    assert_eq!(
        calls.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
        ["/info", "/info", "/annotate"]
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"first_seen\":7"), "{stdout}");
}
