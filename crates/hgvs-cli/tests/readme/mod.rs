//! Compile and execute every Rust example in the SDK and repository READMEs against loopback.

use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const PAR_VARIANT: &str = "NM_002186.2:c.27A>T";
const PARSE_GENOMIC: &str = include_str!("../../../../conformance/parse/genomic.json");
const PARSE_PROTEIN: &str = include_str!("../../../../conformance/parse/protein.json");
const VALIDATE_MISMATCH: &str = include_str!("../../../../conformance/validate/mismatch.json");
const TRANSCRIPTS_OVERLAP: &str = include_str!("../../../../conformance/transcripts/overlap.json");
const MAP_TO_C: &str = include_str!("../../../../conformance/map/to-transcript.json");
const MAP_TO_G: &str = include_str!("../../../../conformance/map/to-genome.json");
const MAP_PROTEIN: &str = include_str!("../../../../conformance/map/protein.json");

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> io::Result<Self> {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        if path.exists() {
            fs::remove_dir_all(&path)?;
        }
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

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root above crates")
        .to_owned()
}

fn extract_rust_blocks(markdown: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if let Some(buf) = current.as_mut() {
            if trimmed == "```" {
                blocks.push(current.take().unwrap_or_default());
            } else {
                buf.push_str(line);
                buf.push('\n');
            }
        } else if let Some(info) = trimmed.strip_prefix("```") {
            let lang = info
                .split(|c: char| c.is_whitespace() || c == ',')
                .next()
                .unwrap_or("");
            if lang == "rust" {
                current = Some(String::new());
            }
        }
    }
    assert!(current.is_none(), "unclosed fenced Rust block in markdown");
    blocks
}

fn reply(payload: &Value, one: impl Fn(&str) -> Value) -> Value {
    if let Some(variants) = payload.get("variants").and_then(Value::as_array) {
        let rows: Vec<_> = variants.iter().map(|v| one(v.as_str().unwrap())).collect();
        return super::chunk(&rows);
    }
    one(payload["variant"].as_str().unwrap())
}

fn handle_parse(payload: &Value) -> (u16, Value) {
    let genomic: Value = serde_json::from_str(PARSE_GENOMIC).unwrap();
    let protein: Value = serde_json::from_str(PARSE_PROTEIN).unwrap();
    let one = |variant: &str| -> (u16, Value) {
        if variant == genomic["input"].as_str().unwrap_or("") {
            return (200, genomic.clone());
        }
        if variant == protein["input"].as_str().unwrap_or("") {
            return (200, protein.clone());
        }
        if variant == "not-hgvs" || variant == "NC_000001.11:g.0G>T" {
            return (
                422,
                json!({
                    "status": "error",
                    "error": {
                        "code": "invalid_input",
                        "message": "Check the HGVS syntax.",
                        "details": {"parser_code": "hgvs.molecule.invalid", "span": {"start": 0, "end": 1}},
                        "request_id": "req-parse-bad"
                    }
                }),
            );
        }
        let mut res = genomic.clone();
        res["input"] = json!(variant);
        res["hgvs"] = json!(variant);
        (200, res)
    };
    if let Some(variants) = payload.get("variants").and_then(Value::as_array) {
        let rows: Vec<Value> = variants
            .iter()
            .map(|v| {
                let (status, body) = one(v.as_str().unwrap_or(""));
                if status == 200 {
                    body
                } else {
                    json!({"status": "error", "input":v,"error": body["error"]})
                }
            })
            .collect();
        return (200, json!({"results": rows}));
    }
    one(payload["variant"].as_str().unwrap_or(""))
}

fn handle_validate(payload: &Value) -> Value {
    let mismatch: Value = serde_json::from_str(VALIDATE_MISMATCH).unwrap();
    let assembly = payload["assembly"].as_str().unwrap_or("GRCh38");
    let check_ref = payload["check_ref"].as_bool().unwrap_or(true);
    let one = |variant: &str| -> Value {
        if variant == mismatch["input"].as_str().unwrap_or("") && check_ref {
            let mut res = mismatch.clone();
            res["assembly"] = json!(assembly);
            res["status"] = json!("ok");
            return res;
        }
        json!({
            "status": "ok",
            "input": variant,
            "assembly": assembly,
            "valid": true,
            "syntax_ok": true,
            "reference_ok": if check_ref { json!(true) } else { Value::Null },
            "issues": []
        })
    };
    reply(payload, one)
}

fn handle_normalize(payload: &Value) -> Value {
    let assembly = payload["assembly"].as_str().unwrap_or("GRCh38");
    let shift = payload["shift"].as_str().unwrap_or("3prime");
    let (hgvs_g, moved_by) = if shift == "5prime" {
        ("NC_000001.11:g.12722683_12722684del", -5i64)
    } else {
        ("NC_000001.11:g.12722695_12722696del", 7i64)
    };
    let one = |variant: &str| {
        json!({
            "status": "ok",
            "input": variant,
            "assembly": assembly,
            "hgvs_g": hgvs_g,
            "shift": shift,
            "allele_key": {"chrom": "1", "pos": 12722695, "ref": "TT", "alt": ""},
            "edit_kind": "del",
            "moved_by": moved_by,
            "left_bound": 12722683,
            "right_bound": 12722695
        })
    };
    reply(payload, one)
}

fn handle_mapping(path: &str, payload: &Value) -> Value {
    let assembly = payload["assembly"].as_str().unwrap_or("GRCh38");
    match path {
        "/transcripts" => {
            let overlap: Value = serde_json::from_str(TRANSCRIPTS_OVERLAP).unwrap();
            reply(payload, |variant| {
                let mut res = overlap.clone();
                res["input"] = json!(variant);
                res["assembly"] = json!(assembly);
                res
            })
        }
        "/map/g-to-c" => {
            let mapped: Value = serde_json::from_str(MAP_TO_C).unwrap();
            let tx = payload.get("transcript").and_then(Value::as_str);
            reply(payload, |variant| {
                let mut res = mapped.clone();
                res["input"] = json!(variant);
                res["assembly"] = json!(assembly);
                if let Some(acc) = tx {
                    res["transcript"] = json!(acc);
                    let change = if acc == "NM_001374258.1" {
                        "c.1919T>A"
                    } else {
                        "c.1799T>A"
                    };
                    res["hgvs_c"] = json!(format!("{acc}:{change}"));
                }
                res
            })
        }
        "/map/c-to-g" => {
            let mapped: Value = serde_json::from_str(MAP_TO_G).unwrap();
            let in_par = payload.get("in_par").and_then(Value::as_str);
            reply(payload, |variant| {
                let mut res = mapped.clone();
                res["input"] = json!(variant);
                res["assembly"] = json!(assembly);
                // Only this transcript has two placements. Any other keeps its own.
                if variant == PAR_VARIANT && in_par == Some("Y") {
                    res["hgvs_g"] = json!("NC_000024.10:g.57184306A>T");
                    res["allele_key"] =
                        json!({"chrom": "Y", "pos": 57184306, "ref": "A", "alt": "T"});
                }
                res
            })
        }
        _ => {
            let prot: Value = serde_json::from_str(MAP_PROTEIN).unwrap();
            let three_letter = payload["three_letter"].as_bool().unwrap_or(true);
            let predicted = payload["predicted"].as_bool().unwrap_or(true);
            reply(payload, |variant| {
                let mut res = prot.clone();
                res["input"] = json!(variant);
                res["assembly"] = json!(assembly);
                res["protein"]["hgvs_p"] = json!(match (three_letter, predicted) {
                    (true, true) => "NP_004324.2:p.(Val600Glu)",
                    (true, false) => "NP_004324.2:p.Val600Glu",
                    (false, true) => "NP_004324.2:p.(V600E)",
                    (false, false) => "NP_004324.2:p.V600E",
                });
                res
            })
        }
    }
}

fn make_readme_name(
    fields: &[String],
    tx: &str,
    canonical: bool,
    label: Option<&str>,
    hgvs_c: &str,
    hgvs_p: &str,
    total: u32,
) -> Value {
    let mut row = json!({
        "transcript": tx,
        "gene": "BRAF",
        "canonical": canonical,
        "hgvs_c": hgvs_c
    });
    if hgvs_sh::wants_path(fields, "names.catalog") {
        row["catalog"] = json!("refseq");
    }
    if hgvs_sh::wants_path(fields, "names.strand") {
        row["strand"] = json!("-");
    }
    if hgvs_sh::wants_path(fields, "names.label")
        && let Some(lbl) = label
    {
        row["label"] = json!(lbl);
    }
    if hgvs_sh::wants_path(fields, "names.mane_ensembl") && tx == "NM_004333.6" {
        row["mane_ensembl"] = json!("ENST00000646891.2");
    }
    if hgvs_sh::wants_path(fields, "names.protein") {
        let mut prot = json!({"prediction": "known"});
        if hgvs_sh::wants_path(fields, "names.protein.hgvs_p") {
            prot["hgvs_p"] = json!(hgvs_p);
        }
        row["protein"] = prot;
    }
    if hgvs_sh::wants_path(fields, "names.location") {
        let mut loc = serde_json::Map::new();
        if hgvs_sh::wants_path(fields, "names.location.region") {
            loc.insert("region".into(), json!("exon"));
        }
        if hgvs_sh::wants_path(fields, "names.location.number") {
            loc.insert("number".into(), json!(15));
        }
        if hgvs_sh::wants_path(fields, "names.location.total") {
            loc.insert("total".into(), json!(total));
        }
        row["location"] = Value::Object(loc);
    }
    row
}

fn make_readme_clinvar(fields: &[String]) -> Value {
    let mut rec = json!({"variant_id": 13961});
    if hgvs_sh::wants_path(fields, "clinvar.records.classifications") {
        let mut cls = json!({
            "kind": "germline",
            "text": "Conflicting classifications of pathogenicity"
        });
        if hgvs_sh::wants_path(fields, "clinvar.records.classifications.review_status") {
            cls["review_status"] = json!("criteria provided, conflicting classifications");
        }
        rec["classifications"] = json!([cls]);
    }
    let named = |path: &str| fields.iter().any(|field| field == path);
    if named("clinvar.records.conditions") {
        rec["conditions"] = json!([{
            "accession": "RCV000067669", "kinds": ["germline", "somatic_clinical_impact"], "names": ["Melanoma"]
        }]);
    }
    if named("clinvar.records.submissions") {
        rec["submissions"] = json!([{
            "submitter": "Wagner Lab, Nationwide Children's Hospital",
            "classifications": [{"kind": "somatic_clinical_impact", "text": "Tier I - Strong"}],
            "origins": ["somatic"],
            "conditions": ["Melanoma"]
        }]);
    }
    rec
}

fn make_annotate_row(variant: &str, transcripts: &Value, fields: &[String]) -> Value {
    if variant == "invalid" {
        return json!({
            "status": "error",
            "input": variant,
            "error": {"code": "invalid_input", "message": "Check the HGVS syntax."}
        });
    }
    let mut obj = serde_json::Map::new();
    obj.insert("status".into(), json!("ok"));
    obj.insert("input".into(), json!(variant));
    obj.insert("hgvs_g".into(), json!("NC_000007.14:g.140753336A>T"));
    if hgvs_sh::wants_path(fields, "names") {
        let mut rows = vec![make_readme_name(
            fields,
            "NM_004333.6",
            true,
            Some("mane_select"),
            "NM_004333.6:c.1799T>A",
            "NP_004324.2:p.(Val600Glu)",
            18,
        )];
        if transcripts == "all" {
            rows.push(make_readme_name(
                fields,
                "NM_001374258.1",
                false,
                None,
                "NM_001374258.1:c.1919T>A",
                "NP_001361187.1:p.(Val640Glu)",
                19,
            ));
        }
        obj.insert("names".into(), Value::Array(rows));
        obj.insert("names_available".into(), json!(17));
    }
    if hgvs_sh::wants_path(fields, "clinvar") {
        let rec = make_readme_clinvar(fields);
        obj.insert("clinvar".into(), json!({"records": [rec]}));
    }
    if hgvs_sh::wants_path(fields, "gnomad") {
        let known = include_str!("../../../../conformance/annotate/gnomad.json");
        let known: Value = serde_json::from_str(known).unwrap();
        let mut gnomad = known["gnomad"].as_object().unwrap().clone();
        gnomad.retain(|key, _| {
            key == "status" || hgvs_sh::wants_path(fields, &format!("gnomad.{key}"))
        });
        obj.insert("gnomad".into(), Value::Object(gnomad));
    }
    Value::Object(obj)
}

fn handle_annotate(payload: &Value) -> Value {
    let assembly = payload["assembly"].as_str().unwrap_or("GRCh38");
    let transcripts = &payload["transcripts"];
    let known = &super::summary::RECORDED["answers"][payload["variant"].as_str().unwrap_or("")];
    if payload["fields"].is_null() && known.is_object() && assembly == "GRCh38" {
        return known["reply"].clone();
    }
    let fields = super::elsewhere::asked_fields(payload);
    let want_names = hgvs_sh::wants_path(&fields, "names");
    let want_clinvar = hgvs_sh::wants_path(&fields, "clinvar");
    let mut releases = serde_json::Map::new();
    if want_names {
        releases.insert("names".into(), json!("2026-12-23"));
    }
    if want_clinvar {
        releases.insert("clinvar".into(), json!("2026_May"));
    }
    // The examples ask for all of it or none.
    if hgvs_sh::wants_path(&fields, "gnomad") {
        releases.insert("gnomad".into(), json!("4.1 exomes"));
    }
    if let Some(variants) = payload.get("variants").and_then(Value::as_array) {
        let rows: Vec<Value> = variants
            .iter()
            .map(|v| make_annotate_row(v.as_str().unwrap_or(""), transcripts, &fields))
            .collect();
        let mut envelope = json!({
            "assembly": assembly,
            "releases": Value::Object(releases),
            "results": rows
        });
        if want_names {
            envelope["canonical_set"] = json!("mane");
        }
        return envelope;
    }
    let variant = payload["variant"].as_str().unwrap_or("");
    let mut single = make_annotate_row(variant, transcripts, &fields);
    single["assembly"] = json!(assembly);
    if want_names {
        single["canonical_set"] = json!("mane");
    }
    single["releases"] = Value::Object(releases);
    single
}

pub(super) fn conformance_reply(call: &Call) -> (u16, String, Vec<(String, String)>) {
    // Requests shared with the guides use the same service recordings.
    static GUIDES: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../../conformance/guides.json")).unwrap()
    });
    let payload: Value = serde_json::from_str(&call.body).unwrap_or(Value::Null);
    for (request, reply) in GUIDES.as_object().unwrap() {
        let mut parts = request.splitn(3, ' ');
        if parts.next() == Some(&call.method)
            && parts.next() == Some(&call.path)
            && serde_json::from_str::<Value>(parts.next().unwrap_or("null")).unwrap() == payload
        {
            let status = u16::try_from(reply[0].as_u64().unwrap()).unwrap();
            return (status, reply[1].to_string(), Vec::new());
        }
    }
    let (status, body) = if call.path == "/search" {
        return super::search::recorded(call);
    } else if call.path.starts_with("/gene/") {
        (200, super::gene::said(&call.path)["reply"].clone())
    } else {
        match call.path.as_str() {
            "/parse" => handle_parse(&payload),
            "/validate" => (200, handle_validate(&payload)),
            "/normalize" => (200, handle_normalize(&payload)),
            "/transcripts" | "/map/g-to-c" | "/map/c-to-g" | "/map/c-to-p" => {
                (200, handle_mapping(&call.path, &payload))
            }
            "/annotate" => (200, handle_annotate(&payload)),
            _ => (
                404,
                json!({"error": {"code": "not_found", "message": "Unknown route"}}),
            ),
        }
    };
    (status, body.to_string(), Vec::new())
}

fn run_rust_blocks(blocks: &[String], url: &str) -> Result<(), String> {
    let root = repo_root();
    let sdk_path = root.join("crates/hgvs-sdk");
    let target_dir = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("readme-runner");
    let temp = TempDir::new("hgvs-readme-runner").map_err(|e| e.to_string())?;
    let pkg_name = temp
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("hgvs-readme-runner");
    let src_dir = temp.path().join("src");
    fs::create_dir_all(&src_dir).map_err(|e| e.to_string())?;

    let sdk_toml = sdk_path.to_string_lossy().replace('\\', "/");
    fs::write(
        temp.path().join("Cargo.toml"),
        format!(
            "[package]\nname = \"{pkg_name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nhgvs-sh = {{ path = \"{sdk_toml}\" }}\n"
        ),
    )
    .map_err(|e| e.to_string())?;
    fs::copy(root.join("Cargo.lock"), temp.path().join("Cargo.lock")).map_err(|e| e.to_string())?;

    let mut source = String::new();
    for (idx, block) in blocks.iter().enumerate() {
        let rewritten = block.replacen("fn main(", "pub fn main(", 1);
        if rewritten == *block {
            return Err(format!("README example #{idx} is missing `fn main(`"));
        }
        source.push_str(&format!("mod example_{idx} {{\n{rewritten}\n}}\n"));
    }
    source.push_str("fn main() -> Result<(), Box<dyn std::error::Error>> {\n");
    for idx in 0..blocks.len() {
        source.push_str(&format!("    example_{idx}::main()?;\n"));
    }
    source.push_str("    Ok(())\n}\n");
    fs::write(src_dir.join("main.rs"), source).map_err(|e| e.to_string())?;

    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args([
            "run",
            "--offline",
            "--manifest-path",
            temp.path().join("Cargo.toml").to_str().unwrap_or(""),
            "--target-dir",
            target_dir.to_str().unwrap_or(""),
        ])
        .env("HGVS_URL", url)
        .output()
        .map_err(|e| format!("failed to run cargo: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "README examples failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

#[test]
fn readme_examples_compile_and_run_against_loopback() {
    let root = repo_root();
    let sdk_readme =
        fs::read_to_string(root.join("crates/hgvs-sdk/README.md")).expect("read SDK README");
    let sdk_details = fs::read_to_string(root.join("docs/rust.md")).expect("read docs/rust.md");
    let root_readme = fs::read_to_string(root.join("README.md")).expect("read repo README");
    let details = fs::read_to_string(root.join("docs/details.md")).expect("read the details");

    let sdk_blocks = extract_rust_blocks(&sdk_details);
    let root_blocks = extract_rust_blocks(&root_readme);
    assert!(
        sdk_blocks.len() >= 7,
        "expected at least 7 Rust examples in docs/rust.md, found {}",
        sdk_blocks.len()
    );
    assert_eq!(
        root_blocks.len(),
        1,
        "repository README.md should keep exactly one short Rust example"
    );
    assert!(
        root_readme.contains("docs/rust.md"),
        "repository README.md must link to docs/rust.md"
    );

    let mut all_blocks = sdk_blocks;
    all_blocks.extend(extract_rust_blocks(&sdk_readme));
    all_blocks.extend(root_blocks);
    all_blocks.extend(extract_rust_blocks(&details));

    let (result, calls) = serve(conformance_reply, |url| {
        Ok(run_rust_blocks(&all_blocks, url))
    })
    .expect("loopback server failed");
    assert!(
        result.is_ok(),
        "README examples must compile and pass: {}",
        result.err().unwrap_or_default()
    );

    let seen: BTreeSet<&str> = calls.iter().map(|c| c.path.as_str()).collect();
    for expected in [
        "/info",
        "/parse",
        "/validate",
        "/normalize",
        "/transcripts",
        "/map/g-to-c",
        "/map/c-to-g",
        "/map/c-to-p",
        "/annotate",
        "/gene/H3-3A?assembly=GRCh38",
        "/gene/H3-3A/variants/1?assembly=GRCh38",
    ] {
        assert!(
            seen.contains(expected),
            "README examples did not exercise {expected}; saw {seen:?}"
        );
    }
}

#[test]
fn broken_readme_example_fails_check() {
    let broken_compile = vec![
        "use hgvs_sh::Client;\nfn main() -> Result<(), Box<dyn std::error::Error>> {\n    let _ = hgvs_sh::SelectionOptions::default();\n    Ok(())\n}\n".to_owned(),
    ];
    let broken_assert = vec![
        "use hgvs_sh::Client;\nfn main() -> Result<(), Box<dyn std::error::Error>> {\n    let url = std::env::var(\"HGVS_URL\")?;\n    let client = Client::new(&url)?;\n    let parsed = client.parse(\"NP_004324.2:p.(V600E)\")?;\n    assert_eq!(parsed.result.hgvs, \"wrong\");\n    Ok(())\n}\n".to_owned(),
    ];

    let (compile_res, _) = serve(conformance_reply, |url| {
        Ok(run_rust_blocks(&broken_compile, url))
    })
    .expect("loopback server failed");
    assert!(
        compile_res.is_err(),
        "broken compile example must fail the README check"
    );

    let (assert_res, _) = serve(conformance_reply, |url| {
        Ok(run_rust_blocks(&broken_assert, url))
    })
    .expect("loopback server failed");
    assert!(
        assert_res.is_err(),
        "broken assertion example must fail the README check"
    );
}
