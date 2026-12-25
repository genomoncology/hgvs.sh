//! Outside-in tests for terminal progress on long batch and VCF runs.

use super::command;
use hgvs_loopback::{Action, serve_actions};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

const G1: &str = "NC_000001.11:g.942934A>T";
const G2: &str = "NC_000007.14:g.140753336A>T";
const BAD: &str = "NC_000001.11:g.0G>T";

#[cfg(unix)]
const PROGRESS_PTY_DRIVER: &str = r#"
import fcntl, json, os, pty, select, struct, subprocess, sys, termios, time

spec = json.loads(sys.argv[1])
master, slave = pty.openpty()
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))

env = {
    "PATH": os.environ.get("PATH", ""),
    "TERM": "xterm-256color",
    "HGVS_API_KEY": "",
}

proc = subprocess.Popen(
    spec["cmd"],
    stdin=subprocess.DEVNULL,
    stdout=subprocess.PIPE,
    stderr=slave,
    env=env,
    close_fds=True,
)
os.close(slave)

pty_buf = bytearray()
out_buf = bytearray()

def pump(timeout=0.1):
    fds = [master, proc.stdout.fileno()]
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
    if proc.stdout.fileno() in r:
        chunk = os.read(proc.stdout.fileno(), 4096)
        if chunk:
            out_buf.extend(chunk)
            got = True
    return got

deadline = time.monotonic() + 20.0
while proc.poll() is None:
    rem = deadline - time.monotonic()
    if rem <= 0:
        proc.kill()
        raise RuntimeError(f"timed out; pty={bytes(pty_buf)!r} out={bytes(out_buf)!r}")
    pump(min(rem, 0.1))

for _ in range(5):
    if not pump(0.05):
        break
out_buf.extend(proc.stdout.read() or b"")
os.close(master)

print(json.dumps({
    "code": proc.returncode,
    "stdout": out_buf.decode("utf-8", errors="replace"),
    "pty": pty_buf.decode("utf-8", errors="replace"),
}))
"#;

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempFile(PathBuf);

impl TempFile {
    fn write(tag: &str, content: &str) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hgvs-cli-progress-{tag}-{}-{id}.vcf",
            std::process::id()
        ));
        fs::write(&path, content)?;
        Ok(Self(path))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
fn run_in_pty(args: &[&str]) -> io::Result<(i64, String, String)> {
    let binary =
        std::env::var_os("HGVS_TEST_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_hgvs").into());
    let mut cmd_vec = vec![binary.to_string_lossy().into_owned()];
    cmd_vec.extend(args.iter().map(|s| (*s).to_owned()));
    let spec = json!({"cmd": cmd_vec}).to_string();
    let out = Command::new("python3")
        .args(["-c", PROGRESS_PTY_DRIVER, &spec])
        .output()?;
    assert!(
        out.status.success(),
        "progress PTY driver failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let result: Value = serde_json::from_slice(&out.stdout).map_err(io::Error::other)?;
    Ok((
        result["code"].as_i64().unwrap(),
        result["stdout"].as_str().unwrap().to_owned(),
        result["pty"].as_str().unwrap().to_owned(),
    ))
}

// Rule 3 of `docs/decisions/how-does-a-batch-keep-several-requests-going.md`
// keeps the nonblank file total.
#[cfg(unix)]
#[test]
fn default_parallel_shows_file_total() {
    let file = TempFile::write("inputs", &format!("{G1}\n\n{G2}\n")).unwrap();
    let action = Action::Delayed {
        delay: Duration::from_millis(750),
        status: 200,
        body: json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string(),
    };
    let ((code, _, pty), _) = serve_actions(
        vec![action],
        |_| {},
        |url| run_in_pty(&["--url", url, "parse", "-f", file.0.to_str().unwrap()]),
    )
    .unwrap();
    assert_eq!(code, 0);
    assert!(pty.contains("0/2 inputs"), "{pty:?}");
}

#[cfg(unix)]
#[test]
fn batch_over_500ms_shows_progress_with_total_and_clears_on_tty() {
    let chunk1 = json!({
        "results": [super::parse_ok_row(G1), super::refusal_row(BAD,"invalid_input", "Bad")]
    })
    .to_string();
    let chunk2 = json!({
        "results": [super::parse_ok_row(G2), super::parse_ok_row(G1)]
    })
    .to_string();
    let actions = vec![
        Action::Delayed {
            delay: Duration::from_millis(650),
            status: 200,
            body: chunk1,
        },
        Action::Delayed {
            delay: Duration::from_millis(450),
            status: 200,
            body: chunk2,
        },
    ];
    let ((code, stdout, pty), calls) = serve_actions(
        actions,
        |_| {},
        |url| {
            run_in_pty(&[
                "--url",
                url,
                "--json",
                "parse",
                "--parallel",
                "1",
                "--batch-size",
                "2",
                G1,
                BAD,
                G2,
                G1,
            ])
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2, "expected two batch chunks");
    assert_eq!(code, 0, "batch should exit 0");
    let rows: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            super::parse_ok_row(G1),
            super::refusal_row(BAD, "invalid_input", "Bad"),
            super::parse_ok_row(G2),
            super::parse_ok_row(G1)
        ]
    );
    assert!(!stdout.contains('\r'), "progress must never reach stdout");
    let finished = "4/4 inputs, 1 refused";
    let clear = " ".repeat(finished.len());
    let end = format!("\r2/4 inputs, 1 refused\r{finished}\r{clear}\r");
    let before_summary = pty.split_once('{').unwrap().0;
    assert!(
        before_summary == end || before_summary == format!("\r0/4 inputs, 0 refused{end}"),
        "{pty:?}"
    );
    // The final summary line on stderr must be intact and cleared of progress text.
    let last_line = pty
        .lines()
        .last()
        .unwrap_or("")
        .rsplit('\r')
        .next()
        .unwrap_or("")
        .trim();
    assert_eq!(
        serde_json::from_str::<Value>(last_line).unwrap(),
        json!({"failed": 1}),
        "progress must be cleared before final stderr line: {pty:?}"
    );
}

#[cfg(unix)]
#[test]
fn progress_hidden_with_quiet_non_tty_or_fast_run() {
    let chunk1 = json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string();
    let chunk2 = json!({"results": [super::parse_ok_row(G2), super::parse_ok_row(G1)]}).to_string();

    // 1. -q suppresses progress even on a slow TTY run
    let ((code, _, pty), _) = serve_actions(
        vec![
            Action::Delayed {
                delay: Duration::from_millis(650),
                status: 200,
                body: chunk1.clone(),
            },
            Action::Delayed {
                delay: Duration::from_millis(300),
                status: 200,
                body: chunk2.clone(),
            },
        ],
        |_| {},
        |url| {
            run_in_pty(&[
                "--url",
                url,
                "-q",
                "--json",
                "parse",
                "--parallel",
                "1",
                "--batch-size",
                "2",
                G1,
                G2,
                G2,
                G1,
            ])
        },
    )
    .unwrap();
    assert_eq!(code, 0, "-q batch failed");
    assert!(
        pty.is_empty(),
        "-q must suppress progress completely, got: {pty:?}"
    );
}

#[cfg(unix)]
#[test]
fn progress_hidden_for_non_tty_and_fast_runs() {
    let chunk1 = json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string();
    let chunk2 = json!({"results": [super::parse_ok_row(G2), super::parse_ok_row(G1)]}).to_string();

    // Piped stderr (not a TTY) suppresses progress even on a slow run
    let (out, _) = serve_actions(
        vec![
            Action::Delayed {
                delay: Duration::from_millis(650),
                status: 200,
                body: chunk1.clone(),
            },
            Action::Delayed {
                delay: Duration::from_millis(200),
                status: 200,
                body: chunk2.clone(),
            },
        ],
        |_| {},
        |url| {
            command()
                .args([
                    "--url",
                    url,
                    "--json",
                    "parse",
                    "--parallel",
                    "1",
                    "--batch-size",
                    "2",
                    G1,
                    G2,
                    G2,
                    G1,
                ])
                .output()
        },
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(
        out.stderr.is_empty(),
        "non-TTY stderr must never show progress: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 3. Fast run (< 500 ms) on a TTY shows no progress
    let ((code, _, pty), _) = serve_actions(
        vec![
            Action::Reply {
                status: 200,
                body: chunk1,
            },
            Action::Reply {
                status: 200,
                body: chunk2,
            },
        ],
        |_| {},
        |url| {
            run_in_pty(&[
                "--url",
                url,
                "--json",
                "parse",
                "--parallel",
                "1",
                "--batch-size",
                "2",
                G1,
                G2,
                G2,
                G1,
            ])
        },
    )
    .unwrap();
    assert_eq!(code, 0);
    assert!(
        !pty.contains("inputs"),
        "fast run under 500 ms must not show progress: {pty:?}"
    );
}

#[cfg(unix)]
#[test]
fn vcf_over_500ms_shows_row_progress_and_clears_before_summary() {
    let vcf_text = concat!(
        "##fileformat=VCFv4.2\n",
        "##reference=GRCh38\n",
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n",
        "chr1\t942934\t.\tG\tT\t.\t.\t.\n",
        "chr7\t140753336\t.\tA\tT\t.\t.\t.\n",
    );
    let vcf = TempFile::write("slow", vcf_text).unwrap();
    let chunk1 = json!({
        "assembly": "GRCh38",
        "releases": {},
        "results": [{
            "status": "error",
            "input": "chr1|942934|G|T",
            "error": {"code": "invalid_input", "message": "Refused allele"}
        }]
    })
    .to_string();
    let chunk2 = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [{
            "status": "ok",
            "input": "chr7|140753336|A|T",
            "hgvs_g": "NC_000007.14:g.140753336A>T",
            "names": [],
            "names_available": 0,
            "clinvar": {"records": [{"variant_id": 13961, "classifications": []}]}
        }]
    })
    .to_string();
    let ((code, stdout, pty), calls) = serve_actions(
        vec![
            Action::Delayed {
                delay: Duration::from_millis(650),
                status: 200,
                body: chunk1.clone(),
            },
            // A refused row is asked about once more, without its build.
            Action::Reply {
                status: 200,
                body: chunk1,
            },
            Action::Delayed {
                delay: Duration::from_millis(450),
                status: 200,
                body: chunk2,
            },
        ],
        |_| {},
        |url| {
            run_in_pty(&[
                "--url",
                url,
                "vcf",
                vcf.0.to_str().unwrap(),
                "--parallel",
                "1",
                "--batch-size",
                "1",
            ])
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 3, "expected two VCF batch chunks");
    assert_eq!(code, 0, "vcf failed");
    assert_eq!(stdout.lines().count(), 2, "expected 2 NDJSON rows");
    assert!(
        pty.contains('\r') && pty.contains("1 row") && pty.contains("1 refused"),
        "VCF progress must show rows finished and refusals so far: {pty:?}"
    );
    let last_line = pty
        .lines()
        .last()
        .unwrap_or("")
        .rsplit('\r')
        .next()
        .unwrap_or("")
        .trim();
    assert!(
        last_line.starts_with("2 rows read,"),
        "progress must clear cleanly before VCF summary: {pty:?}"
    );
}
