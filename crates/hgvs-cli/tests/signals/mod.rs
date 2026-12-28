//! Outside-in tests for clean single/double Ctrl-C (SIGINT) in commands, VCF and shell.

pub(crate) fn command() -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut child = super::command();
        child.creation_flags(0x10); // CREATE_NEW_CONSOLE isolates Ctrl+C from the runner.
        child
    }
    #[cfg(not(windows))]
    super::command()
}
use hgvs_loopback::{Action, Call, serve_actions, serve_calls, serve_matching};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const G1: &str = "NC_000001.11:g.942934A>T";
const G2: &str = "NC_000007.14:g.140753336A>T";
const G3: &str = "NC_000001.11:g.942935C>G";
const G4: &str = "NC_000001.11:g.942936T>A";

#[cfg(unix)]
const SHELL_CTRL_C_PTY_DRIVER: &str = r#"
import fcntl, json, os, pty, re, select, struct, subprocess, sys, termios, time

spec = json.loads(sys.argv[1])
master, slave = pty.openpty()
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))

env = {
    "PATH": os.environ.get("PATH", ""),
    "TERM": "xterm-256color",
    "XDG_STATE_HOME": spec["state_dir"],
    "HGVS_API_KEY": "",
}

def attach_ctty():
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)

proc = subprocess.Popen(
    spec["cmd"],
    stdin=slave,
    stdout=subprocess.PIPE,
    stderr=slave,
    env=env,
    preexec_fn=attach_ctty,
    close_fds=True,
)
os.close(slave)

pty_buf = bytearray()
out_buf = bytearray()
csi_re = re.compile(rb"\x1b\[[0-9;?]*[A-Za-z]")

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

def current_prompt_ready(marker):
    tail = pty_buf.rsplit(b"\n", 1)[-1]
    plain = csi_re.sub(b"", tail)
    segments = [seg for seg in plain.split(b"\r") if seg]
    return bool(segments) and marker in segments[-1] and segments[-1].endswith(b"] > ")

def wait_until(pred, desc, timeout=20.0):
    deadline = time.monotonic() + timeout
    while not pred():
        rem = deadline - time.monotonic()
        if rem <= 0:
            raise RuntimeError(
                f"timed out waiting for {desc}; rc={proc.poll()} pty={bytes(pty_buf)!r} out={bytes(out_buf)!r}"
            )
        pump(min(rem, 0.1))

wait_until(lambda: current_prompt_ready(b"hgvs [GRCh38 @ "), "initial prompt")

for step in spec["steps"]:
    kind = step["kind"]
    if kind == "send":
        pty_mark = len(pty_buf)
        os.write(master, step["data"].encode("latin1"))
    elif kind == "wait_file":
        path = step["path"]
        wait_until(lambda: os.path.exists(path), f"marker file {path}")
    elif kind == "wait_prompt":
        marker = step["marker"].encode("utf-8")
        wait_until(
            lambda: b"\n" in pty_buf[pty_mark:] and current_prompt_ready(marker),
            f"prompt {marker!r}",
        )
    elif kind == "wait_stdout_lines":
        target = step["count"]
        wait_until(lambda: out_buf.count(b"\n") >= target, f"stdout lines >= {target}")

deadline = time.monotonic() + 20.0
while proc.poll() is None:
    rem = deadline - time.monotonic()
    if rem <= 0:
        proc.kill()
        raise RuntimeError(f"timed out waiting for exit; pty={bytes(pty_buf)!r} out={bytes(out_buf)!r}")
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

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hgvs-cli-signals-{label}-{}-{id}",
            std::process::id()
        ));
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

#[cfg(windows)]
pub(crate) fn send_sigint(pid: u32) -> io::Result<()> {
    let sent = Command::new("python")
        .args(["-c", "import sys; sys.path.insert(0,sys.argv[1]); from check_connect import interrupt; interrupt(int(sys.argv[2]))"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sdk"))
        .arg(pid.to_string())
        .status()?;
    assert!(sent.success(), "Could not send Ctrl+C");
    Ok(())
}

#[cfg(unix)]
pub(crate) fn send_sigint(pid: u32) -> io::Result<()> {
    let _ = Command::new("kill")
        .args(["-INT", &pid.to_string()])
        .status()?;
    Ok(())
}

/// Looks again and again until `ready` returns something. The limit only ends a hung test.
/// Every wait in these tests is for something seen rather than a fixed pause.
fn wait_until<T>(
    limit: Duration,
    what: &str,
    mut ready: impl FnMut() -> io::Result<Option<T>>,
) -> io::Result<T> {
    let deadline = Instant::now() + limit;
    let lock = Mutex::new(());
    let cvar = Condvar::new();
    loop {
        if let Some(seen) = ready()? {
            return Ok(seen);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("gave up waiting for {what}"),
            ));
        }
        let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        drop(cvar.wait_timeout(guard, Duration::from_millis(10)));
    }
}

fn wait_exit(child: &mut Child, limit: Duration) -> io::Result<ExitStatus> {
    let status = wait_until(limit, "the command to stop", || child.try_wait());
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    status
}

/// A settings file that holds the command, with Ctrl-C already handled, until `release` opens it.
#[cfg(unix)]
struct HeldConfig(PathBuf);

#[cfg(unix)]
impl HeldConfig {
    fn new(dir: &Path, label: &str) -> io::Result<Self> {
        let path = dir.join(format!("{label}.toml"));
        let made = Command::new("mkfifo").arg(&path).status()?;
        assert!(made.success(), "mkfifo failed: {made}");
        Ok(Self(path))
    }

    /// Opening a named pipe to write returns only once the command has it open to read.
    fn release(&self) -> io::Result<()> {
        let mut writer = Command::new("/bin/sh")
            .args(["-c", r#": > "$0""#])
            .arg(&self.0)
            .spawn()?;
        let status = wait_exit(&mut writer, Duration::from_secs(15))?;
        assert!(status.success(), "could not write settings: {status}");
        Ok(())
    }
}

#[test]
fn sigint_stalled_second_chunk_stdout_file() {
    let dir = TempDir::new("file").unwrap();
    let chunk1 = json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string();

    for (tag, extra_args, expected_lines) in
        [("text", &[][..], 2usize), ("tsv", &["--tsv"][..], 3usize)]
    {
        let out_path = dir.path().join(format!("out-{tag}.txt"));
        let out_path_for_child = out_path.clone();
        let (tx, rx) = mpsc::channel::<usize>();
        let tx = Arc::new(Mutex::new(tx));
        let ((status, stderr), calls) = serve_actions(
            vec![
                Action::Reply {
                    status: 200,
                    body: chunk1.clone(),
                },
                Action::Stall,
            ],
            move |idx| {
                let _ = tx.lock().unwrap().send(idx);
            },
            move |url| {
                let stdout_file = File::create(&out_path_for_child)?;
                let mut child = command()
                    .args(["--url", url])
                    .args(extra_args)
                    .args([
                        "parse",
                        "--parallel",
                        "1",
                        "--batch-size",
                        "2",
                        G1,
                        G2,
                        G3,
                        G4,
                    ])
                    .stdout(Stdio::from(stdout_file))
                    .stderr(Stdio::piped())
                    .spawn()?;
                // Wait until chunk 2 arrives and stalls at the server.
                loop {
                    let seen = rx.recv_timeout(Duration::from_secs(15)).map_err(|_| {
                        io::Error::new(io::ErrorKind::TimedOut, "chunk 2 never arrived")
                    })?;
                    if seen == 1 {
                        break;
                    }
                }
                send_sigint(child.id())?;
                let status = wait_exit(&mut child, Duration::from_secs(15))?;
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    io::Read::read_to_string(&mut pipe, &mut stderr)?;
                }
                Ok((status, stderr))
            },
        )
        .unwrap();

        assert_eq!(calls.len(), 2, "expected 2 chunk requests for {tag}");
        assert_eq!(
            status.code(),
            Some(130),
            "SIGINT must exit 130 for {tag}: stderr={stderr:?}"
        );
        let stdout = fs::read_to_string(&out_path).unwrap();
        assert!(
            stdout.ends_with('\n'),
            "finished stdout file for {tag} must end with whole line: {stdout:?}"
        );
        assert_eq!(
            stdout.lines().count(),
            expected_lines,
            "finished rows must already be on stdout file for {tag}: {stdout:?}"
        );
        assert_eq!(
            stderr.lines().count(),
            1,
            "SIGINT must write exactly one line on stderr for {tag}: {stderr:?}"
        );
        assert!(
            stderr.contains('3'),
            "stderr must name first unfinished input 3 for {tag}: {stderr:?}"
        );
    }
}

#[test]
fn sigint_stalled_second_chunk_stdout_pipe() {
    let chunk1 = json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string();
    let (tx, rx) = mpsc::channel::<usize>();
    let tx = Arc::new(Mutex::new(tx));

    let ((status, lines, stderr), calls) = serve_actions(
        vec![
            Action::Reply {
                status: 200,
                body: chunk1,
            },
            Action::Stall,
        ],
        move |idx| {
            let _ = tx.lock().unwrap().send(idx);
        },
        move |url| {
            let mut child = command()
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
                    G3,
                    G4,
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut reader = BufReader::new(child.stdout.take().unwrap());
            let mut lines = Vec::new();
            for _ in 0..2 {
                let mut line = String::new();
                reader.read_line(&mut line)?;
                lines.push(line);
            }
            loop {
                let seen = rx.recv_timeout(Duration::from_secs(15)).map_err(|_| {
                    io::Error::new(io::ErrorKind::TimedOut, "chunk 2 never arrived")
                })?;
                if seen == 1 {
                    break;
                }
            }
            send_sigint(child.id())?;
            let status = wait_exit(&mut child, Duration::from_secs(15))?;
            let mut rest = String::new();
            io::Read::read_to_string(&mut reader, &mut rest)?;
            assert!(
                rest.is_empty(),
                "no partial bytes may follow finished rows on pipe: {rest:?}"
            );
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                io::Read::read_to_string(&mut pipe, &mut stderr)?;
            }
            Ok((status, lines, stderr))
        },
    )
    .unwrap();

    assert_eq!(calls.len(), 2, "expected 2 chunk requests");
    assert_eq!(status.code(), Some(130), "SIGINT on pipe must exit 130");
    assert_eq!(lines.len(), 2, "expected 2 whole rows from chunk 1");
    for line in &lines {
        assert!(line.ends_with('\n'), "pipe row must be whole: {line:?}");
        let parsed: Value = serde_json::from_str(line).unwrap();
        assert_eq!(parsed["status"], "ok", "pipe row must be valid JSON");
    }
    assert_eq!(
        stderr.lines().count(),
        1,
        "SIGINT must emit exactly one stderr line: {stderr:?}"
    );
    let err: Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(
        err["first_unfinished"], 3,
        "stderr JSON must name first_unfinished=3: {err}"
    );
}

#[test]
fn sigint_vcf_output_file_leaves_no_file_behind() {
    let dir = TempDir::new("vcf-out").unwrap();
    let in_vcf = dir.path().join("in.vcf");
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let out_vcf = out_dir.join("annotated.vcf");
    fs::write(
        &in_vcf,
        concat!(
            "##fileformat=VCFv4.2\n",
            "##reference=GRCh38\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n",
            "chr1\t942934\t.\tG\tT\t.\t.\t.\n",
            "chr7\t140753336\t.\tA\tT\t.\t.\t.\n",
        ),
    )
    .unwrap();
    let chunk1 = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [{
            "status": "ok",
            "input": "chr1|942934|G|T",
            "hgvs_g": "NC_000001.11:g.942934G>T",
            "names": [],
            "names_available": 0,
            "clinvar": {"records": [{"variant_id": 1120563, "classifications": []}]}
        }]
    })
    .to_string();
    let (tx, rx) = mpsc::channel::<usize>();
    let tx = Arc::new(Mutex::new(tx));

    let ((status, stderr), calls) = serve_actions(
        vec![
            Action::Reply {
                status: 200,
                body: chunk1,
            },
            Action::Stall,
        ],
        move |idx| {
            let _ = tx.lock().unwrap().send(idx);
        },
        move |url| {
            let mut child = command()
                .args([
                    "--url",
                    url,
                    "vcf",
                    in_vcf.to_str().unwrap(),
                    "--parallel",
                    "1",
                    "--batch-size",
                    "1",
                    "--out-format",
                    "vcf",
                    "-o",
                    out_vcf.to_str().unwrap(),
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            loop {
                let seen = rx.recv_timeout(Duration::from_secs(15)).map_err(|_| {
                    io::Error::new(io::ErrorKind::TimedOut, "chunk 2 never arrived")
                })?;
                if seen == 1 {
                    break;
                }
            }
            send_sigint(child.id())?;
            let status = wait_exit(&mut child, Duration::from_secs(15))?;
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                io::Read::read_to_string(&mut pipe, &mut stderr)?;
            }
            Ok((status, stderr))
        },
    )
    .unwrap();

    assert_eq!(calls.len(), 2, "expected 2 VCF chunk requests");
    assert_eq!(status.code(), Some(130), "VCF SIGINT must exit 130");
    assert_eq!(
        stderr.lines().count(),
        1,
        "VCF SIGINT must emit one stderr line: {stderr:?}"
    );
    assert!(
        stderr.contains('2'),
        "VCF SIGINT must name first unfinished row 2: {stderr:?}"
    );
    let entries: Vec<_> = fs::read_dir(&out_dir)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        entries.is_empty(),
        "hgvs vcf -o FILE must leave no file behind after SIGINT: {entries:?}"
    );
}

#[test]
fn double_sigint_stops_at_once() {
    // More than a pipe holds, so the command is stuck writing until someone reads.
    let long_row = super::parse_row(G1, &"x".repeat(1024 * 1024));
    let chunk1 = json!({"results": [long_row]}).to_string();
    let (status, _) = serve_actions(
        vec![Action::Reply {
            status: 200,
            body: chunk1,
        }],
        |_| {},
        |url| {
            let mut child = command()
                .args(["--url", url, "--json", "parse", "--batch-size", "1", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut stdin = child.stdin.take().unwrap();
            writeln!(stdin, "{G1}")?;
            let mut stdout = child.stdout.take().unwrap();
            io::Read::read_exact(&mut stdout, &mut [0])?;
            // One Ctrl-C lets the row finish, which it can't. Two sent together can
            // arrive as one, so keep pressing until the command stops.
            let status = wait_until(
                Duration::from_secs(15),
                "a second Ctrl-C to stop the command",
                || {
                    if let Some(status) = child.try_wait()? {
                        return Ok(Some(status));
                    }
                    send_sigint(child.id())?;
                    child.try_wait()
                },
            );
            let _ = child.kill();
            drop((stdin, stdout));
            status
        },
    )
    .unwrap();
    assert_eq!(
        status.code(),
        Some(130),
        "double SIGINT must stop at once with exit 130"
    );
}

/// The rows that were asked for, in order. A row from a pipe waits at most 0.25 seconds for others
/// to fill its request (rule 10 of `how-does-a-batch-keep-several-requests-going.md`). So how the
/// rows are shared out, and whether the last one has gone out yet, depends on the machine's speed.
fn asked_for<'a>(calls: &[Call], rows: &[&'a str]) -> Vec<&'a str> {
    let of_call = |call: &'_ Call| {
        let asked = rows.iter().filter(|row| call.body.contains(**row));
        asked.copied().collect::<Vec<_>>()
    };
    calls.iter().flat_map(of_call).collect()
}

/// Ctrl-C comes when rows 1 and 2 are written. Row 3 may then be held, or on its way.
/// With `row_3_is_asked` it comes only once the service has row 3, so a later request is a new one.
fn check_asked(calls: &[Call], rows: &[&str; 3], row_3_is_asked: bool) {
    let asked = asked_for(calls, rows);
    let may_be_held = !row_3_is_asked && asked == rows[..2];
    assert!(
        asked == rows || may_be_held,
        "each row that was read is asked for once at most, and nothing after Ctrl-C: {asked:?}"
    );
}

/// Waits until the service has been asked for row 3. The limit only ends a hung test.
fn wait_for_row_3(asked: &mpsc::Receiver<()>) -> io::Result<()> {
    let seen = asked.recv_timeout(Duration::from_secs(15));
    seen.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "row 3 was never asked for"))
}

#[test]
fn sigint_waiting_on_stdin_parse_exits_within_five_seconds() {
    for row_3_is_asked in [false, true] {
        sigint_waiting_on_stdin_parse(row_3_is_asked);
    }
}

fn sigint_waiting_on_stdin_parse(row_3_is_asked: bool) {
    let chunk1 = json!({"results": [super::parse_ok_row(G1), super::parse_ok_row(G2)]}).to_string();
    let (tx, rx) = mpsc::channel();
    let ((status, lines, rest, stderr), calls) = serve_matching(
        |_, body| {
            if body.contains(G3) {
                let _ = tx.send(());
                return Action::Stall;
            }
            Action::Reply {
                status: 200,
                body: chunk1.clone(),
            }
        },
        move |url| {
            let mut child = command()
                .args(["--url", url, "parse", "--batch-size", "2", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut stdin = child.stdin.take().unwrap();
            let mut stdout = BufReader::new(child.stdout.take().unwrap());

            // One small write arrives whole, so parse already has input 3 when the
            // full chunk comes out. Keep stdin open so it waits for input 4.
            stdin.write_all(format!("{G1}\n{G2}\n{G3}\n").as_bytes())?;
            let mut lines = Vec::new();
            for _ in 0..2 {
                let mut line = String::new();
                stdout.read_line(&mut line)?;
                lines.push(line);
            }

            if row_3_is_asked {
                wait_for_row_3(&rx)?;
            }
            send_sigint(child.id())?;
            let status = wait_exit(&mut child, Duration::from_secs(5))?;
            drop(stdin);

            let mut rest = String::new();
            io::Read::read_to_string(&mut stdout, &mut rest)?;
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                io::Read::read_to_string(&mut pipe, &mut stderr)?;
            }
            Ok((status, lines, rest, stderr))
        },
    )
    .unwrap();

    check_asked(&calls, &[G1, G2, G3], row_3_is_asked);
    assert_eq!(
        status.code(),
        Some(130),
        "single SIGINT while waiting on stdin must exit 130: stderr={stderr:?}"
    );
    assert_eq!(
        lines,
        vec![format!("{G1}\n"), format!("{G2}\n")],
        "finished rows must be whole on stdout"
    );
    assert!(
        rest.is_empty(),
        "no partial bytes may follow finished rows: {rest:?}"
    );
    assert_eq!(
        stderr.lines().count(),
        1,
        "single SIGINT must emit one stderr line: {stderr:?}"
    );
    assert!(
        stderr.contains("input 3"),
        "stderr must name first unfinished input 3: {stderr:?}"
    );
}

const VCF_STDIN_HEADER: &str = concat!(
    "##fileformat=VCFv4.2\n",
    "##reference=GRCh38\n",
    "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n",
);
const VCF_ROW1: &str = "chr1\t942934\t.\tG\tT\t.\tPASS\t.\n";
const VCF_ROW2: &str = "chr7\t140753336\t.\tA\tT\t.\tPASS\t.\n";
const VCF_ROW3: &str = "chr1\t942935\t.\tC\tG\t.\tPASS\t.\n";

/// The rows above as the service is asked for them.
const VCF_ASKED: [&str; 3] = ["chr1|942934|G|T", "chr7|140753336|A|T", "chr1|942935|C|G"];

fn vcf_two_row_chunk() -> String {
    vcf_answer(&VCF_ASKED.join(" "))
}

/// The answer for those of rows 1 and 2 that the request has.
fn vcf_answer(request: &str) -> String {
    let mut answer = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [
            {
                "status": "ok",
                "input": "chr1|942934|G|T",
                "hgvs_g": "NC_000001.11:g.942934G>T",
                "names": [],
                "names_available": 0,
                "clinvar": {"records": [{"variant_id": 1120563, "classifications": []}]}
            },
            {
                "status": "ok",
                "input": "chr7|140753336|A|T",
                "hgvs_g": "NC_000007.14:g.140753336A>T",
                "names": [],
                "names_available": 0,
                "clinvar": {"records": [{"variant_id": 13961, "classifications": []}]}
            }
        ]
    });
    let results = answer["results"].as_array_mut().unwrap();
    results.retain(|result| request.contains(result["input"].as_str().unwrap()));
    answer.to_string()
}

/// Answers rows 1 and 2, and leaves the request with row 3 open.
fn hold_row_3(request: &str, asked: &mpsc::Sender<()>) -> Action {
    if request.contains(VCF_ASKED[2]) {
        let _ = asked.send(());
        return Action::Stall;
    }
    Action::Reply {
        status: 200,
        body: vcf_answer(request),
    }
}

#[test]
fn sigint_waiting_on_stdin_vcf_output_file() {
    for row_3_is_asked in [false, true] {
        sigint_waiting_on_stdin_vcf_file(row_3_is_asked);
    }
}

fn sigint_waiting_on_stdin_vcf_file(row_3_is_asked: bool) {
    let dir = TempDir::new("vcf-stdin").unwrap();
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let out_vcf = out_dir.join("annotated.vcf");

    // Each of these rows fills the command's output buffer, so it reaches the file at once.
    let long_info = format!("PASS\tNOTE={}\n", "x".repeat(64 * 1024));
    let rows = [VCF_ROW1, VCF_ROW2].map(|row| row.replace("PASS\t.\n", &long_info));
    let input = [VCF_STDIN_HEADER, &rows[0], &rows[1]].concat();
    let (tx, rx) = mpsc::channel();
    let folder = out_dir.clone();
    let ((status, stderr), calls) = serve_matching(
        |_, body| hold_row_3(body, &tx),
        move |url| {
            let mut child = command()
                .args([
                    "--url",
                    url,
                    "vcf",
                    "-",
                    "--batch-size",
                    "2",
                    "--out-format",
                    "vcf",
                    "-o",
                    out_vcf.to_str().unwrap(),
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut stdin = child.stdin.take().unwrap();
            stdin.write_all(input.as_bytes())?;
            wait_until(
                Duration::from_secs(15),
                "row 2 to reach the output file",
                || {
                    for entry in fs::read_dir(&folder)? {
                        if fs::read_to_string(entry?.path())?.contains("\nchr7\t140753336\t") {
                            return Ok(Some(()));
                        }
                    }
                    Ok(None)
                },
            )?;

            stdin.write_all(VCF_ROW3.as_bytes())?;
            if row_3_is_asked {
                wait_for_row_3(&rx)?;
            }
            send_sigint(child.id())?;
            let status = wait_exit(&mut child, Duration::from_secs(5))?;
            drop(stdin);

            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                io::Read::read_to_string(&mut pipe, &mut stderr)?;
            }
            Ok((status, stderr))
        },
    )
    .unwrap();

    check_asked(&calls, &VCF_ASKED, row_3_is_asked);
    assert_eq!(
        status.code(),
        Some(130),
        "single SIGINT on vcf - -o while waiting on stdin must exit 130: stderr={stderr:?}"
    );
    assert_eq!(
        stderr.lines().count(),
        1,
        "vcf - -o SIGINT must emit one stderr line: {stderr:?}"
    );
    assert_eq!(
        stderr,
        "interrupted: stopped before row 3. No file was written.\n"
    );
    let entries: Vec<_> = fs::read_dir(&out_dir)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        entries.is_empty(),
        "vcf - -o must leave no output or temp file after SIGINT: {entries:?}"
    );
}

#[test]
fn sigint_before_a_sorted_vcf_is_read_writes_nothing() {
    let ((status, stdout, stderr), calls) = serve_actions(
        vec![Action::Reply {
            status: 200,
            body: vcf_two_row_chunk(),
        }],
        |_| {},
        |url| {
            let mut child = command()
                .args(["--url", url, "vcf", "-", "--batch-size", "2"])
                .args(["--sort", "position"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut stdin = child.stdin.take().unwrap();
            // More than a pipe holds, so the command has read the rows when this returns.
            let rest = "chr1\t942936\t.\tC\t<DEL>\t.\tPASS\t.\n".repeat(20_000);
            stdin.write_all(
                [VCF_STDIN_HEADER, VCF_ROW1, VCF_ROW2, &rest]
                    .concat()
                    .as_bytes(),
            )?;
            send_sigint(child.id())?;
            wait_exit(&mut child, Duration::from_secs(5))?;
            drop(stdin);
            let out = child.wait_with_output()?;
            Ok((
                out.status,
                out.stdout,
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ))
        },
    )
    .unwrap();
    assert!(calls.len() <= 1);
    assert_eq!(status.code(), Some(130), "{stderr:?}");
    assert!(
        stdout.is_empty(),
        "a sorted list is written whole or not at all"
    );
    assert_eq!(
        stderr,
        "interrupted: nothing was written, because --sort writes at the end\n"
    );
}

#[test]
fn sigint_waiting_on_stdin_vcf_stdout() {
    for row_3_is_asked in [false, true] {
        sigint_waiting_on_stdin_vcf(row_3_is_asked);
    }
}

fn sigint_waiting_on_stdin_vcf(row_3_is_asked: bool) {
    let (tx, rx) = mpsc::channel();
    let ((status, lines, rest, stderr), calls) = serve_matching(
        |_, body| hold_row_3(body, &tx),
        move |url| {
            let mut child = command()
                .args(["--url", url, "vcf", "-", "--batch-size", "2"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut stdin = child.stdin.take().unwrap();
            let mut stdout = BufReader::new(child.stdout.take().unwrap());
            // As in parse above, the command already has row 3 when rows 1 and 2 come out.
            stdin.write_all(
                [VCF_STDIN_HEADER, VCF_ROW1, VCF_ROW2, VCF_ROW3]
                    .concat()
                    .as_bytes(),
            )?;

            let mut lines = Vec::new();
            for _ in 0..2 {
                let mut line = String::new();
                stdout.read_line(&mut line)?;
                lines.push(line);
            }

            if row_3_is_asked {
                wait_for_row_3(&rx)?;
            }
            send_sigint(child.id())?;
            let status = wait_exit(&mut child, Duration::from_secs(5))?;
            drop(stdin);

            let mut rest = String::new();
            io::Read::read_to_string(&mut stdout, &mut rest)?;
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                io::Read::read_to_string(&mut pipe, &mut stderr)?;
            }
            Ok((status, lines, rest, stderr))
        },
    )
    .unwrap();

    check_asked(&calls, &VCF_ASKED, row_3_is_asked);
    assert_eq!(
        status.code(),
        Some(130),
        "single SIGINT on vcf - must exit 130: stderr={stderr:?}"
    );
    assert_eq!(lines.len(), 2, "expected 2 finished NDJSON rows");
    for line in &lines {
        assert!(line.ends_with('\n'), "VCF row must be whole: {line:?}");
        let parsed: Value = serde_json::from_str(line).unwrap();
        assert_eq!(
            parsed["alts"][0]["status"], "ok",
            "finished VCF row must be valid JSON"
        );
    }
    assert!(
        rest.is_empty(),
        "no partial bytes may follow finished VCF rows: {rest:?}"
    );
    assert_eq!(
        stderr.lines().count(),
        1,
        "vcf - SIGINT must emit one stderr line: {stderr:?}"
    );
    assert!(
        stderr.contains("row 3"),
        "vcf - stderr must name first unfinished row 3: {stderr:?}"
    );
}

#[cfg(unix)]
#[test]
fn sigint_before_any_stdin_arrives_exits_within_five_seconds() {
    let dir = TempDir::new("before-stdin").unwrap();
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let out_vcf = out_dir.join("empty.vcf");

    for (label, args, needle) in [
        ("parse", vec!["parse", "-"], "input 1"),
        (
            "vcf",
            vec![
                "vcf",
                "-",
                "--out-format",
                "vcf",
                "-o",
                out_vcf.to_str().unwrap(),
            ],
            "row 1",
        ),
    ] {
        let config = HeldConfig::new(dir.path(), label).unwrap();
        let ((status, stdout, stderr), calls) = serve_actions(
            vec![],
            |_| {},
            |url| {
                let mut child = command()
                    .args(["--url", url, "--config"])
                    .arg(&config.0)
                    .args(&args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;
                let stdin = child.stdin.take().unwrap();
                config.release()?;
                send_sigint(child.id())?;
                let status = wait_exit(&mut child, Duration::from_secs(5))?;
                drop(stdin);

                let mut stdout = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    io::Read::read_to_string(&mut pipe, &mut stdout)?;
                }
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    io::Read::read_to_string(&mut pipe, &mut stderr)?;
                }
                Ok((status, stdout, stderr))
            },
        )
        .unwrap();

        assert!(
            calls.is_empty(),
            "{label}: no request should be sent before any stdin arrives"
        );
        assert_eq!(
            status.code(),
            Some(130),
            "{label}: SIGINT before any stdin must exit 130: stderr={stderr:?}"
        );
        assert!(
            stdout.is_empty(),
            "{label}: SIGINT before any stdin must write no stdout: {stdout:?}"
        );
        assert_eq!(
            stderr.lines().count(),
            1,
            "{label}: SIGINT before any stdin must write one stderr line: {stderr:?}"
        );
        assert!(
            stderr.contains(needle),
            "{label}: stderr must name {needle}: {stderr:?}"
        );
    }

    let entries: Vec<_> = fs::read_dir(&out_dir)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        entries.is_empty(),
        "vcf - -o must leave no file when interrupted before stdin arrives: {entries:?}"
    );
}

#[cfg(unix)]
#[test]
fn shell_ctrl_c_during_stalled_lookup_returns_to_prompt_and_keeps_settings() {
    let dir = TempDir::new("shell-ctrlc").unwrap();
    let marker = dir.path().join("arrived");
    let marker_for_hook = marker.clone();
    let state_dir = dir.path().join("state");
    fs::create_dir_all(&state_dir).unwrap();
    let binary =
        std::env::var_os("HGVS_TEST_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_hgvs").into());

    let ((code, stdout, pty), calls) = serve_actions(
        vec![
            Action::Stall,
            Action::Reply {
                status: 200,
                body: super::parse_ok_row(G2).to_string(),
            },
        ],
        move |idx| {
            if idx == 0 {
                let _ = fs::write(&marker_for_hook, "1");
            }
        },
        |url| {
            let spec = json!({
                "cmd": [binary.to_string_lossy(), "--url", url, "shell"],
                "state_dir": state_dir.to_string_lossy(),
                "steps": [
                    {"kind": "send", "data": ":assembly GRCh37\r"},
                    {"kind": "wait_prompt", "marker": "hgvs [GRCh37 @ "},
                    {"kind": "send", "data": ":format tsv\r"},
                    {"kind": "wait_prompt", "marker": "hgvs [GRCh37 @ "},
                    {"kind": "send", "data": format!("parse {G1}\r")},
                    {"kind": "wait_file", "path": marker.to_string_lossy()},
                    {"kind": "send", "data": "\u{0003}"},
                    {"kind": "wait_prompt", "marker": "hgvs [GRCh37 @ "},
                    {"kind": "send", "data": ":show\r"},
                    {"kind": "wait_prompt", "marker": "hgvs [GRCh37 @ "},
                    {"kind": "send", "data": format!("parse {G2}\r")},
                    {"kind": "wait_stdout_lines", "count": 2},
                    {"kind": "wait_prompt", "marker": "hgvs [GRCh37 @ "},
                    {"kind": "send", "data": ":quit\r"}
                ]
            })
            .to_string();
            let out = Command::new("python3")
                .args(["-c", SHELL_CTRL_C_PTY_DRIVER, &spec])
                .output()?;
            assert!(
                out.status.success(),
                "shell Ctrl-C PTY driver failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let parsed: Value = serde_json::from_slice(&out.stdout).map_err(io::Error::other)?;
            Ok((
                parsed["code"].as_i64().unwrap(),
                parsed["stdout"].as_str().unwrap().to_owned(),
                parsed["pty"].as_str().unwrap().to_owned(),
            ))
        },
    )
    .unwrap();

    assert_eq!(calls.len(), 2, "expected stalled lookup + follow-up lookup");
    assert_eq!(code, 0, "shell must exit 0 cleanly after :quit");
    assert!(
        pty.contains("assembly        GRCh37 (session)"),
        "shell must keep assembly setting after Ctrl-C: {pty:?}"
    );
    assert!(
        pty.contains("format          tsv (session)"),
        "shell must keep format setting after Ctrl-C: {pty:?}"
    );
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "follow-up TSV lookup after Ctrl-C must emit header + 1 row: {stdout:?}"
    );
    assert!(
        lines[0].starts_with("input\tstatus\t"),
        "expected TSV header on follow-up lookup: {lines:?}"
    );
    assert!(
        lines[1].starts_with(&format!("{G2}\tok\t")),
        "expected G2 result row on follow-up lookup: {lines:?}"
    );
}

#[test]
fn sigint_in_the_middle_of_a_genes_variants_says_how_many_came() {
    for (format, far) in [
        (
            "json",
            "Interrupted by Ctrl-C; stopped after 100 of 109 variants",
        ),
        ("text", "interrupted: stopped after 100 of 109 variants\n"),
    ] {
        let (asked, second) = mpsc::channel();
        let service = move |_: usize, call: &Call| {
            if call.path.contains("/variants/2?") {
                let _ = asked.send(());
                return Action::Stall;
            }
            super::gene::recorded(call)
        };
        let run = move |url: &str| {
            let mut child = command()
                .args(["--url", url, "--format", format, "gene", "ASMT", "--all"])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut reader = BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            // A text names ClinVar's month first.
            let count = if format == "text" { 101 } else { 100 };
            for _ in 0..count {
                line.clear();
                reader.read_line(&mut line)?;
                assert!(line.ends_with('\n'), "{line:?}");
            }
            second
                .recv_timeout(Duration::from_secs(15))
                .map_err(io::Error::other)?;
            send_sigint(child.id())?;
            let status = wait_exit(&mut child, Duration::from_secs(15))?;
            let (mut rest, mut said) = (String::new(), String::new());
            io::Read::read_to_string(&mut reader, &mut rest)?;
            io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut said)?;
            assert_eq!(rest, "", "nothing follows the last whole line");
            Ok((status, said))
        };
        let ((status, said), _) = serve_calls(service, run).unwrap();
        assert_eq!(status.code(), Some(130), "{said}");
        if format == "text" {
            assert_eq!(said, far);
        } else {
            let said: Value = serde_json::from_str(&said).unwrap();
            assert_eq!(said["error"]["code"], "interrupted");
            assert_eq!(said["error"]["message"], far);
            let details = json!({"completed": 100, "variants": 109});
            assert_eq!(said["error"]["details"], details);
        }
    }
}

#[test]
fn sigint_during_table_says_no_table_was_written() {
    let dir = TempDir::new("table-sigint").unwrap();
    let input = dir.path().join("in.tsv");
    fs::write(&input, "Gene\tcDNA\nBRAF\tc.1799T>A\n").unwrap();
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let out_tsv = out_dir.join("checked.tsv");

    // 1. Ctrl-C during lookup (stdout and -o FILE).
    let input_str = input.to_str().unwrap().to_owned();
    let out_str = out_tsv.to_str().unwrap().to_owned();
    for extra in [Vec::new(), vec!["-o".to_owned(), out_str]] {
        let (arrived, arrivals) = mpsc::channel();
        let input_arg = input_str.clone();
        let extra_arg = extra.clone();
        let ((status, stdout, stderr), _) = serve_actions(
            vec![Action::Stall],
            move |_| {
                let _ = arrived.send(());
            },
            move |url| {
                let mut child = command()
                    .args(["--url", url, "table", &input_arg])
                    .args(&extra_arg)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;
                arrivals
                    .recv_timeout(Duration::from_secs(15))
                    .map_err(io::Error::other)?;
                send_sigint(child.id())?;
                let status = wait_exit(&mut child, Duration::from_secs(15))?;
                let (mut stdout, mut stderr) = (String::new(), String::new());
                io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut stdout)?;
                io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut stderr)?;
                Ok((status, stdout, stderr))
            },
        )
        .unwrap();
        assert_eq!(status.code(), Some(130), "{extra:?}: {stderr:?}");
        assert!(stdout.is_empty(), "{extra:?} wrote stdout: {stdout:?}");
        assert!(
            stderr.contains("No table was written."),
            "{extra:?} stderr must say no table was written, got: {stderr:?}"
        );
    }
    assert!(!out_tsv.exists(), "interrupted table -o must leave no file");
}

#[cfg(unix)]
#[test]
fn sigint_before_a_table_arrives_on_stdin() {
    let dir = TempDir::new("table-stdin").unwrap();
    let config = HeldConfig::new(dir.path(), "table-stdin").unwrap();
    let ((status, stdout, stderr), calls) = serve_actions(
        vec![],
        |_| {},
        |url| {
            let mut child = command()
                .args(["--url", url, "--config"])
                .arg(&config.0)
                .args(["table", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let stdin = child.stdin.take().unwrap();
            config.release()?;
            send_sigint(child.id())?;
            let status = wait_exit(&mut child, Duration::from_secs(5))?;
            drop(stdin);
            let (mut stdout, mut stderr) = (String::new(), String::new());
            io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut stdout)?;
            io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut stderr)?;
            Ok((status, stdout, stderr))
        },
    )
    .unwrap();
    assert!(calls.is_empty());
    assert_eq!(status.code(), Some(130), "stdin table SIGINT: {stderr:?}");
    assert!(stdout.is_empty());
    assert!(
        stderr.contains("No table was written."),
        "stdin table SIGINT stderr must say no table was written, got: {stderr:?}"
    );
}
