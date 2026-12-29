//! Outside-in tests for the one-call annotation record, CLI formatting, and refused replies.
//!
//! Expected answers and rules (see `docs/decisions/how-are-names-decided-when-tools-disagree.md`):
//! - BRAF V600E (`chr7|140753336|A|T` -> `NC_000007.14:g.140753336A>T`, `NM_004333.6:c.1799T>A`,
//!   `NP_004324.2:p.(Val600Glu)`, exon 15/18, ClinVar VariationID 13961): Rule 1 (HGVS recommendations
//!   on exact RefSeq/MANE versions), source: NCBI RefSeq / MANE Select / ClinVar VariationID 13961.
//! - BRAF splice donor (`NM_004333.6:c.1860+1G>A`, `p.?`, `prediction: "unknown"`): Rule 4 (no protein guess
//!   without outside confirmation), source: HGVS recommendations / NCBI RefSeq.
//! - GOLGA8S (`NC_000015.10:g.23363682T>C`, `NM_001355465.1`, `NM_001355465.2`, `NR_038843.1`,
//!   exon 14/18, none MANE Select / MANE Plus Clinical): Rule 1, source: RefSeq transcripts on
//!   GRCh38 in names release 2026-12-23.
//! - TP53 (`NC_000017.11:g.7676381=`, `NM_000546.6:c.96+1=`, intron 3/10, protein refused):
//!   Rule 1, source: NCBI RefSeq record `NM_000546.6` (11 exons / 10 introns; CDS starts at nt
//!   143, exon 3 spans nt 217..238).
//! - BRCA2 (`NC_000013.11:g.32340301del`, `NM_000059.3:c.5946del`, `chosen_version: "NM_000059.4"`,
//!   `NP_000050.2:p.(Ser1982ArgfsTer22)`, exon 11/27, ClinVar VariationID 9325): Rule 1, source:
//!   NCBI RefSeq / MANE Select / ClinVar VariationID 9325.
//! - LOC100996583 (`NC_000001.11:g.2577208A>T`, `NR_121638.1:n.72-4352A>T`, intron 1/3): Rule 1,
//!   source: NCBI RefSeq GRCh38.
//! - ClinVar 4530241, 1120563, 140821 and 12364 (conditions and submissions): ClinVar's own public
//!   files of May 2026, named in `conformance/README.md`.
//! - gnomAD's counts (*CFTR* F508del, two neighbors in *TP53*, one variant on X): gnomAD's public
//!   exome rows, release 4.1.
//! - Offline multi-gene and unplaced-row fixtures: client pass-through contract, source: synthetic
//!   offline fixtures in `conformance/annotate/`.

use super::command;
use hgvs_loopback::replay;
use serde_json::{Value, json};
use std::path::Path;

const ONE_GENE: &str = include_str!("../../../../conformance/annotate/one-gene.json");
const TWO_GENES: &str = include_str!("../../../../conformance/annotate/two-genes.json");
const NO_CANONICAL: &str = include_str!("../../../../conformance/annotate/no-canonical.json");
const ALL_TRANSCRIPTS: &str = include_str!("../../../../conformance/annotate/all-transcripts.json");
const UNPLACED_ROW: &str = include_str!("../../../../conformance/annotate/unplaced-row.json");
const PROTEIN_REFUSED: &str = include_str!("../../../../conformance/annotate/protein-refused.json");
const NO_CLINVAR_MATCH: &str =
    include_str!("../../../../conformance/annotate/no-clinvar-match.json");
const NAMES_ONLY: &str = include_str!("../../../../conformance/annotate/names-only.json");
const CLINVAR_ONLY: &str = include_str!("../../../../conformance/annotate/clinvar-only.json");
const DEEP_PATH: &str = include_str!("../../../../conformance/annotate/deep-path.json");
const CHOSEN_VERSION: &str = include_str!("../../../../conformance/annotate/chosen-version.json");
const NON_OVERLAPPING_LIST: &str =
    include_str!("../../../../conformance/annotate/non-overlapping-list.json");
const CONSEQUENCE: &str = include_str!("../../../../conformance/annotate/consequence.json");
const CONSEQUENCE_BATCH: &str =
    include_str!("../../../../conformance/annotate/consequence-batch.json");
const EVIDENCE: &str = include_str!("../../../../conformance/annotate/clinvar-evidence.json");
const EVIDENCE_BATCH: &str =
    include_str!("../../../../conformance/annotate/clinvar-evidence-batch.json");
const EVIDENCE_LONG: &str =
    include_str!("../../../../conformance/annotate/clinvar-evidence-long.json");
const CONDITIONS_ONLY: &str =
    include_str!("../../../../conformance/annotate/clinvar-conditions.json");
const SUBMISSIONS_ONLY: &str =
    include_str!("../../../../conformance/annotate/clinvar-submissions.json");
const GNOMAD: &str = include_str!("../../../../conformance/annotate/gnomad.json");
const GNOMAD_BATCH: &str = include_str!("../../../../conformance/annotate/gnomad-batch.json");
const MIXED_BATCH: &str = include_str!("../../../../conformance/annotate/mixed-batch.json");
const REFUSALS: &str = include_str!("../../../../conformance/annotate/refusals.json");

fn run_cli(args: &[&str], body: &str) -> (std::process::Output, Vec<hgvs_loopback::Call>) {
    let mut cmd = command();
    cmd.args(args);
    replay(&mut cmd, 200, body).expect("replay failed")
}

pub(super) fn load_fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance")
        .join(if name.contains('/') { "" } else { "annotate" })
        .join(name);
    let text = std::fs::read_to_string(&path).expect("missing conformance fixture");
    serde_json::from_str(&text).expect("invalid JSON fixture")
}

pub(super) fn mutate_value(root: &mut Value, op: &str, path: &[Value], new_val: Option<&Value>) {
    if op == "none" {
        return;
    }
    let (last, parents) = path.split_last().expect("mutation path must be non-empty");
    let mut cursor = root;
    for seg in parents {
        cursor = match seg {
            Value::String(k) => cursor.get_mut(k.as_str()).expect("missing object key"),
            Value::Number(n) => cursor
                .get_mut(n.as_u64().unwrap() as usize)
                .expect("missing array index"),
            _ => panic!("unsupported path segment: {seg}"),
        };
    }
    match (op, last) {
        ("set", Value::String(k)) => {
            cursor
                .as_object_mut()
                .expect("target parent must be object")
                .insert(k.clone(), new_val.expect("set requires value").clone());
        }
        ("set", Value::Number(n)) => {
            *cursor
                .get_mut(n.as_u64().unwrap() as usize)
                .expect("missing array index") = new_val.expect("set requires value").clone();
        }
        ("delete", Value::String(k)) => {
            let removed = cursor
                .as_object_mut()
                .expect("target parent must be object")
                .remove(k.as_str());
            assert!(removed.is_some(), "delete target key {k:?} did not exist");
        }
        _ => panic!("unsupported mutation op={op} last={last}"),
    }
}

pub(super) fn cli_args_for_request(operation: &str, req: &Value) -> Vec<String> {
    let mut args = vec!["--json".to_owned(), operation.to_owned()];
    if let Some(variant) = req.get("variant").and_then(Value::as_str) {
        args.push(variant.to_owned());
    } else if let Some(variants) = req.get("variants").and_then(Value::as_array) {
        for v in variants {
            args.push(v.as_str().unwrap().to_owned());
        }
    }
    if let Some(tx) = req["transcript"].as_str() {
        args.extend(["--transcript".to_owned(), tx.to_owned()]);
    }
    if let Some(tx) = req.get("transcripts") {
        args.push("--transcripts".to_owned());
        match tx {
            Value::String(s) => args.push(s.clone()),
            Value::Array(items) => {
                let joined = items
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect::<Vec<_>>()
                    .join(",");
                args.push(joined);
            }
            _ => panic!("invalid transcripts spec"),
        }
    }
    if let Some(fields) = req.get("fields").and_then(Value::as_array) {
        args.push("--fields".to_owned());
        let joined = fields
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<Vec<_>>()
            .join(",");
        args.push(joined);
    }
    args
}

struct FixtureCase {
    label: &'static str,
    fixture: &'static str,
    variant: &'static str,
    transcripts: Option<&'static str>,
    fields: Option<&'static str>,
}

const SINGLE_FIXTURE_CASES: &[FixtureCase] = &[
    FixtureCase {
        label: "one-gene",
        fixture: ONE_GENE,
        variant: "chr7|140753336|A|T",
        transcripts: None,
        fields: None,
    },
    FixtureCase {
        label: "two-genes",
        fixture: TWO_GENES,
        variant: "NC_000001.11:g.1000000A>G",
        transcripts: None,
        fields: None,
    },
    FixtureCase {
        label: "no-canonical",
        fixture: NO_CANONICAL,
        variant: "NC_000015.10:g.23363682T>C",
        transcripts: None,
        fields: None,
    },
    FixtureCase {
        label: "all-transcripts",
        fixture: ALL_TRANSCRIPTS,
        variant: "NC_000013.11:g.32340301del",
        transcripts: Some("all"),
        fields: None,
    },
    FixtureCase {
        label: "mane-plus-clinical",
        fixture: include_str!("../../../../conformance/annotate/mane-plus-clinical.json"),
        variant: "NC_000007.14:g.140753336A>T",
        transcripts: Some("NM_001374258.1"),
        fields: None,
    },
    FixtureCase {
        label: "unplaced-row",
        fixture: UNPLACED_ROW,
        variant: "chr7|140753336|A|T",
        transcripts: Some("NM_004333.6,NM_900000003.1"),
        fields: None,
    },
    FixtureCase {
        label: "unplaced-row-with-duplicate-in-request",
        fixture: UNPLACED_ROW,
        variant: "chr7|140753336|A|T",
        transcripts: Some("NM_004333.6,NM_900000003.1,NM_004333.6"),
        fields: None,
    },
    FixtureCase {
        label: "protein-refused",
        fixture: PROTEIN_REFUSED,
        variant: "NC_000009.12:g.133257521T>C",
        transcripts: None,
        fields: Some("names"),
    },
    FixtureCase {
        label: "no-clinvar-match",
        fixture: NO_CLINVAR_MATCH,
        variant: "NM_004333.6:c.1860+1G>A",
        transcripts: None,
        fields: None,
    },
    FixtureCase {
        label: "names-only",
        fixture: NAMES_ONLY,
        variant: "chr7|140753336|A|T",
        transcripts: None,
        fields: Some("names"),
    },
    FixtureCase {
        label: "clinvar-only",
        fixture: CLINVAR_ONLY,
        variant: "chr7|140753336|A|T",
        transcripts: None,
        fields: Some("clinvar"),
    },
    FixtureCase {
        label: "deep-path",
        fixture: DEEP_PATH,
        variant: "chr7|140753336|A|T",
        transcripts: None,
        fields: Some("names.gene,clinvar.records.classifications.kind"),
    },
    FixtureCase {
        label: "chosen-version",
        fixture: CHOSEN_VERSION,
        variant: "NC_000013.11:g.32340301del",
        transcripts: None,
        fields: None,
    },
    FixtureCase {
        label: "non-overlapping-list",
        fixture: NON_OVERLAPPING_LIST,
        variant: "NC_000001.11:g.2577208A>T",
        transcripts: Some("NR_121638.1,NM_004333.6"),
        fields: Some("names"),
    },
    FixtureCase {
        label: "consequence",
        fixture: CONSEQUENCE,
        variant: "NC_000015.10:g.23363682T>C",
        transcripts: None,
        fields: Some("names"),
    },
];

#[test]
fn single_fixtures_round_trip_in_json_text_and_tsv() {
    for case in SINGLE_FIXTURE_CASES {
        let mut args = vec!["--json", "annotate", case.variant];
        if let Some(tx) = case.transcripts {
            args.extend(["--transcripts", tx]);
        }
        if let Some(fields) = case.fields {
            args.extend(["--fields", fields]);
        }
        let expected_tx = match case.transcripts {
            None => json!("canonical"),
            Some("all") => json!("all"),
            Some(list) => json!(list.split(',').collect::<Vec<_>>()),
        };
        let mut expected_req = json!({
            "variant": case.variant,
            "transcripts": expected_tx,
        });
        // Without a choice the service decides, and says what the variant is at a glance too.
        if let Some(fields) = case.fields {
            expected_req["fields"] = fields.split(',').collect();
        }
        let (out, calls) = run_cli(&args, case.fixture);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{} failed: {}",
            case.label,
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(calls.len(), 1, "{} sent wrong request count", case.label);
        assert_eq!(calls[0].path, "/annotate");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            expected_req,
            "{} request body mismatch",
            case.label
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            serde_json::from_str::<Value>(case.fixture).unwrap(),
            "{} stdout mismatch",
            case.label
        );
    }
}

#[test]
fn text_mode_formats_full_name_lines_chosen_version_and_genes_without_canonical() {
    let (text_out, calls) = run_cli(&["annotate", "chr7|140753336|A|T"], ONE_GENE);
    assert_eq!(text_out.status.code(), Some(0));
    assert_eq!(calls.len(), 1);
    assert_eq!(
        std::str::from_utf8(&text_out.stdout).unwrap(),
        concat!(
            "ClinVar May 2026\n",
            "chr7|140753336|A|T\tBRAF\tNM_004333.6:c.1799T>A\tNP_004324.2:p.(Val600Glu)\texon 15/18\t[canonical, mane_select]\tENST00000646891.2\n",
            "chr7|140753336|A|T\tClinVar 13961\t[germline: \"Conflicting classifications of pathogenicity\" (\"criteria provided, conflicting classifications\"), somatic_clinical_impact: \"Tier I - Strong\", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) (\"criteria provided, multiple submitters\"), oncogenicity: \"Oncogenic\" (\"criteria provided, single submitter\")]\n",
        )
    );

    let (cv_out, _) = run_cli(&["annotate", "NC_000013.11:g.32340301del"], CHOSEN_VERSION);
    assert_eq!(cv_out.status.code(), Some(0));
    let cv_lines: Vec<&str> = std::str::from_utf8(&cv_out.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(
        cv_lines[1],
        "NC_000013.11:g.32340301del\tBRCA2\tNM_000059.3:c.5946del\tNP_000050.2:p.(Ser1982ArgfsTer22)\texon 11/27\t[canonical, mane_select] (NCBI chose NM_000059.4)"
    );

    let (nc_out, _) = run_cli(&["annotate", "NC_000015.10:g.23363682T>C"], NO_CANONICAL);
    assert_eq!(nc_out.status.code(), Some(0));
    let nc_text = std::str::from_utf8(&nc_out.stdout).unwrap();
    assert!(nc_text.contains("NM_001355465.1:c.621T>C"));
    assert!(nc_text.contains("NM_001355465.2:c.621T>C"));
    assert!(nc_text.contains("NR_038843.1:n.1646T>C"));
    assert!(nc_text.contains("genes without canonical: GOLGA8S"));

    let empty_with_avail = json!({
        "status": "ok",
        "assembly": "GRCh38",
        "releases": {"names": "2026-12-23"},
        "input": "NC_000015.10:g.23363682T>C",
        "hgvs_g": "NC_000015.10:g.23363682T>C",
        "names": [],
        "names_available": 3,
        "genes_without_canonical": ["GOLGA8S"]
    });
    let (out_avail, _) = run_cli(
        &[
            "annotate",
            "NC_000015.10:g.23363682T>C",
            "--fields",
            "names",
        ],
        &empty_with_avail.to_string(),
    );
    assert_eq!(out_avail.status.code(), Some(0));
    let text_avail = std::str::from_utf8(&out_avail.stdout).unwrap();
    assert!(!text_avail.contains("no overlapping transcripts"));
    assert!(text_avail.contains("3 overlapping transcripts"));
    assert!(text_avail.contains("GOLGA8S"));

    let empty_zero = json!({
        "status": "ok",
        "assembly": "GRCh38",
        "releases": {"names": "2026-12-23"},
        "input": "NC_000001.11:g.10000A>G",
        "hgvs_g": "NC_000001.11:g.10000A>G",
        "names": [],
        "names_available": 0
    });
    let (out_zero, _) = run_cli(
        &["annotate", "NC_000001.11:g.10000A>G", "--fields", "names"],
        &empty_zero.to_string(),
    );
    assert_eq!(out_zero.status.code(), Some(0));
    assert_eq!(
        std::str::from_utf8(&out_zero.stdout).unwrap(),
        "NC_000001.11:g.10000A>G\tNC_000001.11:g.10000A>G\tno overlapping transcripts\n"
    );
}

#[test]
fn text_mode_prints_prediction_word_and_tsv_splits_names() {
    let pred_only = json!({
        "status": "ok",
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23"},
        "input": "chr7|140753336|A|T",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "names": [{
            "transcript": "NM_004333.6",
            "gene": "BRAF",
            "canonical": true,
            "hgvs_c": "NM_004333.6:c.1799T>A",
            "protein": {"prediction": "known"}
        }],
        "names_available": 17
    });
    let (pred_out, _) = run_cli(
        &[
            "annotate",
            "chr7|140753336|A|T",
            "--fields",
            "names.protein.prediction",
        ],
        &pred_only.to_string(),
    );
    assert_eq!(pred_out.status.code(), Some(0));
    assert_eq!(
        std::str::from_utf8(&pred_out.stdout).unwrap(),
        "chr7|140753336|A|T\tBRAF\tNM_004333.6:c.1799T>A\tknown\t[canonical]\n"
    );

    let (tsv_out, calls) = run_cli(
        &[
            "--tsv",
            "annotate",
            "NC_000013.11:g.32340301del",
            "--transcripts",
            "all",
        ],
        ALL_TRANSCRIPTS,
    );
    assert_eq!(tsv_out.status.code(), Some(0));
    assert_eq!(calls.len(), 1);
    let tsv_lines: Vec<&str> = std::str::from_utf8(&tsv_out.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(
        tsv_lines.len(),
        3,
        "expected header + 2 transcript rows: {tsv_lines:?}"
    );
    assert!(tsv_lines[1].contains("NM_000059.4"));
    assert!(tsv_lines[2].contains("NM_000059.3"));
}

#[test]
fn text_mode_escapes_service_text() {
    let nasty = json!({
        "status": "ok",
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "input": "chr7|140753336|A|T",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "names": [
            {
                "transcript": "NM_004333.6",
                "catalog": "refseq",
                "gene": "BRAF\n\u{1b}[2J",
                "strand": "-",
                "canonical": true,
                "label": "mane\tselect\u{1b}[31m",
                "hgvs_c": "NM_004333.6:c.1799T>A"
            },
            {
                "transcript": "NM_900000003.1",
                "catalog": "refseq",
                "gene": "BRAF\r\n",
                "strand": "-",
                "canonical": false,
                "error": {"code": "placement_failed", "message": "bad\nline\u{1b}[2J\u{9b}"}
            }
        ],
        "names_available": 2,
        "clinvar": {
            "records": [{
                "variant_id": 13961,
                "classifications": [{"kind": "germ\nline\u{1b}[2J", "text": "ok"}]
            }]
        }
    });
    let (esc_out, _) = run_cli(
        &[
            "annotate",
            "chr7|140753336|A|T",
            "--transcripts",
            "NM_004333.6,NM_900000003.1",
        ],
        &nasty.to_string(),
    );
    assert_eq!(esc_out.status.code(), Some(0));
    let esc_text = std::str::from_utf8(&esc_out.stdout).unwrap();
    assert!(!esc_text.contains('\u{1b}'), "raw ESC leaked: {esc_text:?}");
    assert!(!esc_text.contains('\u{9b}'), "raw CSI leaked: {esc_text:?}");
    assert_eq!(
        esc_text,
        concat!(
            "ClinVar May 2026\n",
            "chr7|140753336|A|T\tBRAF\\n\\u{1b}[2J\tNM_004333.6:c.1799T>A\t[canonical, mane\\tselect\\u{1b}[31m]\n",
            "chr7|140753336|A|T\tBRAF\\r\\n\tNM_900000003.1\tplacement_failed: bad\\nline\\u{1b}[2J\\u{9b}\n",
            "chr7|140753336|A|T\tClinVar 13961\t[germ\\nline\\u{1b}[2J: \"ok\"]\n",
        )
    );
}

#[test]
fn mixed_batch_preserves_order_classifications_and_item_error() {
    let (out, calls) = run_cli(
        &[
            "--json",
            "annotate",
            "chr7|140753336|A|T",
            "NC_000001.11:g.942934A>T",
        ],
        MIXED_BATCH,
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "mixed batch failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(calls.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variants": ["chr7|140753336|A|T", "NC_000001.11:g.942934A>T"],
            "transcripts": "canonical",
            "fields": ["names", "clinvar"]
        })
    );
    let lines: Vec<Value> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["status"], "ok");
    assert_eq!(lines[0]["clinvar"]["records"][0]["variant_id"], 13961);
    let fixture: Value = serde_json::from_str(MIXED_BATCH).unwrap();
    assert_eq!(lines[0]["clinvar"], fixture["results"][0]["clinvar"]);
    assert_eq!(lines[1]["status"], "error");
    assert_eq!(lines[1]["input"], "NC_000001.11:g.942934A>T");
    assert_eq!(lines[1]["error"]["code"], "reference_mismatch");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap(),
        json!({"failed": 1})
    );
}

const CONSEQUENCE_INPUTS: [&str; 3] = [
    "chr7|140753336|A|T",
    "NM_004333.6:c.1860+1G>A",
    "NM_004333.6:c.1A>G",
];

#[test]
fn consequence_and_so_terms_reach_json_and_tsv() {
    let run = |format: &str| {
        let mut args = vec![format, "annotate"];
        args.extend(CONSEQUENCE_INPUTS);
        args.extend(["--fields", "names"]);
        let (out, _) = run_cli(&args, CONSEQUENCE_BATCH);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{format} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };

    let expected: Value = serde_json::from_str(CONSEQUENCE_BATCH).unwrap();
    let json_out = run("--json");
    let names: Vec<Value> = json_out
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["names"].clone())
        .collect();
    assert_eq!(names.len(), 3);
    for (actual, row) in names.iter().zip(expected["results"].as_array().unwrap()) {
        assert_eq!(*actual, row["names"]);
    }
    assert_eq!(names[2][0]["so_terms"], json!([]), "an empty list stays");

    // An empty list is an empty cell, as in c-to-p. The filled consequence says the service answered.
    let tsv_out = run("--tsv");
    let rows: Vec<Vec<&str>> = tsv_out.lines().map(|l| l.split('\t').collect()).collect();
    let col = |name: &str| rows[0].iter().position(|c| *c == name).unwrap();
    let cells: Vec<_> = rows[1..]
        .iter()
        .map(|r| (r[col("consequence")], r[col("so_terms")]))
        .collect();
    assert_eq!(
        cells,
        [
            ("missense", "SO:0001583"),
            ("splice_donor", "SO:0001575"),
            ("start_codon", ""),
        ]
    );
}

#[test]
fn consequence_and_so_terms_can_be_asked_for_alone_and_left_out() {
    let row = json!({
        "transcript": "NM_004333.6",
        "gene": "BRAF",
        "canonical": true,
        "hgvs_c": "NM_004333.6:c.1799T>A"
    });
    for (field, key, value) in [
        ("names.consequence", "consequence", json!("missense")),
        ("names.so_terms", "so_terms", json!([])),
    ] {
        for sent in [true, false] {
            let mut name = row.clone();
            if sent {
                name[key] = value.clone();
            }
            let reply = json!({
                "status": "ok",
                "assembly": "GRCh38",
                "releases": {"names": "2026-12-23"},
                "input": "chr7|140753336|A|T",
                "hgvs_g": "NC_000007.14:g.140753336A>T",
                "names": [name],
                "names_available": 17
            });
            let (out, calls) = run_cli(
                &[
                    "--json",
                    "annotate",
                    "chr7|140753336|A|T",
                    "--fields",
                    field,
                ],
                &reply.to_string(),
            );
            assert_eq!(out.status.code(), Some(0), "{field} sent={sent}");
            assert_eq!(
                serde_json::from_str::<Value>(&calls[0].body).unwrap()["fields"],
                json!([field])
            );
            assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
        }
    }
}

const CONDITIONS: &str = "clinvar.records.conditions";
const SUBMISSIONS: &str = "clinvar.records.submissions";

#[test]
fn conditions_and_submissions_reach_json_together_and_alone() {
    let both = format!("{CONDITIONS},{SUBMISSIONS}");
    for (reply, fields) in [
        (EVIDENCE, both.as_str()),
        (EVIDENCE_LONG, both.as_str()),
        (CONDITIONS_ONLY, CONDITIONS),
        (SUBMISSIONS_ONLY, SUBMISSIONS),
    ] {
        let expected: Value = serde_json::from_str(reply).unwrap();
        let input = expected["input"].as_str().unwrap();
        let (out, calls) = run_cli(&["--json", "annotate", input, "--fields", fields], reply);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{fields}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
        assert_eq!(sent["fields"], json!(fields.split(',').collect::<Vec<_>>()));
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            expected
        );
    }
}

#[test]
fn a_batch_keeps_empty_lists_and_a_missing_submitter() {
    let expected: Value = serde_json::from_str(EVIDENCE_BATCH).unwrap();
    let rows = expected["results"].as_array().unwrap();
    let mut args = vec!["--json", "annotate"];
    args.extend(rows.iter().map(|row| row["input"].as_str().unwrap()));
    let both = format!("{CONDITIONS},{SUBMISSIONS}");
    args.extend(["--fields", &both]);
    let (out, _) = run_cli(&args, EVIDENCE_BATCH);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), rows.len());
    for (line, row) in lines.iter().zip(rows) {
        assert_eq!(line["clinvar"], row["clinvar"]);
    }
}

#[test]
fn text_names_each_condition_and_submission() {
    let both = format!("{CONDITIONS},{SUBMISSIONS}");
    let input = "NC_000001.11:g.942935G>T";
    let batch: Value = serde_json::from_str(EVIDENCE_BATCH).unwrap();
    let mut reply = batch["results"][1].clone();
    reply["assembly"] = batch["assembly"].clone();
    reply["releases"] = batch["releases"].clone();
    let (out, _) = run_cli(&["annotate", input, "--fields", &both], &reply.to_string());
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| l.contains("ClinVar")).collect();
    assert_eq!(
        lines,
        [
            "ClinVar May 2026".to_owned(),
            format!("{input}\tClinVar 1\tno conditions\tno submissions"),
            format!("{input}\tClinVar 2\t1 condition\t2 submissions"),
            format!(
                "{input}\tClinVar 2 condition\tFirst condition; Second condition\tgermline, oncogenicity\tRCV000000001"
            ),
            format!(
                "{input}\tClinVar 2 submission\tno submitter given\t[germline: null]\tno condition given"
            ),
            format!(
                "{input}\tClinVar 2 submission\tExample laboratory\t[germline: \"Pathogenic\" (\"criteria provided, single submitter\")]\tcondition unknown\tgermline origin"
            ),
        ]
    );

    let (out, _) = run_cli(
        &["annotate", "NC_000005.10:g.1295113G>T", "--fields", &both],
        EVIDENCE,
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains(
            "ClinVar 4530241 submission\tInstitute for Genomic Medicine (IGM) Clinical Laboratory, Nationwide Children's Hospital\t[somatic_clinical_impact: \"Tier II - Potential\", for diagnosis (\"criteria provided, single submitter\")]\tMedulloblastoma WNT activated\tsomatic origin"
        ),
        "{text}"
    );
}

#[test]
fn a_table_refuses_a_list_that_no_cell_can_hold() {
    for (field, plain) in [(CONDITIONS, "conditions"), (SUBMISSIONS, "submissions")] {
        let mut cmd = command();
        // Nothing listens there, so a request would fail with another exit code.
        cmd.args(["--url", "http://127.0.0.1:9", "--tsv", "annotate"]);
        cmd.args(["NC_000005.10:g.1295113G>T", "--fields", field]);
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{field}");
        assert!(out.stdout.is_empty());
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"]["code"], "usage");
        let message = error["error"]["message"].as_str().unwrap();
        assert!(
            message.contains(plain) && message.contains("--json"),
            "{message}"
        );
    }
}

#[test]
fn gnomad_reaches_json_as_the_service_sent_it() {
    let expected: Value = serde_json::from_str(GNOMAD).unwrap();
    let input = expected["input"].as_str().unwrap();
    let (out, calls) = run_cli(&["--json", "annotate", input, "--fields", "gnomad"], GNOMAD);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(sent["fields"], json!(["gnomad"]));
    let printed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(printed, expected);

    let batch: Value = serde_json::from_str(GNOMAD_BATCH).unwrap();
    let rows = batch["results"].as_array().unwrap();
    let mut args = vec!["--json", "annotate", "--fields", "gnomad"];
    args.extend(rows.iter().map(|row| row["input"].as_str().unwrap()));
    let (out, _) = run_cli(&args, GNOMAD_BATCH);
    let printed = String::from_utf8(out.stdout).unwrap();
    let printed = printed
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let printed: Vec<_> = printed.map(|row| row["gnomad"].clone()).collect();
    let sent: Vec<_> = rows.iter().map(|row| row["gnomad"].clone()).collect();
    assert_eq!(printed, sent, "the four answers stay apart");
}

#[test]
fn gnomad_comes_only_when_it_is_named() {
    let (_, calls) = run_cli(&["--json", "annotate", "chr7|140753336|A|T"], ONE_GENE);
    let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(sent.get("fields"), None);
}

#[test]
fn text_says_what_gnomad_counted_and_in_whom() {
    let lines = |args: &[&str], reply: &str| {
        let (out, _) = run_cli(&[&["annotate"], args].concat(), reply);
        let text = String::from_utf8(out.stdout).unwrap();
        let lines = text.lines().filter(|line| line.contains("\tgnomAD "));
        let lines = lines.map(|line| line.split_once('\t').unwrap().1.to_owned());
        lines.collect::<Vec<_>>()
    };
    let input = "NC_000007.14:g.117559592_117559594del";
    let found = lines(&[input, "--fields", "gnomad"], GNOMAD);
    assert_eq!(
        found[..3],
        [
            "gnomAD seen\t18037 of 1460114 alleles\tfrequency 0.0123531\t57 homozygotes",
            "gnomAD highest\tnfe\t16638 of 1110560 alleles\tfrequency 0.0149816\t48 homozygotes",
            "gnomAD group\tafr\t77 of 33444 alleles\tfrequency 0.00230236\t1 homozygote",
        ]
    );
    assert_eq!(found.len(), 11);
    let rows: Value = serde_json::from_str(GNOMAD_BATCH).unwrap();
    let rows = rows["results"].as_array().unwrap();
    let mut args: Vec<_> = rows
        .iter()
        .map(|row| row["input"].as_str().unwrap())
        .collect();
    args.extend(["--fields", "gnomad"]);
    let found = lines(&args, GNOMAD_BATCH);
    let all = found.iter().filter(|line| !line.contains(" group\t"));
    assert_eq!(
        all.collect::<Vec<_>>(),
        [
            "gnomAD zero\t0 of 857804 alleles\tfrequency 0\t0 homozygotes\twarnings AC0",
            "gnomAD highest\tnone",
            "gnomAD not_seen",
            "gnomAD not_covered\tgnomAD read too few people well enough here",
            "gnomAD seen\t645 of 1096032 alleles\tfrequency 0.000588486\t8 homozygotes\t206 hemizygotes",
            "gnomAD highest\teas\t619 of 30198 alleles\tfrequency 0.020498\t8 homozygotes\t189 hemizygotes",
        ]
    );
}

#[test]
fn genomic_and_transcript_fields_keep_mitochondrial_and_noncoding_names() {
    for (operation, fixture) in [
        ("normalize", "normalize/mitochondrial.json"),
        ("g-to-c", "map/to-transcript-noncoding.json"),
    ] {
        let reply = load_fixture(fixture);
        let (out, calls) = run_cli(
            &["--json", operation, reply["input"].as_str().unwrap()],
            &reply.to_string(),
        );
        assert_eq!(out.status.code(), Some(0), "{fixture}");
        assert_eq!(calls.len(), 1);
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
    }
}

#[test]
fn shared_refusals_table_rejects_every_single_change_bad_reply() {
    let table: Vec<Value> = serde_json::from_str(REFUSALS).expect("invalid refusals.json");
    assert!(!table.is_empty(), "refusals table must not be empty");

    for entry in &table {
        let name = entry["name"].as_str().unwrap();
        let fixture_name = entry["fixture"].as_str().unwrap();
        let request = &entry["request"];
        let op = entry["op"].as_str().unwrap();
        let operation = entry["operation"].as_str().unwrap_or("annotate");
        let args = cli_args_for_request(operation, request);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();

        let base = load_fixture(fixture_name);
        if op != "none" {
            // Prove the base fixture passes with this exact request before the single change.
            let (ok_out, _) = run_cli(&arg_refs, &base.to_string());
            assert_eq!(
                ok_out.status.code(),
                Some(i32::from(operation == "validate" && base["valid"] == false)),
                "{name}: unmutated base fixture {fixture_name} must pass: {}",
                String::from_utf8_lossy(&ok_out.stderr)
            );
        }

        let mut bad = base;
        let path = entry
            .get("path")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        mutate_value(&mut bad, op, path, entry.get("value"));

        let (out, calls) = run_cli(&arg_refs, &bad.to_string());
        assert_eq!(calls.len(), 1, "{name} should have sent 1 request");
        assert_eq!(
            out.status.code(),
            Some(4),
            "{name} should exit 4, got {:?} (stdout={}, stderr={})",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.is_empty(), "{name} contaminated stdout");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
            "invalid_response",
            "{name} wrong error code"
        );
    }

    // Boundary check: 9007199254740991 (MAX_SAFE_INTEGER) is accepted; 9007199254740992 is refused.
    let mut max_safe: Value = serde_json::from_str(ONE_GENE).unwrap();
    max_safe["names_available"] = json!(9_007_199_254_740_991u64);
    max_safe["clinvar"]["records"][0]["variant_id"] = json!(9_007_199_254_740_991u64);
    let (ok_max, _) = run_cli(
        &["--json", "annotate", "chr7|140753336|A|T"],
        &max_safe.to_string(),
    );
    assert_eq!(ok_max.status.code(), Some(0), "9007199254740991 must pass");
}

#[test]
fn sdk_canonical_helper_chosen_version_and_protein_refused() {
    use hgvs_sh::{AnnotationRequest, Client, NamePrediction, Transcripts};

    let fixtures = [
        (
            "one-gene",
            ONE_GENE,
            "chr7|140753336|A|T",
            Some(("NM_004333.6", None)),
        ),
        (
            "chosen-version",
            CHOSEN_VERSION,
            "NC_000013.11:g.32340301del",
            Some(("NM_000059.3", Some("NM_000059.4"))),
        ),
        ("two-genes", TWO_GENES, "NC_000001.11:g.1000000A>G", None),
        (
            "no-canonical",
            NO_CANONICAL,
            "NC_000015.10:g.23363682T>C",
            None,
        ),
    ];
    for (label, body, input, expected) in fixtures {
        let (result, calls) = hgvs_loopback::scripted(&[(200, body)], |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            Ok(client.annotate(AnnotationRequest::new(input).transcripts(Transcripts::Canonical)))
        })
        .unwrap();
        assert_eq!(calls.len(), 1, "{label} calls");
        let rec = result.unwrap_or_else(|e| panic!("{label} failed: {e}"));
        let actual = rec
            .canonical()
            .map(|n| (n.transcript.as_str(), n.chosen_version.as_deref()));
        assert_eq!(actual, expected, "{label} canonical()");
    }

    let (refused, calls) =
        hgvs_loopback::scripted(&[(200, PROTEIN_REFUSED)], |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            Ok(client
                .annotate(AnnotationRequest::new("NC_000009.12:g.133257521T>C").fields(["names"])))
        })
        .unwrap();
    assert_eq!(calls.len(), 1);
    let rec = refused.expect("protein-refused fixture must parse");
    let prot = rec.result.names.as_ref().unwrap()[0]
        .protein
        .as_ref()
        .unwrap();
    assert_eq!(prot.prediction, NamePrediction::Refused);
    assert_eq!(prot.hgvs_p, None);
    let err = prot.error.as_ref().expect("refused protein carries error");
    assert_eq!(err.code, "other_bases");
    assert_eq!(
        err.message,
        "On GRCh38 the genome has more or fewer bases here than NM_020469.2. They can shift the reading frame or undo a shift, so our protein name could be wrong."
    );
}

#[test]
fn protein_refused_formats_text_tsv_and_narrow_paths() {
    let (text_out, _) = run_cli(
        &[
            "annotate",
            "NC_000009.12:g.133257521T>C",
            "--fields",
            "names",
        ],
        PROTEIN_REFUSED,
    );
    assert_eq!(text_out.status.code(), Some(0));
    assert_eq!(
        std::str::from_utf8(&text_out.stdout).unwrap(),
        "NC_000009.12:g.133257521T>C\tnote: On GRCh38 the genome has other bases here than NM_020469.2, so a paper can have another name for this change.\nNC_000009.12:g.133257521T>C\tABO\tNM_020469.2:c.262A>G\tprotein refused: other_bases: On GRCh38 the genome has more or fewer bases here than NM_020469.2. They can shift the reading frame or undo a shift, so our protein name could be wrong.\texon 6/7\nNC_000009.12:g.133257521T>C\tgenes without canonical: ABO\n"
    );

    let mut nasty: Value = serde_json::from_str(PROTEIN_REFUSED).unwrap();
    nasty["names"][0]["protein"]["error"]["message"] = json!("bad\nline\u{1b}[2J");
    let (esc_out, _) = run_cli(
        &[
            "annotate",
            "NC_000009.12:g.133257521T>C",
            "--fields",
            "names",
        ],
        &nasty.to_string(),
    );
    assert_eq!(esc_out.status.code(), Some(0));
    let esc_text = std::str::from_utf8(&esc_out.stdout).unwrap();
    assert!(!esc_text.contains('\u{1b}'), "raw ESC leaked: {esc_text:?}");
    assert!(
        esc_text.contains("protein refused: other_bases: bad\\nline\\u{1b}[2J"),
        "expected escaped protein refusal, got: {esc_text:?}"
    );

    let (tsv_out, _) = run_cli(
        &[
            "--tsv",
            "annotate",
            "NC_000009.12:g.133257521T>C",
            "--fields",
            "names",
        ],
        PROTEIN_REFUSED,
    );
    assert_eq!(tsv_out.status.code(), Some(0));
    let tsv_lines: Vec<&str> = std::str::from_utf8(&tsv_out.stdout)
        .unwrap()
        .lines()
        .collect();
    let header: Vec<&str> = tsv_lines[0].split('\t').collect();
    let row: Vec<&str> = tsv_lines[1].split('\t').collect();
    let pred_idx = header
        .iter()
        .position(|&c| c == "protein.prediction")
        .unwrap();
    let hgvs_p_idx = header.iter().position(|&c| c == "protein.hgvs_p").unwrap();
    assert_eq!(row[pred_idx], "refused");
    assert_eq!(row[hgvs_p_idx], "");

    // An older service refuses more.
    let narrow = json!({
        "status": "ok",
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23"},
        "input": "NM_000546.6:c.96+1=",
        "hgvs_g": "NC_000017.11:g.7676381=",
        "names": [{
            "transcript": "NM_000546.6",
            "gene": "TP53",
            "canonical": true,
            "hgvs_c": "NM_000546.6:c.96+1=",
            "protein": {
                "prediction": "refused",
                "error": {
                    "code": "unsupported_syntax",
                    "message": "This change has no supported protein description."
                }
            }
        }],
        "names_available": 18
    });
    let (narrow_out, _) = run_cli(
        &[
            "--json",
            "annotate",
            "NM_000546.6:c.96+1=",
            "--fields",
            "names.protein.prediction",
        ],
        &narrow.to_string(),
    );
    assert_eq!(narrow_out.status.code(), Some(0));
}

#[test]
fn unversioned_transcript_refused_before_sending() {
    use hgvs_sh::{AnnotationRequest, Client, Transcripts};

    let (result, calls) = hgvs_loopback::scripted(&[], |url| {
        let client = Client::new(url).map_err(std::io::Error::other)?;
        Ok(client.annotate(
            AnnotationRequest::new("chr7|140753336|A|T")
                .transcripts(Transcripts::list(["NM_004333"])),
        ))
    })
    .unwrap();
    assert!(calls.is_empty(), "must not send any request");
    let err = result.unwrap_err();
    assert_eq!(err.code(), "invalid_config");
    assert_eq!(
        err.message(),
        "Give each transcript with its version, such as NM_004333.6."
    );

    let (out, cli_calls) = run_cli(
        &[
            "annotate",
            "chr7|140753336|A|T",
            "--transcripts",
            "NM_004333",
        ],
        ONE_GENE,
    );
    assert!(cli_calls.is_empty(), "CLI must not send any request");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("Give each transcript with its version, such as NM_004333.6."),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn clinical_impact_is_a_kind_and_somatic_is_an_origin() {
    let fields = format!("{CONDITIONS},{SUBMISSIONS}");
    for kind in ["somatic", "somatic_clinical_impact"] {
        let mut reply: Value = serde_json::from_str(EVIDENCE).unwrap();
        let record = &mut reply["clinvar"]["records"][0];
        record["conditions"][0]["kinds"] = json!([kind, "future"]);
        record["submissions"][0]["classifications"][0]["kind"] = json!(kind);
        record["submissions"][0]["origins"] = json!(["somatic"]);
        record["future"] = json!({"kind": "somatic"});
        let input = reply["input"].as_str().unwrap();
        let args = ["--json", "annotate", input, "--fields", &fields];
        let (out, _) = run_cli(&args, &reply.to_string());
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        let record = &answer["clinvar"]["records"][0];
        assert_eq!(
            record["conditions"][0]["kinds"],
            json!(["somatic_clinical_impact", "future"])
        );
        let submission = &record["submissions"][0];
        assert_eq!(
            submission["classifications"][0]["kind"],
            "somatic_clinical_impact"
        );
        assert_eq!(submission["origins"], json!(["somatic"]));
        assert_eq!(record["future"]["kind"], "somatic");
    }
}
