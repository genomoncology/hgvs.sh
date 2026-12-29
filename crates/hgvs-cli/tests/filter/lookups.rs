//! Conditions on what a lookup says: gene, consequence, transcript, protein and ClinVar.

use super::{
    HEADER, LIMITS, ONE_PERSON, asked, ids, in_a_page, language::classifications, pipe, row_of,
    rows, summary,
};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::process::Output;

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO";

fn name(gene: &str, transcript: &str, consequence: &str, protein: &str) -> Value {
    json!({
        "transcript": transcript, "gene": gene, "canonical": true,
        "hgvs_c": format!("{transcript}:c.1A>T"), "consequence": consequence,
        "protein": {"prediction": "known", "hgvs_p": format!("NP_000001.1:p.({protein})")}
    })
}

/// A transcript that isn't its gene's canonical one.
fn other_name(gene: &str, transcript: &str, consequence: &str) -> Value {
    let mut row = name(gene, transcript, consequence, "Val1Ter");
    row["canonical"] = json!(false);
    row.as_object_mut().unwrap().remove("protein");
    row
}

pub(super) fn record(id: u32, kind: &str, text: &str, review: &str) -> Value {
    json!({"variant_id": id, "classifications": [{"kind": kind, "text": text, "review_status": review}]})
}

const ONE_STAR: &str = "criteria provided, conflicting classifications";
pub(super) const TWO_STARS: &str = "criteria provided, multiple submitters, no conflicts";

/// What the stand-in service knows about a variant. The first five are the alleles of
/// `one-person.vcf`, with the genes, words and texts that the real service gives for them.
fn known(variant: &str) -> Value {
    let (names, records) = match variant {
        "chr7|140753336|A|T" => (
            vec![
                name("BRAF", "NM_004333.6", "missense", "Val600Glu"),
                other_name("BRAF", "NM_001374258.1", "intronic"),
            ],
            vec![json!({"variant_id": 13961, "classifications": [
                {"kind": "germline", "text": "Conflicting classifications of pathogenicity", "review_status": ONE_STAR},
                {"kind": "somatic_clinical_impact", "text": "Tier I - Strong", "review_status": TWO_STARS},
                {"kind": "oncogenicity", "text": "Oncogenic", "review_status": ONE_STAR}
            ]})],
        ),
        "chr17|7673776|G|A" => (
            vec![name("TP53", "NM_000546.6", "missense", "Arg282Trp")],
            vec![record(
                12364,
                "germline",
                "Pathogenic/Likely pathogenic",
                TWO_STARS,
            )],
        ),
        "chr17|7673776|G|C" => (
            vec![name("TP53", "NM_000546.6", "missense", "Arg282Gly")],
            vec![record(
                142536,
                "germline",
                "Pathogenic",
                "reviewed by expert panel",
            )],
        ),
        "chr1|942934|G|T" => (
            vec![name("SAMD11", "NM_001385641.1", "synonymous", "Thr642=")],
            vec![record(
                1,
                "germline",
                "Likely benign",
                "criteria provided, single submitter",
            )],
        ),
        // Two genes and two records.
        "chr2|1|G|T" => (
            vec![
                name("LEFT", "NM_1.1", "missense", "Val1Ter"),
                name("RIGHT", "NM_2.1", "synonymous", "Val1="),
            ],
            vec![
                record(
                    5,
                    "germline",
                    "Pathogenic",
                    "no assertion criteria provided",
                ),
                record(6, "germline", "Benign", "practice guideline"),
            ],
        ),
        // A gene that has no canonical transcript.
        "chr2|3|G|T" => (
            vec![
                other_name("NODEFAULT", "NM_8.1", "noncoding"),
                other_name("NODEFAULT", "NM_9.1", "intronic"),
            ],
            Vec::new(),
        ),
        // Terms that hold a comma, alone and with another.
        "chr2|4|G|T" => (
            Vec::new(),
            vec![record(
                8,
                "germline",
                "Pathogenic, low penetrance",
                TWO_STARS,
            )],
        ),
        "chr2|5|G|T" => (
            Vec::new(),
            vec![record(
                9,
                "germline",
                "Pathogenic/Pathogenic, low penetrance",
                TWO_STARS,
            )],
        ),
        // The service can't name the change, or can't say what it does.
        "chr2|2|G|T" => (
            vec![
                json!({"transcript": "NM_3.1", "gene": "BROKEN", "canonical": true,
                "error": {"code": "unplaced", "message": "No placement."}}),
            ],
            vec![record(7, "germline", "Benign", "a status from next year")],
        ),
        _ => (Vec::new(), Vec::new()),
    };
    let clinvar = if records.is_empty() {
        json!({"status": "no_match"})
    } else {
        json!({ "records": records })
    };
    json!({"names": names, "clinvar": clinvar})
}

/// The rows that `transcripts` picks. A canonical request also gets every transcript of a gene that
/// has no canonical one, and a list gets a row even for a transcript that isn't here.
fn chosen(names: &[Value], transcripts: &Value) -> Vec<Value> {
    if let Some(list) = transcripts.as_array() {
        let missing = |transcript: &Value| {
            json!({"transcript": transcript, "gene": "ELSEWHERE", "canonical": false,
                "error": {"code": "no_overlap", "message": "Not here."}})
        };
        let row = |transcript: &Value| {
            let found = names.iter().find(|name| name["transcript"] == *transcript);
            found.cloned().unwrap_or_else(|| missing(transcript))
        };
        return list.iter().map(row).collect();
    }
    let is_chosen = |name: &&Value| {
        transcripts == "all" || name["canonical"] == true || name["gene"] == "NODEFAULT"
    };
    names.iter().filter(is_chosen).cloned().collect()
}

/// Sends only what a request asks for, as the service does.
fn answer(
    variant: &str,
    fields: &[&str],
    transcripts: &Value,
    known: &impl Fn(&str) -> Value,
) -> Value {
    let row_name = row_of(variant);
    if row_name.ends_with("|N") {
        return json!({"status": "error", "input": variant, "error": {"code": "reference_mismatch", "message": "Mismatch"}});
    }
    if variant.starts_with("chr9|") {
        return json!({"status": "error", "input": variant, "error": {"code": "internal_error", "message": "Try again"}});
    }
    let wants = |path: &str| {
        fields
            .iter()
            .any(|field| *field == path || path.starts_with(&format!("{field}.")))
    };
    let mut row = json!({"status": "ok", "input": variant, "hgvs_g": "NC_000001.11:g.1A>T"});
    let known = known(row_name);
    if fields.iter().any(|field| field.starts_with("names")) {
        let all = known["names"].as_array().unwrap();
        let mut names = chosen(all, transcripts);
        for name in &mut names {
            let name = name.as_object_mut().unwrap();
            name.retain(|key, _| {
                !matches!(key.as_str(), "consequence" | "protein")
                    || wants(&format!("names.{key}.hgvs_p"))
                    || wants(&format!("names.{key}"))
            });
        }
        row["names_available"] = json!(all.len());
        row["names"] = json!(names);
        if row_name == "chr2|3|G|T" {
            row["genes_without_canonical"] = json!(["NODEFAULT"]);
        }
    }
    if fields.iter().any(|field| field.starts_with("clinvar")) {
        let mut clinvar = known["clinvar"].clone();
        let records = clinvar.get_mut("records").and_then(Value::as_array_mut);
        for record in records.into_iter().flatten() {
            let classified = fields.iter().any(|field| field.contains("classifications"));
            if !classified && !wants("clinvar.records.classifications") {
                record.as_object_mut().unwrap().remove("classifications");
            }
            let entries = record
                .get_mut("classifications")
                .and_then(Value::as_array_mut);
            for entry in entries.into_iter().flatten() {
                if !wants("clinvar.records.classifications.review_status") {
                    entry.as_object_mut().unwrap().remove("review_status");
                }
            }
        }
        row["clinvar"] = clinvar;
    }
    row
}

pub(super) fn service(call: &Call) -> (u16, String, Vec<(String, String)>) {
    reply_to(call, &known)
}

/// The reply of a service that knows this about each variant.
pub(super) fn reply_to(
    call: &Call,
    known: &impl Fn(&str) -> Value,
) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let list = |key: &str| -> Vec<&str> {
        let values = body[key].as_array().into_iter().flatten();
        values.filter_map(Value::as_str).collect()
    };
    let fields = list("fields");
    let results: Vec<_> = list("variants")
        .into_iter()
        .map(|variant| answer(variant, &fields, &body["transcripts"], known))
        .collect();
    let mut releases = json!({});
    for part in ["names", "clinvar"] {
        if fields.iter().any(|field| field.starts_with(part)) {
            releases[part] = json!("test");
        }
    }
    let reply = json!({"assembly": "GRCh38", "releases": releases, "results": results});
    (200, reply.to_string(), Vec::new())
}

fn run(vcf: &str, args: &[&str]) -> (Output, Vec<Call>) {
    in_a_page::agrees(&service, vcf, args);
    let shown = [
        "--json",
        "vcf",
        "-",
        "--fields",
        "clinvar.records.variant_id",
    ];
    pipe(service, vcf, &[&shown[..], args].concat())
}

/// Each kept row with the alleles that matched.
fn matched(out: &Output) -> Vec<(String, Value)> {
    let rows = rows(out);
    ids(out)
        .into_iter()
        .zip(rows.iter().map(|row| row["matched"].clone()))
        .collect()
}

#[test]
fn the_services_agreed_scenarios() {
    for (condition, kept) in [
        ("clinvar = \"Pathogenic\"", vec![("ROW_TWO", json!(["C"]))]),
        (
            "not clinvar in (\"Benign\", \"Likely benign\", \"Benign/Likely benign\")",
            vec![
                ("ROW_LIMIT", json!(["T"])),
                ("ROW_TWO", json!(["A", "C"])),
                ("ROW_NORECORD", json!(["A"])),
            ],
        ),
        (
            "gene = TP53 and consequence = missense",
            vec![("ROW_TWO", json!(["A", "C"]))],
        ),
    ] {
        let line = format!("{LIMITS} and {condition}");
        let (out, calls) = run(ONE_PERSON, &["--filter", &line]);
        assert_eq!(out.status.code(), Some(0), "{line}: {:?}", summary(&out));
        let found = matched(&out);
        let found: Vec<_> = found
            .iter()
            .map(|(id, m)| (id.as_str(), m.clone()))
            .collect();
        assert_eq!(found, kept, "{line}");
        assert_eq!(
            asked(&calls),
            [json!([
                "chr7|140753336|A|T",
                "chr17|7673776|G|A",
                "chr17|7673776|G|C",
                "chr1|942934|G|T",
                "chr1|10001|T|A"
            ])],
            "the file goes first"
        );
        let alleles = kept
            .iter()
            .map(|(_, matched)| matched.as_array().unwrap().len());
        let alleles: usize = alleles.sum();
        let mut counts = json!({"rows_read": 8, "rows_kept": kept.len(), "rows_unknown": 1, "alleles_matched": alleles, "alleles_unknown": 1, "alleles_unknown_reasons": {"a value is missing": 1}, "alleles_not_carried": 0,
            "alleles_looked_up": 5, "alleles_skipped_by_filter": 4, "alleles_not_looked_up": 0, "alleles_refused": 0});
        if line.contains("gene") {
            counts["genes_not_found"] = json!([]);
        }
        if line.contains("clinvar") {
            // BRAF V600E is "Conflicting classifications of pathogenicity".
            let related = usize::from(line.contains("clinvar = \"Pathogenic\""));
            counts["rows_with_related_clinvar"] = json!(related);
        }
        assert_eq!(summary(&out), counts, "{line}");
    }
}

#[test]
fn a_call_without_reads_cannot_establish_that_the_sample_carries_a_match() {
    let vcf = carried_rows("S", &[("unread", "GT:DP", "0/2:0")]);
    let (out, calls) = run(&vcf, &["--filter", "gene = TP53"]);
    assert!(out.stdout.is_empty() && calls.is_empty());
    assert_eq!(summary(&out)["rows_unknown"], 1);
    assert_eq!(summary(&out)["alleles_unknown"], 2);

    let vcf = carried_rows("S", &[("read", "GT:DP:AD", "0/2:0:0,0,3")]);
    let (out, calls) = run(&vcf, &["--filter", "gene = TP53"]);
    assert_eq!(ids(&out), ["read"]);
    assert_eq!(asked(&calls), [json!([C])]);
}

#[test]
fn partial_counts_keep_only_the_carried_allele() {
    let vcf = carried_rows("S", &[("partial", "GT:DP:AD", "0/2:0:.,3,0")]);
    let args = ["--filter", "gene = TP53"];
    assert!(in_a_page::agrees(&service, &vcf, &args));
    let (out, calls) = run(&vcf, &args);
    assert_eq!(ids(&out), ["partial"]);
    assert_eq!(asked(&calls), [json!([C])]);
}

#[test]
fn never_reports_a_pathogenic_allele_that_the_person_does_not_carry() {
    let vcf = carried_rows(
        "SAMPLE_01",
        &[
            ("ROW_CARRIES_A", "GT:DP:GQ", "0/1:40:99"),
            ("ROW_CARRIES_C", "GT:DP:GQ", "0/2:40:99"),
            ("ROW_CARRIES_NEITHER", "GT:DP:GQ", "0/0:40:99"),
        ],
    );
    let (out, calls) = run(&vcf, &["--filter", "gq >= 30 and clinvar = \"Pathogenic\""]);
    assert_eq!(matched(&out), [("ROW_CARRIES_C".to_owned(), json!(["C"]))]);
    assert_eq!(asked(&calls), [json!([A, C])]);
    assert_eq!(
        summary(&out),
        json!({"rows_read": 3, "rows_kept": 1, "rows_unknown": 0, "alleles_matched": 1, "alleles_unknown": 0, "alleles_not_carried": 4,
            "rows_with_related_clinvar": 1, "alleles_looked_up": 2, "alleles_skipped_by_filter": 0, "alleles_not_looked_up": 0,
            "alleles_refused": 0})
    );
}

/// Made-up rows without a sample. Their names say what the service knows about them.
const FACTS: &str = "\
chr7\t140753336\tbraf\tA\tT\t50\tPASS\t.
chr17\t7673776\ttp53\tG\tC\t50\tPASS\t.
chr1\t942934\tsilent\tG\tT\t50\tPASS\t.
chr1\t10001\tnothing\tT\tA\t50\tPASS\t.
chr2\t1\ttwo\tG\tT\t50\tPASS\t.
chr2\t2\tbroken\tG\tT\t50\tPASS\t.
chr2\t3\tnodefault\tG\tT\t50\tPASS\t.
chr3\t4\trefused\tG\tN\t50\tPASS\t.
chr3\t5\tsymbolic\tG\t<DEL>\t50\tPASS\t.
";

/// A line, the rows it keeps and the rows it can't decide.
const FACT_CASES: &[(&str, &str, &str)] = &[
    ("gene = tp53", "tp53", "refused symbolic"),
    // Not in a gene is an answer. A gene without a canonical transcript answers with all of its own.
    ("gene = missing", "nothing", "refused symbolic"),
    ("gene = NODEFAULT", "nodefault", "refused symbolic"),
    (
        "consequence = noncoding",
        "nodefault",
        "broken refused symbolic",
    ),
    // Only the canonical transcripts count here, and BRAF's other one is intronic.
    (
        "consequence = intronic",
        "nodefault",
        "broken refused symbolic",
    ),
    (
        "gene = BROKEN and consequence = missense",
        "",
        "broken refused symbolic",
    ),
    (
        "consequence = SO:0001583",
        "braf tp53 two",
        "broken refused symbolic",
    ),
    ("transcript = NM_000546.6", "tp53", "refused symbolic"),
    (
        "transcript in (NM_000546, NM_004333.5)",
        "tp53",
        "refused symbolic",
    ),
    ("protein = V600E", "braf", "broken refused symbolic"),
    ("protein = p.Val600Glu", "braf", "broken refused symbolic"),
    (
        "protein = \"NP_004324.2:p.(Val600Glu)\"",
        "braf",
        "broken refused symbolic",
    ),
    ("protein = V1*", "two", "broken refused symbolic"),
    // One transcript, and one ClinVar record, must meet every condition.
    (
        "gene = LEFT and consequence = missense",
        "two",
        "refused symbolic",
    ),
    (
        "gene = LEFT and consequence = synonymous",
        "",
        "refused symbolic",
    ),
    (
        "gene = LEFT and not consequence = missense",
        "",
        "refused symbolic",
    ),
    (
        "clinvar = \"Benign\" and clinvar_stars = 4",
        "two",
        "broken refused symbolic",
    ),
    (
        "clinvar = \"Pathogenic\" and clinvar_stars = 4",
        "",
        "refused symbolic",
    ),
    // As ClinVar's own VCF writes it.
    (
        "clinvar in (pathogenic, Likely_benign)",
        "tp53 silent two",
        "refused symbolic",
    ),
    // A whole classification, and only the inherited one.
    (
        "clinvar = \"Conflicting classifications of pathogenicity\"",
        "braf",
        "refused symbolic",
    ),
    (
        "clinvar = \"Benign\" and clinvar_tumor = \"Oncogenic\"",
        "",
        "refused symbolic",
    ),
    ("clinvar_tumor = \"Oncogenic\"", "braf", "refused symbolic"),
    (
        "clinvar_tumor = \"Oncogenic\" and clinvar_tumor_stars = 2",
        "braf",
        "refused symbolic",
    ),
    // The higher of the two tumor ones, and never the inherited one's.
    ("clinvar_tumor_stars >= 2", "braf", "refused symbolic"),
    ("clinvar_tumor_stars < 2", "", "refused symbolic"),
    (
        "clinvar_tumor = Oncogenic and clinvar_stars = 1 and clinvar_tumor_stars = 2",
        "braf",
        "refused symbolic",
    ),
    // Nobody asks about the tumor's stars here.
    (
        "clinvar_tumor = missing and clinvar_stars >= 2",
        "tp53 two",
        "broken refused symbolic",
    ),
    (
        "clinvar_tumor = Oncogenic and clinvar_stars = 1 and not clinvar = missing",
        "braf",
        "refused symbolic",
    ),
    (
        "clinvar_stars in 1..3",
        "braf tp53 silent",
        "broken refused symbolic",
    ),
    ("clinvar_id = 13961", "braf", "refused symbolic"),
    // Looked up and not found is an answer. A lookup that failed is not.
    ("clinvar = missing", "nothing nodefault", "refused symbolic"),
    (
        "not clinvar = \"Benign\"",
        "braf tp53 silent nothing two nodefault",
        "refused symbolic",
    ),
    // The file alone keeps these, whatever the lookup says.
    (
        "position < 3 or gene = TP53",
        "tp53 two broken",
        "refused symbolic",
    ),
];

#[test]
fn each_looked_up_field_reads_its_own_part_of_the_reply() {
    let vcf = format!("{HEADER}{COLUMNS}\n{FACTS}");
    for (line, kept, unknown) in FACT_CASES {
        let (out, _) = run(&vcf, &["--keep-unknown", "--filter", line]);
        assert_eq!(out.status.code(), Some(0), "{line}: {:?}", summary(&out));
        let (yes, open): (Vec<_>, Vec<_>) = matched(&out)
            .into_iter()
            .partition(|(_, found)| *found != json!([]));
        let names = |rows: Vec<(String, Value)>| {
            let names: Vec<_> = rows.into_iter().map(|(id, _)| id).collect();
            names.join(" ")
        };
        assert_eq!(
            (names(yes), names(open)),
            ((*kept).to_owned(), (*unknown).to_owned()),
            "{line}"
        );

        // Without --keep-unknown the same rows match, and the others are counted.
        let (out, _) = run(&vcf, &["--filter", line]);
        assert_eq!(ids(&out).join(" "), *kept, "{line}");
        assert_eq!(
            summary(&out)["rows_unknown"],
            unknown.split_whitespace().count(),
            "{line}"
        );
        assert_eq!(
            summary(&out)["alleles_not_carried"],
            Value::Null,
            "nobody carries anything here"
        );
    }
}

#[test]
fn a_filter_that_names_a_transcript_looks_at_all_of_them() {
    let vcf = format!("{HEADER}{COLUMNS}\n{FACTS}");
    let show = |options: &[&str]| {
        let args = ["--json", "vcf", "-", "--fields", "names.consequence"];
        let (out, calls) = pipe(service, &vcf, &[&args[..], options].concat());
        assert_eq!(
            out.status.code(),
            Some(0),
            "{options:?}: {:?}",
            summary(&out)
        );
        // Without the second question about a refused allele, which has no build.
        let first = calls.iter().filter(|call| call.body.contains("|GRCh38"));
        let wanted: Vec<Value> = first
            .map(|call| serde_json::from_str::<Value>(&call.body).unwrap()["transcripts"].clone())
            .collect();
        (rows(&out), wanted)
    };
    let list = "NM_004333.6,NM_77.1";
    for scope in ["canonical", "all", list] {
        let everything = show(&["--transcripts", scope]).0;
        for (line, id) in [
            ("transcript = NM_001374258", "braf"),
            (
                "transcript = NM_001374258.1 and consequence = intronic",
                "braf",
            ),
            ("transcript in (NM_9, NM_78)", "nodefault"),
            // No single transcript is both.
            ("transcript = NM_004333 and consequence = intronic", ""),
            // A transcript that was listed but isn't here says nothing.
            ("transcript = NM_77.1", ""),
        ] {
            let (mut found, asked) = show(&["--transcripts", scope, "--filter", line]);
            for row in &mut found {
                row.as_object_mut().unwrap().remove("matched");
            }
            let same: Vec<_> = everything
                .iter()
                .filter(|row| row["id"] == id)
                .cloned()
                .collect();
            assert_eq!(
                found, same,
                "--transcripts {scope} with {line}: the output is as without a filter"
            );
            let expected = if scope == list {
                vec![json!("all"), json!(["NM_004333.6", "NM_77.1"])]
            } else {
                vec![json!("all")]
            };
            assert_eq!(asked, expected, "--transcripts {scope}");
        }
    }

    // Any other filter looks at the transcripts that the output shows.
    let intronic = |scope| {
        let (found, asked) = show(&[
            "--transcripts",
            scope,
            "--filter",
            "gene = BRAF and consequence = intronic",
        ]);
        (found.len(), asked)
    };
    assert_eq!(intronic("canonical"), (0, vec![json!("canonical")]));
    assert_eq!(intronic("all"), (1, vec![json!("all")]));

    // Without transcripts in the output, one request says it all.
    let args = [
        "--transcripts",
        list,
        "--filter",
        "transcript = NM_001374258",
    ];
    let (out, calls) = run(&vcf, &args);
    let first = calls.iter().filter(|call| call.body.contains("|GRCh38"));
    assert_eq!((ids(&out), first.count()), (vec!["braf".to_owned()], 1));
}

#[test]
fn the_unknown_count_says_when_it_is_an_upper_limit() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\tFORMAT\tS\n\
        chr17\t7673776\tnot_measured\tG\tC\t50\tPASS\t.\tGT\t0/1\n\
        chr1\t942934\tnot_measured_either\tG\tT\t50\tPASS\t.\tGT\t0/1\n"
    );
    let line = "gq >= 30 and clinvar = \"Pathogenic\"";
    let args = ["vcf", "-", "--fields", "clinvar", "--filter", line];
    let text = |more: &[&str]| {
        let (out, calls) = pipe(service, &vcf, &[&args[..], more].concat());
        (String::from_utf8(out.stderr).unwrap(), calls.len())
    };
    // Without a lookup nobody can tell that the second row is benign.
    assert_eq!(
        text(&[]),
        (
            "2 rows read, 0 kept, 0 left out, 2 unknown, 0 alleles match, 0 alleles looked up, 2 skipped because of the filter, 0 not looked up, 0 refused\n\
             2 alleles couldn't be judged: a value is missing. That is an upper limit, because not every allele was looked up. Add --keep-unknown to look them all up and see those that are left.\n"
                .to_owned(),
            0
        )
    );
    assert_eq!(
        text(&["--keep-unknown"]),
        (
            "2 rows read, 1 kept (1 of them unknown), 1 left out, 0 alleles match, 2 alleles looked up, 0 not looked up, 0 refused\n\
             1 allele couldn't be judged: a value is missing.\n"
                .to_owned(),
            1
        )
    );
}

#[test]
fn asks_only_for_what_the_filter_and_the_output_need() {
    let fields = |shown: &str| {
        let args = [
            "--json",
            "vcf",
            "-",
            "--filter",
            "gene = TP53 and clinvar_stars > 1",
            "--fields",
            shown,
        ];
        let (out, calls) = pipe(service, ONE_PERSON, &args);
        let body: Value = serde_json::from_str(&calls[0].body).unwrap();
        (
            rows(&out)[0]["alts"][0]["result"].clone(),
            body["fields"].clone(),
        )
    };
    let (shown, asked) = fields("clinvar.records.variant_id");
    assert_eq!(
        asked,
        json!([
            "clinvar.records.variant_id",
            "names.gene",
            "clinvar.records.classifications.review_status"
        ])
    );
    assert_eq!(
        shown,
        json!({"assembly": "GRCh38", "input": "chr17|7673776|G|A", "hgvs_g": "NC_000001.11:g.1A>T",
            "releases": {"clinvar": "test"}, "clinvar": {"records": [{"variant_id": 12364}]}}),
        "the output holds only what --fields names"
    );
    // Beside its parent too: a service that doesn't know a value leaves it out of the parent.
    assert_eq!(
        fields("names.gene,clinvar").1,
        json!([
            "names.gene",
            "clinvar",
            "clinvar.records.classifications.review_status"
        ])
    );
}

/// Rows of one place, each with its own FORMAT and sample.
fn carried_rows(samples: &str, rows: &[(&str, &str, &str)]) -> String {
    let mut vcf = format!("{HEADER}{COLUMNS}\tFORMAT\t{samples}\n");
    for (id, format, values) in rows {
        vcf.push_str(&format!(
            "chr17\t7673776\t{id}\tG\tA,C\t50\tPASS\t.\t{format}\t{values}\n"
        ));
    }
    vcf
}

const A: &str = "chr17|7673776|G|A";
const C: &str = "chr17|7673776|G|C";

#[test]
fn a_looked_up_filter_considers_only_the_alleles_the_sample_carries() {
    let vcf = carried_rows(
        "S",
        &[
            ("first", "GT:GQ", "0/1:99"),
            ("second", "GT:GQ", "0/2:99"),
            ("neither", "GT:GQ", "0/0:99"),
            ("half", "GT:GQ", "./2:99"),
            ("silent", "GQ", "99"),
            ("low", "GT:GQ", "0/1:5"),
        ],
    );
    // C is "Pathogenic". The person in the row `first` doesn't carry it.
    for line in [
        "gq >= 30 and clinvar = \"Pathogenic\"",
        "gq >= 30 and genotype != hom and clinvar = \"Pathogenic\"",
        "gq >= 30 and genotype != missing and clinvar = \"Pathogenic\"",
    ] {
        let (out, calls) = run(&vcf, &["--filter", line]);
        // A row without GT says nothing about who carries what, but its genotype is then unknown.
        let silent = !line.contains("hom") && !line.contains("missing");
        let expected = if silent {
            vec!["second", "silent"]
        } else {
            vec!["second"]
        };
        assert_eq!(ids(&out), expected, "{line}");
        if silent {
            assert_eq!(asked(&calls), [json!([A, C, A, C])]);
            assert_eq!(
                summary(&out),
                json!({"rows_read": 6, "rows_kept": 2, "rows_unknown": 1, "alleles_matched": 2, "alleles_unknown": 2, "alleles_unknown_reasons": {"a value is missing": 2}, "alleles_not_carried": 4,
                    "rows_with_related_clinvar": 1, "alleles_looked_up": 4, "alleles_skipped_by_filter": 4, "alleles_not_looked_up": 0,
                    "alleles_refused": 0}),
                "the row `low` is ruled out by the file, so it isn't counted as not carried"
            );
            assert_eq!(
                rows(&out)[0]["alts"][0],
                json!({"alt": "A", "status": "not_looked_up", "reason": "the sample doesn't carry it"})
            );
        }
    }

    // A copy that wasn't called leaves both alleles unknown, whatever ClinVar says.
    let (out, _) = run(
        &vcf,
        &[
            "--keep-unknown",
            "--filter",
            "gq >= 30 and clinvar = \"Pathogenic\"",
        ],
    );
    let half = json!([]);
    assert_eq!(matched(&out)[1], ("half".to_owned(), half));

    // Asking for the alleles that nobody carries turns the rule off.
    let (out, _) = run(
        &vcf,
        &["--filter", "genotype = ref and clinvar = \"Pathogenic\""],
    );
    assert_eq!(ids(&out), ["first", "neither", "low"]);
    assert_eq!(summary(&out)["alleles_not_carried"], Value::Null);

    let (out, calls) = run(
        &vcf,
        &["--filter", "not genotype in (het, hom) and gene = TP53"],
    );
    assert!(out.stdout.is_empty() && calls.is_empty());
    assert_eq!(summary(&out)["alleles_not_carried"], 5);

    // The file's own columns alone keep their rows as before.
    let (out, _) = run(&vcf, &["--filter", "gq >= 30"]);
    assert_eq!(ids(&out), ["first", "second", "neither", "half", "silent"]);
    assert_eq!(summary(&out)["alleles_not_carried"], Value::Null);
}

#[test]
fn with_several_samples_the_summary_says_that_a_match_may_be_anyones() {
    let vcf = carried_rows("MOTHER\tCHILD", &[("hers", "GT", "0/2\t0/0")]);
    let line = "clinvar = \"Pathogenic\"";
    let note = "This file has 2 samples, and a match may belong to any of them. Add --sample NAME to pick one.";

    let (out, _) = run(&vcf, &["--filter", line]);
    assert_eq!(matched(&out), [("hers".to_owned(), json!(["C"]))]);
    assert_eq!(summary(&out)["sample_note"], note);
    assert_eq!(summary(&out)["alleles_not_carried"], Value::Null);
    let args = ["vcf", "-", "--fields", "clinvar", "--filter", line];
    let text = String::from_utf8(pipe(service, &vcf, &args).0.stderr).unwrap();
    assert!(text.ends_with(&format!("\n{note}\n")), "{text}");

    for (sample, kept, not_carried) in [("MOTHER", 1, 1), ("CHILD", 0, 2)] {
        let (out, _) = run(&vcf, &["--filter", line, "--sample", sample]);
        assert_eq!(ids(&out).len(), kept, "{sample}");
        assert_eq!(summary(&out)["alleles_not_carried"], not_carried);
        assert_eq!(summary(&out)["sample_note"], Value::Null);
    }
}

/// A file with one row for each classification.
pub(super) fn one_row_each(texts: &[(&str, &str)]) -> String {
    let mut vcf = format!("{HEADER}{COLUMNS}\n");
    for place in 0..texts.len() {
        vcf += &format!("chr2\t{}\t.\tG\tT\t50\tPASS\t.\n", place + 1);
    }
    vcf
}

/// A service that knows the classification of each of those rows. An empty text is a variant that
/// ClinVar doesn't list.
pub(super) fn classified(
    texts: &[(&str, &str)],
) -> impl Fn(&Call) -> (u16, String, Vec<(String, String)>) + Send + Sync {
    move |call: &Call| {
        // The command asks first what the service allows, and that has no body.
        let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
        let answer = |variant: &Value| {
            let place = variant.as_str()?.split('|').nth(1)?.parse::<usize>().ok()?;
            let (kind, text) = texts.get(place - 1)?;
            let clinvar = match *text {
                "" => json!({"status": "no_match"}),
                text => json!({"records": [record(1, kind, text, TWO_STARS)]}),
            };
            Some(
                json!({"status": "ok", "input": variant, "hgvs_g": "NC_000002.12:g.1G>T", "clinvar": clinvar}),
            )
        };
        let variants = body["variants"].as_array().into_iter().flatten();
        let results: Vec<_> = variants.map(|variant| answer(variant).unwrap()).collect();
        let reply =
            json!({"assembly": "GRCh38", "releases": {"clinvar": "test"}, "results": results});
        (200, reply.to_string(), Vec::new())
    }
}

/// What `hgvs vcf --filter` says on stderr about rows with these classifications, one row each.
fn notes_on(texts: &[(&str, &str)], line: &str) -> (String, usize) {
    let (vcf, service) = (one_row_each(texts), classified(texts));
    let args = ["vcf", "-", "--fields", "clinvar", "--filter", line];
    let text = String::from_utf8(pipe(service, &vcf, &args).0.stderr).unwrap();
    let kept = text
        .split(", ")
        .nth(1)
        .and_then(|count| count.strip_suffix(" kept"));
    (text.clone(), kept.unwrap().parse().unwrap())
}

const CONFLICTING: &str = "Conflicting classifications of pathogenicity";

/// Every classification in the shared table, with ClinVar's kind for it.
pub(super) fn kinds() -> Vec<(&'static str, &'static str)> {
    let kinds = classifications().map(|(field, text, _)| match field {
        "clinvar" => ("germline", text),
        _ if text.starts_with("Tier ") => ("somatic_clinical_impact", text),
        _ => ("oncogenicity", text),
    });
    kinds.collect()
}

#[test]
fn a_file_with_every_classification_is_filtered_by_their_terms() {
    let table: Vec<_> = classifications().collect();
    let mut texts = kinds();
    texts.push(("germline", ""));
    let (vcf, service) = (one_row_each(&texts), classified(&texts));
    let holds = |wanted_field: &str, wanted: &[&str]| -> Vec<usize> {
        let rows = table.iter().enumerate().filter(|(_, (field, _, terms))| {
            *field == wanted_field && terms.iter().any(|term| wanted.contains(term))
        });
        rows.map(|(place, _)| place + 1).collect()
    };
    let other_than =
        |held: &[usize]| -> Vec<_> { (1..=texts.len()).filter(|n| !held.contains(n)).collect() };
    let pathogenic = holds("clinvar", &["Pathogenic", "Likely pathogenic"]);
    for (line, wanted) in [
        (
            "clinvar has (\"Pathogenic\", \"Likely pathogenic\")",
            pathogenic.clone(),
        ),
        (
            "not clinvar has (\"Pathogenic\", \"Likely pathogenic\")",
            other_than(&pathogenic),
        ),
        (
            "clinvar has Pathogenic and not clinvar has \"Likely pathogenic\"",
            holds("clinvar", &["Pathogenic"])
                .into_iter()
                .filter(|place| !holds("clinvar", &["Likely pathogenic"]).contains(place))
                .collect(),
        ),
        (
            "clinvar_tumor has \"Likely benign\"",
            holds("clinvar_tumor", &["Likely benign"]),
        ),
    ] {
        let args = ["--filter", line];
        assert!(in_a_page::agrees(&service, &vcf, &args), "{line}");
        let shown = ["--json", "vcf", "-", "--fields", "clinvar"];
        let (out, _) = pipe(&service, &vcf, &[&shown[..], &args].concat());
        let found: Vec<_> = rows(&out)
            .iter()
            .map(|row| usize::try_from(row["pos"].as_u64().unwrap()).unwrap())
            .collect();
        assert_eq!(found, wanted, "{line}");
    }
}

#[test]
fn the_summary_counts_each_classification_close_to_the_one_asked_for() {
    let inherited = [
        "Pathogenic",
        "Likely pathogenic",
        "Pathogenic/Likely pathogenic",
        "Pathogenic; drug response",
        "Uncertain significance",
        CONFLICTING,
        "Conflicting classifications of pathogenicity; other",
        "Likely benign",
        "Benign",
        "Benign/Likely benign",
        "risk factor",
    ];
    let texts = inherited.map(|text| ("germline", text));
    let conflicting = [CONFLICTING, inherited[6]];
    for (line, kept, near, by_part) in [
        (
            "clinvar = \"Pathogenic\"",
            1,
            vec![inherited[1], inherited[2], inherited[3]],
            Some((2, "clinvar has \"Pathogenic\"")),
        ),
        (
            "clinvar = \"Likely pathogenic\"",
            1,
            vec![inherited[0], inherited[2], inherited[3]],
            Some((1, "clinvar has \"Likely pathogenic\"")),
        ),
        (
            "clinvar in (\"Pathogenic\", \"Likely pathogenic\")",
            2,
            vec![inherited[2], inherited[3]],
            Some((2, "clinvar has (\"Pathogenic\", \"Likely pathogenic\")")),
        ),
        // `has` takes the combinations in, and its note names the others.
        ("clinvar has \"Pathogenic\"", 3, vec![inherited[1]], None),
        ("clinvar has (Benign, \"Likely benign\")", 3, vec![], None),
        ("clinvar = \"Uncertain significance\"", 1, vec![], None),
        (
            "clinvar = \"Benign\"",
            1,
            vec![inherited[7], inherited[9]],
            Some((1, "clinvar has \"Benign\"")),
        ),
        (
            "clinvar = \"Likely benign\"",
            1,
            vec![inherited[8], inherited[9]],
            Some((1, "clinvar has \"Likely benign\"")),
        ),
        // The conflicting one isn't benign, so it is still worth a word.
        (
            "clinvar = \"Pathogenic\" and not clinvar = \"Benign\"",
            1,
            vec![inherited[1], inherited[2], inherited[3]],
            Some((2, "clinvar has \"Pathogenic\"")),
        ),
    ] {
        let mut near: Vec<_> = near.into_iter().chain(conflicting).collect();
        let place = |text: &&str| {
            let order = [
                "Pathogenic",
                "Pathogenic/Likely pathogenic",
                "Likely pathogenic",
                CONFLICTING,
                "Uncertain significance",
                "Likely benign",
                "Benign/Likely benign",
                "Benign",
            ];
            let place = order.iter().position(|term| term == text);
            (place.unwrap_or(order.len()), (*text).to_owned())
        };
        near.sort_by_key(place);
        let advice = by_part.map(|(count, condition)| {
            format!(" For {count} of them, write has in place of = or in, as in {condition}.")
        });
        let named: Vec<_> = near.iter().map(|text| format!("1 \"{text}\"")).collect();
        let note = format!(
            "{} rows were left out with a related ClinVar classification: {}. Add them to the filter to see them.{}\n",
            near.len(),
            named.join(", "),
            advice.unwrap_or_default()
        );
        let (out, count) = notes_on(&texts, line);
        assert_eq!(count, kept, "{line}");
        assert!(out.ends_with(&note), "{line}: {out}");
    }
    for (line, kept) in [
        // What `not` rules out isn't offered, and what the filter takes isn't left out.
        ("not clinvar = \"Pathogenic\"", 10),
        ("clinvar = \"risk factor\"", 1),
        (
            "clinvar = \"Uncertain significance\" and not clinvar in (\"Conflicting classifications of pathogenicity\", \"Conflicting classifications of pathogenicity; other\")",
            1,
        ),
    ] {
        let (out, count) = notes_on(&texts, line);
        assert_eq!(count, kept, "{line}");
        assert!(!out.contains("related"), "{line}: {out}");
    }
}

/// Whoever copies the note's condition loses nothing that the filter found.
#[test]
fn the_note_repeats_all_that_a_person_asked_for() {
    let texts = [
        "Pathogenic",
        "Likely pathogenic",
        "Pathogenic/Likely pathogenic",
        "Pathogenic; drug response",
        "Benign",
        "Benign/Likely benign",
    ];
    let texts = texts.map(|text| ("germline", text));
    for (line, count, condition) in [
        (
            "clinvar in (\"Pathogenic\", \"Likely pathogenic\")",
            2,
            "clinvar has (\"Pathogenic\", \"Likely pathogenic\")",
        ),
        (
            "clinvar = likely_pathogenic or clinvar = Pathogenic",
            2,
            "clinvar has (\"Likely pathogenic\", \"Pathogenic\")",
        ),
        (
            "clinvar in (Pathogenic, missing)",
            2,
            "clinvar has (\"Pathogenic\", missing)",
        ),
        (
            "clinvar in (Pathogenic, \"Pathogenic; drug response\")",
            1,
            "clinvar has \"Pathogenic\"",
        ),
        (
            "clinvar in (Benign, \"Pathogenic; drug response\")",
            1,
            "(clinvar has \"Benign\" or clinvar = \"Pathogenic; drug response\")",
        ),
    ] {
        let (before, kept) = notes_on(&texts, line);
        let place = before.find("write has in place of = or in, as in ");
        let copied = &before[place.unwrap_or_else(|| panic!("{line}: {before}"))..];
        assert_eq!(
            copied,
            format!("write has in place of = or in, as in {condition}.\n"),
            "{line}"
        );
        assert_eq!(notes_on(&texts, condition).1, kept + count, "{line}");
    }
}

#[test]
fn the_note_on_related_classifications_runs_from_pathogenic_to_benign() {
    let mut texts = vec![("germline", "Pathogenic/Likely pathogenic"); 3];
    texts.extend([("germline", CONFLICTING); 6]);
    let (out, _) = notes_on(&texts, "clinvar = \"Pathogenic\"");
    let note = "9 rows were left out with a related ClinVar classification: 3 \"Pathogenic/Likely pathogenic\", 6 \"Conflicting classifications of pathogenicity\". Add them to the filter to see them. For 3 of them, write has in place of = or in, as in clinvar has \"Pathogenic\".\n";
    assert!(out.ends_with(note), "{out}");

    let others = [
        "Affects",
        "association",
        "drug response",
        "other",
        "protective",
        "risk factor",
    ];
    let others = others.map(|other| format!("Pathogenic; {other}"));
    texts.extend(others.iter().map(|text| ("germline", text.as_str())));
    let (out, _) = notes_on(&texts, "clinvar = \"Pathogenic\"");
    assert!(
        out.contains("15 rows were left out with a related ClinVar classification: 3 \"Pathogenic/Likely pathogenic\", 6 \"Conflicting")
            && out.ends_with(", 1 \"Pathogenic; drug response\", 3 with others. Add them to the filter to see them. For 9 of them, write has in place of = or in, as in clinvar has \"Pathogenic\".\n"),
        "{out}"
    );
}

#[test]
fn a_tumor_classification_is_related_only_if_it_holds_the_one_asked_for() {
    let texts = [
        ("oncogenicity", "Likely oncogenic"),
        ("oncogenicity", "Likely benign"),
        (
            "oncogenicity",
            "Conflicting classifications of oncogenicity",
        ),
        ("oncogenicity", "Benign/Likely benign"),
        // The same words about an inherited disease are another field's.
        ("germline", "Benign/Likely benign"),
    ];
    let (out, _) = notes_on(&texts, "clinvar_tumor = \"Benign\"");
    let note = "1 row was left out with a related ClinVar classification, \"Benign/Likely benign\". To see it, write has in place of = or in, as in clinvar_tumor has \"Benign\".\n";
    assert!(out.ends_with(note), "{out}");
    let (out, _) = notes_on(&texts, "clinvar_tumor = \"Oncogenic\"");
    assert!(!out.contains("related"), "{out}");
}

#[test]
fn the_summary_names_what_a_whole_classification_left_out() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\n\
        chr17\t7673776\tboth\tG\tA\t50\tPASS\t.\n\
        chr7\t140753336\tconflicting\tA\tT\t50\tPASS\t.\n\
        chr2\t2\tbenign\tG\tT\t50\tPASS\t.\n\
        chr9\t1\tfailed\tG\tT\t50\tPASS\t.\n"
    );
    let summary_of = |line: &str| {
        let args = ["vcf", "-", "--fields", "clinvar", "--filter", line];
        String::from_utf8(pipe(service, &vcf, &args).0.stderr).unwrap()
    };
    assert_eq!(
        summary_of("clinvar = \"Pathogenic\""),
        "4 rows read, 0 kept, 3 left out, 1 unknown, 0 alleles match, 4 alleles looked up, 0 not looked up, 0 refused, 1 service fault(s)\n\
         1 allele couldn't be judged: the service failed. Add --keep-unknown to see it.\n\
         2 rows were left out with a related ClinVar classification: 1 \"Pathogenic/Likely pathogenic\", 1 \"Conflicting classifications of pathogenicity\". Add them to the filter to see them. For 1 of them, write has in place of = or in, as in clinvar has \"Pathogenic\".\n"
    );
    // Another condition rules the row out too, so the classification isn't why.
    let other_gene = summary_of("clinvar = \"Pathogenic\" and gene = TP53");
    assert!(
        other_gene.contains(", \"Pathogenic/Likely pathogenic\". To see it, write has"),
        "{other_gene}"
    );
    let no_gene = summary_of("clinvar = \"Pathogenic\" and gene = SAMD11");
    assert!(!no_gene.contains("related"), "{no_gene}");
}

/// Each record is asked by itself, so one that is pathogenic and one that isn't both count.
#[test]
fn a_variant_with_two_records_can_have_a_classification_and_not_have_it() {
    let vcf = format!("{HEADER}{COLUMNS}\nchr2\t1\ttwo\tG\tT\t50\tPASS\t.\n");
    for sign in ["has", "="] {
        for line in [
            format!("clinvar {sign} Pathogenic"),
            format!("not (clinvar {sign} Pathogenic)"),
        ] {
            let (out, _) = run(&vcf, &["--filter", &line]);
            assert_eq!(ids(&out), ["two"], "{line}");
        }
        let line = format!("clinvar {sign} Pathogenic and not (clinvar {sign} Pathogenic)");
        let (out, _) = run(&vcf, &["--filter", &line]);
        assert!(ids(&out).is_empty(), "{line}");
    }
}

#[test]
fn a_related_classification_may_hold_a_comma() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\n\
        chr2\t4\tlow\tG\tT\t50\tPASS\t.\n\
        chr2\t5\tboth\tG\tT\t50\tPASS\t.\n"
    );
    for (line, kept, related) in [
        ("clinvar = \"Pathogenic, low penetrance\"", vec!["low"], 1),
        // Low penetrance is a kind of pathogenic, so leaving it out is worth a word.
        ("clinvar = \"Pathogenic\"", vec![], 2),
        ("clinvar = \"Likely pathogenic, low penetrance\"", vec![], 0),
        ("clinvar has \"Pathogenic\"", vec!["low", "both"], 0),
    ] {
        let (out, _) = run(&vcf, &["--filter", line]);
        assert_eq!(ids(&out), kept, "{line}");
        assert_eq!(
            summary(&out)["rows_with_related_clinvar"],
            related,
            "{line}"
        );
    }
}

#[test]
fn a_filter_that_needs_a_lookup_refuses_to_run_without_one() {
    let (out, calls) = run(
        ONE_PERSON,
        &["--no-lookup", "--filter", "pass and gene = TP53"],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty() && calls.is_empty());
    assert_eq!(
        summary(&out)["error"]["message"],
        "The filter asks about gene, which has to be looked up. Leave out --no-lookup."
    );
}

#[test]
fn a_lookup_that_stops_halfway_keeps_the_rows_it_decided() {
    // The same allele twice, a row the lookup rules out, then a request that is refused.
    let vcf = format!(
        "{HEADER}{COLUMNS}\n\
        chr17\t7673776\tone\tG\tC\t50\tPASS\t.\n\
        chr17\t7673776\ttwo\tG\tC\t50\tPASS\t.\n\
        chr1\t942934\tother\tG\tT\t50\tPASS\t.\n\
        chr1\t1\tstop\tG\tT\t50\tPASS\t.\n"
    );
    let stops = |call: &Call| {
        if call.body.contains("chr1|1|") {
            let refusal = json!({"error": {"code": "invalid_input", "message": "No more"}});
            return (400, refusal.to_string(), Vec::new());
        }
        service(call)
    };
    let args = [
        "--json",
        "--parallel",
        "1",
        "vcf",
        "-",
        "--batch-size",
        "1",
        "--fields",
        "clinvar",
        "--filter",
        "gene = TP53",
    ];
    let (out, _) = pipe(stops, &vcf, &args);
    assert_ne!(out.status.code(), Some(0));
    assert_eq!(ids(&out), ["one", "two"]);
    assert_eq!(summary(&out)["first_unfinished"], 4);
}

#[test]
fn vcf_and_table_output_mark_what_the_lookup_decided() {
    let line = format!("{LIMITS} and clinvar = \"Pathogenic\"");
    let show = |form: &[&str]| {
        let args = [
            form,
            &[
                "-",
                "--fields",
                "clinvar.records.variant_id",
                "--filter",
                &line,
            ],
        ]
        .concat();
        let out = pipe(service, ONE_PERSON, &args).0;
        assert_eq!(out.status.code(), Some(0));
        let text = String::from_utf8(out.stdout).unwrap();
        text.lines().last().unwrap().to_owned()
    };
    let row = show(&["vcf", "--out-format", "vcf"]);
    let added = "HGVS_matched=0,1;HGVS_status=ok,ok;HGVS_clinvar_records_variant_id=12364,142536";
    assert!(row.contains(added), "{row}");
    let row = show(&["--tsv", "vcf"]);
    assert!(
        row.starts_with("6\tchr17\t7673776\tROW_TWO\tG\tC\tyes\t"),
        "{row}"
    );
}

/// A changed start codon goes by its own name, and never by an amino acid that nobody can predict.
#[test]
fn a_changed_start_codon_is_found_by_its_own_name() {
    let known = |_: &str| {
        let mut name = name("BRAF", "NM_004333.6", "start_codon", "Met1?");
        name["protein"]["prediction"] = json!("unknown");
        json!({"names": [name], "clinvar": {"status": "no_match"}})
    };
    let vcf = format!("{HEADER}{COLUMNS}\nchr7\t140924703\tstart\tT\tC\t.\tPASS\t.\n");
    for (protein, is_found) in [
        ("\"M1?\"", true),
        ("\"Met1?\"", true),
        ("\"p.(Met1?)\"", true),
        ("M1V", false),
        ("V600E", false),
    ] {
        let line = format!("protein = {protein}");
        let args = [
            "vcf",
            "-",
            "--fields",
            "clinvar.records.variant_id",
            "--filter",
            &line,
        ];
        let (out, _) = pipe(|call: &Call| reply_to(call, &known), &vcf, &args);
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{protein}: {said}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text.contains("140924703"), is_found, "{protein}: {text}");
    }
}
