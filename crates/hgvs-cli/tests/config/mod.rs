//! Outside-in tests for unified settings resolution, `hgvs config`, shell `:profile`/`:show`,
//! `hgvs vcf` resolved assembly checks, and descriptive setting error messages.

use super::command;
use hgvs_loopback::{Call, Reply, replay, scripted, with_headers};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const CODING: &str = "NM_004333.6:c.1799T>A";
const GENOMIC: &str = "NC_000007.14:g.140753336A>T";
const PROTEIN_OUT: &str = "NP_004324.2:p.(Val600Glu)";

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hgvs-cli-config-{label}-{}-{id}",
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

fn config_show_json(args: &[&str], envs: &[(&str, &str)]) -> io::Result<Value> {
    let out = command()
        .args(["--json", "config", "show"])
        .args(args)
        .envs(envs.iter().copied())
        .output()?;
    assert_eq!(
        out.status.code(),
        Some(0),
        "config show --json failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "config show --json wrote unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).map_err(io::Error::other)
}

fn config_show_text(args: &[&str], envs: &[(&str, &str)]) -> io::Result<String> {
    let out = command()
        .args(["config", "show"])
        .args(args)
        .envs(envs.iter().copied())
        .output()?;
    assert_eq!(
        out.status.code(),
        Some(0),
        "config show failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "config show wrote unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).map_err(io::Error::other)
}

fn assert_setting(shown: &Value, key: &str, value: Value, origin: &str) {
    let entry = shown.get(key);
    assert_eq!(
        entry.and_then(|item| item.get("value")),
        Some(&value),
        "wrong value for {key} in config show: {shown}"
    );
    assert_eq!(
        entry
            .and_then(|item| item.get("origin"))
            .and_then(Value::as_str),
        Some(origin),
        "wrong origin for {key} in config show: {shown}"
    );
}

fn annotate_ok(variant: &str, assembly: &str, fields: &[&str]) -> String {
    let field_strings: Vec<String> = fields.iter().map(|f| (*f).to_owned()).collect();
    let want_names = hgvs_sh::wants_path(&field_strings, "names");
    let want_clinvar = hgvs_sh::wants_path(&field_strings, "clinvar");
    let want_classes = hgvs_sh::wants_path(&field_strings, "clinvar.records.classifications");
    let mut obj = serde_json::Map::new();
    obj.insert("status".into(), json!("ok"));
    obj.insert("assembly".into(), json!(assembly));
    let mut releases = serde_json::Map::new();
    if want_names {
        obj.insert("canonical_set".into(), json!("mane"));
        releases.insert("names".into(), json!("2026-12-23"));
    }
    if want_clinvar {
        releases.insert("clinvar".into(), json!("2026_May"));
    }
    obj.insert("releases".into(), Value::Object(releases));
    obj.insert("input".into(), json!(variant));
    obj.insert("hgvs_g".into(), json!(GENOMIC));
    if want_names {
        let mut name = json!({
            "transcript": "NM_004333.6",
            "gene": "BRAF",
            "canonical": true,
            "hgvs_c": CODING
        });
        if hgvs_sh::wants_path(&field_strings, "names.catalog") {
            name["catalog"] = json!("refseq");
        }
        if hgvs_sh::wants_path(&field_strings, "names.strand") {
            name["strand"] = json!("-");
        }
        if hgvs_sh::wants_path(&field_strings, "names.label") {
            name["label"] = json!("mane_select");
        }
        if hgvs_sh::wants_path(&field_strings, "names.mane_ensembl") {
            name["mane_ensembl"] = json!("ENST00000646891.2");
        }
        if hgvs_sh::wants_path(&field_strings, "names.protein") {
            let mut prot = json!({"prediction": "known"});
            if hgvs_sh::wants_path(&field_strings, "names.protein.hgvs_p") {
                prot["hgvs_p"] = json!(PROTEIN_OUT);
            }
            name["protein"] = prot;
        }
        if hgvs_sh::wants_path(&field_strings, "names.location") {
            let mut loc = serde_json::Map::new();
            if hgvs_sh::wants_path(&field_strings, "names.location.region") {
                loc.insert("region".into(), json!("exon"));
            }
            if hgvs_sh::wants_path(&field_strings, "names.location.number") {
                loc.insert("number".into(), json!(15));
            }
            if hgvs_sh::wants_path(&field_strings, "names.location.total") {
                loc.insert("total".into(), json!(18));
            }
            name["location"] = Value::Object(loc);
        }
        obj.insert("names".into(), json!([name]));
        obj.insert("names_available".into(), json!(17));
    }
    if want_clinvar {
        let mut rec = json!({"variant_id": 13961});
        if want_classes {
            rec["classifications"] = json!([{"kind": "germline", "text": "Pathogenic"}]);
        }
        obj.insert("clinvar".into(), json!({"records": [rec]}));
    }
    Value::Object(obj).to_string()
}

fn transcripts_ok(variant: &str, assembly: &str) -> String {
    json!({
        "status": "ok",
        "input": variant,
        "assembly": assembly,
        "releases": {"names":"2026-12-23"},
        "hgvs_g": variant,
        "names_available":0,
        "names": []
    })
    .to_string()
}

fn parse_batch_ok(variants: &[&str]) -> String {
    let rows: Vec<_> = variants.iter().map(|v| super::parse_ok_row(v)).collect();
    json!({"results": rows}).to_string()
}

fn run_shell_raw(args: &[&str], envs: &[(&str, &str)], stdin: &str) -> io::Result<Output> {
    let mut child = command()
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
}

fn check_url_step(
    args: &[&str],
    envs: &[(&str, &str)],
    expected_url: &str,
    origin: &str,
) -> io::Result<()> {
    let shown = config_show_json(args, envs)?;
    assert_setting(&shown, "url", json!(expected_url), origin);
    let out = command()
        .args(args)
        .args(["parse", GENOMIC])
        .envs(envs.iter().copied())
        .output()?;
    assert!(
        out.status.success(),
        "parse failed for url origin {origin}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}

#[test]
fn url_precedence_ladder_matches_config_show_and_target_server() {
    let dir = TempDir::new("url-ladder").unwrap();
    let reply = super::parse_ok_row(GENOMIC).to_string();
    let (((((), flag_calls), env_calls), profile_calls), file_calls) =
        scripted(&[(200, &reply)], |file_url| {
            scripted(&[(200, &reply)], |profile_url| {
                scripted(&[(200, &reply)], |env_url| {
                    scripted(&[(200, &reply)], |flag_url| {
                        let cfg = dir.write(
                            "config.toml",
                            &format!(
                                "url = \"{file_url}\"\n[profiles.chosen]\nurl = \"{profile_url}\"\n"
                            ),
                        )?;
                        let cfg_s = cfg.to_str().unwrap();
                        check_url_step(
                            &["--config", cfg_s, "--profile", "chosen", "--url", flag_url],
                            &[("HGVS_URL", env_url)],
                            flag_url,
                            "flag",
                        )?;
                        check_url_step(
                            &["--config", cfg_s, "--profile", "chosen"],
                            &[("HGVS_URL", env_url)],
                            env_url,
                            "environment",
                        )?;
                        check_url_step(
                            &["--config", cfg_s, "--profile", "chosen"],
                            &[],
                            profile_url,
                            "profile",
                        )?;
                        check_url_step(&["--config", cfg_s], &[], file_url, "file")?;
                        let shown = config_show_json(&[], &[])?;
                        assert_setting(&shown, "url", json!("https://hgvs.sh"), "default");
                        Ok(())
                    })
                })
            })
        })
        .unwrap();

    assert_eq!(flag_calls.len(), 1, "flag url server must receive 1 call");
    assert_eq!(env_calls.len(), 1, "env url server must receive 1 call");
    assert_eq!(
        profile_calls.len(),
        1,
        "profile url server must receive 1 call"
    );
    assert_eq!(file_calls.len(), 1, "file url server must receive 1 call");
}

type EnvPairs<'a> = &'a [(&'a str, &'a str)];
type AssemblyCase<'a> = (&'a [&'a str], EnvPairs<'a>, &'a str, &'a str);
type BatchCase<'a> = (&'a [&'a str], EnvPairs<'a>, usize, &'a str, &'a [usize]);
type BadCase<'a> = (&'a [&'a str], EnvPairs<'a>, &'a [&'a str], Option<&'a str>);
type VcfCase<'a> = (&'a [&'a str], EnvPairs<'a>, &'a str, &'a str);

#[test]
fn assembly_precedence_ladder_matches_config_show_and_requests() {
    let dir = TempDir::new("assembly-ladder").unwrap();
    let cfg = dir
        .write(
            "config.toml",
            "assembly = \"GRCh37\"\n\
             [profiles.chosen]\nassembly = \"GRCh38\"\n",
        )
        .unwrap();
    let cfg_s = cfg.to_str().unwrap();

    let steps: &[AssemblyCase<'_>] = &[
        (
            &[
                "--config",
                cfg_s,
                "--profile",
                "chosen",
                "--assembly",
                "GRCh37",
            ],
            &[("HGVS_ASSEMBLY", "GRCh38")],
            "GRCh37",
            "flag",
        ),
        (
            &["--config", cfg_s, "--profile", "chosen"],
            &[("HGVS_ASSEMBLY", "GRCh37")],
            "GRCh37",
            "environment",
        ),
        (
            &["--config", cfg_s, "--profile", "chosen"],
            &[],
            "GRCh38",
            "profile",
        ),
        (&["--config", cfg_s], &[], "GRCh37", "file"),
        (&[], &[], "GRCh38", "default"),
    ];
    for &(flags, envs, exp_asm, exp_asm_origin) in steps {
        let shown = config_show_json(flags, envs).unwrap();
        assert_setting(&shown, "assembly", json!(exp_asm), exp_asm_origin);

        let reply = transcripts_ok(GENOMIC, exp_asm);
        let mut cmd = command();
        cmd.args(["--json", "transcripts", GENOMIC])
            .args(flags)
            .envs(envs.iter().copied());
        let (out, calls) = replay(&mut cmd, 200, &reply).unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "transcripts failed for {flags:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(calls.len(), 1, "expected 1 transcripts call");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            if exp_asm_origin == "default" {
                json!({"variant":GENOMIC})
            } else {
                json!({"variant":GENOMIC, "assembly":exp_asm})
            },
            "transcripts request body mismatch for {flags:?} {envs:?}"
        );
    }
}

#[test]
fn batch_size_precedence_ladder_matches_config_show_and_chunking() {
    let dir = TempDir::new("batch-ladder").unwrap();
    let cfg = dir
        .write(
            "config.toml",
            "batch_size = 4\n[profiles.chosen]\nbatch_size = 3\n",
        )
        .unwrap();
    let cfg_s = cfg.to_str().unwrap();

    let variants = ["v1", "v2", "v3", "v4", "v5"];
    let steps: &[BatchCase<'_>] = &[
        (
            &[
                "--config",
                cfg_s,
                "--profile",
                "chosen",
                "--batch-size",
                "1",
            ],
            &[("HGVS_BATCH_SIZE", "2")],
            1,
            "flag",
            &[1, 1, 1, 1, 1],
        ),
        (
            &["--config", cfg_s, "--profile", "chosen"],
            &[("HGVS_BATCH_SIZE", "2")],
            2,
            "environment",
            &[2, 2, 1],
        ),
        (
            &["--config", cfg_s, "--profile", "chosen"],
            &[],
            3,
            "profile",
            &[3, 2],
        ),
        (&["--config", cfg_s], &[], 4, "file", &[4, 1]),
        (&[], &[], 25, "default", &[5]),
    ];

    for &(flags, envs, exp_size, exp_origin, chunk_lens) in steps {
        let shown = config_show_json(flags, envs).unwrap();
        assert_setting(&shown, "batch_size", json!(exp_size), exp_origin);

        let mut offset = 0usize;
        let bodies: Vec<String> = chunk_lens
            .iter()
            .map(|&len| {
                let slice = &variants[offset..offset + len];
                offset += len;
                parse_batch_ok(slice)
            })
            .collect();
        let replies: Vec<(u16, &str)> = bodies.iter().map(|b| (200, b.as_str())).collect();
        let (out, calls) = scripted(&replies, |url| {
            command()
                .args(["--url", url, "--json", "parse"])
                .args(variants)
                .args(["--parallel", "1"])
                .args(flags)
                .envs(envs.iter().copied())
                .output()
        })
        .unwrap();
        assert_eq!(out.status.code(), Some(0), "parse batch failed");
        let actual_lens: Vec<usize> = calls
            .iter()
            .map(|c| {
                serde_json::from_str::<Value>(&c.body).unwrap()["variants"]
                    .as_array()
                    .unwrap()
                    .len()
            })
            .collect();
        assert_eq!(
            actual_lens, chunk_lens,
            "wrong chunking for batch_size {exp_size} ({exp_origin})"
        );
    }
}

struct RetryCase<'a> {
    flags: &'a [&'a str],
    envs: EnvPairs<'a>,
    fields: &'a [&'a str],
    retries: usize,
    timeout_ms: u64,
    origin: &'a str,
}

fn check_retry_case(case: &RetryCase<'_>) -> io::Result<()> {
    let shown = config_show_json(case.flags, case.envs)?;
    assert_setting(&shown, "fields", json!(case.fields), case.origin);
    assert_setting(&shown, "max_retries", json!(case.retries), case.origin);
    assert_setting(&shown, "timeout_ms", json!(case.timeout_ms), case.origin);

    let reply = annotate_ok(CODING, "GRCh38", case.fields);
    let limited: Reply<'_> = (
        429,
        r#"{"error":{"code":"rate_limited","message":"Wait"}}"#,
        &[("Retry-After", "0")],
    );
    let mut replies = vec![limited; case.retries];
    replies.push((200, &reply, &[]));
    let (out, calls) = with_headers(&replies, |url| {
        command()
            .args(["--url", url, "--json", "annotate", CODING])
            .args(case.flags)
            .envs(case.envs.iter().copied())
            .output()
    })?;
    assert_eq!(out.status.code(), Some(0), "annotate with retries failed");
    assert_eq!(
        calls.len(),
        case.retries + 1,
        "expected max_retries+1 attempts for origin {}",
        case.origin
    );
    let first = calls
        .first()
        .ok_or_else(|| io::Error::other("missing first call"))?;
    let body: Value = serde_json::from_str(&first.body).map_err(io::Error::other)?;
    let mut expected = json!({"variant": CODING, "transcripts": "canonical"});
    if case.origin != "default" {
        expected["fields"] = json!(case.fields);
    }
    assert_eq!(
        body, expected,
        "annotate request mismatch for origin {}",
        case.origin
    );
    Ok(())
}

#[test]
fn fields_retries_and_timeout_precedence_matches_config_show_and_requests() {
    let dir = TempDir::new("sel-retry-ladder").unwrap();
    let cfg = dir
        .write(
            "config.toml",
            "fields = [\"clinvar.records.variant_id\"]\n\
             max_retries = 0\ntimeout_ms = 4000\n\
             [profiles.chosen]\n\
             fields = [\"names.protein.hgvs_p\", \"clinvar.records.classifications\"]\n\
             max_retries = 1\ntimeout_ms = 5000\n",
        )
        .unwrap();
    let cfg_s = cfg.to_str().unwrap();
    let env_all: EnvPairs<'_> = &[
        ("HGVS_FIELDS", "names.protein.hgvs_p"),
        ("HGVS_MAX_RETRIES", "2"),
        ("HGVS_TIMEOUT_MS", "2500"),
    ];
    let cases = [
        RetryCase {
            flags: &[
                "--config",
                cfg_s,
                "--profile",
                "chosen",
                "--fields",
                "clinvar.records.classifications",
                "--max-retries",
                "3",
                "--timeout",
                "1500",
            ],
            envs: env_all,
            fields: &["clinvar.records.classifications"],
            retries: 3,
            timeout_ms: 1500,
            origin: "flag",
        },
        RetryCase {
            flags: &["--config", cfg_s, "--profile", "chosen"],
            envs: env_all,
            fields: &["names.protein.hgvs_p"],
            retries: 2,
            timeout_ms: 2500,
            origin: "environment",
        },
        RetryCase {
            flags: &["--config", cfg_s, "--profile", "chosen"],
            envs: &[],
            fields: &["names.protein.hgvs_p", "clinvar.records.classifications"],
            retries: 1,
            timeout_ms: 5000,
            origin: "profile",
        },
        RetryCase {
            flags: &["--config", cfg_s],
            envs: &[],
            fields: &["clinvar.records.variant_id"],
            retries: 0,
            timeout_ms: 4000,
            origin: "file",
        },
        RetryCase {
            flags: &[],
            envs: &[],
            fields: &["names", "clinvar"],
            retries: 2,
            timeout_ms: 30000,
            origin: "default",
        },
    ];
    for case in &cases {
        check_retry_case(case).unwrap();
    }
}

#[test]
fn missing_configuration_folder_names_the_platform_setting() {
    let out = command().args(["config", "path"]).output().unwrap();
    assert_eq!(out.status.code(), Some(5));
    let message = String::from_utf8(out.stderr).unwrap();
    let folder = if cfg!(windows) { "APPDATA" } else { "HOME" };
    assert!(
        message.contains(&format!("XDG_CONFIG_HOME or {folder} to an absolute path")),
        "{message}"
    );
}

#[test]
fn config_path_reports_target_before_creation_and_honors_precedence() {
    let dir = TempDir::new("config-path").unwrap();
    let xdg = dir.path().join("xdg");
    let xdg_s = xdg.to_str().unwrap();
    let expected_path = xdg.join("hgvs/config.toml");

    let path_out = command()
        .args(["config", "path"])
        .env("XDG_CONFIG_HOME", xdg_s)
        .output()
        .unwrap();
    assert_eq!(path_out.status.code(), Some(0), "config path must exit 0");
    assert!(
        path_out.stderr.is_empty(),
        "config path stderr must be empty"
    );
    assert_eq!(
        String::from_utf8(path_out.stdout).unwrap().trim_end(),
        expected_path.to_str().unwrap(),
        "config path must report XDG path even before creation"
    );

    let env_path = dir.path().join("env.toml");
    let flag_path = dir.path().join("flag.toml");
    let out_env = command()
        .args(["config", "path"])
        .env("XDG_CONFIG_HOME", xdg_s)
        .env("HGVS_CONFIG", &env_path)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out_env.stdout).unwrap().trim_end(),
        env_path.to_str().unwrap(),
        "config path must prefer HGVS_CONFIG over XDG"
    );
    let out_flag = command()
        .args(["--config", flag_path.to_str().unwrap(), "config", "path"])
        .env("XDG_CONFIG_HOME", xdg_s)
        .env("HGVS_CONFIG", &env_path)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out_flag.stdout).unwrap().trim_end(),
        flag_path.to_str().unwrap(),
        "config path must prefer --config over HGVS_CONFIG"
    );
}

fn assert_template_valid(template: &str) {
    for key in [
        "url",
        "allow_insecure_http",
        "assembly",
        "batch_size",
        "parallel",
        "fields",
        "max_retries",
        "timeout_ms",
        "profile",
        "[profiles.",
    ] {
        assert!(
            template.contains(key),
            "config init template missing key '{key}': {template}"
        );
    }
    for line in template.lines() {
        let trimmed = line.trim();
        assert!(
            trimmed.is_empty() || trimmed.starts_with('#'),
            "config init template must be commented out, found: {line:?}"
        );
    }
}

#[test]
fn config_init_writes_0600_template_in_0700_dir_and_refuses_overwrite() {
    let dir = TempDir::new("config-init").unwrap();
    let xdg = dir.path().join("xdg");
    let xdg_s = xdg.to_str().unwrap();
    let expected_path = xdg.join("hgvs/config.toml");

    let init_out = command()
        .args(["config", "init"])
        .env("XDG_CONFIG_HOME", xdg_s)
        .output()
        .unwrap();
    assert_eq!(
        init_out.status.code(),
        Some(0),
        "config init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(
        expected_path.is_file(),
        "config init must create config.toml"
    );
    assert_template_valid(&fs::read_to_string(&expected_path).unwrap());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(expected_path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        let file_mode = fs::metadata(&expected_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "config dir must be 0700, got {dir_mode:o}");
        assert_eq!(
            file_mode, 0o600,
            "config file must be 0600, got {file_mode:o}"
        );
    }

    let text = config_show_text(&[], &[("XDG_CONFIG_HOME", xdg_s)]).unwrap();
    for setting in [
        "config",
        "profile",
        "url",
        "assembly",
        "batch_size",
        "parallel",
        "fields",
        "max_retries",
        "timeout_ms",
    ] {
        assert!(
            text.lines().any(|line| line.starts_with(setting)),
            "config show text missing line for '{setting}':\n{text}"
        );
    }

    let custom = "# keep me intact\n";
    fs::write(&expected_path, custom).unwrap();
    let second = command()
        .args(["config", "init"])
        .env("XDG_CONFIG_HOME", xdg_s)
        .output()
        .unwrap();
    assert_eq!(
        second.status.code(),
        Some(5),
        "second config init must exit 5"
    );
    assert!(
        second.stdout.is_empty(),
        "second config init refusal must stay off stdout"
    );
    assert_eq!(
        fs::read_to_string(&expected_path).unwrap(),
        custom,
        "second config init must leave existing file untouched"
    );
}

#[cfg(unix)]
#[test]
fn config_init_leaves_no_partial_file_when_write_fails() {
    let dir = TempDir::new("config-init-full").unwrap();
    let xdg = dir.path().join("xdg");
    let expected_path = xdg.join("hgvs/config.toml");

    // Simulate a full disk with a 0-byte file size limit and SIGXFSZ ignored so write() returns EFBIG.
    let bin = command().get_program().to_os_string();
    let failed = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            r#"trap '' XFSZ; ulimit -f 0; exec "$1" config init"#,
            "sh",
        ])
        .arg(&bin)
        .env_clear()
        .env("HGVS_API_KEY", "")
        .env("XDG_CONFIG_HOME", &xdg)
        .output()
        .unwrap();
    assert_eq!(
        failed.status.code(),
        Some(5),
        "failed config init must exit 5, stderr={}",
        String::from_utf8_lossy(&failed.stderr)
    );
    assert!(
        !expected_path.exists(),
        "failed config init must not leave a partial file at {}",
        expected_path.display()
    );
    if let Ok(entries) = fs::read_dir(expected_path.parent().unwrap()) {
        let leftovers: Vec<_> = entries.filter_map(Result::ok).collect();
        assert!(
            leftovers.is_empty(),
            "failed config init must not leave temporary files behind: {leftovers:?}"
        );
    }

    // Running again without the limit must now succeed and write the whole template.
    let retry = command()
        .args(["config", "init"])
        .env("XDG_CONFIG_HOME", &xdg)
        .output()
        .unwrap();
    assert_eq!(
        retry.status.code(),
        Some(0),
        "config init after failed write must succeed, stderr={}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert_template_valid(&fs::read_to_string(&expected_path).unwrap());
}

#[test]
fn config_init_refuses_existing_file() {
    // 1. Existing regular file.
    let dir = TempDir::new("config-init-existing").unwrap();
    let cfg = dir.write("xdg/hgvs/config.toml", "# existing\n").unwrap();
    let out = command()
        .args(["config", "init"])
        .env("XDG_CONFIG_HOME", dir.path().join("xdg"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert_eq!(fs::read_to_string(&cfg).unwrap(), "# existing\n");
}

#[cfg(unix)]
#[test]
fn config_init_refuses_live_and_dangling_symlinks() {
    use std::os::unix::fs::symlink;

    // 2. Live symlink pointing to an existing file.
    let live_dir = TempDir::new("config-init-symlink").unwrap();
    let real = live_dir.write("real.toml", "# real target\n").unwrap();
    let live_link = live_dir.path().join("xdg/hgvs/config.toml");
    fs::create_dir_all(live_link.parent().unwrap()).unwrap();
    symlink(&real, &live_link).unwrap();
    let out = command()
        .args(["config", "init"])
        .env("XDG_CONFIG_HOME", live_dir.path().join("xdg"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert!(
        fs::symlink_metadata(&live_link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_link(&live_link).unwrap(), real);
    assert_eq!(fs::read_to_string(&real).unwrap(), "# real target\n");

    // 3. Dangling symlink pointing to a missing file.
    let dead_dir = TempDir::new("config-init-dangling").unwrap();
    let missing = dead_dir.path().join("does-not-exist.toml");
    let dead_link = dead_dir.path().join("xdg/hgvs/config.toml");
    fs::create_dir_all(dead_link.parent().unwrap()).unwrap();
    symlink(&missing, &dead_link).unwrap();
    let out = command()
        .args(["config", "init"])
        .env("XDG_CONFIG_HOME", dead_dir.path().join("xdg"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert!(
        fs::symlink_metadata(&dead_link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_link(&dead_link).unwrap(), missing);
    assert!(!missing.exists());
}

fn message_for_missing_file(path: &str) -> String {
    let out = command()
        .args(["--json", "config", "show"])
        .env("HGVS_CONFIG", path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5));
    let shown: Value = serde_json::from_slice(&out.stderr).unwrap();
    shown["error"]["message"].as_str().unwrap().to_owned()
}

#[test]
fn a_file_that_cannot_be_read_is_named_with_its_whole_path() {
    let dir = TempDir::new("config-long").unwrap();
    let start = dir.path().to_str().unwrap();
    for length in [127, 128, 129, 1000] {
        let file = "/mine.toml";
        let folder = "/deep-folder".repeat(length);
        let room = length - start.len() - file.len();
        let path = format!("{start}{}{file}", &folder[..room]);
        assert_eq!(path.len(), length);
        let said = message_for_missing_file(&path);
        assert!(
            said.contains(&format!("'{path}' from HGVS_CONFIG")),
            "{said}"
        );
    }
}

#[test]
fn a_line_break_in_the_name_of_a_file_does_not_break_the_message() {
    let dir = TempDir::new("config-break").unwrap();
    let folder = dir.path().to_str().unwrap();
    let said = message_for_missing_file(&format!("{folder}/mine\nand more.toml"));
    assert!(
        said.contains(&format!("'{folder}/mine and more.toml' from HGVS_CONFIG")),
        "{said}"
    );
    assert!(!said.contains('\n'), "{said}");
}

/// Escape codes, line breaks, signs that turn the text and signs that nobody sees.
#[cfg(unix)]
const HARMFUL: &[char] = &[
    '\n',
    '\r',
    '\t',
    '\u{1b}',
    '\u{7}',
    '\u{7f}',
    '\u{9b}',
    '\u{ad}',
    '\u{61c}',
    '\u{180e}',
    '\u{200b}',
    '\u{200d}',
    '\u{200e}',
    '\u{200f}',
    '\u{2028}',
    '\u{2029}',
    '\u{202a}',
    '\u{202e}',
    '\u{2060}',
    '\u{2066}',
    '\u{2067}',
    '\u{2069}',
    '\u{fe0f}',
    '\u{feff}',
    '\u{e0041}',
];

/// No name of a file can color the terminal, break a line or turn the text, whatever command says it.
#[cfg(unix)]
#[test]
fn every_message_that_names_a_file_makes_its_whole_path_harmless() {
    let dir = TempDir::new("harmless").unwrap();
    let folder = dir.path().to_str().unwrap();
    let signs: String = HARMFUL.iter().map(|sign| format!("a{sign}")).collect();
    let deep = "Größe-日本/".repeat(20);
    let missing = format!("{folder}/{deep}{signs}[31mend.txt");
    let shown = format!("{folder}/{deep}{}[31mend.txt", "a ".repeat(HARMFUL.len()));
    let place = format!("{folder}/{signs}[31mend.txt");
    fs::create_dir(&place).unwrap();
    let shown_place = format!("{folder}/{}[31mend.txt", "a ".repeat(HARMFUL.len()));
    let two = dir.write("two.txt", "NM_004333.6:c.1799T>A\n").unwrap();
    let (two, url) = (two.to_str().unwrap(), "http://127.0.0.1:9");
    let bad = format!("{folder}/bad{signs}.toml");
    fs::write(&bad, "[").unwrap();
    let shown_bad = format!("{folder}/bad{}.toml", "a ".repeat(HARMFUL.len()));
    for (args, shown) in [
        (vec!["--config", &missing, "config", "show"], &shown),
        (vec!["--config", &bad, "config", "show"], &shown_bad),
        (vec!["--config", &bad, "config", "init"], &shown_bad),
        (vec!["parse", "-f", &missing], &shown),
        (vec!["parse", "-f", &place], &shown_place),
        (vec!["annotate", "-f", &missing], &shown),
        (vec!["table", &missing], &shown),
        (vec!["table", two, "-o", &place], &shown_place),
        (vec!["vcf", &missing], &shown),
        (vec!["vcf", &place], &shown_place),
        (vec!["vcf", two, "-o", &place], &shown_place),
        (vec!["vcf", two, "-o", two], &two.to_owned()),
    ] {
        let mut args = args;
        args.extend(["--url", url]);
        let out = command().args(&args).output().unwrap();
        let said = String::from_utf8(out.stderr).unwrap();
        assert_ne!(out.status.code(), Some(0), "{args:?}");
        assert!(said.contains(shown), "{args:?}: {said:?}");
        let mut signs = said.trim_end().chars();
        assert!(
            !signs.any(|sign| sign != '\n' && HARMFUL.contains(&sign)),
            "{said:?}"
        );
    }
    // Several files are named in front of each line.
    let odd = format!("{folder}/odd{signs}.txt");
    fs::write(&odd, "NM_004333.6:c.1799T>A\nnonsense\n").unwrap();
    let shown = format!("{folder}/odd{}.txt", "a ".repeat(HARMFUL.len()));
    let ok = super::parse_ok_row(CODING);
    let refused = super::refusal_row("nonsense", "invalid_input", "Bad");
    let reply = json!({"results": [ok.clone(), ok, refused]}).to_string();
    let (out, _) = scripted(&[(200, reply.as_str())], |url| {
        command()
            .args(["--url", url, "parse", "-f", two, "-f", &odd])
            .stdin(Stdio::null())
            .output()
    })
    .unwrap();
    for text in [out.stdout, out.stderr] {
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains(&shown), "{text:?}");
        assert!(
            !text.contains(|sign: char| sign != '\n' && HARMFUL.contains(&sign)),
            "{text:?}"
        );
    }
    // JSON gives a script the exact path. Text shows one line.
    let out = command()
        .args(["--config", &bad, "config", "path"])
        .output()
        .unwrap();
    let gaps = "a ".repeat(HARMFUL.len());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{folder}/bad{gaps}.toml\n")
    );
    let out = command()
        .args(["--json", "--config", &bad, "config", "path"])
        .output()
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"path":bad})
    );
    assert!(
        !String::from_utf8(out.stdout)
            .unwrap()
            .trim_end()
            .contains(HARMFUL)
    );
}

#[test]
fn parse_allows_valid_unused_settings_in_file() {
    let dir = TempDir::new("parse-valid").unwrap();
    let valid_cfg = dir
        .write(
            "valid.toml",
            "assembly = \"GRCh37\"\n\
             fields = [\"clinvar.records.variant_id\"]\n",
        )
        .unwrap();
    let reply = super::parse_ok_row(GENOMIC).to_string();
    let (out, calls) = replay(
        command().args([
            "--config",
            valid_cfg.to_str().unwrap(),
            "--json",
            "parse",
            GENOMIC,
        ]),
        200,
        &reply,
    )
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "parse must succeed with valid unused settings in file: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(calls.len(), 1, "parse must send 1 request");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variant": GENOMIC}),
        "parse body must not include assembly"
    );
}

fn assert_bad_setting(
    args: &[&str],
    envs: &[(&str, &str)],
    must_contain: &[&str],
    must_not_contain: Option<&str>,
) -> io::Result<()> {
    let mut cmd = command();
    cmd.args(args).envs(envs.iter().copied());
    let (out, calls) = if args.contains(&"parse") {
        replay(&mut cmd, 200, "{}")?
    } else {
        (cmd.output()?, Vec::<Call>::new())
    };
    assert_eq!(
        calls.len(),
        usize::from(must_contain.contains(&"unknown-field"))
    );
    assert!(calls.iter().all(|call| call.path == "/info"));
    assert_eq!(
        out.status.code(),
        Some(5),
        "invalid setting must exit 5: {args:?} {envs:?}"
    );
    assert!(out.stdout.is_empty(), "error leaked to stdout");
    let stderr = String::from_utf8(out.stderr).map_err(io::Error::other)?;
    if let Some(secret) = must_not_contain {
        assert!(
            !stderr.contains(secret),
            "rejected value {secret:?} leaked in stderr: {stderr}"
        );
    }
    let parsed: Value = serde_json::from_str(&stderr).map_err(io::Error::other)?;
    let message = parsed
        .get("error")
        .and_then(|item| item.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    for needle in must_contain {
        assert!(
            message.contains(needle),
            "message {message:?} missing {needle:?} for {args:?} {envs:?}"
        );
    }
    Ok(())
}

#[test]
fn bad_settings_name_setting_origin_and_allowed_values_without_leaking_secrets() {
    let dir = TempDir::new("bad-settings").unwrap();
    let bad_asm_cfg = dir
        .write("bad-asm.toml", "assembly = \"secret-asm-sentinel\"\n")
        .unwrap();
    let bad_field_cfg = dir
        .write("bad-field.toml", "fields = [\"unknown-field\"]\n")
        .unwrap();
    let bad_key_cfg = dir
        .write("bad-key.toml", "mystery_key = \"secret-val-sentinel\"\n")
        .unwrap();
    let bad_prof_url = dir
        .write(
            "bad-prof-url.toml",
            "[profiles.bad]\nurl = \"http://secret-host-sentinel.example\"\n",
        )
        .unwrap();

    let bad_cases: &[BadCase<'_>] = &[
        (
            &["--json", "parse", GENOMIC],
            &[("HGVS_TIMEOUT_MS", "secret-to-sentinel")],
            &["HGVS_TIMEOUT_MS", "1", "4294967295"],
            Some("secret-to-sentinel"),
        ),
        (
            &["--json", "parse", GENOMIC],
            &[("HGVS_ASSEMBLY", "secret-env-asm-sentinel")],
            &["HGVS_ASSEMBLY", "GRCh38", "GRCh37"],
            Some("secret-env-asm-sentinel"),
        ),
        (
            &["--json", "parse", GENOMIC],
            &[("HGVS_PROFILE", "missing-prof")],
            &["HGVS_PROFILE", "missing-prof"],
            None,
        ),
        (
            &[
                "--json",
                "--config",
                bad_asm_cfg.to_str().unwrap(),
                "parse",
                GENOMIC,
            ],
            &[],
            &["assembly", "file", "GRCh38", "GRCh37"],
            Some("secret-asm-sentinel"),
        ),
        (
            &[
                "--json",
                "--config",
                bad_field_cfg.to_str().unwrap(),
                "parse",
                GENOMIC,
            ],
            &[],
            &["fields", "file", "unknown-field", "names", "clinvar"],
            None,
        ),
        (
            &[
                "--json",
                "--config",
                bad_key_cfg.to_str().unwrap(),
                "parse",
                GENOMIC,
            ],
            &[],
            &["mystery_key"],
            Some("secret-val-sentinel"),
        ),
        (
            &[
                "--json",
                "--config",
                bad_prof_url.to_str().unwrap(),
                "--profile",
                "bad",
                "config",
                "show",
            ],
            &[],
            &["url", "profile"],
            Some("secret-host-sentinel"),
        ),
    ];
    for &(args, envs, must_contain, secret) in bad_cases {
        assert_bad_setting(args, envs, must_contain, secret).unwrap();
    }
}

#[test]
fn shell_profile_applies_url_and_assembly_and_show_covers_all_settings() {
    let dir = TempDir::new("shell-profile").unwrap();
    let r_b_tx = transcripts_ok(GENOMIC, "GRCh37");
    let r_b_ann = annotate_ok(CODING, "GRCh37", &["clinvar.records.variant_id"]);
    let ((out, calls_b), calls_a) = scripted(&[], |url_a| {
        scripted(&[(200, &r_b_tx), (200, &r_b_ann)], |url_b| {
            let cfg = dir.write(
                "config.toml",
                &format!(
                    "url = \"{url_a}\"\n\
                     assembly = \"GRCh38\"\n\
                     batch_size = 10\n\
                     [profiles.b]\n\
                     url = \"{url_b}\"\n\
                     assembly = \"GRCh37\"\n\
                     batch_size = 7\n\
                     fields = [\"clinvar.records.variant_id\"]\n"
                ),
            )?;
            let stdin = format!(
                ":show\n\
                 :profile b\n\
                 :show\n\
                 transcripts {GENOMIC}\n\
                 {CODING}\n\
                 :quit\n"
            );
            run_shell_raw(
                &[
                    "--config",
                    cfg.to_str().unwrap(),
                    "shell",
                    "--force-interactive",
                ],
                &[],
                &stdin,
            )
        })
    })
    .unwrap();

    assert_eq!(out.status.code(), Some(0), "shell session must exit 0");
    assert!(
        calls_a.is_empty(),
        "server A must not be called after :profile b"
    );
    assert_eq!(calls_b.len(), 2, "server B must receive both lookups");
    assert_eq!(
        serde_json::from_str::<Value>(&calls_b[0].body).unwrap(),
        json!({
            "variant": GENOMIC,
            "assembly": "GRCh37",
        }),
        "transcripts inside shell must use profile assembly"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls_b[1].body).unwrap(),
        json!({
            "variant": CODING,
            "assembly": "GRCh37",
            "transcripts": "canonical",
            "fields": ["clinvar.records.variant_id"]
        }),
        "bare annotate inside shell must use profile assembly and selection"
    );

    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("assembly") && stderr.contains("batch_size"),
        ":show must include assembly and batch_size: {stderr}"
    );
    assert!(
        stderr.contains("hgvs [GRCh37 @ 127.0.0.1:"),
        "prompt must switch to GRCh37 @ server B after :profile b: {stderr}"
    );
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("profile = b") && line.contains("url = http://127.0.0.1:")),
        ":profile b confirmation must print the URL it now uses: {stderr}"
    );
}

#[test]
fn vcf_refuses_wrong_build_against_resolved_assembly_from_env_and_file() {
    let dir = TempDir::new("vcf-refuse").unwrap();
    let row = "chr1\t942934\t.\tG\tT\t.\tPASS\t.\n";
    let grch38_vcf = dir
        .write(
            "b38.vcf",
            &format!(
                "##fileformat=VCFv4.2\n\
                 ##contig=<ID=chr1,length=248956422>\n\
                 ##contig=<ID=chr2,length=242193529>\n\
                 #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}"
            ),
        )
        .unwrap();
    let cfg_37 = dir.write("b37.toml", "assembly = \"GRCh37\"\n").unwrap();

    for (args, envs) in [
        (
            &["vcf", grch38_vcf.to_str().unwrap()][..],
            &[("HGVS_ASSEMBLY", "GRCh37")][..],
        ),
        (
            &[
                "--config",
                cfg_37.to_str().unwrap(),
                "vcf",
                grch38_vcf.to_str().unwrap(),
            ],
            &[],
        ),
    ] {
        let (out, calls) = scripted(&[], |url| {
            command()
                .args(["--url", url])
                .args(args)
                .envs(envs.iter().copied())
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(calls.is_empty(), "mismatched VCF must send zero requests");
        assert_eq!(out.status.code(), Some(2), "mismatched VCF must exit 2");
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(
            err.contains("GRCh38") && err.contains("GRCh37"),
            "refusal must name both builds: {err}"
        );
    }
}

fn vcf_single_reply(assembly: &str) -> String {
    json!({
        "assembly": assembly,
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026-01"},
        "results": [{
            "status": "ok",
            "input": "chr1|942934|G|T",
            "hgvs_g": "NC_000001.11:g.942934G>T",
            "names": [],
            "names_available": 0,
            "clinvar": {"records": [{"variant_id": 1, "classifications": []}]}
        }]
    })
    .to_string()
}

#[test]
fn vcf_accepts_a_matching_file_from_any_origin_and_an_unmarked_file_only_with_a_flag() {
    let dir = TempDir::new("vcf-accept").unwrap();
    let row = "chr1\t942934\t.\tG\tT\t.\tPASS\t.\n";
    let grch37_vcf = dir
        .write(
            "b37.vcf",
            &format!(
                "##fileformat=VCFv4.2\n\
                 ##contig=<ID=chr1,length=249250621>\n\
                 ##contig=<ID=chr2,length=243199373>\n\
                 #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}"
            ),
        )
        .unwrap();
    let unmarked_vcf = dir
        .write(
            "unmarked.vcf",
            &format!("##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}"),
        )
        .unwrap();
    let cfg_37 = dir.write("b37.toml", "assembly = \"GRCh37\"\n").unwrap();

    let reply_37 = vcf_single_reply("GRCh37");
    let reply_38 = vcf_single_reply("GRCh38");
    let cases: &[VcfCase<'_>] = &[
        (
            &["vcf", grch37_vcf.to_str().unwrap()],
            &[("HGVS_ASSEMBLY", "GRCh37")],
            "GRCh37",
            &reply_37,
        ),
        (
            &[
                "--config",
                cfg_37.to_str().unwrap(),
                "vcf",
                grch37_vcf.to_str().unwrap(),
            ],
            &[],
            "GRCh37",
            &reply_37,
        ),
        (
            &[
                "--config",
                cfg_37.to_str().unwrap(),
                "vcf",
                unmarked_vcf.to_str().unwrap(),
                "--assembly",
                "GRCh38",
            ],
            &[],
            "GRCh38",
            &reply_38,
        ),
    ];

    for &(args, envs, expected_asm, reply) in cases {
        let (out, calls) = scripted(&[(200, reply)], |url| {
            command()
                .args(["--url", url])
                .args(args)
                .envs(envs.iter().copied())
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "VCF with resolved {expected_asm} must succeed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(calls.len(), 1, "expected 1 VCF batch request");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap()["assembly"],
            expected_asm,
            "VCF request must send resolved assembly"
        );
    }
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn vcf_never_takes_a_saved_assembly_as_the_build_of_an_unmarked_file() {
    let dir = TempDir::new("vcf-unmarked").unwrap();
    let unmarked = dir
        .write(
            "unmarked.vcf",
            "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n\
             chr1\t942934\t.\tG\tT\t.\tPASS\t.\n",
        )
        .unwrap();
    let saved = dir.write("b38.toml", "assembly = \"GRCh38\"\n").unwrap();

    let saved_config = ["--config", saved.to_str().unwrap()];
    let cases: [(&[&str], EnvPairs<'_>); 2] =
        [(&saved_config, &[]), (&[], &[("HGVS_ASSEMBLY", "GRCh38")])];
    for (args, envs) in cases {
        let (out, calls) = scripted(&[], |url| {
            command()
                .args(["--url", url])
                .args(args)
                .args(["vcf", unmarked.to_str().unwrap()])
                .envs(envs.iter().copied())
                .stdin(Stdio::null())
                .output()
        })
        .unwrap();
        assert!(calls.is_empty(), "an unmarked file must send no request");
        assert_eq!(out.status.code(), Some(2), "an unmarked file must exit 2");
        let err = text(out.stderr);
        assert!(
            err.contains("--assembly GRCh38"),
            "must say how to vouch for the file: {err}"
        );
    }
}

// Rule 1 of `docs/decisions/how-does-a-batch-keep-several-requests-going.md`,
// using the same precedence as batch_size.
#[test]
fn parallel_sources_and_limits() {
    let dir = TempDir::new("parallel").unwrap();
    let path = dir
        .write(
            "settings.toml",
            "parallel = 5\n[profiles.p]\nparallel = 3\n",
        )
        .unwrap();
    let file = path.to_str().unwrap();
    let profile = ["--config", file, "--profile", "p"];
    let env = [("HGVS_PARALLEL", "2")];
    for (args, vars, value, origin) in [
        (&[][..], &[][..], 4, "default"),
        (&profile[..2], &[], 5, "file"),
        (&profile, &[], 3, "profile"),
        (&profile, &env, 2, "environment"),
        (&["--parallel", "64"], &env, 64, "flag"),
    ] {
        assert_setting(
            &config_show_json(args, vars).unwrap(),
            "parallel",
            json!(value),
            origin,
        );
    }
    for bad in ["0", "65"] {
        assert!(
            !command()
                .args(["config", "show", "--parallel", bad])
                .output()
                .unwrap()
                .status
                .success(),
            "accepted parallel={bad}"
        );
    }
}

#[test]
fn config_subcommands_honor_documented_options_and_formats() {
    let dir = TempDir::new("config-opts").unwrap();

    // config show: --tsv, --format tsv, --allow-insecure-http, -q.
    let show_tsv = command()
        .args([
            "-q",
            "--allow-insecure-http",
            "--url",
            "http://internal.example",
            "--format",
            "tsv",
            "config",
            "show",
            "--assembly",
            "GRCh37",
            "--batch-size",
            "7",
            "--fields",
            "names,clinvar",
        ])
        .output()
        .unwrap();
    assert_eq!(show_tsv.status.code(), Some(0));
    assert!(show_tsv.stderr.is_empty());
    let tsv = text(show_tsv.stdout);
    let lines: Vec<_> = tsv.lines().collect();
    assert_eq!(
        lines,
        [
            "setting\tvalue\torigin",
            "config\t\tdefault",
            "profile\t\tdefault",
            "url\thttp://internal.example\tflag",
            "allow_insecure_http\ttrue\tflag",
            "assembly\tGRCh37\tflag",
            "batch_size\t7\tflag",
            "parallel\t4\tdefault",
            "format\ttsv\tflag",
            "fields\tnames|clinvar\tflag",
            "max_retries\t2\tdefault",
            "timeout_ms\t30000\tdefault",
        ],
        "config show --tsv mismatch:\n{tsv}"
    );

    // config path: --json, --tsv, --format, HGVS_FORMAT, -q, and invalid HGVS_FORMAT.
    let target = dir.path().join("custom.toml");
    let target_s = target.to_str().unwrap();
    let path_json = command()
        .args(["-q", "--json", "--config", target_s, "config", "path"])
        .output()
        .unwrap();
    assert_eq!(path_json.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&path_json.stdout).unwrap(),
        json!({"path": target_s})
    );
    let path_tsv = command()
        .args(["--config", target_s, "config", "path"])
        .env("HGVS_FORMAT", "tsv")
        .output()
        .unwrap();
    assert_eq!(path_tsv.status.code(), Some(0));
    assert_eq!(text(path_tsv.stdout), format!("path\n{target_s}\n"));
    let path_override = command()
        .args(["--format", "text", "--config", target_s, "config", "path"])
        .env("HGVS_FORMAT", "json")
        .output()
        .unwrap();
    assert_eq!(path_override.status.code(), Some(0));
    assert_eq!(text(path_override.stdout), format!("{target_s}\n"));
    let bad_env = command()
        .args(["config", "path"])
        .env("HGVS_FORMAT", "bogus")
        .output()
        .unwrap();
    assert_eq!(bad_env.status.code(), Some(5));

    check_config_init(&dir, &target);
}

fn check_config_init(dir: &TempDir, target: &std::path::Path) {
    let target_s = target.to_str().unwrap();
    // config init: --config, --json, --tsv, HGVS_FORMAT, -q, and structured refusal.
    let init_json = command()
        .args(["-q", "--json", "--config", target_s, "config", "init"])
        .output()
        .unwrap();
    assert_eq!(init_json.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&init_json.stdout).unwrap(),
        json!({"path": target_s})
    );
    assert!(target.is_file());
    assert_template_valid(&fs::read_to_string(target).unwrap());

    let dup_json = command()
        .args(["--json", "--config", target_s, "config", "init"])
        .output()
        .unwrap();
    assert_eq!(dup_json.status.code(), Some(5));
    assert!(dup_json.stdout.is_empty());
    let dup_err: Value = serde_json::from_slice(&dup_json.stderr).unwrap();
    assert_eq!(dup_err["error"]["code"], "invalid_config");

    let tsv_target = dir.path().join("second.toml");
    let tsv_target_s = tsv_target.to_str().unwrap();
    let init_tsv = command()
        .args(["--tsv", "config", "init"])
        .env("HGVS_CONFIG", tsv_target_s)
        .output()
        .unwrap();
    assert_eq!(init_tsv.status.code(), Some(0));
    assert_eq!(text(init_tsv.stdout), format!("path\n{tsv_target_s}\n"));
    assert_template_valid(&fs::read_to_string(&tsv_target).unwrap());
}

#[test]
fn profile_stays_on_one_line_in_both_displays() {
    let dir = TempDir::new("profile-lines").unwrap();
    let file = dir
        .write(
            "config.toml",
            "[profiles.\"a\\nurl\\tother\"]\nparallel = 3\n",
        )
        .unwrap();
    let args = [
        "--config",
        file.to_str().unwrap(),
        "--profile",
        "a\nurl\tother",
    ];
    let config = config_show_text(&args, &[]).unwrap();
    let shell = run_shell_raw(
        &[&args[..], &["shell", "--force-interactive"]].concat(),
        &[],
        ":show\n:quit\n",
    )
    .unwrap();
    let shell = String::from_utf8(shell.stderr).unwrap();
    let source = format!(
        "config          {} (flag)\nprofile         a url other (flag)\n",
        file.display()
    );
    let settings = "url             https://hgvs.sh (default)\n\
                    allow_insecure_http false (default)\n\
                    assembly        GRCh38 (default)\n\
                    batch_size      25 (default)\n\
                    parallel        3 (profile)\n";
    let format = "format          text (default)\n";
    let rest = "fields          names,clinvar (default)\n\
                max_retries     2 (default)\n\
                timeout_ms      30000 (default)\n";
    assert_eq!(config, format!("{source}{settings}{format}{rest}"));
    let banner = "hgvs shell: url=https://hgvs.sh assembly=GRCh38 fields=names,clinvar (:help for commands)\n";
    let prompt = "hgvs [GRCh38] > ";
    assert_eq!(
        shell,
        format!(
            "{banner}{prompt}{settings}verb            annotate (default)\n{format}{source}{rest}{prompt}"
        )
    );
    let tsv = config_show_text(&args, &[("HGVS_FORMAT", "tsv")]).unwrap();
    assert_eq!(
        tsv,
        format!(
            "setting\tvalue\torigin\nconfig\t{}\tflag\nprofile\ta url other\tflag\n\
        url\thttps://hgvs.sh\tdefault\nallow_insecure_http\tfalse\tdefault\nassembly\tGRCh38\tdefault\n\
        batch_size\t25\tdefault\nparallel\t3\tprofile\nformat\ttsv\tenvironment\nfields\tnames|clinvar\tdefault\n\
        max_retries\t2\tdefault\ntimeout_ms\t30000\tdefault\n",
            file.display()
        )
    );
    assert_setting(
        &config_show_json(&args, &[]).unwrap(),
        "profile",
        json!("a\nurl\tother"),
        "flag",
    );
}

const DEBUG_SENTINEL: &str = "invented-key-for-this-test";

fn assert_no_hostile_leak(label: &str, bad: &str, secrets: &[&str], where_name: &str, text: &str) {
    assert!(
        !text.contains(bad),
        "{label} ({where_name}) echoed address: {text}"
    );
    for secret in secrets {
        assert!(
            !text.contains(secret),
            "{label} ({where_name}) leaked {secret:?}: {text}"
        );
    }
}

fn assert_config_show_refuses_hostile_url(
    dir: &TempDir,
    idx: usize,
    label: &str,
    bad: &str,
    secrets: &[&str],
) {
    let run = |args: &[&str], envs: &[(&str, &str)]| {
        command()
            .args(args)
            .envs(envs.iter().copied())
            .output()
            .unwrap()
    };
    let cfg_path = dir.path().join(format!("bad-{idx}.toml"));
    fs::write(&cfg_path, format!("url = \"{bad}\"\n")).unwrap();
    let cfg_str = cfg_path.to_string_lossy().into_owned();
    let shows = [
        (
            "flag config show",
            2,
            run(&["--url", bad, "config", "show"], &[]),
        ),
        (
            "env config show",
            5,
            run(&["config", "show"], &[("HGVS_URL", bad)]),
        ),
        (
            "file config show",
            5,
            run(&["--config", &cfg_str, "config", "show"], &[]),
        ),
        (
            "file config show --json",
            5,
            run(&["--json", "--config", &cfg_str, "config", "show"], &[]),
        ),
        (
            "file config show --tsv",
            5,
            run(&["--tsv", "--config", &cfg_str, "config", "show"], &[]),
        ),
    ];
    for (where_name, expected_code, out) in &shows {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(*expected_code),
            "{label} ({where_name}) must fail with exit {expected_code}: stdout={stdout} stderr={stderr}",
        );
        assert!(
            stderr.contains("invalid_url"),
            "{label} ({where_name}) must report invalid_url: {stderr}"
        );
        assert_no_hostile_leak(label, bad, secrets, where_name, &stdout);
        assert_no_hostile_leak(label, bad, secrets, where_name, &stderr);
    }
}

#[test]
fn hostile_urls_are_refused_and_never_printed() {
    use hgvs_sh::{Client, ClientOptions};

    let pw = "SecretPass7c3d";
    let half_a = "SecretP";
    let half_b = "Pass7c3d";
    let cases = [
        ("query before @", format!("https://user:{pw}?rest@host")),
        ("fragment before @", format!("https://user:{pw}#rest@host")),
        (
            "slash in password",
            format!("https://user:{half_a}/{half_b}@host"),
        ),
        ("non-numeric port", format!("https://user:{pw}")),
        ("no scheme with @", format!("user:{pw}@host")),
        ("at in path", format!("https://example.com/{pw}@host")),
        ("empty port", "https://example.com:".to_owned()),
        ("word port", "https://example.com:abc".to_owned()),
        ("ipv6 word port", "https://[::1]:abc".to_owned()),
    ];
    let secrets = [pw, half_a, half_b, "user:"];
    let dir = TempDir::new("hostile-urls").unwrap();

    for (idx, (label, bad)) in cases.iter().enumerate() {
        let opts = ClientOptions {
            url: Some(bad.clone()),
            ..ClientOptions::default()
        };
        let opts_dbg = format!("{opts:?}");
        assert!(
            opts_dbg.contains("url: Some(\"<redacted>\")"),
            "{label}: ClientOptions Debug did not replace whole address: {opts_dbg}"
        );
        assert_no_hostile_leak(label, bad, &secrets, "ClientOptions Debug", &opts_dbg);

        let mut settings = ClientOptions {
            url: Some("http://127.0.0.1:1".to_owned()),
            ..ClientOptions::default()
        }
        .resolve()
        .unwrap();
        settings.url.clone_from(bad);
        let settings_dbg = format!("{settings:?}");
        assert!(
            settings_dbg.contains("url: \"<redacted>\""),
            "{label}: ResolvedSettings Debug did not replace whole address: {settings_dbg}"
        );
        assert_no_hostile_leak(
            label,
            bad,
            &secrets,
            "ResolvedSettings Debug",
            &settings_dbg,
        );

        let client_err =
            Client::new(bad).expect_err(&format!("{label}: Client::new must refuse {bad}"));
        assert_eq!(client_err.code(), "invalid_url", "{label}: {client_err}");
        let resolve_err = opts
            .clone()
            .resolve()
            .expect_err(&format!("{label}: resolve must refuse {bad}"));
        assert_eq!(resolve_err.code(), "invalid_url", "{label}: {resolve_err}");
        let insecure_err = ClientOptions {
            url: Some(bad.clone()),
            allow_insecure_http: Some(true),
            ..ClientOptions::default()
        }
        .resolve()
        .expect_err(&format!(
            "{label}: resolve with allow_insecure_http must refuse {bad}"
        ));
        assert_eq!(
            insecure_err.code(),
            "invalid_url",
            "{label}: {insecure_err}"
        );

        assert_config_show_refuses_hostile_url(&dir, idx, label, bad, &secrets);
        for (where_name, text) in [
            ("Client::new Debug", format!("{client_err:?}")),
            ("Client::new Display", format!("{client_err}")),
            ("resolve Debug", format!("{resolve_err:?}")),
            ("resolve Display", format!("{resolve_err}")),
        ] {
            assert_no_hostile_leak(label, bad, &secrets, where_name, &text);
        }
    }
}

#[test]
fn debug_never_prints_keys() {
    use hgvs_sh::{Client, ClientOptions};

    let with_creds = format!(
        "https://user:{DEBUG_SENTINEL}@example.com/api?token={DEBUG_SENTINEL}#frag={DEBUG_SENTINEL}"
    );
    let opts = ClientOptions {
        url: Some(with_creds.clone()),
        api_key: Some(DEBUG_SENTINEL.to_owned()),
        ..ClientOptions::default()
    };
    let shown_opts = format!("{opts:?}");
    assert!(
        !shown_opts.contains(DEBUG_SENTINEL),
        "ClientOptions Debug leaked key: {shown_opts}"
    );
    assert!(
        shown_opts.contains("api_key: \"set\""),
        "ClientOptions Debug should show api_key as set: {shown_opts}"
    );
    let shown_default = format!("{:?}", ClientOptions::default());
    assert!(
        shown_default.contains("api_key: \"not set\""),
        "ClientOptions Debug should show api_key as not set: {shown_default}"
    );
    let query_only = ClientOptions {
        url: Some(format!("https://example.com/api?token={DEBUG_SENTINEL}")),
        ..ClientOptions::default()
    };
    assert!(
        !format!("{query_only:?}").contains(DEBUG_SENTINEL),
        "ClientOptions Debug leaked query token: {query_only:?}"
    );

    let mut settings = ClientOptions {
        url: Some("http://127.0.0.1:1".to_owned()),
        ..ClientOptions::default()
    }
    .resolve()
    .unwrap();
    let client = settings.build_client().unwrap();
    assert!(!format!("{client:?}").contains(DEBUG_SENTINEL));
    settings.url = with_creds.clone();
    assert!(
        !format!("{settings:?}").contains(DEBUG_SENTINEL),
        "ResolvedSettings Debug leaked URL credentials: {settings:?}"
    );

    let key_err = ClientOptions {
        api_key: Some(DEBUG_SENTINEL.to_owned()),
        ..ClientOptions::default()
    }
    .resolve_with_format_origin(None)
    .unwrap_err();
    let url_err = ClientOptions {
        url: Some(with_creds.clone()),
        ..ClientOptions::default()
    }
    .resolve_with_format_origin(None)
    .unwrap_err();
    let client_err = Client::new(&with_creds).unwrap_err();
    let dir = TempDir::new("debug-redaction").unwrap();
    let key_cfg = dir.path().join("key.toml");
    fs::write(&key_cfg, format!("api_key = \"{DEBUG_SENTINEL}\"\n")).unwrap();
    let cfg_key_err = ClientOptions {
        config: Some(key_cfg),
        ..ClientOptions::default()
    }
    .resolve_with_format_origin(None)
    .unwrap_err();
    let broken_cfg = dir.path().join("broken.toml");
    fs::write(&broken_cfg, format!("url = \"{DEBUG_SENTINEL}\n")).unwrap();
    let cfg_syntax_err = ClientOptions {
        config: Some(broken_cfg),
        ..ClientOptions::default()
    }
    .resolve_with_format_origin(None)
    .unwrap_err();
    for (label, text) in [
        ("SettingFailure(key) Debug", format!("{key_err:?}")),
        ("Failure(key) Display", format!("{}", key_err.failure)),
        ("SettingFailure(url) Debug", format!("{url_err:?}")),
        ("Failure(url) Display", format!("{}", url_err.failure)),
        ("Client::new Failure Debug", format!("{client_err:?}")),
        ("Client::new Failure Display", format!("{client_err}")),
        ("config unknown key Debug", format!("{cfg_key_err:?}")),
        ("config syntax error Debug", format!("{cfg_syntax_err:?}")),
    ] {
        assert!(
            !text.contains(DEBUG_SENTINEL),
            "{label} leaked sentinel: {text}"
        );
    }
}

#[test]
fn debug_never_prints_file_contents() {
    use hgvs_sh::{table, vcf};

    let csv = format!("Patient,Gene,cDNA\n{DEBUG_SENTINEL},KRAS,c.34G>A\n");
    let sheet = table::Sheet::read(csv.clone().into_bytes(), b',').unwrap();
    let finished = table::Finished {
        bytes: csv.into_bytes(),
        tally: table::Tally::default(),
    };
    let mut header = vcf::Header::default();
    for (line_no, line) in [
        "##fileformat=VCFv4.2".to_owned(),
        format!("##PEDIGREE=<Child={DEBUG_SENTINEL},Father=DAD,Mother=MUM>"),
        format!(
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\t{DEBUG_SENTINEL}\tDAD\tMUM"
        ),
    ]
    .iter()
    .enumerate()
    {
        header.read(line, line_no + 1).unwrap();
    }
    let vcf_line = format!(
        "chr7\t140753336\t{DEBUG_SENTINEL}\tA\tT\t50\tPASS\tNOTE={DEBUG_SENTINEL}\tGT:NOTE\t0/1:{DEBUG_SENTINEL}"
    );
    let row = vcf::Row::parse(&vcf_line, 1).unwrap();
    let sample = row.sample(0);
    let ped = vcf::Ped::parse(&format!("FAM {DEBUG_SENTINEL} DAD MUM 1 2\n")).unwrap();
    let people = vcf::People::find(&header, Some(&ped), &vcf::Roles::default()).unwrap();

    for (label, text) in [
        ("table::Sheet", format!("{sheet:?}")),
        ("table::Finished", format!("{finished:?}")),
        ("vcf::Header", format!("{header:?}")),
        ("vcf::Row", format!("{row:?}")),
        ("vcf::Sample", format!("{sample:?}")),
        ("vcf::Ped", format!("{ped:?}")),
        ("vcf::People", format!("{people:?}")),
    ] {
        assert!(
            !text.contains(DEBUG_SENTINEL),
            "{label} Debug leaked file content: {text}"
        );
    }
}

#[test]
fn new_source_in_a_profile_is_checked_at_the_chosen_service() {
    let dir = TempDir::new("new-source").unwrap();
    let cfg = dir
        .write(
            "config.toml",
            "[profiles.study]\nfields = [\"newsource\"]\n",
        )
        .unwrap();
    let reply = json!({"input":GENOMIC,"status":"ok","assembly":"GRCh38","hgvs_g":GENOMIC,
        "newsource":{"status":"nothing_found"},"releases":{"newsource":"June"}});
    let (out, calls) = hgvs_loopback::serve(
        |call| {
            let body = if call.path == "/info" {
                json!({"fields":{"newsource":"Evidence"}})
            } else {
                reply.clone()
            };
            (200, body.to_string(), vec![])
        },
        |url| {
            command()
                .env("HGVS_URL", url)
                .env("HGVS_CONFIG", &cfg)
                .args(["--profile", "study", "--json", "annotate", GENOMIC])
                .output()
        },
    )
    .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].path, "/info");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap()["fields"],
        json!(["newsource"])
    );
}
