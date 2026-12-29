//! Outside-in checks of the installed command.

use hgvs_loopback::replay;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Output, Stdio},
};

const REQUEST: &str = include_str!("../../../conformance/first-lookup/request.json");
const RESPONSE: &str = include_str!("../../../conformance/first-lookup/response.json");

// Build the service's batch from the standalone rows expected on stdout.
// The envelope holds the fields shared by the entire chunk.
#[cfg(test)]
fn chunk(rows: &[Value]) -> Value {
    let mut envelope = json!({});
    let mut results = rows.to_vec();
    for row in &mut results {
        if let Some(fields) = row.as_object_mut() {
            for key in ["assembly", "canonical_set", "releases", "not_held"] {
                if let Some(value) = fields.remove(key) {
                    envelope[key] = value;
                }
            }
        }
    }
    envelope["results"] = Value::Array(results);
    envelope
}

#[cfg(test)]
fn parse_row(input: &str, hgvs: &str) -> Value {
    let mut row: Value =
        serde_json::from_str(include_str!("../../../conformance/parse/genomic.json")).unwrap();
    row["input"] = json!(input);
    row["hgvs"] = json!(hgvs);
    row
}

#[cfg(test)]
fn parse_ok_row(input: &str) -> Value {
    parse_row(input, input)
}

#[cfg(test)]
fn refusal_row(input: &str, code: &str, message: &str) -> Value {
    json!({"status":"error","input":input,"error":{"code":code,"message":message}})
}

#[cfg(test)]
fn damaged(input: &str) -> Value {
    refusal_row(
        input,
        "invalid_response",
        "The service sent an unfamiliar answer. Update the client to read it.",
    )
}

#[cfg(test)]
fn assert_rows(out: &Output, expected: &[Value]) {
    let actual = serde_json::Deserializer::from_slice(&out.stdout)
        .into_iter::<Value>()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(actual, expected);
    let faults = expected
        .iter()
        .filter(|row| row["error"]["code"] == "invalid_response")
        .count();
    let failed = expected
        .iter()
        .filter(|row| row["status"] == "error")
        .count()
        - faults;
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed":failed,"faults":faults})
    );
}

#[cfg(test)]
fn first_answer(batch: &Value) -> Value {
    let mut first = batch["results"][0].clone();
    for key in ["assembly", "releases", "canonical_set"] {
        if let Some(value) = batch.get(key) {
            first[key] = value.clone();
        }
    }
    first
}

/// The row that a client asks about, without the genome build behind it.
fn row_of(name: &str) -> &str {
    let builds = ["|GRCh37", "|GRCh38"];
    let row = builds.iter().find_map(|build| name.strip_suffix(build));
    row.unwrap_or(name)
}

fn command() -> Command {
    let binary =
        std::env::var_os("HGVS_TEST_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_hgvs").into());
    let mut cmd = Command::new(binary);
    cmd.env_clear().env("HGVS_API_KEY", "");
    #[cfg(windows)]
    for key in ["SystemRoot", "TEMP", "TMP", "USERPROFILE"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd
}

fn unwritable_stdout() -> std::io::Result<Stdio> {
    // On Unix Rust deliberately ignores EBADF on stdout.
    #[cfg(unix)]
    {
        use std::os::{fd::OwnedFd, unix::net::UnixDatagram};
        Ok(Stdio::from(OwnedFd::from(UnixDatagram::unbound()?)))
    }
    #[cfg(windows)]
    // Pass a read-only handle to a real file. A write must fail without a broken pipe.
    std::fs::File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).map(Stdio::from)
}

#[cfg(windows)]
fn close_after_one_line(
    args: &[&str],
    first: &[u8],
    rest: &[u8],
) -> std::io::Result<(String, String)> {
    let mut child = command()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    input.write_all(first)?;
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
    drop(input.write_all(rest));
    drop(input);
    let out = child.wait_with_output()?;
    let code = out.status.code().unwrap();
    Ok((
        line,
        format!("{}exit {code}\n", String::from_utf8_lossy(&out.stderr)),
    ))
}

#[cfg(unix)]
/// Runs `hgvs ARGS | head -n 1` and sends `rest` only after the reader has closed.
/// Returns the line and everything on stderr, which ends with the exit code of `hgvs`.
///
/// The shell makes the pipe. One made in this process can be copied into a program
/// that another test is starting at that moment, and then it stays open.
fn close_after_one_line(
    args: &[&str],
    first: &[u8],
    rest: &[u8],
) -> std::io::Result<(String, String)> {
    let mut child = Command::new("/bin/sh")
        .args([
            "-c",
            r#"{ "$@"; echo "exit $?" >&2; } | { head -n 1; exec <&-; echo closed; }"#,
            "sh",
        ])
        .arg(command().get_program())
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HGVS_API_KEY", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pipe = || std::io::Error::other("missing pipe");
    let mut stdin = child.stdin.take().ok_or_else(pipe)?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or_else(pipe)?);
    stdin.write_all(first)?;
    let mut line = String::new();
    stdout.read_line(&mut line)?;
    let mut closed = String::new();
    stdout.read_line(&mut closed)?;
    if closed != "closed\n" {
        return Err(std::io::Error::other(format!("reader said {closed:?}")));
    }
    // The command may already have stopped, which closes this pipe too.
    drop(stdin.write_all(rest));
    drop(stdin);
    let out = child.wait_with_output()?;
    Ok((line, String::from_utf8_lossy(&out.stderr).into_owned()))
}

fn run(expected: &Value, status: u16, body: &str) -> Result<Output, Box<dyn std::error::Error>> {
    let variant = expected["variant"]
        .as_str()
        .ok_or("missing variant in test fixture")?;
    let assembly = expected["assembly"]
        .as_str()
        .ok_or("missing assembly in test fixture")?;
    let transcripts = match &expected["transcripts"] {
        Value::String(mode) => mode.clone(),
        Value::Array(items) => items
            .iter()
            .map(|v| v.as_str().ok_or("non-string transcript"))
            .collect::<Result<Vec<_>, _>>()?
            .join(","),
        _ => "canonical".to_owned(),
    };
    let fields: Vec<&str> = expected["fields"]
        .as_array()
        .ok_or("missing fields in test fixture")?
        .iter()
        .map(|v| v.as_str().ok_or("non-string field"))
        .collect::<Result<_, _>>()?;
    let mut cmd = command();
    cmd.args([
        "--json",
        "annotate",
        variant,
        "--assembly",
        assembly,
        "--transcripts",
        &transcripts,
        "--fields",
        &fields.join(","),
    ]);
    let (output, calls) = replay(&mut cmd, status, body)?;
    let [call] = calls.as_slice() else {
        return Err(format!(
            "expected exactly one annotation request, got {}",
            calls.len()
        )
        .into());
    };
    assert_eq!(call.method, "POST", "wrong HTTP method");
    assert_eq!(call.path, "/annotate", "wrong request target");
    assert!(!call.authorized, "empty API key must be anonymous");
    assert_eq!(
        serde_json::from_str::<Value>(&call.body)?,
        *expected,
        "wrong selection"
    );
    Ok(output)
}

#[test]
fn first_lookup() {
    let expected = serde_json::from_str(REQUEST).unwrap();
    let output = run(&expected, 200, RESPONSE).unwrap();
    assert!(output.status.success(), "lookup failed");
    assert!(output.stderr.is_empty(), "unexpected stderr");
    assert_eq!(output.stdout.last(), Some(&b'\n'));
    assert_eq!(output.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        serde_json::from_str::<Value>(RESPONSE).unwrap()
    );
}

fn single() -> Value {
    json!({"variant":"test","assembly":"GRCh38","transcripts":"canonical","fields":["clinvar.records.variant_id"]})
}

#[test]
fn single_field() {
    for record in [
        json!({"records":[{"variant_id": 123}]}),
        json!({"status":"no_match"}),
    ] {
        let answer = json!({
            "status":"ok",
            "assembly":"GRCh38",
            "releases":{"clinvar":"example"},
            "input":"test",
            "hgvs_g":"NC_000007.14:g.140753336A>T",
            "clinvar":record
        });
        let output = run(&single(), 200, &answer.to_string()).unwrap();
        assert!(output.status.success(), "single field failed");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            answer
        );
    }
}

#[test]
fn refusal() {
    let reply = json!({"status":"error","error":{"code":"invalid_input","message":"Invalid position","request_id":"example"}});
    let output = run(&single(), 422, &reply.to_string()).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "refusal contaminated stdout");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stderr).unwrap(),
        reply
    );
}

#[test]
fn redirect() {
    let output = run(&single(), 307, "untrusted").unwrap();
    assert!(!output.status.success(), "redirect succeeded");
    assert!(output.stdout.is_empty(), "redirect contaminated stdout");
    let error = serde_json::from_slice::<Value>(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "redirect");
}

#[test]
fn secret_stays_local() {
    let sentinel = "unusable-sentinel";
    let mut cmd = command();
    cmd.env("HGVS_API_KEY", sentinel).args([
        "--json",
        "annotate",
        "test",
        "--fields",
        "clinvar.records.variant_id",
    ]);
    let (output, calls) = replay(&mut cmd, 200, RESPONSE).unwrap();
    assert!(calls.is_empty(), "unsupported credentials were sent");
    assert_eq!(output.status.code(), Some(5));
    assert!(
        output.stdout.is_empty(),
        "credential error contaminated stdout"
    );
    assert!(
        !String::from_utf8(output.stderr).unwrap().contains(sentinel),
        "credential leaked"
    );
}

#[test]
fn non_json_proxy_error() {
    let output = run(&single(), 500, "<html>private error</html>").unwrap();
    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty(), "proxy error contaminated stdout");
    let diagnostic = String::from_utf8(output.stderr).unwrap();
    assert!(!diagnostic.contains("private"), "raw error leaked");
    assert!(diagnostic.contains("500"), "status missing");
}

// `cfg(test)` lets Clippy treat the helpers in these modules as test code too.
#[cfg(test)]
mod additions;
#[cfg(test)]
mod annotate;
#[cfg(test)]
mod batches;
#[cfg(test)]
mod beside;
#[cfg(test)]
mod check_table;
#[cfg(test)]
mod config;
#[cfg(test)]
mod coordinates;
#[cfg(test)]
mod elsewhere;
#[cfg(test)]
mod filter;
#[cfg(test)]
mod gene;
#[cfg(test)]
mod germline;
#[cfg(test)]
mod info;
#[cfg(test)]
mod listed;
#[cfg(test)]
mod nested;
#[cfg(test)]
mod newcomer;
#[cfg(test)]
mod normalize;
#[cfg(test)]
mod notes;
#[cfg(test)]
mod offline;
#[cfg(test)]
mod parse;
#[cfg(test)]
mod pipes;
#[cfg(test)]
mod profiles;
#[cfg(all(test, unix))]
mod progress;
#[cfg(test)]
mod readme;
#[cfg(test)]
mod retries;
#[cfg(test)]
mod search;
#[cfg(test)]
mod shell;
#[cfg(test)]
mod signals;
#[cfg(test)]
mod summary;
#[cfg(test)]
mod table;
#[cfg(test)]
mod terminal;
#[cfg(test)]
mod transcripts;
#[cfg(test)]
mod tumor;
#[cfg(test)]
mod typed;
#[cfg(test)]
mod usability;
#[cfg(test)]
mod validate;
#[cfg(test)]
mod vcf;
#[cfg(test)]
mod view;
#[cfg(test)]
mod warnings;
