//! Shared `conformance/files/` cases and web-reader checks for circles and chart bars.

use super::generated::Dice;
use super::in_a_page::Page;
use super::page::varied;
use super::{command, summary};
use hgvs_loopback::{Call, serve};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

fn files_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("conformance/files")
}

/// Serve invented replies from a case folder's `replies.json`, matching requested fields and build.
fn serve_replies(replies: &Value, call: &Call) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap();
    let assembly = body["assembly"].as_str().unwrap_or("GRCh38");
    let fields: Vec<&str> = body["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let wants_gnomad = fields.iter().any(|field| field.starts_with("gnomad"));
    let results: Vec<Value> = body["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|variant| {
            let input = variant.as_str().unwrap();
            let key = input.strip_suffix(&format!("|{assembly}")).unwrap_or(input);
            let mut row = replies
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("missing invented reply for {key}"));
            row["input"] = json!(input);
            if row["status"] == "ok" && !wants_gnomad {
                row.as_object_mut().unwrap().remove("gnomad");
            }
            row
        })
        .collect();
    let mut releases = Map::new();
    releases.insert("names".into(), json!("test"));
    releases.insert("clinvar".into(), json!("test"));
    if wants_gnomad {
        releases.insert("gnomad".into(), json!("test"));
    }
    let reply = json!({"assembly": assembly, "releases": releases, "results": results});
    (200, reply.to_string(), Vec::new())
}

fn filter_checks(answer: &Value) -> Vec<(String, u64)> {
    let mut checks = Vec::new();
    for list in ["parts", "bars"] {
        for item in answer[list].as_array().into_iter().flatten() {
            checks.push((
                item["filter"].as_str().unwrap().to_owned(),
                item["count"].as_u64().unwrap(),
            ));
        }
    }
    for extra in [
        "whole",
        "unsettled",
        "none",
        "passedTumorOnly",
        "total",
        "notCounted",
        "unknown",
    ] {
        if let Some(item) = answer.get(extra).filter(|v| v.is_object()) {
            checks.push((
                item["filter"].as_str().unwrap().to_owned(),
                item["count"].as_u64().unwrap(),
            ));
        }
    }
    let mut part_filters: BTreeMap<&str, &str> = BTreeMap::new();
    for item in answer["parts"].as_array().into_iter().flatten() {
        if let (Some(id), Some(f)) = (item["id"].as_str(), item["filter"].as_str()) {
            part_filters.insert(id, f);
        }
    }
    for extra in ["unsettled", "none"] {
        if let Some(f) = answer[extra]["filter"].as_str() {
            part_filters.insert(extra, f);
        }
    }
    for q in answer["questions"].as_array().into_iter().flatten() {
        let qf = q["filter"].as_str().unwrap();
        let wf = q["wellReadFilter"].as_str().unwrap();
        let uf = q["unknownFilter"].as_str().unwrap();
        for (fk, ck) in [
            ("filter", "count"),
            ("wellReadFilter", "wellRead"),
            ("notWellReadFilter", "notWellRead"),
            ("withoutAReadingFilter", "withoutAReading"),
            ("unknownFilter", "unknown"),
        ] {
            checks.push((q[fk].as_str().unwrap().to_owned(), q[ck].as_u64().unwrap()));
        }
        checks.push((
            format!("({wf}) or ({uf})"),
            q["wellRead"].as_u64().unwrap() + q["unknown"].as_u64().unwrap(),
        ));
        for (field, base) in [
            ("byPart", qf),
            ("wellReadByPart", wf),
            ("unknownByPart", uf),
        ] {
            for (part, count) in q[field].as_object().into_iter().flatten() {
                if let Some(pf) = part_filters.get(part.as_str()) {
                    checks.push((format!("({base}) and ({pf})"), count.as_u64().unwrap()));
                }
            }
        }
    }
    checks
}

type ReplyService<'a> = &'a (dyn Fn(&Call) -> (u16, String, Vec<(String, String)>) + Send + Sync);

fn run_conformance_case(
    service: ReplyService<'_>,
    vcf: &str,
    ped: Option<&str>,
    suite: &Value,
    case: &Value,
    label: &str,
) {
    assert!(
        case["how"]
            .as_str()
            .is_some_and(|how| !how.trim().is_empty()),
        "{label}: missing hand-worked explanation"
    );
    let mut ask = Map::new();
    if let Some(ped_text) = ped {
        ask.insert("ped".into(), json!(ped_text));
    }
    for key in ["roles", "sample", "transcripts"] {
        if !case[key].is_null() {
            ask.insert(key.into(), case[key].clone());
        } else if !suite[key].is_null() {
            ask.insert(key.into(), suite[key].clone());
        }
    }
    ask.insert("columns".into(), json!(["chromosome", "position", "alt"]));
    let base_ask = Value::Object(ask);
    let build = case["assembly"]
        .as_str()
        .or_else(|| suite["assembly"].as_str());

    let mut page = Page::start(service, vcf, &base_ask, build).unwrap();
    page.read().unwrap();
    let before_page = page
        .wait(&json!({"do": "page", "from": 0, "count": 50}))
        .unwrap();
    let before_progress = page.progress();

    let call = json!({
        "do": "diagram",
        "kind": case["kind"],
        "within": case["within"],
        "who": case["who"],
    });
    if let Some(want_err) = case.get("expectedError") {
        let fault = page
            .ask(&call)
            .expect_err("{label}: expected refusal through web reader");
        assert_eq!(fault["code"], want_err["code"], "{label}: {fault}");
        assert_eq!(fault["why"]["code"], want_err["why"], "{label}: {fault}");
        assert_eq!(
            page.wait(&json!({"do": "page", "from": 0, "count": 50}))
                .unwrap(),
            before_page,
            "{label}: disturbed page on refusal"
        );
        assert_eq!(
            page.progress()["results"],
            before_progress["results"],
            "{label}: disturbed progress on refusal"
        );
        return;
    }
    let first = page
        .wait(&call)
        .unwrap_or_else(|fault| panic!("{label}: {fault}"));
    let final_answer = if first.get("soFar").is_some() {
        assert!(
            first["toLookUp"].as_u64().unwrap() > 0,
            "{label}: waiting must have toLookUp > 0"
        );
        assert!(
            page.progress()["countsToLookUp"].as_u64().unwrap_or(0) > 0,
            "{label}: progress must report countsToLookUp while waiting"
        );
        page.work().unwrap();
        assert!(
            page.progress()["countsToLookUp"].is_null(),
            "{label}: countsToLookUp must clear when lookups finish"
        );
        page.wait(&call).unwrap()
    } else {
        first
    };

    assert_eq!(final_answer, case["expected"], "{label}");
    assert_eq!(
        page.wait(&json!({"do": "page", "from": 0, "count": 50}))
            .unwrap(),
        before_page,
        "{label}: disturbed page"
    );
    assert_eq!(
        page.progress()["results"],
        before_progress["results"],
        "{label}: disturbed progress"
    );

    for (line, expected_count) in filter_checks(&final_answer) {
        let mut check_ask = base_ask.clone();
        check_ask["filter"] = json!(line);
        let mut verify = Page::open(service, vcf, &check_ask).unwrap();
        let results = verify.progress()["results"].as_u64().unwrap();
        assert_eq!(results, expected_count, "{label}: filter `{line}`");
    }
}

/// Every shared case in `conformance/files/` passes through the web reader's JSON interface,
/// without disturbing the rows on screen, and every returned filter line matches its exact count.
#[test]
fn conformance_files_match_through_web_reader() {
    let mut folders: Vec<PathBuf> = fs::read_dir(files_dir())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    assert!(!folders.is_empty(), "conformance/files/ must have cases");

    for folder in folders {
        let suite: Value =
            serde_json::from_str(&fs::read_to_string(folder.join("cases.json")).unwrap()).unwrap();
        let vcf = fs::read_to_string(folder.join(suite["file"].as_str().unwrap())).unwrap();
        let replies = suite["replies"]
            .as_str()
            .map(|name| {
                serde_json::from_str::<Value>(&fs::read_to_string(folder.join(name)).unwrap())
                    .unwrap()
            })
            .unwrap_or_else(|| json!({}));
        let service = |call: &Call| serve_replies(&replies, call);
        let dir_name = folder.file_name().unwrap().to_string_lossy();
        for case in suite["cases"].as_array().unwrap() {
            let ped_name = case
                .as_object()
                .and_then(|obj| obj.get("ped"))
                .unwrap_or(&suite["ped"])
                .as_str();
            let ped = ped_name.map(|name| fs::read_to_string(folder.join(name)).unwrap());
            let label = format!("{dir_name} :: {}", case["name"].as_str().unwrap());
            run_conformance_case(&service, &vcf, ped.as_deref(), &suite, case, &label);
        }
    }
}

fn forty_row_trio() -> (String, &'static str) {
    let ped = "FAM\tKID\tDAD\tMUM\t1\t2\nFAM\tDAD\t0\t0\t1\t1\nFAM\tMUM\t0\t0\t2\t1\n";
    let vcf = format!(
        "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tKID\tDAD\tMUM\n{}",
        (1..=40)
            .map(|n| format!(
                "chr4\t{n}\t.\tG\tT\t50\tPASS\t.\tGT:DP:GQ:AD\t0/1:30:99:15,15\t0/0:30:99:30,0\t0/0:30:99:30,0\n"
            ))
            .collect::<String>()
    );
    (vcf, ped)
}

/// Missing roles, samples, bad `within` filters and missing genome builds report the right faults.
#[test]
fn diagram_calls_report_faults_and_work_without_assembly() {
    let (vcf, ped) = forty_row_trio();
    let mut bare = Page::open(&varied, &vcf, &json!({})).unwrap();
    assert_eq!(
        bare.ask(&json!({"do": "diagram", "kind": "family"}))
            .unwrap_err()["code"],
        "role_needed",
        "family without roles needs role_needed"
    );
    assert_eq!(
        bare.ask(&json!({"do": "diagram", "kind": "tumor_normal"}))
            .unwrap_err()["code"],
        "role_needed",
        "tumor_normal without roles needs role_needed"
    );
    assert_eq!(
        bare.ask(&json!({"do": "diagram", "kind": "shares"}))
            .unwrap_err()["code"],
        "sample_needed",
        "shares on multi-sample file needs sample_needed"
    );
    assert_eq!(
        bare.ask(&json!({"do": "diagram", "kind": "effects"}))
            .unwrap_err()["code"],
        "sample_needed",
        "effects on multi-sample file needs sample_needed"
    );
    assert_eq!(
        bare.ask(&json!({"do": "diagram", "kind": "effects", "within": "depth >"}))
            .unwrap_err()["code"],
        "invalid_filter",
        "bad within filter needs invalid_filter"
    );

    let no_build = vcf.replace("##reference=GRCh38\n", "");
    let mut offline = Page::open(
        &varied,
        &no_build,
        &json!({"ped": ped, "columns": ["position"]}),
    )
    .unwrap();
    let fam = offline
        .wait(&json!({"do": "diagram", "kind": "family"}))
        .unwrap();
    assert_eq!(fam["parts"][0]["count"], 40, "family works without build");
    let shares = offline
        .wait(&json!({"do": "diagram", "kind": "shares"}))
        .unwrap();
    assert_eq!(shares["bars"][3]["count"], 40, "shares work without build");
    assert_eq!(
        offline
            .ask(&json!({"do": "diagram", "kind": "effects"}))
            .unwrap_err()["code"],
        "assembly_needed",
        "effects without build needs assembly_needed"
    );
}

/// Data release changes mid-lookup restart effect bars cleanly without mixing releases or double-sending.
#[test]
fn diagram_effects_restart_cleanly_on_release_change_and_small_cache() {
    let (vcf, ped) = forty_row_trio();
    let sent = Mutex::new(Vec::new());
    let before = |call: &Call| {
        if let Ok(body) = serde_json::from_str::<Value>(&call.body) {
            sent.lock()
                .unwrap()
                .extend(body["variants"].as_array().cloned().unwrap_or_default());
        }
        varied(call)
    };
    let after = |call: &Call| {
        let (status, body, headers) = varied(call);
        let body = body
            .replace(r#""clinvar":"test""#, r#""clinvar":"next""#)
            .replace(
                r#""consequence":"missense""#,
                r#""consequence":"synonymous""#,
            );
        (status, body, headers)
    };
    let mut page = Page::start(&before, &vcf, &json!({}), None).unwrap();
    page.forget_replies();
    page.ask(&json!({"do": "open", "size": vcf.len(), "ask": {"ped": ped}}))
        .unwrap();
    page.read().unwrap();
    let first = page
        .wait(&json!({"do": "diagram", "kind": "effects"}))
        .unwrap();
    assert!(
        first["toLookUp"].as_u64().unwrap() > 0,
        "effects must wait before lookups"
    );
    assert!(
        page.look_up(5),
        "must send at least one batch before switch"
    );
    {
        let sent = sent.lock().unwrap();
        assert_eq!(
            sent.len(),
            sent.iter()
                .map(Value::to_string)
                .collect::<BTreeSet<_>>()
                .len(),
            "no variant sent twice before release change"
        );
    }
    page.service = &after;
    page.work().unwrap();
    let final_effects = page
        .wait(&json!({"do": "diagram", "kind": "effects"}))
        .unwrap();
    assert_eq!(final_effects["bars"][0]["count"], 0, "no old missense left");
    assert!(
        final_effects["bars"][4]["count"].as_u64().unwrap() > 0,
        "synonymous from new release counted"
    );
}

fn filter_needs_lookup(line: &str) -> bool {
    [
        "gene",
        "consequence",
        "transcript",
        "protein",
        "clinvar",
        "gnomad",
        "rare",
    ]
    .iter()
    .any(|word| line.contains(word))
}

fn cli_matched(url: &str, vcf_path: &Path, base_args: &[String], filter_line: &str) -> u64 {
    let mut cmd = command();
    cmd.args(["--url", url, "--json", "vcf"])
        .arg(vcf_path)
        .args(["--filter", filter_line]);
    if filter_needs_lookup(filter_line) {
        cmd.args(["--fields", "names,clinvar,gnomad"]);
    } else {
        cmd.arg("--no-lookup");
    }
    let output = cmd
        .args(base_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "hgvs vcf failed ({:?}) for `{filter_line}` ({base_args:?}): {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    summary(&output)["alleles_matched"].as_u64().unwrap()
}

fn serve_map(
    replies: &BTreeMap<String, Value>,
    call: &Call,
) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap();
    let assembly = body["assembly"].as_str().unwrap_or("GRCh38");
    let fields: Vec<&str> = body["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let wants_gnomad = fields.iter().any(|field| field.starts_with("gnomad"));
    let results: Vec<Value> = body["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|variant| {
            let input = variant.as_str().unwrap();
            let key = input.strip_suffix(&format!("|{assembly}")).unwrap_or(input);
            let mut row = replies
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("missing invented reply for {key}"));
            row["input"] = json!(input);
            if row["status"] == "ok" && !wants_gnomad {
                row.as_object_mut().unwrap().remove("gnomad");
            }
            row
        })
        .collect();
    let mut releases = Map::new();
    releases.insert("names".into(), json!("test"));
    releases.insert("clinvar".into(), json!("test"));
    if wants_gnomad {
        releases.insert("gnomad".into(), json!("test"));
    }
    (
        200,
        json!({"assembly": assembly, "releases": releases, "results": results}).to_string(),
        Vec::new(),
    )
}

fn rand_sample_cell(dice: &mut Dice, multi: bool) -> String {
    let gt = if multi {
        dice.pick(&[
            "0/0", "0/1", "0/2", "1/2", "1/1", "2/2", "./.", "./1", "0|1", "1",
        ])
    } else {
        dice.pick(&["0/0", "0/1", "1/1", "0|1", "1", "0", "./.", "./1", "0/0"])
    };
    match dice.below(12) {
        0 => format!("{gt}:0:0:{}", if multi { "0,0,0" } else { "0,0" }),
        1 => format!("{gt}:.:.:{}", if multi { "20,20,0" } else { "20,20" }),
        2 if !multi => format!(
            "{gt}:30:99:.:{}",
            dice.pick(&["0.0", "0.004", "0.005", "0.245", "0.445", "0.645", "0.9"])
        ),
        _ => {
            let dp = dice.pick(&["5", "10", "20", "40", "200", "250"]);
            let gq = dice.pick(&["9", "19", "20", "99", "."]);
            let ad = if multi {
                dice.pick(&["40,0,0", "20,20,0", "0,10,30", "10,15,15", "0,0,0"])
            } else {
                dice.pick(&[
                    "40,0", "249,1", "199,1", "152,49", "151,49", "111,89", "71,129", "20,20",
                    "0,40", "0,0",
                ])
            };
            format!("{gt}:{dp}:{gq}:{ad}:.")
        }
    }
}

fn rand_reply(dice: &mut Dice, chrom: &str, pos: usize, alt: &str) -> Value {
    let gnomad = match dice.below(5) {
        0 => json!({
            "status": "seen", "allele_count": 5, "allele_number": 10000, "frequency": 0.0005, "homozygotes": 0,
            "highest": {"group": "nfe", "allele_count": 5, "allele_number": 10000, "frequency": 0.0005, "homozygotes": 0},
            "groups": [{"group": "nfe", "allele_count": 5, "allele_number": 10000, "frequency": 0.0005, "homozygotes": 0}],
            "warnings": []
        }),
        1 => json!({
            "status": "seen", "allele_count": 500, "allele_number": 10000, "frequency": 0.05, "homozygotes": 0,
            "highest": {"group": "nfe", "allele_count": 500, "allele_number": 10000, "frequency": 0.05, "homozygotes": 0},
            "groups": [{"group": "nfe", "allele_count": 500, "allele_number": 10000, "frequency": 0.05, "homozygotes": 0}],
            "warnings": []
        }),
        2 => json!({
            "status": "seen", "allele_count": 25, "allele_number": 500, "frequency": 0.05, "homozygotes": 0,
            "highest": {"group": "nfe", "allele_count": 25, "allele_number": 500, "frequency": 0.05, "homozygotes": 0},
            "groups": [{"group": "nfe", "allele_count": 25, "allele_number": 500, "frequency": 0.05, "homozygotes": 0}],
            "warnings": []
        }),
        3 => json!({"status": "not_seen"}),
        _ => json!({"status": "not_covered", "reason": "low coverage"}),
    };
    let name = |gene: &str, tx: &str, csq: &str| {
        let kind = if tx.starts_with("NR_") { "n" } else { "c" };
        json!({
            "gene": gene, "transcript": tx, "canonical": true,
            "hgvs_c": format!("{tx}:{kind}.10T>{alt}"), "consequence": csq,
            "catalog": "refseq", "strand": "+",
            "location": {"region": "exon", "number": 1, "total": 9}
        })
    };
    let hgvs_g = format!("NC_000001.11:g.{pos}T>{alt}");
    match dice.below(10) {
        0 => {
            json!({"status": "error", "error": {"code": "reference_mismatch", "message": "bad ref"}})
        }
        1 => {
            json!({"status": "ok", "hgvs_g": hgvs_g, "names_available": 0, "names": [], "clinvar": {"status": "no_match"}, "gnomad": gnomad})
        }
        2 => json!({
            "status": "ok", "hgvs_g": hgvs_g, "names_available": 2,
            "names": [name("GXA", "NM_000001.1", "missense"), name("GXB", "NM_000001.2", "Missense")],
            "clinvar": {"status": "no_match"}, "gnomad": gnomad
        }),
        3 => json!({
            "status": "ok", "hgvs_g": hgvs_g, "names_available": 2,
            "names": [name("GXA", "NM_000002.1", "Missense"), name("NBR2", "NR_002970.2", "Intronic")],
            "clinvar": {"status": "no_match"}, "gnomad": gnomad
        }),
        _ => {
            let csq = dice.pick(&[
                "missense",
                "Missense",
                "frameshift",
                "nonsense",
                "splice_donor",
                "SPLICE_DONOR",
                "splice_acceptor",
                "SPLICE_ACCEPTOR",
                "splice_region",
                "synonymous",
                "intronic",
                "Intronic",
                "start_codon",
                "unknown",
                "future_effect",
            ]);
            let gene = if chrom == "chr1" || dice.below(2) == 0 {
                "GXA"
            } else {
                "GXB"
            };
            json!({
                "status": "ok", "hgvs_g": hgvs_g, "names_available": 1,
                "names": [name(gene, "NM_000003.1", csq)],
                "clinvar": {"status": "no_match"}, "gnomad": gnomad
            })
        }
    }
}

fn wait_diagram(page: &mut Page<'_>, kind: &str, within: Option<&str>) -> Value {
    let call = json!({"do": "diagram", "kind": kind, "within": within});
    let first = page.wait(&call).unwrap();
    if first.get("soFar").is_some() {
        page.work().unwrap();
        let next = page.wait(&call).unwrap();
        assert!(
            next.get("soFar").is_none(),
            "diagram {kind} ({within:?}) still waiting after work(): {next}; progress={}",
            page.progress()
        );
        next
    } else {
        first
    }
}

struct GeneratedCase {
    index: usize,
    vcf: String,
    ped: Option<String>,
    roles: Option<Value>,
    build: &'static str,
    within: Option<&'static str>,
    cli_roles: Vec<String>,
}

fn generate_trio_roles(
    mode: usize,
    sex: Option<&str>,
    build: &str,
) -> (Option<String>, Option<Value>, Vec<String>) {
    let sex_code = match sex {
        Some("male") => "1",
        Some("female") => "2",
        _ => "0",
    };
    let (ped, roles, mut cli_roles) = match mode {
        0 => (
            Some(format!(
                "F\tKID\tDAD\tMUM\t{sex_code}\t2\nF\tDAD\t0\t0\t1\t1\nF\tMUM\t0\t0\t2\t1\n"
            )),
            None,
            Vec::new(),
        ),
        1 => (None, None, Vec::new()),
        _ => {
            let mut r = json!({"child": "KID", "father": "DAD", "mother": "MUM"});
            let mut a = vec![
                "--child".into(),
                "KID".into(),
                "--father".into(),
                "DAD".into(),
                "--mother".into(),
                "MUM".into(),
            ];
            if let Some(s) = sex {
                r["sex"] = json!(s);
                a.extend(["--sex".into(), s.into()]);
            }
            (None, Some(r), a)
        }
    };
    cli_roles.extend(["--assembly".into(), build.into()]);
    (ped, roles, cli_roles)
}

fn generate_trios(count: usize) -> (Vec<GeneratedCase>, BTreeMap<String, Value>) {
    let mut dice = Dice(114_300);
    let mut replies = BTreeMap::new();
    let mut cases = Vec::with_capacity(count);
    for index in 0..count {
        let sex = [Some("male"), Some("female"), None][dice.below(3)];
        let build = if dice.below(2) == 0 {
            "GRCh38"
        } else {
            "GRCh37"
        };
        let mode = index % 3;
        let has_other = mode != 1 && dice.below(3) == 0;
        let header_ped = if mode == 1 {
            "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n"
        } else {
            ""
        };
        let samples = if has_other {
            "KID\tDAD\tMUM\tOTHER"
        } else {
            "KID\tDAD\tMUM"
        };
        let mut vcf = format!(
            "##fileformat=VCFv4.2\n##reference={build}\n{header_ped}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\t{samples}\n"
        );
        for n in 0..7 {
            let par2 = if build == "GRCh38" {
                155_800_000
            } else {
                155_000_000
            };
            let (chrom, pos) = match dice.below(7) {
                0 => ("chrX", 100_000 + index * 20 + n),
                1 => ("chrX", 50_000_000 + index * 20 + n),
                2 => ("chrX", par2 + index * 20 + n),
                3 => ("chrY", 5_000_000 + index * 20 + n),
                4 => ("chrM", 100 + index * 20 + n),
                _ => ("chr1", 1000 + index * 20 + n),
            };
            let alt = match dice.below(10) {
                0 => "C,G",
                1 => "<DEL>",
                2 => "*",
                3 => ".",
                _ => "A",
            };
            let multi = alt == "C,G";
            let flt = dice.pick(&["PASS", "PASS", "LowQual", "."]);
            let (k, d, m) = if has_other && dice.below(4) == 0 && !multi {
                (
                    "0/0:40:99:40,0:.".into(),
                    "0/0:40:99:40,0:.".into(),
                    "0/0:40:99:40,0:.".into(),
                )
            } else {
                (
                    rand_sample_cell(&mut dice, multi),
                    rand_sample_cell(&mut dice, multi),
                    rand_sample_cell(&mut dice, multi),
                )
            };
            let extra = if has_other {
                format!("\t{}", rand_sample_cell(&mut dice, multi))
            } else {
                String::new()
            };
            vcf.push_str(&format!(
                "{chrom}\t{pos}\t.\tT\t{alt}\t50\t{flt}\t.\tGT:DP:GQ:AD:AF\t{k}\t{d}\t{m}{extra}\n"
            ));
            for a in alt.split(',') {
                if matches!(a, "A" | "C" | "G") {
                    let wire_chrom = if chrom == "chrM" { "chrMT" } else { chrom };
                    replies.insert(
                        format!("{wire_chrom}|{pos}|T|{a}"),
                        rand_reply(&mut dice, chrom, pos, a),
                    );
                }
            }
        }
        let within = [
            None,
            Some("pass"),
            Some("depth >= 10"),
            Some("gene = GXA"),
            Some("rare"),
            Some("well_read"),
        ][(index / 3) % 6];
        let (ped, roles, cli_roles) = generate_trio_roles(mode, sex, build);
        cases.push(GeneratedCase {
            index,
            vcf,
            ped,
            roles,
            build,
            within,
            cli_roles,
        });
    }
    (cases, replies)
}

fn generate_tumors(count: usize) -> (Vec<GeneratedCase>, BTreeMap<String, Value>) {
    let mut dice = Dice(114_600);
    let mut replies = BTreeMap::new();
    let mut cases = Vec::with_capacity(count);
    for index in 0..count {
        let build = if dice.below(2) == 0 {
            "GRCh38"
        } else {
            "GRCh37"
        };
        let header_roles = index % 2 == 0;
        let cols = if index % 4 < 2 { "N1\tT1" } else { "T1\tN1" };
        let hdr = if header_roles {
            "##tumor_sample=T1\n##normal_sample=N1\n"
        } else {
            ""
        };
        let mut vcf = format!(
            "##fileformat=VCFv4.2\n##reference={build}\n{hdr}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\t{cols}\n"
        );
        for n in 0..7 {
            let pos = 1000 + index * 20 + n;
            let alt = match dice.below(10) {
                0 => "C,G",
                1 => "<DEL>",
                2 => ".",
                _ => "A",
            };
            let multi = alt == "C,G";
            let flt = dice.pick(&["PASS", "PASS", "weak_evidence", "."]);
            let (a, b) = (
                rand_sample_cell(&mut dice, multi),
                rand_sample_cell(&mut dice, multi),
            );
            vcf.push_str(&format!(
                "chr7\t{pos}\t.\tT\t{alt}\t50\t{flt}\t.\tGT:DP:GQ:AD:AF\t{a}\t{b}\n"
            ));
            for allele in alt.split(',') {
                if matches!(allele, "A" | "C" | "G") {
                    replies.insert(
                        format!("chr7|{pos}|T|{allele}"),
                        rand_reply(&mut dice, "chr7", pos, allele),
                    );
                }
            }
        }
        let within = [
            None,
            Some("pass"),
            Some("depth >= 10"),
            Some("gene = GXA"),
            Some("rare"),
        ][(index / 2) % 5];
        let (roles, mut cli_roles) = if header_roles {
            (None, Vec::new())
        } else {
            (
                Some(json!({"tumor": "T1", "normal": "N1"})),
                vec![
                    "--tumor".into(),
                    "T1".into(),
                    "--normal".into(),
                    "N1".into(),
                ],
            )
        };
        cli_roles.extend(["--assembly".into(), build.into()]);
        cases.push(GeneratedCase {
            index,
            vcf,
            ped: None,
            roles,
            build,
            within,
            cli_roles,
        });
    }
    (cases, replies)
}

struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "hgvs-diagram-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn verify_one_case_against_cli(
    svc: ReplyService<'_>,
    url: &str,
    c: &GeneratedCase,
    (vcf_path, ped_path): (&Path, Option<&PathBuf>),
    circle_kind: &str,
    focal_sample: &str,
    selected_samples: &[Option<&str>],
) {
    let mut base_circ: Option<Value> = None;
    let mut base_sh: Option<Value> = None;
    let mut base_fx: Option<Value> = None;
    for &chosen in selected_samples {
        let mut ask = Map::new();
        if let Some(ped) = &c.ped {
            ask.insert("ped".into(), json!(ped));
        }
        if let Some(roles) = &c.roles {
            ask.insert("roles".into(), roles.clone());
        }
        if let Some(s) = chosen {
            ask.insert("sample".into(), json!(s));
        }
        ask.insert("columns".into(), json!(["position"]));
        let mut page = Page::start(svc, &c.vcf, &Value::Object(ask), Some(c.build)).unwrap();
        page.read().unwrap();
        let circ = wait_diagram(&mut page, circle_kind, c.within);
        let sh = wait_diagram(&mut page, "shares", c.within);
        let fx = wait_diagram(&mut page, "effects", c.within);

        assert_eq!(
            sh["sample"], focal_sample,
            "case {} {chosen:?}: sh sample",
            c.index
        );
        assert_eq!(
            fx["sample"], focal_sample,
            "case {} {chosen:?}: fx sample",
            c.index
        );
        assert_eq!(
            sh["total"], fx["total"],
            "case {} {chosen:?}: chart totals",
            c.index
        );
        let bar_sum: u64 = sh["bars"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["count"].as_u64().unwrap())
            .sum();
        assert_eq!(
            bar_sum + sh["notCounted"]["count"].as_u64().unwrap(),
            sh["total"]["count"].as_u64().unwrap(),
            "case {} {chosen:?}: share sum == total",
            c.index
        );
        if let Some(w) = &base_circ {
            assert_eq!(&circ, w, "case {} {chosen:?}: circles changed", c.index);
        } else {
            base_circ = Some(circ.clone());
        }
        if let Some(w) = &base_sh {
            assert_eq!(&sh, w, "case {} {chosen:?}: shares changed", c.index);
        } else {
            base_sh = Some(sh.clone());
        }
        if let Some(w) = &base_fx {
            assert_eq!(&fx, w, "case {} {chosen:?}: effects changed", c.index);
        } else {
            base_fx = Some(fx.clone());
        }

        let mut args = c.cli_roles.clone();
        if let Some(p) = ped_path {
            args.extend(["--ped".into(), p.display().to_string()]);
        }
        if let Some(s) = chosen {
            args.extend(["--sample".into(), s.into()]);
        }
        let mut seen: BTreeMap<String, u64> = BTreeMap::new();
        for ans in [&circ, &sh, &fx] {
            for (line, want) in filter_checks(ans) {
                if let Some(&prev) = seen.get(&line) {
                    assert_eq!(
                        prev, want,
                        "case {} ({circle_kind}, sample={chosen:?}): conflicting counts for `{line}`",
                        c.index
                    );
                    continue;
                }
                let got = cli_matched(url, vcf_path, &args, &line);
                assert_eq!(
                    got, want,
                    "case {} ({circle_kind}, within={:?}, sample={chosen:?}): CLI `{line}`",
                    c.index, c.within
                );
                seen.insert(line, want);
            }
        }
    }
}

fn verify_cases_against_cli(
    cases: &[GeneratedCase],
    replies: Arc<BTreeMap<String, Value>>,
    circle_kind: &str,
    focal_sample: &str,
    selected_samples: &[Option<&str>],
) {
    let dir = ScratchDir::new(circle_kind);
    let paths: Vec<(PathBuf, Option<PathBuf>)> = cases
        .iter()
        .map(|c| {
            let vcf_path = dir.0.join(format!("case_{}.vcf", c.index));
            fs::write(&vcf_path, &c.vcf).unwrap();
            let ped_path = c.ped.as_ref().map(|text| {
                let p = dir.0.join(format!("case_{}.ped", c.index));
                fs::write(&p, text).unwrap();
                p
            });
            (vcf_path, ped_path)
        })
        .collect();
    let replies_srv = Arc::clone(&replies);
    serve(
        move |call| serve_map(&replies_srv, call),
        |url| {
            let workers = 4.min(cases.len().max(1));
            let chunk_size = cases.len().div_ceil(workers);
            std::thread::scope(|scope| {
                for (chunk, path_chunk) in cases.chunks(chunk_size).zip(paths.chunks(chunk_size)) {
                    let replies_w = Arc::clone(&replies);
                    scope.spawn(move || {
                        let svc = |call: &Call| serve_map(&replies_w, call);
                        for (c, (vcf_path, ped_path)) in chunk.iter().zip(path_chunk) {
                            verify_one_case_against_cli(
                                &svc,
                                url,
                                c,
                                (vcf_path, ped_path.as_ref()),
                                circle_kind,
                                focal_sample,
                                selected_samples,
                            );
                        }
                    });
                }
            });
            Ok(())
        },
    )
    .unwrap();
}

/// Fast randomized CLI parity check run on every `cargo test` (6 trios + 5 tumors, every person selected once).
#[test]
fn random_trios_and_tumors_match_cli_with_every_sample_selected() {
    let (trios, trio_replies) = generate_trios(6);
    verify_cases_against_cli(
        &trios,
        Arc::new(trio_replies),
        "family",
        "KID",
        &[None, Some("KID"), Some("DAD"), Some("MUM")],
    );
    let (tumors, tumor_replies) = generate_tumors(5);
    verify_cases_against_cli(
        &tumors,
        Arc::new(tumor_replies),
        "tumor_normal",
        "T1",
        &[None, Some("T1"), Some("N1")],
    );
}

/// Full 300-trio CLI parity proof: every circle part, question, share bar and effect bar against `hgvs vcf --filter` with every person selected once.
#[test]
#[ignore]
fn three_hundred_random_trios_match_cli_with_every_sample_selected() {
    let (trios, replies) = generate_trios(300);
    verify_cases_against_cli(
        &trios,
        Arc::new(replies),
        "family",
        "KID",
        &[None, Some("KID"), Some("DAD"), Some("MUM")],
    );
}

/// Full 300-tumor CLI parity proof: every circle part, share bar and effect bar against `hgvs vcf --filter` with every person selected once.
#[test]
#[ignore]
fn three_hundred_random_tumors_match_cli_with_every_sample_selected() {
    let (tumors, replies) = generate_tumors(300);
    verify_cases_against_cli(
        &tumors,
        Arc::new(replies),
        "tumor_normal",
        "T1",
        &[None, Some("T1"), Some("N1")],
    );
}
