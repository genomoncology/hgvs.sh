//! Shared `conformance/files/` cases and web-reader checks for circles and chart bars.
mod native;
mod workbook;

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
    static SERVICE: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../../conformance/files/service.json")).unwrap()
    });
    let route = &SERVICE["vcf"];
    let assembly = body["assembly"]
        .as_str()
        .unwrap_or_else(|| route["assembly"].as_str().unwrap());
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
    let mut releases = route["releases"].clone();
    if wants_gnomad {
        releases["gnomad"] = route["whenRequested"]["gnomad"].clone();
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
        let mut args = c.cli_roles.clone();
        if let Some(p) = ped_path {
            args.extend(["--ped".into(), p.display().to_string()]);
        }
        if let Some(s) = chosen {
            args.extend(["--sample".into(), s.into()]);
        }
        if let Some(within @ "depth >= 10") = c.within {
            let rows = cli_matched(url, vcf_path, &args, within);
            assert_eq!(circ["whole"]["count"], rows, "case {} {chosen:?}", c.index);
        } else {
            for (base, answer) in [
                (&mut base_circ, &circ),
                (&mut base_sh, &sh),
                (&mut base_fx, &fx),
            ] {
                assert_eq!(
                    base.get_or_insert_with(|| answer.clone()),
                    answer,
                    "case {} {chosen:?}",
                    c.index
                );
            }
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

/// Fast randomized CLI parity check run on every `cargo test` (9 trios + 5 tumors, every person selected once).
#[test]
fn random_trios_and_tumors_match_cli_with_every_sample_selected() {
    let (trios, trio_replies) = generate_trios(9);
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

fn collect_counts<'a>(
    expected: &mut BTreeMap<(&'a str, String), Value>,
    kind: &'a str,
    diagram: &Value,
) {
    for key in [
        "whole",
        "unsettled",
        "none",
        "passedTumorOnly",
        "total",
        "notCounted",
        "unknown",
    ] {
        if let Some(s) = diagram.get(key) {
            expected.insert((kind, key.to_owned()), s.clone());
        }
    }
    for key in ["parts", "bars"] {
        for s in diagram[key].as_array().into_iter().flatten() {
            expected.insert((kind, s["id"].as_str().unwrap().to_owned()), s.clone());
        }
    }
    for q in diagram["questions"].as_array().into_iter().flatten() {
        for (n, f) in [
            ("count", "filter"),
            ("wellRead", "wellReadFilter"),
            ("notWellRead", "notWellReadFilter"),
            ("withoutAReading", "withoutAReadingFilter"),
            ("unknown", "unknownFilter"),
        ] {
            let id = format!("{}.{}", q["id"].as_str().unwrap(), n);
            expected.insert(("questions", id), json!({"count":q[n],"filter":q[f]}));
        }
    }
}

fn check_count_filter(
    svc: ReplyService<'_>,
    text: &str,
    ask: &Value,
    url: &str,
    path: &Path,
    args: &[String],
    row: &Value,
) {
    let line = row["filter"].as_str().unwrap();
    let mut question = ask.clone();
    question["filter"] = json!(line);
    let mut reader = Page::open(svc, text, &question).unwrap();
    let listing = reader
        .wait(&json!({"do":"page","from":0,"count":100}))
        .unwrap();
    let expected_rows: Vec<_> = listing["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| json!([e["row"], e["alt"]]))
        .collect();
    let out = command()
        .args(["--url", url, "--json", "vcf"])
        .arg(path)
        .args(args)
        .args(["--filter", line, "--fields", "names,clinvar"])
        .output()
        .unwrap();
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "{line}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut listed = Vec::new();
    for record in String::from_utf8(out.stdout).unwrap().lines() {
        let record: Value = serde_json::from_str(record).unwrap();
        for alt in record["matched"].as_array().unwrap() {
            listed.push(json!([record["row"], alt]));
        }
    }
    assert_eq!(listed, expected_rows, "{line}");
    assert_eq!(listed.len(), row["count"], "{line}");
}

#[test]
fn counts_list_every_filter_in_the_reader() {
    let cases = questions();
    for case in cases["charts"].as_array().unwrap() {
        let folder = case["folder"].as_str().unwrap();
        let circle = case["circle"].as_str();
        let dir = files_dir().join(folder);
        let path = dir.join("variants.vcf");
        let text = fs::read_to_string(&path).unwrap();
        let ped = dir.join("family.ped");
        let mut args = Vec::new();
        let mut ask = json!({"columns":["position"]});
        if ped.exists() {
            args.extend(["--ped".to_owned(), ped.display().to_string()]);
            ask["ped"] = json!(fs::read_to_string(&ped).unwrap());
        }
        let replies: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("replies.json")).unwrap()).unwrap();
        let svc = |call: &Call| serve_replies(&replies, call);
        let copy = replies.clone();
        serve(
            move |call| serve_replies(&copy, call),
            |url| {
                for question in cases["within"].as_array().unwrap() {
                    let within = question["filter"].as_str();
                    let mut page = Page::open(&svc, &text, &ask).unwrap();
                    let mut vcf = hgvs_sh::Vcf::open(&path)
                        .unwrap()
                        .with_client(&hgvs_sh::Client::new(url).unwrap());
                    if ped.exists() {
                        vcf = vcf.ped(&ped).unwrap();
                    }
                    let run = |flags: &[&str]| {
                        let mut cmd = command();
                        cmd.args(["--url", url, "vcf"])
                            .arg(&path)
                            .args(&args)
                            .arg("--counts")
                            .args(flags);
                        if let Some(line) = within {
                            cmd.args(["--filter", line]);
                        }
                        let out = cmd.output().unwrap();
                        assert!(
                            out.status.success(),
                            "{folder}: {}",
                            String::from_utf8_lossy(&out.stderr)
                        );
                        String::from_utf8(out.stdout).unwrap()
                    };
                    let rows: Vec<Value> = serde_json::from_str(&run(&["--json"])).unwrap();
                    let mut expected = BTreeMap::new();
                    for kind in circle.into_iter().chain(["shares", "effects"]) {
                        let diagram = wait_diagram(&mut page, kind, within);
                        let native = match kind {
                            "family" => vcf.family_counts(within),
                            "tumor_normal" => vcf.tumor_normal_counts(within),
                            "shares" => vcf.share_bars(within),
                            _ => vcf.effect_bars(within),
                        }
                        .unwrap();
                        assert_eq!(json!(native), diagram, "{folder} {kind} {within:?}");
                        if let Some(positions) = question["positions"].as_array() {
                            let total = diagram.get("whole").unwrap_or(&diagram["total"]);
                            assert_eq!(total["count"], positions.len(), "{folder} {kind}");
                        }
                        collect_counts(&mut expected, kind, &diagram);
                    }
                    let mut table = "group\tpart\tcount\tfilter\n".to_owned();
                    for row in &rows {
                        let group = row["group"].as_str().unwrap();
                        if group == "two_hits" {
                            let why = cases["twoHits"]["omitted"].as_str().unwrap();
                            assert_eq!(row, &json!({"group":group,"omitted":why}));
                            table.push_str(&format!("{group}\t{why}\t\t\n"));
                            continue;
                        }
                        let part = row["part"].as_str().unwrap();
                        let want = expected.remove(&(group, part.to_owned())).unwrap();
                        assert_eq!(row["count"], want["count"], "{folder} {part}");
                        assert_eq!(row["filter"], want["filter"], "{folder} {part}");
                        let line = row["filter"].as_str().unwrap();
                        check_count_filter(&svc, &text, &ask, url, &path, &args, row);
                        table.push_str(&format!("{group}\t{part}\t{}\t{line}\n", row["count"]));
                    }
                    assert!(expected.is_empty(), "{folder} {expected:?}");
                    assert_eq!(run(&[]), table, "{folder}");
                    let offline: Vec<Value> =
                        serde_json::from_str(&run(&["--no-lookup", "--json"])).unwrap();
                    let mut local: Vec<_> = rows
                        .into_iter()
                        .filter(|r| r["group"] != "effects")
                        .collect();
                    local.push(json!({"group":"effects","omitted":"Lookups disabled"}));
                    assert_eq!(offline, local, "{folder}");
                }
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn counts_from_standard_input_match_the_file_when_nothing_matches() {
    let case = &questions()["empty"];
    let path = files_dir()
        .join(case["folder"].as_str().unwrap())
        .join("variants.vcf");
    let line = case["filter"].as_str().unwrap();
    let args = ["--counts", "--json", "--no-lookup", "--filter", line];
    let file = command().arg("vcf").arg(&path).args(args).output().unwrap();
    let pipe = command()
        .args(["vcf", "-"])
        .args(args)
        .stdin(fs::File::open(path).unwrap())
        .output()
        .unwrap();
    assert!(
        file.status.success(),
        "{}",
        String::from_utf8_lossy(&file.stderr)
    );
    assert!(
        pipe.status.success(),
        "{}",
        String::from_utf8_lossy(&pipe.stderr)
    );
    assert_eq!(file.stdout, pipe.stdout);
    let rows: Vec<Value> = serde_json::from_slice(&pipe.stdout).unwrap();
    assert_eq!(
        rows.last(),
        Some(&json!({"group":"effects","omitted":"Lookups disabled"}))
    );
    for row in &rows[..rows.len() - 1] {
        assert_eq!(row["count"], 0);
        assert!(row["filter"].as_str().unwrap().contains(line));
    }
}

fn questions() -> Value {
    serde_json::from_slice(&fs::read(files_dir().join("questions.json")).unwrap()).unwrap()
}

fn check_selection(
    case: &Value,
    v: &hgvs_sh::Vcf,
    path: &Path,
    args: &[String],
    url: Option<&str>,
) {
    let line = case["filter"].as_str().unwrap();
    let rows = v.rows().filter(line).collect().unwrap();
    let found: Vec<_> = rows.iter().map(|r| json!([r.row, r.alt])).collect();
    assert_eq!(json!(found), case["expected"], "{line}");
    let mut cmd = command();
    if let Some(url) = url {
        cmd.args(["--url", url]);
    }
    cmd.args(["--json", "vcf"])
        .arg(path)
        .args(args)
        .args(["--filter", line]);
    if url.is_none() {
        cmd.arg("--no-lookup");
    }
    let out = cmd.output().unwrap();
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "{line}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut pairs = vec![];
    for record in String::from_utf8(out.stdout).unwrap().lines() {
        let row: Value = serde_json::from_str(record).unwrap();
        for alt in row["matched"].as_array().unwrap() {
            pairs.push(json!([row["row"], alt]));
        }
    }
    assert_eq!(json!(pairs), case["expected"], "{line}");
}

fn check_file_errors(single: &hgvs_sh::Vcf, path: &Path, cases: &Value) {
    for case in cases["errors"].as_array().unwrap() {
        let line = case["filter"].as_str().unwrap();
        assert_eq!(single.count(Some(line)).unwrap_err().code(), case["code"]);
        let out = command()
            .args(["--json", "vcf"])
            .arg(path)
            .args(["--no-lookup", "--filter", line])
            .output()
            .unwrap();
        assert!(out.stdout.is_empty());
        let error = &summary(&out)["error"];
        let expected = case.get("command").unwrap_or(case);
        assert_eq!(error["code"], expected["code"], "{line}");
        if let Some(message) = expected.get("message") {
            assert_eq!(error["message"], *message, "{line}");
        }
    }
}

#[test]
fn shared_file_questions() {
    let cases = questions();
    let people = &cases["people"];
    let open = |case: &Value| {
        let dir = files_dir().join(case["folder"].as_str().unwrap());
        let path = dir.join("variants.vcf");
        let mut file = hgvs_sh::Vcf::open(&path).unwrap();
        let mut args = vec![];
        if let Some(sample) = case["sample"].as_str() {
            file = file.sample(sample);
            args.extend(["--sample".to_string(), sample.to_string()]);
        }
        if case["ped"] == true {
            let ped = dir.join("family.ped");
            file = file.ped(&ped).unwrap();
            args.extend(["--ped".to_string(), ped.display().to_string()]);
        }
        (file, path, args)
    };
    let (v, path, args) = open(people);
    for case in people["questions"].as_array().unwrap() {
        check_selection(case, &v, &path, &args, None);
    }
    for pick in people["choices"].as_array().unwrap() {
        let name = pick["field"].as_str().unwrap();
        let choices = v.choices(name).unwrap();
        if let Some(counts) = pick.get("counts") {
            let found: Map<_, _> = choices
                .values
                .iter()
                .map(|c| (c.value.clone(), json!(c.count)))
                .collect();
            assert_eq!(json!(found), *counts, "{name}");
        } else if let Some(range) = pick.get("range") {
            let found = choices.range.unwrap();
            assert_eq!(
                (found.from, found.to),
                (range[0].as_f64().unwrap(), range[1].as_f64().unwrap()),
                "{name}"
            );
        } else {
            assert_eq!(json!(choices.missing), pick["missing"], "{name}");
        }
    }
    for case in cases["filters"].as_array().unwrap() {
        let (v, path, args) = open(case);
        if case["lookup"] == true {
            let replies =
                serde_json::from_slice(&fs::read(path.with_file_name("replies.json")).unwrap())
                    .unwrap();
            serve(
                move |c| serve_replies(&replies, c),
                |url| {
                    check_selection(
                        case,
                        &open(case)
                            .0
                            .with_client(&hgvs_sh::Client::new(url).unwrap()),
                        &path,
                        &args,
                        Some(url),
                    );
                    Ok(())
                },
            )
            .unwrap();
        } else {
            check_selection(case, &v, &path, &args, None);
        }
    }
    let (single, path, _) = open(&cases["empty"]);
    check_file_errors(&single, &path, &cases);
    let note = &cases["note"];
    let (mut v, _, _) = open(note);
    let row = note["row"].as_u64().unwrap() as usize;
    let alt = note["alt"].as_str().unwrap();
    let text = note["text"].as_str().unwrap();
    v.set_note(row, alt, text).unwrap();
    let dir = ScratchDir::new("shared-note");
    let path = dir.0.join("noted.vcf.gz");
    let failed = &cases["failedSave"];
    let absent = dir
        .0
        .join(failed["directory"].as_str().unwrap())
        .join("out.vcf");
    assert_eq!(v.save(absent).unwrap_err().code(), failed["code"]);
    assert_eq!(json!(v.note_counts().unsaved), failed["unsaved"]);
    v.save(&path).unwrap();
    assert_eq!(json!(v.note_counts().unsaved), failed["afterRetry"]);
    let notes = hgvs_sh::Vcf::open(path).unwrap().notes();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].row, notes[0].alt.as_str(), notes[0].note.as_str()),
        (row, alt, text)
    );
}

#[test]
fn missing_frequency_needs_a_source() {
    let case = &questions()["noGnomad"];
    let status = case["status"].as_u64().unwrap() as u16;
    let body = case["reply"].to_string();
    serve(
        move |_| (status, body.clone(), Vec::new()),
        |url| {
            let file = hgvs_sh::Vcf::open(files_dir().join(case["file"].as_str().unwrap()))
                .unwrap()
                .with_client(&hgvs_sh::Client::new(url).unwrap());
            let error = file.count(case["filter"].as_str()).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains(case["reply"]["error"]["code"].as_str().unwrap()),
                "{error}"
            );
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn shared_file_frame_preserves_unknown_frequency_and_text_page() {
    let cases = questions();
    check_frame(&cases["frame"]);
    check_frame(&cases["frequency"]);
}

fn check_frame(case: &Value) {
    use hgvs_sh::vcf::{Cell, Values};
    let dir = files_dir();
    let replies =
        serde_json::from_slice(&fs::read(dir.join(case["replies"].as_str().unwrap())).unwrap())
            .unwrap();
    serve(
        move |call| serve_replies(&replies, call),
        |url| {
            let file = hgvs_sh::Vcf::open(dir.join(case["file"].as_str().unwrap()))
                .unwrap()
                .with_client(&hgvs_sh::Client::new(url).unwrap());
            let names = case["values"].as_object().unwrap().keys().cloned();
            for column in file.rows().columns(names).frame().unwrap() {
                let values = match column.values {
                    Values::Integer(v) => json!(v),
                    Values::Number(v) => json!(v),
                    Values::Boolean(v) => json!(v),
                    Values::Text(v) => json!(v),
                    Values::Partners(v) => json!(v),
                };
                let name = &column.name;
                assert_eq!(values, case["values"][name], "{name}");
                if let Some(states) = case["states"].get(name) {
                    assert_eq!(json!(column.states), *states, "{name}");
                } else {
                    assert!(column.states.is_empty());
                }
            }
            if case["file"] == "frequency.vcf" {
                let choices = file.choices("gnomad_any_group_af").unwrap();
                assert_eq!(json!(choices.range), json!({"from":0.0,"to":0.49}));
                assert_eq!(choices.missing, Some(3));
            } else {
                // The viewer reads the adjacent gnomAD status to explain a blank frequency.
                let rows = file.rows().columns(["gnomad_max_af"]).collect().unwrap();
                assert_eq!(rows[1].lines[0][0], Cell::Text(String::new()));
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn shared_file_order_and_people() {
    use hgvs_sh::vcf::Cell;
    let case = &questions()["ordered"];
    let path = files_dir()
        .join(case["folder"].as_str().unwrap())
        .join("variants.vcf");
    for q in [case, &case["again"], case] {
        let sample = q["sample"].as_str().unwrap();
        let order = q["order"].as_str().unwrap();
        let filter = q["filter"].as_str().unwrap();
        let columns: Vec<String> = serde_json::from_value(q["columns"].clone()).unwrap();
        let expected: Vec<Vec<_>> = q["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                row.as_array()
                    .unwrap()
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string())
                    })
                    .collect()
            })
            .collect();
        let v = hgvs_sh::Vcf::open(&path).unwrap().sample(sample);
        let got = v
            .rows()
            .columns(columns.clone())
            .order(order)
            .filter(filter)
            .collect()
            .unwrap();
        let lines: Vec<_> = got.into_iter().flat_map(|r| r.lines).collect();
        assert_eq!(
            lines,
            expected
                .iter()
                .map(|row| row.iter().cloned().map(Cell::Text).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
        let out = command()
            .args(["--tsv", "vcf"])
            .arg(&path)
            .args([
                "--no-lookup",
                "--sample",
                sample,
                "--columns",
                &columns.join(","),
                "--filter",
                filter,
                "--sort",
                order,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        let want: Vec<_> = std::iter::once(&columns)
            .chain(&expected)
            .map(|row| row.join("\t"))
            .collect();
        assert_eq!(text.lines().collect::<Vec<_>>(), want);
    }
}

#[test]
fn shared_file_stream_and_invalid_questions() {
    let cases = questions();
    let q = &cases["stream"];
    let path = files_dir().join(q["file"].as_str().unwrap());
    let rows = hgvs_sh::VcfStream::open(&path).unwrap();
    let cells: Vec<_> = rows
        .into_iter()
        .map(|row| {
            let row = row.unwrap();
            json!([row.row, row.chrom, row.pos, row.ref_allele, row.alts[0].alt])
        })
        .collect();
    assert_eq!(json!(cells), q["rows"]);
    let mut v = hgvs_sh::Vcf::open(files_dir().join("single-sample/variants.vcf")).unwrap();
    for bad in cases["invalid"].as_array().unwrap() {
        let error = match bad["operation"].as_str().unwrap() {
            "rows" if bad["order"].is_string() => v
                .rows()
                .order(bad["order"].as_str().unwrap())
                .collect()
                .unwrap_err(),
            "rows" => v
                .rows()
                .columns(serde_json::from_value::<Vec<String>>(bad["columns"].clone()).unwrap())
                .frame()
                .unwrap_err(),
            "choices" => v.choices(bad["field"].as_str().unwrap()).unwrap_err(),
            "note" => v
                .set_note(
                    bad["row"].as_u64().unwrap() as usize,
                    bad["alt"].as_str().unwrap(),
                    "Review",
                )
                .unwrap_err(),
            other => panic!("{other}"),
        };
        assert_eq!(error.code(), bad["code"]);
    }
}

#[test]
fn two_hits_keeps_no_unknown_and_partner_rows_distinct() {
    let q = &questions()["twoHits"];
    let path = files_dir().join(q["file"].as_str().unwrap());
    let replies = serde_json::from_slice(
        &fs::read(files_dir().join(q["replies"].as_str().unwrap())).unwrap(),
    )
    .unwrap();
    let (_, calls) = serve(
        |_| panic!("A local question sent a request"),
        |url| {
            let v = hgvs_sh::Vcf::open(&path)
                .unwrap()
                .with_client(&hgvs_sh::Client::new(url).unwrap());
            assert_eq!(
                json!(v.family_counts(None).unwrap())["twoHitsOmitted"],
                q["omitted"]
            );
            assert_eq!(
                json!(v.choices("TWO_HITS").unwrap())["omitted"],
                q["omitted"]
            );
            Ok(())
        },
    )
    .unwrap();
    assert!(calls.is_empty());
    serve(
        move |call| serve_replies(&replies, call),
        |url| {
            let v = hgvs_sh::Vcf::open(&path)
                .unwrap()
                .with_client(&hgvs_sh::Client::new(url).unwrap());
            let rows = v
                .rows()
                .filter("two_hits")
                .columns(["row"])
                .collect()
                .unwrap();
            assert_eq!(rows.iter().map(|r| r.row).collect::<Vec<_>>(), [1, 2]);
            assert_eq!(
                json!(rows.iter().map(|r| &r.partners).collect::<Vec<_>>()),
                q["partners"]
            );
            let choices = v.choices("two_hits").unwrap();
            let counts: BTreeMap<_, _> =
                choices.values.iter().map(|c| (&c.value, c.count)).collect();
            assert_eq!(json!(counts), json!({"yes":q["yes"],"no":q["no"]}));
            assert_eq!(json!(choices.missing), q["unknown"]);
            v.family_counts(Some("(TWO_HITS)")).unwrap();
            assert_eq!(v.choices("two_hits").unwrap(), choices);
            let d = json!(v.family_counts(Some("pass and TWO_HITS")).unwrap());
            let ask = &d["questions"][3];
            assert_eq!(ask["id"], "two_hits");
            assert_eq!(ask["count"], q["yes"]);
            assert_eq!(ask["byPart"], json!({"child_father":1,"child_mother":1}));
            assert_eq!(ask["unknown"], q["unknown"]);
            assert_eq!(ask["unknownByPart"], json!({"child_father":1}));
            assert_eq!(ask["withoutAReading"], 2);
            assert_eq!(d["whole"]["count"], 2);
            assert_eq!(ask["filter"], "");
            assert_eq!(
                v.count(Some(d["whole"]["filter"].as_str().unwrap()))
                    .unwrap(),
                2
            );
            let empty = json!(
                v.family_counts(Some("position < 100 and two_hits"))
                    .unwrap()
            );
            assert_eq!(empty["questions"][3]["count"], 0);
            assert_eq!(empty["questions"][3]["unknown"], 0);
            // A partner that a narrower question excluded cannot prove a whole-file no.
            assert_eq!(
                json!(v.choices("two_hits").unwrap())["omitted"],
                q["omitted"]
            );
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn every_printed_family_filter_replays_its_count() {
    let hits = &questions()["twoHits"];
    let root = files_dir();
    let mut files = vec![root.join(hits["file"].as_str().unwrap())];
    for dir in fs::read_dir(&root).unwrap().flatten() {
        if dir.path().join("family.ped").exists() {
            files.push(dir.path().join("variants.vcf"));
        }
    }
    for path in files {
        let text = fs::read_to_string(&path).unwrap();
        let ped = path.with_file_name("family.ped");
        let mut args = Vec::new();
        let mut ask = json!({"columns":["position"]});
        let replies = if ped.exists() {
            args.extend(["--ped".to_owned(), ped.display().to_string()]);
            ask["ped"] = json!(fs::read_to_string(&ped).unwrap());
            path.with_file_name("replies.json")
        } else {
            root.join(hits["replies"].as_str().unwrap())
        };
        let replies = replies
            .exists()
            .then(|| serde_json::from_str::<Value>(&fs::read_to_string(replies).unwrap()).unwrap());
        let svc = move |call: &Call| match &replies {
            Some(r) => serve_replies(r, call),
            None => super::lookups::service(call),
        };
        serve(svc.clone(), |url| {
            for (within, paired) in [("pass and (TWO_HITS)", true), ("pass", false)] {
                let run = |flags: &[&str]| {
                    let out = command()
                        .args(["--url", url, "vcf"])
                        .arg(&path)
                        .args(&args)
                        .args(["--counts", "--filter", within])
                        .args(flags)
                        .output()
                        .unwrap();
                    assert!(
                        out.status.success(),
                        "{path:?} {within}: {}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    String::from_utf8(out.stdout).unwrap()
                };
                let rows: Vec<Value> = serde_json::from_str(&run(&["--json"])).unwrap();
                let table = run(&[]);
                assert!(rows.iter().any(|r| r["part"] == "whole"));
                assert_eq!(table.lines().count(), rows.len() + 1);
                for (row, line) in rows.iter().zip(table.lines().skip(1)) {
                    let Some(filter) = row.get("filter") else {
                        assert!(row["omitted"].is_string());
                        continue;
                    };
                    let filter = filter.as_str().unwrap();
                    assert_eq!(line.split('\t').nth(3), Some(filter), "{line}");
                    if !filter.is_empty() {
                        check_count_filter(&svc, &text, &ask, url, &path, &args, row);
                    }
                    let total = matches!(row["part"].as_str(), Some("whole" | "total"));
                    assert_eq!(filter.is_empty(), paired && !total, "{path:?} {row}");
                }
            }
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn the_filter_follows_the_person_but_the_typed_text_stays() {
    let dir = files_dir().join("family-and-tumor");
    let text = fs::read_to_string(dir.join("variants.vcf")).unwrap();
    let ped = fs::read_to_string(dir.join("family.ped")).unwrap();
    let ask = json!({"columns":["position","tumor.depth"], "ped":ped});
    let mut page = Page::open(&|_| unreachable!(), &text, &ask).unwrap();
    let own = "depth >= 60 or position = 400";
    let mut view = json!({"file":"variants.vcf", "own":own, "people":{"child":"KID","tumor":"T1"}});
    // The child has depth 40 throughout. The tumor has 80 and carries rows 1–3,
    // of which the normal sample carries only row 3.
    for (action, filter, positions) in [
        (
            json!({"type":"show"}),
            "child.depth >= 60 or position = 400",
            vec![400],
        ),
        (
            json!({"type":"pair","pair":true}),
            "tumor.depth >= 60 or position = 400",
            vec![100, 200, 300, 400],
        ),
        (
            json!({"type":"part","id":"tumor_only"}),
            "genotype = any and tumor.genotype in (het, hom) and normal.genotype = ref and (tumor.depth >= 60 or position = 400)",
            vec![100, 200],
        ),
        (
            json!({"type":"pair","pair":false}),
            "child.depth >= 60 or position = 400",
            vec![400],
        ),
    ] {
        let change = page
            .ask(&json!({"do":"step_view","view":view,"action":action}))
            .unwrap();
        view = change["view"].clone();
        assert_eq!(view["own"], own);
        assert_eq!(change["filter"], filter);
        let mut question = ask.clone();
        question["filter"] = change["filter"].clone();
        page.ask(&json!({"do":"ask","ask":question})).unwrap();
        page.work().unwrap();
        let mut expected = String::from("position\ttumor.depth\n");
        for pos in positions {
            expected.push_str(&format!("{pos}\t80\n"));
        }
        assert_eq!(page.save("tsv").unwrap(), expected);
    }
}

#[test]
fn only_plain_readings_follow_the_switch() {
    let own = "child.depth > 30 and (GQ >= 90 or caller_fraction = missing) and alt_reads > 10";
    let request = json!({"do":"step_view","view":{"file":"mixed.vcf", "own":own,
        "people":{"child":"KID","tumor":"T1"}}, "action":{"type":"pair","pair":true}});
    let answer = hgvs_vcf_web::Calls::default().call(request.to_string().as_bytes());
    let change: Value = serde_json::from_str(&answer).unwrap();
    let expected = "child.depth > 30 and (tumor.GQ >= 90 or tumor.caller_fraction = missing) and tumor.alt_reads > 10";
    assert_eq!(change["ok"]["filter"], expected, "{answer}");
}

#[test]
fn the_mothers_readings_follow_her_into_the_saved_table() {
    let dir = files_dir().join("family-boy");
    let text = fs::read_to_string(dir.join("variants.vcf")).unwrap();
    let ped = fs::read_to_string(dir.join("family.ped")).unwrap();
    let mut ask = json!({"columns":["position","depth"], "ped":ped, "sample":"MUM"});
    let mut page = Page::open(&|_| unreachable!(), &text, &ask).unwrap();
    let own = "child.depth >= 100 and (GQ >= 90 or caller_fraction = missing) and alt_reads = 0 and depth = 40";
    let mut view = json!({"file":"variants.vcf","own":own,"part":"child_only",
        "people":{"child":"KID","mother":"MUM","father":"DAD"}});
    for (sample, expected) in [
        ("MUM", "position\tdepth\n200\t40\n300\t40\n"),
        ("DAD", "position\tdepth\n300\t40\n"),
    ] {
        let change = page
            .ask(&json!({"do":"step_view","view":view,"action":{"type":"sample","sample":sample}}))
            .unwrap();
        view = change["view"].clone();
        assert_eq!(view["own"], own);
        ask["filter"] = change["filter"].clone();
        ask["sample"] = view["sample"].clone();
        page.ask(&json!({"do":"ask","ask":ask})).unwrap();
        page.work().unwrap();
        assert_eq!(page.save("tsv").unwrap(), expected);
        let role = if sample == "MUM" { "mother" } else { "father" };
        let expected = format!(
            "child.depth >= 100 and ({role}.GQ >= 90 or {role}.caller_fraction = missing) and {role}.alt_reads = 0 and {role}.depth = 40"
        );
        assert!(
            change["filter"].as_str().unwrap().ends_with(&expected),
            "{change}"
        );
    }
}
