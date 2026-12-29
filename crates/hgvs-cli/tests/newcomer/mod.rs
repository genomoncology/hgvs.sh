//! What stopped people on their first day with the command.

use super::command;
use flate2::{Compression, write::GzEncoder};
use hgvs_loopback::{scripted, serve};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const G1: &str = "NC_000001.11:g.942934G>T";
const G2: &str = "NC_000001.11:g.942935C>T";

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("hgvs-newcomer-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, content: &str) -> String {
        let path = self.0.join(name);
        fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn repo_file(name: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(name),
    )
    .unwrap()
}

/// LOCALHOST reaches this computer without being one of the names for it that the client knows,
/// so it stands for an address on a private network.
fn as_private(url: &str) -> String {
    url.replace("127.0.0.1", "LOCALHOST")
}

#[test]
fn plain_http_on_a_private_network_needs_permission() {
    let reply = super::parse_ok_row(G1).to_string();
    let replies = [(200, reply.as_str()); 4];
    let dir = TempDir::new();
    let ((), calls) = scripted(&replies, |url| {
        let url = as_private(url);
        let run = |args: &[&str], envs: &[(&str, &str)]| {
            command()
                .args(args)
                .envs(envs.iter().copied())
                .stdin(Stdio::null())
                .output()
                .unwrap()
        };
        let allowed = ("HGVS_ALLOW_INSECURE_HTTP", "true");
        let file = dir.write(
            "allowed.toml",
            &format!("url = \"{url}\"\nallow_insecure_http = true\n"),
        );
        let profile = dir.write(
            "profile.toml",
            &format!("[profiles.lab]\nurl = \"{url}\"\nallow_insecure_http = true\n"),
        );

        for out in [
            run(&["--url", &url, "parse", G1], &[]),
            run(
                &["--url", &url, "parse", G1],
                &[("HGVS_ALLOW_INSECURE_HTTP", "false")],
            ),
        ] {
            assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
            for name in [
                "allow_insecure_http",
                "--allow-insecure-http",
                "HGVS_ALLOW_INSECURE_HTTP",
            ] {
                assert!(stderr(&out).contains(name), "{}", stderr(&out));
            }
        }

        let key = "secret-key-sentinel";
        let out = run(
            &["--url", &url, "--allow-insecure-http", "parse", G1],
            &[("HGVS_API_KEY", key)],
        );
        assert!(!out.status.success(), "a key must not go over plain HTTP");
        assert!(!stderr(&out).contains(key), "{}", stderr(&out));

        for out in [
            run(&["--url", &url, "--allow-insecure-http", "parse", G1], &[]),
            run(&["--url", &url, "parse", G1], &[allowed]),
            run(&["--config", &file, "parse", G1], &[]),
            run(
                &["--config", &profile, "--profile", "lab", "parse", G1],
                &[],
            ),
        ] {
            assert!(out.status.success(), "{}", stderr(&out));
        }

        let shown = run(&["--json", "config", "show"], &[allowed]);
        let shown: Value = serde_json::from_slice(&shown.stdout).unwrap();
        assert_eq!(
            shown["allow_insecure_http"],
            json!({"value": true, "origin": "environment"})
        );
        let out = run(&["parse", G1], &[("HGVS_ALLOW_INSECURE_HTTP", "maybe")]);
        assert_eq!(out.status.code(), Some(5));
        assert!(stderr(&out).contains("true or false"), "{}", stderr(&out));
        Ok(())
    })
    .unwrap();
    assert_eq!(calls.len(), 4, "only the allowed calls may leave");
    assert!(calls.iter().all(|call| !call.authorized));
}

#[test]
fn an_unset_address_says_that_the_public_service_is_not_live() {
    // Nothing listens on port 1, so no request leaves this computer.
    let out = command()
        .args(["--max-retries", "0", "parse", G1])
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4));
    let said = stderr(&out);
    for text in ["isn't live yet", "url setting", "HGVS_URL"] {
        assert!(said.contains(text), "{said}");
    }
    for doc in [
        "docs/details.md",
        "conformance/README.md",
        "docs/migrate-from-biocommons.md",
        "docs/guides/command.md",
        "docs/guides/node.md",
        "docs/guides/python.md",
        "docs/guides/r.md",
        "docs/guides/rust.md",
        "docs/rust.md",
        "crates/hgvs-table-web/README.md",
        "crates/hgvs-vcf-web/README.md",
        "docs/python.md",
        "docs/r.md",
        "docs/node.md",
    ] {
        let top: String = repo_file(doc)
            .lines()
            .take(10)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            top.contains("isn't live yet") && top.contains("HGVS_URL"),
            "{doc} must say near the top that hgvs.sh isn't live yet and name HGVS_URL"
        );
    }
}

#[test]
fn vcf_help_requires_a_build_only_for_lookups() {
    let dir = TempDir::new();
    let vcf = dir.write(
        "no-build.vcf",
        "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr1\t100\t.\tG\tT\t.\t.\t.\n",
    );
    let out = command()
        .args(["--url", "http://127.0.0.1:1", "vcf", &vcf])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));

    let offline = command()
        .args(["vcf", &vcf, "--no-lookup", "--tsv", "--columns", "pos"])
        .output()
        .unwrap();
    assert!(offline.status.success(), "{}", stderr(&offline));
    assert_eq!(offline.stdout, b"pos\n100\n");

    let help = command().args(["vcf", "--help"]).output().unwrap();
    let help = String::from_utf8(help.stdout).unwrap();
    let line = help
        .lines()
        .find(|line| line.contains("--assembly"))
        .unwrap();
    assert!(line.contains("lookups are refused"), "{line}");
    assert!(line.contains("Without lookups"), "{line}");
}

#[test]
fn a_limit_refusal_says_the_limit() {
    let error = json!({
        "code": "limit_exceeded",
        "message": "Request exceeds the configured limit.",
        "details": {"dimension": "max_hgvs_len", "limit": 512},
    });
    let whole = json!({"error": error}).to_string();
    let batch = json!({"results": [
        super::parse_ok_row(G1),
        {"status": "error", "input": G2, "error": error},
    ]})
    .to_string();
    for (reply, args) in [
        ((413, whole.as_str()), &["parse", G1][..]),
        ((200, batch.as_str()), &["parse", G1, G2][..]),
        ((200, batch.as_str()), &["--tsv", "parse", G1, G2][..]),
    ] {
        let (out, _) = scripted(&[reply], |url| {
            command()
                .args(["--url", url])
                .args(args)
                .args(["--batch-size", "2"])
                .output()
        })
        .unwrap();
        let said = format!("{}{}", stderr(&out), String::from_utf8_lossy(&out.stdout));
        assert!(
            said.contains("The limit is 512 (max_hgvs_len)."),
            "{args:?}: {said}"
        );
    }
}

#[test]
fn a_limit_that_the_service_states_is_not_said_again() {
    let refusal = |message: &str| {
        let error = json!({
            "code": "limit_exceeded",
            "message": message,
            "details": {"dimension": "max_indel_span", "limit": 50_000},
        });
        let reply = json!({"error": error}).to_string();
        let (out, _) = scripted(&[(422, reply.as_str())], |url| {
            command().args(["--url", url, "parse", G1]).output()
        })
        .unwrap();
        stderr(&out)
    };
    for message in [
        "The change spans 75,000 bases. The limit is 50,000.",
        "At most 50000 bases may change.",
    ] {
        assert_eq!(refusal(message), format!("limit_exceeded: {message}\n"));
    }
    // Another number that only holds the same digits doesn't state the limit.
    let message = "The change spans 150,000 bases.";
    assert_eq!(
        refusal(message),
        format!("limit_exceeded: {message} The limit is 50000 (max_indel_span).\n")
    );
}

#[test]
fn a_vcf_saved_on_windows_with_a_byte_order_mark_reads_like_any_other() {
    let dir = TempDir::new();
    let text = "##fileformat=VCFv4.2\r\n##reference=GRCh38\r\n\
        #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\r\n\
        chr1\t100\tkept\tG\tT\t50\tPASS\t.\r\nchr1\t200\tleft\tG\tT\t5\tPASS\t.\r\n";
    let plain = dir.write("plain.vcf", text);
    let marked = dir.write("marked.vcf", &format!("\u{feff}{text}"));
    let zipped = format!("{marked}.gz");
    let mut gzip = GzEncoder::new(fs::File::create(&zipped).unwrap(), Compression::fast());
    gzip.write_all(&fs::read(&marked).unwrap()).unwrap();
    gzip.finish().unwrap();
    let bare_header = text.split_once("#CHROM").unwrap().1;
    let first_line = dir.write("first-line.vcf", &format!("\u{feff}#CHROM{bare_header}"));
    let shown = |file: &str, args: &[&str]| {
        let out = command()
            .args(["vcf", "--no-lookup", file])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        (out.stdout, out.stderr)
    };
    for format in ["ndjson", "vcf"] {
        for filter in [&[][..], &["--filter", "quality > 30"][..]] {
            let args = [&["--out-format", format][..], filter].concat();
            assert_eq!(shown(&marked, &args), shown(&plain, &args), "{args:?}");
            shown(&first_line, &args);
            assert_eq!(shown(&zipped, &args), shown(&plain, &args), "{args:?}");
        }
    }
}

#[test]
fn vcf_help_says_how_a_failed_allele_reads() {
    let help = command().args(["vcf", "--help"]).output().unwrap();
    let help = String::from_utf8(help.stdout).unwrap();
    assert!(help.contains("HGVS_status=error:CODE"), "{help}");
}

#[test]
fn spaces_and_a_byte_order_mark_around_a_variant_are_trimmed() {
    let dir = TempDir::new();
    let first = dir.write("first.txt", &format!("\u{feff}{G1} \r\n\t{G2}\r\n"));
    let second = dir.write("second.txt", &format!("\u{feff}\r\n\u{feff}{G2}\n"));
    let third = dir.write("third.txt", &format!("\u{feff}{G1}\n"));
    let spaced = format!(" {G1}\t");
    let echo = |call: &hgvs_loopback::Call| {
        let sent: Value = serde_json::from_str(&call.body).unwrap();
        let body = match sent["variants"].as_array() {
            Some(rows) => {
                let rows: Vec<_> = rows.iter().map(|v| v.as_str().unwrap()).collect();
                let rows: Vec<_> = rows.into_iter().map(super::parse_ok_row).collect();
                json!({"results": rows})
            }
            None => super::parse_ok_row(sent["variant"].as_str().unwrap()),
        };
        (200, body.to_string(), Vec::new())
    };
    let (_, calls) = serve(echo, |url| {
        for args in [
            &["parse", &spaced][..],
            &["parse", &spaced, G2][..],
            &["parse", "-f", &first, "-f", &third][..],
        ] {
            let out = command().args(["--url", url]).args(args).output()?;
            assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        }
        // A mark is dropped once, at the start of a file. Anywhere else it is part of the line.
        command()
            .args(["--url", url, "parse", "-f", &second])
            .output()
    })
    .unwrap();
    let sent: Vec<Value> = calls
        .iter()
        .map(|call| serde_json::from_str(&call.body).unwrap())
        .collect();
    assert_eq!(
        sent,
        [
            json!({"variant": G1}),
            json!({"variants": [G1, G2]}),
            json!({"variants": [G1, G2, G1]}),
            json!({"variants": [format!("\u{feff}{G2}")]}),
        ]
    );
}

#[test]
fn exit_code_tables_name_rows_that_the_client_cannot_read() {
    let mut unreadable = super::parse_ok_row(G2);
    unreadable["hgvs"] = json!(7);
    let batch = json!({"results": [super::parse_ok_row(G1), unreadable]}).to_string();
    let (out, _) = scripted(&[(200, &batch)], |url| {
        command().args(["--url", url, "parse", G1, G2]).output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("invalid_response"),
        "{}",
        stderr(&out)
    );

    let help = command().arg("--help").output().unwrap();
    let help = String::from_utf8(help.stdout).unwrap();
    for (name, text) in [
        ("help", help),
        ("docs/details.md", repo_file("docs/details.md")),
    ] {
        assert!(text.contains("this client can't read"), "{name}");
    }
}

#[test]
fn the_details_say_that_refused_rows_go_again_whatever_the_batch_size() {
    let details = repo_file("docs/details.md");
    let after = details
        .split("Then the error tells you to lower it.")
        .nth(1);
    assert!(
        after.is_some_and(|text| text.starts_with(
            " Rows that the service refused for its limit on size or time still go again in smaller requests."
        )),
        "docs/details.md must say so right after it explains --batch-size"
    );
}

/// Prose descriptions in `docs/commands.md` that explain an example rather than show its stdout.
fn is_example_prose(line: &str) -> bool {
    const PROSE_STARTS: &[&str] = &[
        "Writes ",
        "Returns ",
        "Looks up ",
        "Contacts ",
        "Reads ",
        "Finds ",
        "Lists ",
        "Compares ",
        "Shows ",
        "Gives ",
        "One screen:",
        "Everything the service can list,",
    ];
    line.ends_with('.') && PROSE_STARTS.iter().any(|prefix| line.starts_with(prefix))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DocSource {
    Details,
    Reference,
}

enum DocForm {
    /// Complete stdout lines printed right below the command in `docs/commands.md`.
    ExactLines(Vec<String>),
    /// Labelled excerpt (`Example <label>: <snippet>`) checked as a substring.
    Excerpt(String),
    /// Interactive shell prompt (`hgvs [GRCh38] > <input>`) executed on stdin.
    ShellPrompt { prompt: String, input: String },
    /// Prose sentence explaining what the command does (counted explicitly, never silently skipped).
    Described,
    /// Command with no indented line below it.
    NoPrintedOutput,
}

struct DocExample {
    source: DocSource,
    command: String,
    form: DocForm,
}

/// Match a printed output line whose variable parts are marked with `...`.
fn matches_pattern(actual: &str, pattern: &str) -> bool {
    let mut rest = actual;
    let parts: Vec<_> = pattern.split("...").collect();
    if parts.len() == 1 {
        return actual == pattern;
    }
    for (idx, part) in parts.iter().enumerate() {
        if idx == 0 {
            let Some(after) = rest.strip_prefix(part) else {
                return false;
            };
            rest = after;
        } else if idx + 1 == parts.len() {
            return rest.ends_with(part);
        } else if let Some(at) = rest.find(part) {
            rest = &rest[at + part.len()..];
        } else {
            return false;
        }
    }
    true
}

fn parse_details_examples() -> Vec<DocExample> {
    let details = repo_file("docs/details.md").replace("\\\n", "");
    let mut examples = Vec::new();
    let mut in_shell = false;
    for line in details.lines() {
        if let Some(info) = line.strip_prefix("```") {
            in_shell = info == "sh";
            continue;
        }
        if !in_shell {
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("hgvs ") {
            assert_eq!(
                line, trimmed,
                "unexpected leading space before a command: {line:?}"
            );
            examples.push(DocExample {
                source: DocSource::Details,
                command: line.to_owned(),
                form: DocForm::NoPrintedOutput,
            });
        } else {
            // Every non-hgvs line in docs/details.md ```sh blocks must be a known setup/install/build line.
            let known_other = [
                "cargo install ",
                "HGVS_INSTALL_URL=",
                "sh install.sh ",
                "rm -f ",
                "python3 release/build.py ",
                "HGVS_UPDATE_REFERENCE=1 ",
            ];
            assert!(
                known_other.iter().any(|p| line.starts_with(p)),
                "unclassified shell line in docs/details.md (misplaced hgvs command?): {line:?}"
            );
        }
    }
    assert_eq!(
        examples.len(),
        64,
        "the number of commands in docs/details.md changed"
    );
    examples
}

fn classify_doc_details(cmd: &str, details: Vec<String>) -> DocForm {
    if details.is_empty() {
        return DocForm::NoPrintedOutput;
    }
    if details.len() == 1 {
        let only = &details[0];
        if let Some(rest) = only.strip_prefix("Example ")
            && let Some((_, needle)) = rest.split_once(": ")
        {
            return DocForm::Excerpt(needle.to_owned());
        }
        if let Some((prompt, input)) = only.split_once("] > ")
            && prompt.starts_with("hgvs [")
        {
            return DocForm::ShellPrompt {
                prompt: format!("{prompt}] > "),
                input: input.to_owned(),
            };
        }
        if is_example_prose(only) {
            return DocForm::Described;
        }
    }
    assert!(
        details.iter().all(|l| !is_example_prose(l)),
        "mixed prose and output lines for {cmd:?}: {details:?}"
    );
    DocForm::ExactLines(details)
}

fn parse_reference_examples() -> Vec<DocExample> {
    let commands_doc = repo_file("docs/commands.md");
    let lines: Vec<_> = commands_doc.lines().collect();
    let mut examples = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i] != "Examples" {
            i += 1;
            continue;
        }
        i += 1;
        while i < lines.len() && !lines[i].is_empty() {
            let line = lines[i];
            assert!(
                line.starts_with("  ") && !line.starts_with("   "),
                "bad indentation before example command in docs/commands.md: {line:?}"
            );
            let cmd = &line[2..];
            assert!(
                cmd.starts_with("hgvs ")
                    || cmd.starts_with("printf ")
                    || cmd.starts_with("HGVS_CONFIG="),
                "unexpected example command in docs/commands.md: {cmd:?}"
            );
            let mut details = Vec::new();
            let mut j = i + 1;
            while j < lines.len() && lines[j].starts_with("    ") {
                details.push(lines[j][4..].to_owned());
                j += 1;
            }
            examples.push(DocExample {
                source: DocSource::Reference,
                command: cmd.to_owned(),
                form: classify_doc_details(cmd, details),
            });
            i = j;
        }
    }
    assert_eq!(
        examples.len(),
        73,
        "docs/commands.md example command count changed"
    );
    let counts = examples.iter().fold([0usize; 5], |mut acc, ex| {
        let slot = match &ex.form {
            DocForm::ExactLines(_) => 0,
            DocForm::Excerpt(_) => 1,
            DocForm::ShellPrompt { .. } => 2,
            DocForm::Described => 3,
            DocForm::NoPrintedOutput => 4,
        };
        acc[slot] += 1;
        acc
    });
    assert_eq!(
        counts,
        [16, 4, 2, 29, 22],
        "docs/commands.md example form counts [exact, excerpt, prompt, described, plain] changed"
    );
    examples
}

fn check_exact_lines(example: &str, stdout: &str, expected: &[String]) -> Option<String> {
    let actual: Vec<_> = stdout.lines().collect();
    // `KCND3` shows its first `read as` line after `ClinVar May 2026`, followed by its hit and ClinVar line.
    if example == "hgvs search 'KCND3:c.1798G>A (p.Gly600Arg)'" && expected.len() == 1 {
        let want = expected[0].replace("    ", "\t");
        if actual.len() == 4
            && actual[0] == "ClinVar May 2026"
            && actual[1] == want
            && actual[2].contains("NM_001378969.1:c.1798G>A")
            && actual[3].contains("ClinVar 192254")
        {
            return None;
        }
        return Some(format!(
            "{example}\nunexpected KCND3 stdout ({} lines):\n{stdout}",
            actual.len()
        ));
    }
    if actual.len() != expected.len() {
        return Some(format!(
            "{example}\nexpected {} stdout line(s), got {}:\n{stdout}",
            expected.len(),
            actual.len()
        ));
    }
    for (got, raw_want) in actual.iter().zip(expected) {
        let want = raw_want.replace("    ", "\t");
        if !matches_pattern(got, &want) {
            return Some(format!(
                "{example}\nstdout mismatch:\n  got:  {got:?}\n  want: {want:?}"
            ));
        }
    }
    None
}

fn check_shell_prompt(
    example: &str,
    prompt: &str,
    input: &str,
    url: &str,
    stdout: &str,
    err: &str,
) -> Option<String> {
    let host_port = url.strip_prefix("http://").unwrap_or(url);
    let want_prompt = if example.contains("https://internal.example") {
        prompt.replace("internal.example", host_port)
    } else {
        prompt.replace("] > ", &format!(" @ {host_port}] > "))
    };
    let after_banner = err.split_once('\n').map_or("", |(_, rest)| rest);
    let want_prompts = format!("{want_prompt}{want_prompt}");
    if after_banner != want_prompts {
        return Some(format!(
            "{example}\nprompt mismatch:\n  got:  {after_banner:?}\n  want: {want_prompts:?}"
        ));
    }
    let ok = match input {
        "chr7|140753336|A|T" => {
            let lines: Vec<_> = stdout.lines().collect();
            lines.len() == 9
                && lines[0].contains("\tfrequency\t")
                && lines[6] == "ClinVar May 2026"
                && lines[7].contains("NM_004333.6:c.1799T>A")
                && lines[8].contains("ClinVar 13961")
        }
        "c-to-p NM_004333.6:c.1799T>A" => stdout == "NP_004324.2:p.(Val600Glu)\n",
        other => {
            return Some(format!(
                "{example}\nunexpected shell prompt input {other:?}; add explicit assertion"
            ));
        }
    };
    if !ok {
        return Some(format!(
            "{example}\nshell prompt input {input:?} produced unexpected stdout:\n{stdout}"
        ));
    }
    None
}

fn check_json_command(example: &str, stdout: &str, err: &str) -> Option<String> {
    let parsed: Result<Vec<Value>, _> = stdout.lines().map(serde_json::from_str).collect();
    let Ok(vals) = parsed else {
        return Some(format!("{example}\ninvalid JSON stdout:\n{stdout}"));
    };
    if example.contains("--filter 'pass and two_hits'") {
        // The example family has just one change. It has a gene, but no partner.
        let decided = serde_json::from_str::<Value>(err).is_ok_and(|v| {
            v["rows_read"] == 1 && v["alleles_matched"] == 0 && v["alleles_unknown"] == 0
        });
        return (!(vals.is_empty() && decided)).then(|| format!("{example}\n{stdout}\n{err}"));
    }
    if vals.is_empty() {
        return Some(format!("{example}\nempty JSON stdout"));
    }
    let ok = if example.contains(" info") {
        vals.len() == 1 && vals[0]["limits"]["max_batch_size"] == 500
    } else if example.contains(" parse ") {
        vals.len() == 3
            && vals[0]["hgvs"] == "NC_000001.11:g.942934A>T"
            && vals[1]["error"]["code"] == "invalid_input"
            && vals[2]["hgvs"] == "NP_004324.2:p.(Val600Glu)"
    } else if example.contains(" validate 'NC_000001.11:g.942934G>T'") {
        vals.len() == 1 && vals[0]["valid"] == true && vals[0]["reference_ok"] == true
    } else if example.contains(" --check-ref") {
        vals.len() == 1 && vals[0]["valid"] == false && vals[0]["reference_ok"] == false
    } else if example.contains(" --no-check-ref") {
        vals.len() == 1 && vals[0]["valid"] == true && vals[0]["reference_ok"].is_null()
    } else if example.contains(" normalize ") {
        vals.len() == 1
            && vals[0]["hgvs_g"] == "NC_000001.11:g.12722683_12722684del"
            && vals[0]["allele_key"]
                == json!({"chrom": "1", "pos": 12722695, "ref": "TT", "alt": ""})
    } else if example.contains(" transcripts ") {
        vals.len() == 1
            && vals[0]["names"][0]["transcript"] == "NM_001304360.2"
            && vals[0]["names"][0]["label"] == "mane_select"
    } else if example.contains(" g-to-c ") {
        vals.len() == 1 && vals[0]["hgvs_c"] == "NM_004333.6:c.1799T>A"
    } else if example.contains(" c-to-g ") {
        vals.len() == 1 && vals[0]["hgvs_g"] == "NC_000007.14:g.140753336A>T"
    } else if example.contains(" c-to-p ") {
        vals.len() == 1 && vals[0]["protein"]["hgvs_p"] == "NP_004324.2:p.(Val600Glu)"
    } else if example.contains(" --fail-on-item-error") {
        vals.len() == 2
            && vals[0]["status"] == "ok"
            && vals[1]["error"]["code"] == "invalid_input"
            && err.trim() == r#"{"failed":1}"#
    } else if example.contains(" --fields gnomad") {
        vals.len() == 1 && vals[0]["gnomad"]["status"].is_string()
    } else if example.contains("clinvar.records.conditions") {
        vals.len() == 1
            && vals[0]["clinvar"]["records"][0]["conditions"].is_array()
            && vals[0]["clinvar"]["records"][0]["submissions"].is_array()
    } else if example.contains(" --transcripts all ") {
        vals.len() == 1 && vals[0]["names"].as_array().is_some_and(|a| a.len() == 2)
    } else if example.contains(" annotate ") {
        vals.len() == 1 && vals[0]["status"] == "ok"
    } else if example.contains(" filter-fields") {
        vals.len() >= 30
            && vals.iter().any(|v| v["name"] == "pass")
            && vals.iter().any(|v| v["name"] == "clinvar")
    } else if example.contains(" config show") {
        vals.len() == 1
            && vals[0]["url"]["value"].is_string()
            && (!example.contains("GRCh37") || vals[0]["assembly"]["value"] == "GRCh37")
    } else {
        false
    };
    (!ok).then(|| format!("{example}\nunexpected JSON output:\nstdout={stdout}\nstderr={err}"))
}

fn check_written_file(example: &str, dir: &Path) -> Option<Option<String>> {
    let check_text = |name: &str, pred: fn(&str) -> bool| {
        let Ok(body) = std::fs::read_to_string(dir.join(name)) else {
            return Some(format!("{example}\ndid not write {name}"));
        };
        (!pred(&body)).then(|| format!("{example}\nunexpected content in {name}:\n{body}"))
    };
    if example.ends_with("> hgvs.1") {
        return Some(check_text("hgvs.1", |s| {
            s.contains(".TH") && s.contains("hgvs")
        }));
    }
    if example.ends_with("> hgvs-parse.1") {
        return Some(check_text("hgvs-parse.1", |s| {
            s.contains(".TH") && s.contains("parse")
        }));
    }
    if example.contains(" | man -l -") {
        return Some(check_text("page.1", |s| {
            s.contains(".TH") && s.contains("hgvs")
        }));
    }
    if example.ends_with("> hgvs.bash") {
        return Some(check_text("hgvs.bash", |s| s.contains("complete -")));
    }
    if example.ends_with("> _hgvs") {
        return Some(check_text("_hgvs", |s| s.contains("#compdef hgvs")));
    }
    if example.ends_with("> h3-3a.tsv") {
        return Some(check_text("h3-3a.tsv", |s| {
            s.lines().count() > 1 && s.contains("H3-3A")
        }));
    }
    if example.ends_with("-o findings.xlsx") {
        let rows = std::fs::read(dir.join("findings.xlsx"))
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                hgvs_sh::excel::Workbook::open(bytes)
                    .and_then(|book| book.read(0))
                    .map_err(|e| e.to_string())
            });
        return Some(match rows {
            Ok(sheet)
                if sheet.rows.len() == 2
                    && sheet.rows[0]
                        == ["gene", "position", "id", "depth", "clinvar", "releases"]
                    && sheet.rows[1].starts_with(&[
                        "BRAF".into(),
                        "140753336".into(),
                        ".".into(),
                        "42".into(),
                    ]) =>
            {
                None
            }
            Ok(sheet) => Some(format!("{example} gave {:?}", sheet.rows)),
            Err(e) => Some(format!("{example} failed: {e}")),
        });
    }
    if example.contains("-o checked.") {
        return check_table_written_file(example, dir);
    }
    if example.contains("-o annotated.vcf.gz") {
        let res = std::fs::read(dir.join("annotated.vcf.gz"))
            .map_err(|e| format!("did not write annotated.vcf.gz: {e}"))
            .and_then(|bytes| {
                if !bytes.starts_with(&[0x1f, 0x8b]) {
                    return Err("annotated.vcf.gz is not gzipped".into());
                }
                let mut text = String::new();
                flate2::read::MultiGzDecoder::new(&bytes[..])
                    .read_to_string(&mut text)
                    .map_err(|e| format!("corrupt gzip in annotated.vcf.gz: {e}"))?;
                check_annotated_vcf(&text)
            });
        return Some(res.err().map(|e| format!("{example}\n{e}")));
    }
    if example.contains("-o annotated.vcf") {
        let res = std::fs::read_to_string(dir.join("annotated.vcf"))
            .map_err(|e| format!("did not write annotated.vcf: {e}"))
            .and_then(|text| check_annotated_vcf(&text));
        return Some(res.err().map(|e| format!("{example}\n{e}")));
    }
    None
}

fn check_table_written_file(example: &str, dir: &Path) -> Option<Option<String>> {
    if example.contains("-o checked.csv") {
        let res = std::fs::read_to_string(dir.join("checked.csv"))
            .map_err(|e| format!("did not write checked.csv: {e}"))
            .and_then(|s| {
                let lines: Vec<_> = s.lines().collect();
                let want_head = format!("Gene,cDNA,{}", super::check_table::TABLE_HEADS.join(","));
                let want_row = format!(
                    "KRAS,c.34G>A,check,\"{}\",{},\"{}",
                    super::check_table::KRAS_G12S[1],
                    super::check_table::KRAS_G12S[2..].join(","),
                    super::check_table::data_prefix()
                );
                if lines.len() == 2 && lines[0] == want_head && lines[1].starts_with(&want_row) {
                    Ok(())
                } else {
                    Err(format!("unexpected checked.csv:\n{s}"))
                }
            });
        return Some(res.err().map(|e| format!("{example}\n{e}")));
    }
    if example.contains("-o checked.tsv") {
        let res = std::fs::read_to_string(dir.join("checked.tsv"))
            .map_err(|e| format!("did not write checked.tsv: {e}"))
            .and_then(|s| {
                let lines: Vec<_> = s.lines().collect();
                let want_head = format!(
                    "cDNA\tProtein\t{}",
                    super::check_table::TABLE_HEADS.join("\t")
                );
                let want_row = [
                    "c.50C>T",
                    "p.Ala17Val",
                    "ok",
                    "NM_138694.4: 3 bases from a splice site, so it may affect splicing. The table names no transcript, so this is on NM_138694.4, the gene's default one, and the protein change agrees.",
                    "NM_138694.4:c.50C>T",
                    "PKHD1",
                    "NM_138694.4:c.50C>T",
                    "NP_619639.3:p.(Ala17Val)",
                    "NC_000006.12:g.52084884G>A",
                    "2734908",
                    "Uncertain significance",
                    "2",
                    "",
                    "0.0000131846",
                ];
                let cells: Vec<_> = lines.get(1).map_or_else(Vec::new, |l| l.split('\t').collect());
                if lines.len() == 2
                    && lines[0] == want_head
                    && cells.len() == 15
                    && cells[..14] == want_row
                    && cells[14].starts_with(super::check_table::data_prefix())
                {
                    Ok(())
                } else {
                    Err(format!("unexpected checked.tsv:\n{s}"))
                }
            });
        return Some(res.err().map(|e| format!("{example}\n{e}")));
    }
    if example.contains("-o checked.xlsx") {
        let res = std::fs::read(dir.join("checked.xlsx"))
            .map_err(|e| format!("did not write checked.xlsx: {e}"))
            .and_then(|bytes| super::check_table::check_kras_workbook(&bytes));
        return Some(res.err().map(|e| format!("{example}\nchecked.xlsx: {e}")));
    }
    None
}

fn check_annotated_vcf(text: &str) -> Result<(), String> {
    let data: Vec<_> = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    if !text.contains("#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO") || data.len() != 1 {
        return Err(format!("unexpected VCF lines:\n{text}"));
    }
    let cols: Vec<_> = data[0].split('\t').collect();
    if cols.len() < 8
        || cols[0] != "chr7"
        || cols[1] != "140753336"
        || cols[3] != "A"
        || cols[4] != "T"
    {
        return Err(format!("unexpected VCF row: {:?}", data[0]));
    }
    for want in [
        "HGVS_status=ok",
        "HGVS_names=BRAF&NM_004333.6&NM_004333.6:c.1799T>A&NP_004324.2:p.(Val600Glu)",
        "HGVS_clinvar=13961",
    ] {
        if !cols[7].split(';').any(|kv| kv == want) {
            return Err(format!("missing {want:?} in VCF INFO: {:?}", cols[7]));
        }
    }
    Ok(())
}

fn check_other_command_output(
    example: &str,
    stdout: &str,
    err: &str,
    dir: &Path,
) -> Option<String> {
    if let Some(res) = check_written_file(example, dir) {
        return res;
    }
    if example.contains(" --json ") {
        return check_json_command(example, stdout, err);
    }
    let exact = match example {
        "hgvs --version" => Some(format!("hgvs {}\n", env!("CARGO_PKG_VERSION"))),
        "hgvs parse 'NP_004324.2:p.(V600E)'"
        | "printf '%s\\n' 'NP_004324.2:p.(V600E)' | hgvs parse" => {
            Some("NP_004324.2:p.(Val600Glu)\n".into())
        }
        "hgvs normalize 'NC_000001.11:g.12722688_12722689delTT'" => {
            Some("NC_000001.11:g.12722695_12722696del\n".into())
        }
        "hgvs g-to-c 'NC_000007.14:g.140753336A>T' --transcript NM_001374258.1" => {
            Some("NM_001374258.1:c.1919T>A\n".into())
        }
        "hgvs c-to-g 'NM_002186.2:c.27A>T' --in-par Y" => {
            Some("NC_000024.10:g.57184306A>T\n".into())
        }
        "hgvs c-to-p 'NM_004333.6:c.1799T>A' --one-letter --no-predicted" => {
            Some("NP_004324.2:p.V600E\n".into())
        }
        _ => None,
    };
    if let Some(want) = exact {
        return (stdout != want).then(|| format!("{example}\ngot {stdout:?}, want {want:?}"));
    }
    if let Some((_, cols)) = example.split_once("--columns ")
        && let Some(cols) = cols.split_whitespace().next()
    {
        let want_head = cols.replace(',', "\t");
        if stdout.lines().next() != Some(want_head.as_str()) {
            return Some(format!(
                "{example}\nexpected TSV header {want_head:?}, got:\n{stdout}"
            ));
        }
        return None;
    }
    let ok = if example.contains("--help")
        || example.contains(" -h")
        || example.starts_with("hgvs help ")
    {
        stdout.starts_with("Usage: hgvs")
    } else if example == "hgvs info" {
        stdout.contains("Server version") && stdout.contains("max_batch_size")
    } else if example == "hgvs search 'BRAF V600E'" {
        let lines: Vec<_> = stdout.lines().collect();
        lines.len() == 3 && lines[0] == "ClinVar May 2026" && lines[1].contains("ClinVar 13961")
    } else if example == "hgvs search 'KCND3:c.1798G>A (p.Gly600Arg)'" {
        let lines: Vec<_> = stdout.lines().collect();
        lines.len() == 4 && lines[1].contains("read as NM_001378969.1:c.1798G>A on GRCh38")
    } else if example.contains(" --tsv ") {
        stdout.lines().next().is_some_and(|l| l.contains('\t'))
    } else if example.starts_with("hgvs gene ") {
        stdout.contains("H3-3A")
    } else if example.contains("--dry-run") {
        stdout.contains("KRAS c.34G>A")
    } else if example.starts_with("hgvs transcripts ") {
        stdout.contains("NM_") && stdout.contains('\t')
    } else if example.contains(" annotate ") {
        stdout.contains("NP_004324.2:p.(Val600Glu)")
            || stdout.contains("ClinVar 13961")
            || stdout.contains("\tgnomAD seen\t")
    } else if example == "hgvs filter-fields" {
        stdout.contains("chromosome") && stdout.contains("clinvar")
    } else if example == "hgvs config show" {
        stdout.contains("url ") && stdout.contains("assembly ")
    } else if example.ends_with("config path") {
        stdout.trim_end().ends_with(".toml")
    } else if example.ends_with("config init") {
        let written = Path::new(stdout.trim());
        written.is_file() || dir.join(written).is_file()
    } else if example.contains(" --why ") {
        stdout == "Row 1, chr7:140753336 A>T, is listed.\n"
    } else if example.contains("--filter 'caller_somatic'") {
        serde_json::from_str::<Value>(stdout)
            .is_ok_and(|row| row["matched"] == serde_json::json!(["T"]))
    } else if example.starts_with("hgvs vcf ") {
        stdout
            .lines()
            .all(|l| serde_json::from_str::<Value>(l).is_ok_and(|v| v["chrom"] == "chr7"))
    } else {
        false
    };
    (!ok).then(|| format!("{example}\nunexpected stdout:\n{stdout}\nstderr:\n{err}"))
}

fn check_example_result(
    ex: &DocExample,
    url: &str,
    stdout: &str,
    err: &str,
    dir: &Path,
) -> Option<String> {
    match &ex.form {
        DocForm::ExactLines(lines) => check_exact_lines(&ex.command, stdout, lines),
        DocForm::Excerpt(needle) => {
            if stdout.contains(needle.as_str()) || stdout.contains(&needle.replace("    ", "\t")) {
                None
            } else {
                Some(format!(
                    "{}\nmissing documented snippet {needle:?} in stdout:\n{stdout}",
                    ex.command
                ))
            }
        }
        DocForm::ShellPrompt { prompt, input } => {
            check_shell_prompt(&ex.command, prompt, input, url, stdout, err)
        }
        DocForm::Described | DocForm::NoPrintedOutput => {
            check_other_command_output(&ex.command, stdout, err, dir)
        }
    }
}

fn write_example_workspace(dir: &TempDir, settings: &str) -> std::io::Result<()> {
    dir.write("lab.toml", settings);
    dir.write(
        "sample.vcf",
        "##fileformat=VCFv4.2\n##reference=GRCh38\n##contig=<ID=chr7,length=159345973>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\nchr7\t140753336\t.\tA\tT\t99\tPASS\t.\tGT:DP:GQ\t0/1:42:99\n",
    );
    let of_several = |names: &str, values: &str| {
        format!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\t{names}\nchr7\t140753336\t.\tA\tT\t99\tPASS\t.\tGT:DP:GQ:AD\t{values}\n"
        )
    };
    let values = "0/1:42:99:20,22\t0/0:40:99:40,0";
    let pair = of_several("T1\tN1", values).replace(
        "#CHROM",
        "##source=Mutect2\n##tumor_sample=T1\n##normal_sample=N1\n#CHROM",
    );
    dir.write("pair.vcf", &pair);
    let values = format!("{values}\t0/0:38:99:38,0");
    dir.write("family.vcf", &of_several("KID\tDAD\tMUM", &values));
    dir.write("family.ped", "FAM KID DAD MUM 2 2\n");
    dir.write("variants.csv", "Gene,cDNA\nKRAS,c.34G>A\n");
    dir.write(
        "variants.jsonl",
        "{\"Gene\":\"KRAS\",\"cDNA\":\"c.34G>A\"}\n",
    );
    dir.write("supplement.tsv", "cDNA\tProtein\nc.50C>T\tp.Ala17Val\n");
    std::fs::write(
        dir.0.join("supplement.xlsx"),
        super::check_table::workbook(),
    )?;
    dir.write(
        "names-from-a-paper.txt",
        "BRAF V600E\nKCND3:c.1798G>A (p.Gly600Arg)\n",
    );
    Ok(())
}

fn example_shell(dir: &TempDir) -> Command {
    let mut shell = Command::new("sh");
    shell.env_clear().env("HOME", &dir.0);
    #[cfg(windows)]
    {
        for key in ["APPDATA", "LOCALAPPDATA", "USERPROFILE"] {
            shell.env(key, &dir.0);
        }
        for key in ["SystemRoot", "TEMP", "TMP", "COMSPEC"] {
            shell.env(key, env::var_os(key).unwrap());
        }
    }
    shell
}

#[test]
fn every_shell_example_in_the_details_and_help_runs_as_printed() {
    let settings = repo_file("docs/details.md");
    let settings = settings.split("```toml\n").nth(1).unwrap();
    let settings = settings.split("```").next().unwrap();
    let binary =
        env::var_os("HGVS_TEST_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_hgvs").into());
    let folder = Path::new(&binary).parent().unwrap().to_str().unwrap();
    let path = env::join_paths(
        std::iter::once(PathBuf::from(folder))
            .chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();

    let mut all = parse_details_examples();
    all.extend(parse_reference_examples());
    // A table asks for other variants than the rest, so it has its own recorded replies.
    let (tables, others): (Vec<_>, Vec<_>) = all
        .into_iter()
        .partition(|ex| ex.command.starts_with("hgvs table"));

    let run = |url: &str, examples: &[DocExample]| -> std::io::Result<(Vec<String>, [usize; 4])> {
        let mut failed = Vec::new();
        let mut tally = [0usize; 4]; // [details_ran, details_checked, ref_ran, ref_checked]
        for ex in examples {
            let dir = TempDir::new();
            write_example_workspace(&dir, settings)?;
            let runs = ex
                .command
                .replace("https://internal.example", url)
                .replace("hgvs shell", "hgvs shell --force-interactive")
                .replace(" shell --assembly", " shell --force-interactive --assembly")
                .replace(" | man -l -", " > page.1");
            let stdin_data = match &ex.form {
                DocForm::ShellPrompt { input, .. } => format!("{input}\n:quit\n"),
                _ => String::new(),
            };
            let mut child = example_shell(&dir)
                .args([
                    "-ec",
                    &format!("gzip -k sample.vcf family.vcf pair.vcf\n{runs}"),
                ])
                .current_dir(&dir.0)
                .env("PATH", &path)
                .env("HGVS_URL", url)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            if !stdin_data.is_empty() {
                std::io::Write::write_all(&mut child.stdin.take().unwrap(), stdin_data.as_bytes())?;
            } else {
                drop(child.stdin.take());
            }
            let out = child.wait_with_output()?;
            let base = if ex.source == DocSource::Details {
                0
            } else {
                2
            };
            tally[base] += 1;
            let wants_one = (ex.command.contains("validate 'NC_000001.11:g.942934A>T'")
                && !ex.command.contains("--no-check-ref"))
                || ex.command.contains("--fail-on-item-error");
            // Nobody sits at a terminal here, and the viewer says that it needs one.
            let is_view = ex.command.starts_with("hgvs view");
            let want_code = if is_view { 2 } else { i32::from(wants_one) };
            let is_told = !is_view || stderr(&out).contains("hgvs view needs a terminal");
            if out.status.code() != Some(want_code) || !is_told {
                failed.push(format!(
                    "{}\nexpected exit {want_code}, got {:?}\n{}",
                    ex.command,
                    out.status.code(),
                    stderr(&out)
                ));
            } else {
                tally[base + 1] += 1;
                if !is_view
                    && let Some(diff) = check_example_result(
                        ex,
                        url,
                        &String::from_utf8_lossy(&out.stdout),
                        &stderr(&out),
                        &dir.0,
                    )
                {
                    failed.push(diff);
                }
            }
        }
        Ok((failed, tally))
    };
    let ((mut failed, t1), _) =
        serve(super::readme::conformance_reply, |url| run(url, &others)).unwrap();
    let ((t_failed, t2), _) = serve(super::check_table::recorded, |url| run(url, &tables)).unwrap();
    failed.extend(t_failed);
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    let totals = [t1[0] + t2[0], t1[1] + t2[1], t1[2] + t2[2], t1[3] + t2[3]];
    assert_eq!(
        totals,
        [64, 64, 73, 73],
        "expected every docs/details.md (64) and docs/commands.md (73) example to run and check output"
    );
}
