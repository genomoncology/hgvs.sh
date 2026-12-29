//! Outside-in tests for `--tsv`, `--format`, `HGVS_FORMAT` and table output across commands.

use super::command;
use hgvs_loopback::{replay, scripted};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const PARSE_GENOMIC: &str = include_str!("../../../../conformance/parse/genomic.json");
const PARSE_PROTEIN: &str = include_str!("../../../../conformance/parse/protein.json");
const VALIDATE_MISMATCH: &str = include_str!("../../../../conformance/validate/mismatch.json");
const TRANSCRIPTS_OVERLAP: &str = include_str!("../../../../conformance/transcripts/overlap.json");
const MAP_TO_TX: &str = include_str!("../../../../conformance/map/to-transcript.json");
const MAP_TO_GENOME: &str = include_str!("../../../../conformance/map/to-genome.json");
const MAP_PROTEIN: &str = include_str!("../../../../conformance/map/protein.json");

const G1: &str = "NC_000001.11:g.942934A>T";
const G2: &str = "NC_000007.14:g.140753336A>T";
const C1: &str = "NM_004333.6:c.1799T>A";
const P1: &str = "NP_004324.2:p.(V600E)";
const BAD: &str = "NC_000001.11:g.0G>T";

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hgvs-cli-table-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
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

fn parse_tsv(stdout: &[u8]) -> Vec<Vec<String>> {
    let text = String::from_utf8(stdout.to_vec()).expect("TSV stdout must be valid UTF-8");
    assert!(
        text.ends_with('\n'),
        "TSV stdout must end with newline: {text:?}"
    );
    assert!(
        !text.contains('\x1b'),
        "TSV stdout must never contain ANSI escapes: {text:?}"
    );
    let rows: Vec<Vec<String>> = text
        .lines()
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect();
    assert!(!rows.is_empty(), "TSV output must include header line");
    let width = rows[0].len();
    for (idx, row) in rows.iter().enumerate() {
        assert_eq!(
            row.len(),
            width,
            "row {idx} column count mismatch against header {:?}: {:?}",
            rows[0],
            row
        );
    }
    rows
}

fn fixture(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn run_batch(args: &[&str], body: &str) -> Output {
    let (out, calls) = scripted(&[(200, body)], |url| {
        command().args(["--url", url]).args(args).output()
    })
    .unwrap();
    assert_eq!(calls.len(), 1, "expected one batch request for {args:?}");
    out
}

#[test]
fn format_flags_conflicts_and_dropped_plain() {
    let reply = PARSE_GENOMIC;
    for args in [
        &["--tsv", "parse", G1][..],
        &["--format", "tsv", "parse", G1],
        &["--tsv", "--format", "tsv", "parse", G1],
        &["parse", G1, "--tsv"],
    ] {
        let mut cmd = command();
        cmd.args(args);
        let (out, calls) = replay(&mut cmd, 200, reply).unwrap();
        assert_eq!(calls.len(), 1, "expected one request for {args:?}");
        assert_eq!(out.status.code(), Some(0), "failed for {args:?}");
        assert!(out.stderr.is_empty(), "unexpected stderr for {args:?}");
        let rows = parse_tsv(&out.stdout);
        assert_eq!(rows.len(), 2, "expected header + 1 row for {args:?}");
        assert_eq!(rows[0][0], "input", "first column must be input");
        assert_eq!(rows[1][1], "ok", "status cell must be ok");
    }

    let mut same_json = command();
    same_json.args(["--json", "--format", "json", "parse", G1]);
    let (out, calls) = replay(&mut same_json, 200, reply).unwrap();
    assert_eq!(calls.len(), 1, "same format repeated should succeed");
    assert_eq!(out.status.code(), Some(0), "--json --format json failed");
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["hgvs"], G1, "wrong json spelling");

    for bad_args in [
        &["--json", "--tsv", "parse", G1][..],
        &["--format", "text", "--json", "parse", G1],
        &["--format", "text", "--tsv", "parse", G1],
        &["--format", "json", "--tsv", "parse", G1],
        &["--format", "tsv", "--json", "parse", G1],
        &["--format", "json", "--format", "tsv", "parse", G1],
        &["--plain", "parse", G1],
        &["--format", "csv", "parse", G1],
    ] {
        let (out, calls) = scripted(&[], |url| {
            command().args(["--url", url]).args(bad_args).output()
        })
        .unwrap();
        assert!(
            calls.is_empty(),
            "conflicting or unknown format must not call server: {bad_args:?}"
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected usage error exit 2 for {bad_args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stdout.is_empty(),
            "usage error must not write stdout for {bad_args:?}"
        );
    }
}

#[test]
fn format_settings_precedence_and_config_show() {
    let dir = TempDir::new("format-ladder").unwrap();
    let cfg = dir
        .write(
            "config.toml",
            "format = \"tsv\"\n[profiles.json_prof]\nformat = \"json\"\n",
        )
        .unwrap();
    let cfg_s = cfg.to_str().unwrap();

    // Flag > env > profile > file > default
    let show_flag = command()
        .args([
            "--config",
            cfg_s,
            "--profile",
            "json_prof",
            "--format",
            "text",
            "config",
            "show",
        ])
        .env("HGVS_FORMAT", "tsv")
        .output()
        .unwrap();
    assert_eq!(show_flag.status.code(), Some(0), "config show flag failed");
    let flag_text = String::from_utf8(show_flag.stdout).unwrap();
    assert!(
        flag_text.contains("format          text (flag)"),
        "expected format text (flag), got:\n{flag_text}"
    );

    let show_env = command()
        .args([
            "--config",
            cfg_s,
            "--profile",
            "json_prof",
            "config",
            "show",
        ])
        .env("HGVS_FORMAT", "tsv")
        .output()
        .unwrap();
    assert_eq!(show_env.status.code(), Some(0), "config show env failed");
    let env_rows = parse_tsv(&show_env.stdout);
    assert_eq!(env_rows[0], ["setting", "value", "origin"]);
    assert!(
        env_rows
            .iter()
            .any(|r| r == &["format", "tsv", "environment"]),
        "expected format tsv environment in TSV config show: {env_rows:?}"
    );

    let show_profile = command()
        .args([
            "--config",
            cfg_s,
            "--profile",
            "json_prof",
            "config",
            "show",
        ])
        .output()
        .unwrap();
    assert_eq!(
        show_profile.status.code(),
        Some(0),
        "config show profile failed"
    );
    let profile_json: Value = serde_json::from_slice(&show_profile.stdout).unwrap();
    assert_eq!(
        profile_json["format"],
        json!({"value": "json", "origin": "profile"}),
        "expected profile format in config show JSON: {profile_json}"
    );

    let show_file = command()
        .args(["--config", cfg_s, "config", "show"])
        .output()
        .unwrap();
    assert_eq!(show_file.status.code(), Some(0), "config show file failed");
    let file_rows = parse_tsv(&show_file.stdout);
    assert!(
        file_rows.iter().any(|r| r == &["format", "tsv", "file"]),
        "expected format tsv file in config show: {file_rows:?}"
    );

    let show_default = command()
        .args(["--json", "config", "show"])
        .output()
        .unwrap();
    let default_json: Value = serde_json::from_slice(&show_default.stdout).unwrap();
    assert_eq!(
        default_json["format"],
        json!({"value": "json", "origin": "flag"}),
        "expected flag json in config show"
    );

    let show_default_text = command().args(["config", "show"]).output().unwrap();
    let default_text = String::from_utf8(show_default_text.stdout).unwrap();
    assert!(
        default_text.contains("format          text (default)"),
        "expected default format in config show:\n{default_text}"
    );
}

#[test]
fn format_invalid_values_and_config_init_template() {
    let dir = TempDir::new("format-invalid").unwrap();
    let bad_env = command()
        .env("HGVS_FORMAT", "xml")
        .args(["config", "show"])
        .output()
        .unwrap();
    assert_eq!(
        bad_env.status.code(),
        Some(5),
        "invalid HGVS_FORMAT must exit 5"
    );
    assert!(
        bad_env.stdout.is_empty(),
        "invalid HGVS_FORMAT must stay off stdout"
    );

    let bad_cfg = dir.write("bad.toml", "format = \"yaml\"\n").unwrap();
    let bad_file = command()
        .args(["--config", bad_cfg.to_str().unwrap(), "config", "show"])
        .output()
        .unwrap();
    assert_eq!(
        bad_file.status.code(),
        Some(5),
        "invalid format in config file must exit 5"
    );

    let xdg = dir.0.join("xdg");
    let init = command()
        .env("XDG_CONFIG_HOME", xdg.to_str().unwrap())
        .args(["config", "init"])
        .output()
        .unwrap();
    assert_eq!(init.status.code(), Some(0), "config init failed");
    let template = fs::read_to_string(xdg.join("hgvs/config.toml")).unwrap();
    assert!(
        template.contains("# format = "),
        "config init template must document format:\n{template}"
    );

    // config path, config init, and filter-fields must also reject invalid HGVS_FORMAT.
    let init_dir = TempDir::new("format-invalid-init").unwrap();
    let init_xdg = init_dir.0.join("xdg");
    for args in [
        &["config", "path"][..],
        &["config", "init"],
        &["filter-fields"],
    ] {
        let out = command()
            .env("HGVS_FORMAT", "xml")
            .env("XDG_CONFIG_HOME", init_xdg.to_str().unwrap())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(5),
            "invalid HGVS_FORMAT for {args:?} must exit 5, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stdout.is_empty(),
            "invalid HGVS_FORMAT for {args:?} must stay off stdout"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("HGVS_FORMAT"),
            "invalid HGVS_FORMAT for {args:?} must name HGVS_FORMAT on stderr"
        );
    }
    assert!(
        !init_xdg.join("hgvs/config.toml").exists(),
        "config init with invalid HGVS_FORMAT must not create the file"
    );
}

#[test]
fn resolve_with_env_ignores_invalid_hgvs_format() {
    if std::env::var_os("HGVS_FORMAT").is_some() {
        let resolved = hgvs_sh::ClientOptions::default()
            .resolve_with_env()
            .expect("resolve_with_env must ignore HGVS_FORMAT");
        assert_eq!(resolved.format, hgvs_sh::OutputFormat::Text);
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args([
            "--exact",
            "table::resolve_with_env_ignores_invalid_hgvs_format",
        ])
        .env_clear()
        .env("HGVS_FORMAT", "xml")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "resolve_with_env failed with HGVS_FORMAT=xml:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn tsv_parse_good_refused_and_repeated() {
    let g_res = fixture(PARSE_GENOMIC);
    let p_res = fixture(PARSE_PROTEIN);
    let body = super::chunk(&[
        g_res.clone(),
        super::refusal_row(BAD, "invalid_input", "Bad\tline\nbreak\r\nhere"),
        p_res,
        g_res,
    ])
    .to_string();

    let out = run_batch(&["--tsv", "parse", G1, BAD, P1, G1], &body);
    assert_eq!(out.status.code(), Some(0), "tsv parse batch should exit 0");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 1}),
        "tsv batch stderr must match JSON mode"
    );
    let rows = parse_tsv(&out.stdout);
    assert_eq!(
        rows[0],
        [
            "input",
            "status",
            "syntax",
            "hgvs",
            "accession",
            "molecule",
            "location",
            "edit",
            "predicted",
            "error_code",
            "error_message",
        ],
        "wrong parse TSV header"
    );
    assert_eq!(rows.len(), 5, "expected header + 4 rows");
    assert_eq!(rows[1][0], G1);
    assert_eq!(rows[1][1], "ok");
    assert_eq!(rows[1][2], "hgvs.g");
    assert_eq!(rows[1][3], G1);
    assert_eq!(rows[1][4], "NC_000001.11");
    assert_eq!(rows[1][5], "genomic");
    assert!(
        rows[1][6].contains("942934"),
        "location missing: {}",
        rows[1][6]
    );
    assert!(rows[1][7].contains("substitution"), "edit missing");
    assert_eq!(rows[1][8], "false");
    assert_eq!(rows[1][9], "");
    assert_eq!(rows[1][10], "");

    // Refused row keeps input, empty reply cells, sanitized error message
    assert_eq!(rows[2][0], BAD);
    assert_eq!(rows[2][1], "error");
    for (col, cell) in rows[2].iter().enumerate().take(9).skip(2) {
        assert_eq!(cell, "", "refused row col {col} must be empty");
    }
    assert_eq!(rows[2][9], "invalid_input");
    assert_eq!(
        rows[2][10], "Bad line break here",
        "tabs and line breaks must become spaces"
    );

    // Protein parse has empty location cell
    assert_eq!(rows[3][0], P1);
    assert_eq!(rows[3][3], "NP_004324.2:p.(Val600Glu)");
    assert_eq!(rows[3][6], "", "protein location must be empty cell");
    assert_eq!(rows[3][8], "true");

    // Repeated input stays in order
    assert_eq!(rows[4], rows[1], "repeated input must keep its row");

    // --fail-on-item-error exits 1 in TSV mode just like JSON mode
    let strict = run_batch(
        &["--tsv", "parse", "--fail-on-item-error", G1, BAD, P1, G1],
        &body,
    );
    assert_eq!(
        strict.status.code(),
        Some(1),
        "strict TSV batch with refusal must exit 1"
    );
}

#[test]
fn tsv_validate_good_negative_unchecked_refused_and_repeated() {
    let valid_row = json!({
        "status":"ok",
        "input": G1,
        "assembly": "GRCh38",
        "valid": true,
        "syntax_ok": true,
        "reference_ok": true,
        "issues": []
    });
    let body = super::chunk(&[
        valid_row.clone(),
        fixture(VALIDATE_MISMATCH),
        super::refusal_row(BAD, "unsupported_syntax", "Unsupported\tnotation"),
        valid_row,
    ])
    .to_string();

    let out = run_batch(&["--tsv", "validate", G1, G1, BAD, G1], &body);
    assert_eq!(out.status.code(), Some(0), "tsv validate batch exit code");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 1})
    );
    let rows = parse_tsv(&out.stdout);
    assert_eq!(
        rows[0],
        [
            "input",
            "status",
            "assembly",
            "valid",
            "syntax_ok",
            "reference_ok",
            "issues",
            "expected_ref",
            "observed_ref",
            "error_code",
            "error_message",
            "note",
        ]
    );
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows[1],
        [
            G1, "ok", "GRCh38", "true", "true", "true", "", "", "", "", "", ""
        ]
    );
    assert_eq!(rows[2][3], "false");
    assert_eq!(rows[2][5], "false");
    assert!(
        rows[2][6].contains("reference_mismatch"),
        "issues cell missing code: {}",
        rows[2][6]
    );
    assert_eq!(rows[2][7], "A");
    assert_eq!(rows[2][8], "G");
    assert_eq!(rows[3][1], "error");
    assert_eq!(rows[3][9], "unsupported_syntax");
    assert_eq!(rows[3][10], "Unsupported notation");
    assert_eq!(rows[4], rows[1]);

    // Single negative validation in TSV mode prints header + row and exits 1 (like JSON mode)
    let mut cmd = command();
    cmd.args(["--tsv", "validate", G1]);
    let (neg_out, _) = replay(&mut cmd, 200, VALIDATE_MISMATCH).unwrap();
    assert_eq!(
        neg_out.status.code(),
        Some(1),
        "single negative validate TSV must exit 1"
    );
    assert!(neg_out.stderr.is_empty(), "negative check is not an error");
    assert_eq!(parse_tsv(&neg_out.stdout).len(), 2);

    // --no-check-ref leaves reference_ok cell empty
    let unchecked = json!({
        "status": "ok",
        "input": G1,
        "assembly": "GRCh38",
        "valid": true,
        "syntax_ok": true,
        "reference_ok": null,
        "issues": []
    })
    .to_string();
    let mut unchecked_cmd = command();
    unchecked_cmd.args(["--tsv", "validate", "--no-check-ref", G1]);
    let (unchecked_out, _) = replay(&mut unchecked_cmd, 200, &unchecked).unwrap();
    assert_eq!(unchecked_out.status.code(), Some(0));
    let urows = parse_tsv(&unchecked_out.stdout);
    assert_eq!(urows[1][5], "", "unchecked reference_ok must be empty");
}

#[test]
fn tsv_normalize_good_refused_and_repeated() {
    let norm = json!({
        "status":"ok",
        "input": G2,
        "assembly": "GRCh38",
        "hgvs_g": G2,
        "shift": "3prime",
        "allele_key": {"chrom": "7", "pos": 140753336, "ref": "A", "alt": "T"},
        "edit_kind": "sub",
        "moved_by": 0,
        "left_bound": 140753336,
        "right_bound": 140753336
    });
    let body = super::chunk(&[
        norm.clone(),
        super::refusal_row(BAD, "invalid_input", "Invalid position"),
        norm,
    ])
    .to_string();

    let out = run_batch(&["--tsv", "normalize", G2, BAD, G2], &body);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 1})
    );
    let rows = parse_tsv(&out.stdout);
    assert_eq!(
        rows[0],
        [
            "input",
            "status",
            "assembly",
            "hgvs_g",
            "shift",
            "allele_key.chrom",
            "allele_key.pos",
            "allele_key.ref",
            "allele_key.alt",
            "edit_kind",
            "moved_by",
            "left_bound",
            "right_bound",
            "error_code",
            "error_message",
            "note",
        ]
    );
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows[1],
        [
            G2,
            "ok",
            "GRCh38",
            G2,
            "3prime",
            "7",
            "140753336",
            "A",
            "T",
            "sub",
            "0",
            "140753336",
            "140753336",
            "",
            "",
            "",
        ]
    );
    assert_eq!(rows[2][0], BAD);
    assert_eq!(rows[2][1], "error");
    assert_eq!(rows[2][13], "invalid_input");
    assert_eq!(rows[3], rows[1]);
}

#[test]
fn tsv_transcripts_multi_hit_empty_refused_and_repeated() {
    let mut overlap = fixture(TRANSCRIPTS_OVERLAP);
    let tx_input = overlap["input"].as_str().unwrap().to_owned();
    // Synthetic third placement checks that a row refusal stays with that name.
    overlap["names"].as_array_mut().unwrap().push(json!({
        "transcript": "NM_001304360.3",
        "gene": "CFAP74",
        "strand": "-",
        "catalog": "refseq",
        "canonical": false,
        "error": {"code": "not_found", "message": "Off\texon"}
    }));
    overlap["names_available"] = json!(3);
    let empty = json!({
        "status":"ok", "input": G2, "hgvs_g":G2, "assembly":"GRCh38",
        "canonical_set":"mane", "releases":{"names":"2026-12-23"},
        "names":[], "names_available":0
    });
    let body = super::chunk(&[
        overlap.clone(),
        empty,
        super::refusal_row(BAD, "invalid_input", "Bad coord"),
        overlap,
    ])
    .to_string();

    let out = run_batch(
        &["--tsv", "transcripts", &tx_input, G2, BAD, &tx_input],
        &body,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 1})
    );
    let rows = parse_tsv(&out.stdout);
    let header = FULL_ANNOTATE_TSV_HEADER
        .iter()
        .copied()
        .filter(|key| !key.starts_with("clinvar."))
        .collect::<Vec<_>>();
    assert_eq!(rows[0], header);
    assert_eq!(rows.len(), 9, "unexpected transcript TSV row count");
    assert_eq!(rows[2][5], "NM_001304360.1");
    assert_eq!(rows[2][13], "NM_001304360.1:c.-20+3701G>A");
    assert_eq!(rows[2][16], "intron");
    assert_eq!(rows[2][17], "1");
    assert_eq!(rows[2][18], "38");
    assert_eq!(rows[1][5], "NM_001304360.2");
    assert_eq!(rows[1][9], "true");
    assert_eq!(rows[1][10], "mane_select");
    assert_eq!(rows[1][11], "ENST00000682832.2");
    assert_eq!(rows[3][1], "ok");
    assert_eq!(rows[3][13], "");
    assert_eq!(rows[3][19], "not_found");
    assert_eq!(rows[3][20], "Off exon");
    assert_eq!(rows[3][25], "");
    assert_eq!(rows[4][0], G2);
    assert_eq!(rows[4][1], "ok");
    assert_eq!(rows[4][21], "0");
    assert_eq!(rows[4][26], "names=2026-12-23");
    for col in (5..21).chain([22, 23, 24, 25, 27, 28]) {
        assert_eq!(rows[4][col], "", "empty-hit row col {col} must be empty");
    }
    assert_eq!(rows[5][0], BAD);
    assert_eq!(rows[5][1], "error");
    assert_eq!(rows[5][27], "invalid_input");
    assert_eq!(rows[5][28], "Bad coord");
    // Repeated input keeps all 3 hit rows
    assert_eq!(rows[6], rows[1]);
    assert_eq!(rows[7], rows[2]);
    assert_eq!(rows[8], rows[3]);
}

#[test]
fn tsv_g_to_c_c_to_g_and_c_to_p_good_refused_and_repeated() {
    // g-to-c
    let g_to_c = fixture(MAP_TO_TX);
    let g_to_c_body = super::chunk(&[
        g_to_c.clone(),
        super::refusal_row(BAD, "ambiguous_transcript", "Pick one"),
        g_to_c,
    ])
    .to_string();
    let out = run_batch(&["--tsv", "g-to-c", G2, BAD, G2], &g_to_c_body);
    assert_eq!(out.status.code(), Some(0));
    let rows = parse_tsv(&out.stdout);
    assert_eq!(
        rows[0],
        [
            "input",
            "status",
            "assembly",
            "canonical_set",
            "hgvs_g",
            "transcript",
            "catalog",
            "gene",
            "strand",
            "canonical",
            "label",
            "mane_ensembl",
            "chosen_version",
            "hgvs_c",
            "location.region",
            "location.number",
            "location.total",
            "releases",
            "error_code",
            "error_message",
            "note",
        ]
    );
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1][13], C1);
    assert_eq!(rows[1][11], "ENST00000646891.2");
    assert_eq!(rows[1][17], "names=2026-12-23");
    assert_eq!(rows[2][1], "error");
    assert_eq!(rows[2][18], "ambiguous_transcript");
    assert_eq!(rows[3], rows[1]);

    // c-to-g
    let c_to_g = fixture(MAP_TO_GENOME);
    let c_to_g_body = super::chunk(&[
        c_to_g.clone(),
        super::refusal_row(BAD, "not_found", "Unknown transcript"),
        c_to_g,
    ])
    .to_string();
    let out = run_batch(&["--tsv", "c-to-g", C1, BAD, C1], &c_to_g_body);
    assert_eq!(out.status.code(), Some(0));
    let rows = parse_tsv(&out.stdout);
    assert_eq!(
        rows[0],
        [
            "input",
            "status",
            "assembly",
            "releases",
            "hgvs_g",
            "allele_key.chrom",
            "allele_key.pos",
            "allele_key.ref",
            "allele_key.alt",
            "error_code",
            "error_message",
            "note",
        ]
    );
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1][4], G2);
    assert_eq!(rows[1][5], "7");
    assert_eq!(rows[2][1], "error");
    assert_eq!(rows[2][9], "not_found");
    assert_eq!(rows[3], rows[1]);
}

#[test]
fn tsv_c_to_p_good_refused_and_repeated() {
    let mut c_to_p = fixture(MAP_PROTEIN);
    c_to_p["so_terms"] = json!(["SO:0001583", "SO:0001619"]);
    let c_to_p_body = super::chunk(&[
        c_to_p.clone(),
        super::refusal_row(BAD, "reference_mismatch", "Mismatch"),
        c_to_p,
    ])
    .to_string();
    let out = run_batch(&["--tsv", "c-to-p", C1, BAD, C1], &c_to_p_body);
    assert_eq!(out.status.code(), Some(0));
    let rows = parse_tsv(&out.stdout);
    assert_eq!(
        rows[0],
        [
            "input",
            "status",
            "assembly",
            "releases",
            "transcript",
            "protein.prediction",
            "protein.hgvs_p",
            "consequence",
            "so_terms",
            "codon",
            "location.region",
            "location.number",
            "location.total",
            "error_code",
            "error_message",
            "note",
        ]
    );
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1][5], "known");
    assert_eq!(rows[1][6], "NP_004324.2:p.(Val600Glu)");
    assert_eq!(
        rows[1][8], "SO:0001583|SO:0001619",
        "multiple so_terms must join with |"
    );
    assert_eq!(&rows[1][10..13], ["exon", "15", "18"]);
    assert_eq!(rows[2][1], "error");
    assert_eq!(rows[2][13], "reference_mismatch");
    assert_eq!(rows[3], rows[1]);
}

const FULL_ANNOTATE_TSV_HEADER: &[&str] = &[
    "input",
    "status",
    "assembly",
    "canonical_set",
    "hgvs_g",
    "transcript",
    "catalog",
    "gene",
    "strand",
    "canonical",
    "label",
    "mane_ensembl",
    "chosen_version",
    "hgvs_c",
    "protein.prediction",
    "protein.hgvs_p",
    "location.region",
    "location.number",
    "location.total",
    "name.error_code",
    "name.error_message",
    "names_available",
    "genes_without_canonical",
    "consequence",
    "so_terms",
    "clinvar.status",
    "clinvar.records.variant_id",
    "clinvar.records.classifications",
    "clinvar.records.classifications.review_status",
    "clinvar.records.classifications.statements",
    "note",
    "releases",
    "error_code",
    "error_message",
];

const CLINVAR_ONLY_TSV_HEADER: &[&str] = &[
    "input",
    "status",
    "assembly",
    "canonical_set",
    "hgvs_g",
    "clinvar.status",
    "clinvar.records.variant_id",
    "clinvar.records.classifications",
    "clinvar.records.classifications.review_status",
    "clinvar.records.classifications.statements",
    "note",
    "releases",
    "error_code",
    "error_message",
];

#[test]
fn tsv_annotate_emits_one_row_per_name_and_sanitizes_cells() {
    let good = json!({
        "status": "ok",
        "input": C1,
        "hgvs_g": G2,
        "names": [{
            "transcript": "NM_004333.6",
            "catalog": "refseq",
            "gene": "BRAF",
            "strand": "-",
            "canonical": true,
            "label": "mane_select",
            "mane_ensembl": "ENST00000646891.2",
            "chosen_version": "NM_004333.7",
            "hgvs_c": C1,
            "protein": {"prediction": "known", "hgvs_p": "NP_004324.2:p.(Val600Glu)"},
            "consequence": "missense\tA",
            "so_terms": ["SO:0001583", "SO:0001630"],
            "location": {"region": "exon", "number": 15, "total": 18}
        }],
        "names_available": 17,
        "clinvar": {
            "records": [
                {"variant_id": 120, "classifications": [
                    {"kind": "germline", "text": "Pathogenic\tA", "review_status": "criteria\tprovided"},
                    {"kind": "oncogenicity", "text": null}
                ]},
                {"variant_id": 121, "classifications": [
                    {"kind": "germline", "text": "Likely\npathogenic", "review_status": "no assertion"}
                ]}
            ]
        }
    });
    let absent_and_empty = json!({
        "status": "ok",
        "input": G2,
        "hgvs_g": G2,
        "names": [{
            "transcript": "NM_004333.6",
            "catalog": "refseq",
            "gene": "BRAF",
            "strand": "-",
            "canonical": true,
            "hgvs_c": C1,
            "protein": {"prediction": "absent"}
        }],
        "names_available": 1,
        "clinvar": {"status": "no_match"}
    });
    let body = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "results": [
            good.clone(),
            absent_and_empty,
            {"status": "error", "input": BAD, "error": {"code": "invalid_input", "message": "Bad\tinput"}},
            good,
        ]
    })
    .to_string();

    let out = run_batch(&["--tsv", "annotate", C1, G2, BAD, C1], &body);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 1})
    );
    let rows = parse_tsv(&out.stdout);
    assert_eq!(rows[0], FULL_ANNOTATE_TSV_HEADER, "annotate TSV header");
    assert_eq!(rows.len(), 5);
    let col = |name: &str| rows[0].iter().position(|c| c == name).unwrap();
    assert_eq!(rows[1][col("mane_ensembl")], "ENST00000646891.2");
    assert_eq!(rows[1][col("chosen_version")], "NM_004333.7");
    assert_eq!(rows[1][col("hgvs_c")], C1);
    assert_eq!(rows[1][col("protein.hgvs_p")], "NP_004324.2:p.(Val600Glu)");
    assert_eq!(rows[1][col("consequence")], "missense A");
    assert_eq!(rows[1][col("so_terms")], "SO:0001583|SO:0001630");
    assert_eq!(
        rows[2][col("consequence")],
        "",
        "today's service sends none"
    );
    assert_eq!(rows[1][col("clinvar.records.variant_id")], "120|121");
    assert_eq!(
        rows[1][col("clinvar.records.classifications")],
        "germline:Pathogenic A&oncogenicity:|germline:Likely pathogenic"
    );
    assert_eq!(
        rows[1][col("clinvar.records.classifications.review_status")],
        "criteria provided&|no assertion"
    );
    let releases = &rows[1][col("releases")];
    assert_eq!(releases, "clinvar=2026_May|names=2026-12-23");
    assert_eq!(rows[2][col("protein.prediction")], "absent");
    assert_eq!(rows[2][col("protein.hgvs_p")], "");
    assert_eq!(rows[2][col("clinvar.status")], "no_match");
    assert_eq!(rows[3][0], BAD);
    assert_eq!(rows[3][1], "error");
    assert_eq!(rows[3][col("error_code")], "invalid_input");
    assert_eq!(rows[3][col("error_message")], "Bad input");
    assert_eq!(rows[4], rows[1]);
}

fn clinvar_records_row(input: &str, records: Value) -> Value {
    json!({
        "status": "ok",
        "input": input,
        "hgvs_g": G2,
        "clinvar": {"records": records}
    })
}

#[test]
fn tsv_annotate_aligns_clinvar_classifications_with_records() {
    let g3 = "NC_000001.11:g.942935C>G";
    let body = json!({
        "assembly": "GRCh38",
        "releases": {"clinvar": "2026_May"},
        "results": [
            clinvar_records_row(G1, json!([
                {"variant_id": 120, "classifications": []},
                {"variant_id": 121, "classifications": [{"kind": "germline", "text": "Benign", "review_status": "single submitter"}]}
            ])),
            clinvar_records_row(G2, json!([
                {"variant_id": 120, "classifications": [{"kind": "germline", "text": "Pathogenic", "review_status": "expert panel"}]},
                {"variant_id": 121, "classifications": [{"kind": "germline", "text": null}]}
            ])),
            clinvar_records_row(C1, json!([
                {"variant_id": 120, "classifications": [
                    {"kind": "germline", "text": "Pathogenic", "review_status": "expert panel"},
                    {"kind": "oncogenicity", "text": null},
                    {"kind": "somatic_clinical_impact", "text": "Likely pathogenic", "review_status": "single submitter"}
                ]},
                {"variant_id": 121, "classifications": [{"kind": "germline", "text": "Benign"}]}
            ])),
            clinvar_records_row(P1, json!([
                {"variant_id": 13961, "classifications": [{"kind": "germline", "text": "Pathogenic"}]}
            ])),
            clinvar_records_row(g3, json!([
                {"variant_id": 200, "classifications": []},
                {"variant_id": 201, "classifications": []}
            ])),
        ]
    })
    .to_string();

    let out = run_batch(
        &[
            "--tsv", "annotate", "--fields", "clinvar", G1, G2, C1, P1, g3,
        ],
        &body,
    );
    assert_eq!(out.status.code(), Some(0), "clinvar alignment TSV failed");
    let rows = parse_tsv(&out.stdout);
    assert_eq!(rows[0], CLINVAR_ONLY_TSV_HEADER, "clinvar-only TSV header");
    assert_eq!(rows.len(), 6, "expected header + 5 ClinVar alignment rows");
    let vid = rows[0]
        .iter()
        .position(|c| c == "clinvar.records.variant_id")
        .unwrap();
    let cls = rows[0]
        .iter()
        .position(|c| c == "clinvar.records.classifications")
        .unwrap();
    let rev = rows[0]
        .iter()
        .position(|c| c == "clinvar.records.classifications.review_status")
        .unwrap();
    let expected = [
        ("120|121", "|germline:Benign", "|single submitter"),
        ("120|121", "germline:Pathogenic|germline:", "expert panel|"),
        (
            "120|121",
            "germline:Pathogenic&oncogenicity:&somatic_clinical_impact:Likely pathogenic|germline:Benign",
            "expert panel&&single submitter|",
        ),
        ("13961", "germline:Pathogenic", ""),
        ("200|201", "", ""),
    ];
    for (idx, exp) in expected.iter().enumerate() {
        let r = &rows[idx + 1];
        assert_eq!((r[vid].as_str(), r[cls].as_str(), r[rev].as_str()), *exp);
    }
}

#[test]
fn tsv_single_refusal_matches_json_mode_stderr_and_exit() {
    let reply = json!({
        "status": "error",
        "error": {"code": "invalid_input", "message": "Invalid position"}
    })
    .to_string();
    let mut cmd = command();
    cmd.args(["--tsv", "parse", BAD]);
    let (out, calls) = replay(&mut cmd, 422, &reply).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(out.status.code(), Some(1), "single refusal must exit 1");
    assert!(
        out.stdout.is_empty(),
        "single refusal in TSV mode must write zero stdout bytes"
    );
    let err: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(err["error"]["code"], "invalid_input");
}

#[test]
fn tsv_info_outputs_single_header_and_row_per_assembly() {
    let info = json!({
        "version": "0.1.7",
        "assemblies": [
            {
                "name": "GRCh38",
                "sources": ["names", "clinvar"],
                "fields": ["names.protein.hgvs_p", "clinvar.records.variant_id"],
                "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
                "catalogs": ["refseq"],
                "transcript_ranking": true
            },
            {
                "name": "GRCh37",
                "sources": ["names"],
                "fields": ["names.protein.hgvs_p"],
                "releases": {"names": "2026-12-23"},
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
    .to_string();
    let mut cmd = command();
    cmd.args(["--tsv", "info"]);
    let (out, calls) = replay(&mut cmd, 200, &info).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(out.status.code(), Some(0));
    let rows = parse_tsv(&out.stdout);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][0], "version");
    assert_eq!(rows[0][1], "assembly");
    assert_eq!(rows[0][5], "catalogs");
    assert_eq!(rows[1][5], "refseq");
    assert_eq!(rows[1][0], "0.1.7");
    assert_eq!(rows[1][1], "GRCh38");
    assert_eq!(rows[1][2], "names|clinvar");
    assert_eq!(rows[1][6], "true");
    assert_eq!(rows[2][0], "0.1.7");
    assert_eq!(rows[2][1], "GRCh37");
    assert_eq!(rows[2][2], "names");
    assert_eq!(rows[2][6], "false");
}

#[test]
fn every_way_to_ask_for_tsv_gives_a_vcf_table() {
    let dir = TempDir::new("vcf-tsv").unwrap();
    let vcf = dir
        .write(
            "sample.vcf",
            "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n",
        )
        .unwrap();
    for args in [
        &["--tsv", "vcf"][..],
        &["vcf", "--tsv"],
        &["vcf", "--format", "tsv"],
        &["vcf", "--out-format", "tsv"],
        &["vcf", "--tsv", "--out-format", "tsv"],
    ] {
        let (out, calls) = scripted(&[], |url| {
            let vcf = vcf.to_str().unwrap();
            command().args(["--url", url]).args(args).arg(vcf).output()
        })
        .unwrap();
        assert!(calls.is_empty(), "an empty file has nothing to look up");
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        let table = String::from_utf8(out.stdout).unwrap();
        assert_eq!(table.lines().count(), 1, "{args:?}");
        assert!(
            table.starts_with("row\tchrom\tpos\tid\tref\talt\tinput\tstatus\t"),
            "{args:?}: {table}"
        );
    }
}

#[test]
fn shell_accepts_format_tsv_with_header_before_each_answer() {
    let reply1 = PARSE_GENOMIC;
    let reply2 = PARSE_PROTEIN;
    let (out, calls) = scripted(&[(200, reply1), (200, reply2)], |url| {
        let mut child = command()
            .args(["--url", url, "shell", "--force-interactive"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            writeln!(stdin, ":format tsv")?;
            writeln!(stdin, ":show")?;
            writeln!(stdin, "parse {G1}")?;
            writeln!(stdin, "parse {P1}")?;
            writeln!(stdin, ":quit")?;
        }
        child.wait_with_output()
    })
    .unwrap();
    assert_eq!(calls.len(), 2, "expected two lookups in shell");
    assert_eq!(out.status.code(), Some(0), "shell exited non-zero");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("format = tsv"),
        "expected format = tsv confirmation: {stderr}"
    );
    assert!(
        stderr.contains("format          tsv (session)"),
        "expected :show format tsv (session): {stderr}"
    );
    let rows = parse_tsv(&out.stdout);
    // Header + answer 1 + Header + answer 2 = 4 lines
    assert_eq!(
        rows.len(),
        4,
        "shell :format tsv must write column names before each answer: {rows:?}"
    );
    assert_eq!(rows[0][0], "input");
    assert_eq!(rows[1][0], G1);
    assert_eq!(
        rows[2], rows[0],
        "second answer must also start with header"
    );
    assert_eq!(rows[3][0], P1);
}

#[test]
fn tsv_pipe_closed_early_ends_quietly() {
    let g_res = fixture(PARSE_GENOMIC);
    let body = json!({
        "results": [g_res.clone(), g_res]
    })
    .to_string();
    let (status_and_err, _) = scripted(&[(200, &body)], |url| {
        let mut child = command()
            .args(["--url", url, "--tsv", "parse", G1, G1])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut first_line = String::new();
        reader.read_line(&mut first_line)?;
        drop(reader);
        let out = child.wait_with_output()?;
        Ok((first_line, out))
    })
    .unwrap();
    let (first_line, out) = status_and_err;
    assert!(
        first_line.starts_with("input\tstatus\t"),
        "expected header line first: {first_line:?}"
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "broken pipe in TSV mode must exit 0"
    );
    assert!(
        out.stderr.is_empty(),
        "broken pipe in TSV mode must stay quiet: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn man_and_completions_include_format_and_tsv() {
    let man = command().args(["man"]).output().unwrap();
    assert!(man.status.success(), "hgvs man failed");
    let man_text = String::from_utf8(man.stdout).unwrap();
    assert!(man_text.contains("format"), "man page missing --format");
    assert!(man_text.contains("tsv"), "man page missing --tsv");
    assert!(
        !man_text.contains("--plain"),
        "man page must not include dropped --plain"
    );

    let bash = command().args(["completions", "bash"]).output().unwrap();
    assert!(bash.status.success(), "bash completions failed");
    let bash_text = String::from_utf8(bash.stdout).unwrap();
    assert!(bash_text.contains("--format"), "bash missing --format");
    assert!(bash_text.contains("--tsv"), "bash missing --tsv");
    assert!(!bash_text.contains("--plain"), "bash must not have --plain");
}
