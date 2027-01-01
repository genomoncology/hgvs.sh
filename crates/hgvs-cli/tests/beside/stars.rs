//! Star names such as CYP2C9*3 in a table, and the privacy guard against genotype pairs.
//! Replies below were recorded from `POST /search` on December 30, 2026; only `rsid_agrees: true`
//! was added by hand to `CYP2C9*3 rs1057910` (pending the service emitting it on agreeing star
//! replies), and server-specific `docs_url`/`request_id` fields were omitted from error rows.

use super::super::command;
use super::super::elsewhere::{ask, asked_fields, leave_out};
use super::files::{by_name, checked_with, serve_rows};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn unquote(cell: &str) -> String {
    cell.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .map_or_else(|| cell.to_owned(), |s| s.replace("\"\"", "\""))
}

fn parse_sheet(bytes: &[u8], delimiter: u8) -> Vec<BTreeMap<String, String>> {
    let sheet = hgvs_sh::table::Sheet::read(bytes.to_vec(), delimiter).unwrap();
    let mut rows = sheet.cells();
    let heads = rows.next().unwrap();
    rows.map(|cells| {
        heads
            .iter()
            .zip(cells)
            .map(|(head, cell)| (head.clone(), cell.clone()))
            .collect()
    })
    .collect()
}

const CYP2C9_3_SAID: &str = "The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 for this change. For the clinical function of CYP2C9*3 it says \"No function\".";
const CYP2C9_3_RS_SAID: &str = "The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 and rs1057910 for this change. For the clinical function of CYP2C9*3 it says \"No function\".";
const TPMT_3A_ERR: &str = "The Clinical Pharmacogenetics Implementation Consortium lists TPMT*3A for 2 changes together on one chromosome, not for one variant: `NM_000367.5:c.719A>G` and `NM_000367.5:c.460G>A`. For the clinical function of TPMT*3A it says \"No function\".";
const CYP2C9_1_ERR: &str = "The Clinical Pharmacogenetics Implementation Consortium has CYP2C9*1 as its reference for CYP2C9, so that name stands for no change on GRCh38. For the clinical function of CYP2C9*1 it says \"Normal function\".";
const UNLISTED_ERR: &str = "The Clinical Pharmacogenetics Implementation Consortium's list of December 9, 2026 doesn't have CYP2C9*999. The paper may also give an rs number. Try that number.";
const OLDER_SERVICE_ERR: &str = "Cannot read 'CYP2C9*3' as a variant.";

const CYP2C9_3_G: &str = "NC_000010.11:g.94981296A>C";
const CYP2C9_3_C: &str = "NM_000771.4:c.1075A>C";
const CYP2C9_3_P: &str = "NP_000762.2:p.(Ile359Leu)";
const CYP2C9_2_C: &str = "NM_000771.4:c.430C>T";

const CYP2C9_3_GRCH38: &str = r#"{"input":"CYP2C9*3","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 for this change. For the clinical function of CYP2C9*3 it says \"No function\"."],"star_name":{"name":"CYP2C9*3","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"No function"},"name":"NC_000010.11:g.94981296A>C","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false},"hgvs_g":"NC_000010.11:g.94981296A>C","address":"/variant/GRCh38-10-94981296-A-C","names":[{"canonical":true,"catalog":"refseq","consequence":"missense","gene":"CYP2C9","hgvs_c":"NM_000771.4:c.1075A>C","label":"mane_select","location":{"number":7,"region":"exon","total":9},"mane_ensembl":"ENST00000260682.8","protein":{"hgvs_p":"NP_000762.2:p.(Ile359Leu)","prediction":"known"},"so_terms":["SO:0001583"],"strand":"+","transcript":"NM_000771.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":8408,"classifications":[{"kind":"germline","text":"drug response; other","review_status":"criteria provided, multiple submitters, no conflicts"}]}]}}"#;
const CYP2C9_3_GRCH37: &str = r#"{"input":"CYP2C9*3","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 for this change. For the clinical function of CYP2C9*3 it says \"No function\"."],"star_name":{"name":"CYP2C9*3","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"No function"},"name":"NC_000010.10:g.96741053A>C","assembly":"GRCh37","assembly_from":"request","chose_default_transcript":false},"hgvs_g":"NC_000010.10:g.96741053A>C","address":"/variant/GRCh37-10-96741053-A-C","names":[{"canonical":true,"catalog":"refseq","consequence":"missense","gene":"CYP2C9","hgvs_c":"NM_000771.4:c.1075A>C","label":"mane_select","location":{"number":7,"region":"exon","total":9},"mane_ensembl":"ENST00000260682.8","protein":{"hgvs_p":"NP_000762.2:p.(Ile359Leu)","prediction":"known"},"so_terms":["SO:0001583"],"strand":"+","transcript":"NM_000771.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":8408,"classifications":[{"kind":"germline","text":"drug response; other","review_status":"criteria provided, multiple submitters, no conflicts"}]}]}}"#;
const CYP2C9_2_GRCH38: &str = r#"{"input":"CYP2C9*2","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*2 for this change. For the clinical function of CYP2C9*2 it says \"Decreased function\"."],"star_name":{"name":"CYP2C9*2","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"Decreased function"},"name":"NC_000010.11:g.94942290C>T","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false},"hgvs_g":"NC_000010.11:g.94942290C>T","address":"/variant/GRCh38-10-94942290-C-T","names":[{"canonical":true,"catalog":"refseq","consequence":"missense","gene":"CYP2C9","hgvs_c":"NM_000771.4:c.430C>T","label":"mane_select","location":{"number":3,"region":"exon","total":9},"mane_ensembl":"ENST00000260682.8","protein":{"hgvs_p":"NP_000762.2:p.(Arg144Cys)","prediction":"known"},"so_terms":["SO:0001583"],"strand":"+","transcript":"NM_000771.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":8409,"classifications":[{"kind":"germline","text":"Likely benign; drug response; other","review_status":"criteria provided, multiple submitters, no conflicts"}]}]}}"#;
const DPYD_2A_GRCH38: &str = r#"{"input":"DPYD*2A","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists DPYD*2A for this change. For the clinical function of DPYD*2A it says \"No function\"."],"star_name":{"name":"DPYD*2A","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"No function"},"name":"NC_000001.11:g.97450058C>T","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false},"hgvs_g":"NC_000001.11:g.97450058C>T","address":"/variant/GRCh38-1-97450058-C-T","names":[{"canonical":true,"catalog":"refseq","consequence":"splice_donor","gene":"DPYD","hgvs_c":"NM_000110.4:c.1905+1G>A","label":"mane_select","location":{"number":14,"region":"intron","total":22},"mane_ensembl":"ENST00000370192.8","protein":{"hgvs_p":"NP_000101.2:p.?","prediction":"unknown"},"so_terms":["SO:0001575"],"strand":"-","transcript":"NM_000110.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":432,"classifications":[{"kind":"germline","text":"drug response","review_status":"reviewed by expert panel"}]}]}}"#;
const CYP2C9_3_RS1057910_GRCH38: &str = r#"{"input":"CYP2C9*3 rs1057910","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 and rs1057910 for this change. For the clinical function of CYP2C9*3 it says \"No function\"."],"star_name":{"name":"CYP2C9*3","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"No function"},"name":"NC_000010.11:g.94981296A>C","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false,"rsid_agrees":true},"hgvs_g":"NC_000010.11:g.94981296A>C","address":"/variant/GRCh38-10-94981296-A-C","names":[{"canonical":true,"catalog":"refseq","consequence":"missense","gene":"CYP2C9","hgvs_c":"NM_000771.4:c.1075A>C","label":"mane_select","location":{"number":7,"region":"exon","total":9},"mane_ensembl":"ENST00000260682.8","protein":{"hgvs_p":"NP_000762.2:p.(Ile359Leu)","prediction":"known"},"so_terms":["SO:0001583"],"strand":"+","transcript":"NM_000771.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":8408,"classifications":[{"kind":"germline","text":"drug response; other","review_status":"criteria provided, multiple submitters, no conflicts"}]}]}}"#;
const CYP2C9_3_RS6025_GRCH38: &str = r#"{"input":"CYP2C9*3 rs6025","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 for this change. For the clinical function of CYP2C9*3 it says \"No function\"."],"star_name":{"name":"CYP2C9*3","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"No function"},"name":"NC_000010.11:g.94981296A>C","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false,"numbers_beside":[{"number":"rs6025","listed_for":["NM_000130.5:c.1601G>A","NM_000130.5:c.1601="]}]},"hgvs_g":"NC_000010.11:g.94981296A>C","address":"/variant/GRCh38-10-94981296-A-C","names":[{"canonical":true,"catalog":"refseq","consequence":"missense","gene":"CYP2C9","hgvs_c":"NM_000771.4:c.1075A>C","label":"mane_select","location":{"number":7,"region":"exon","total":9},"mane_ensembl":"ENST00000260682.8","protein":{"hgvs_p":"NP_000762.2:p.(Ile359Leu)","prediction":"known"},"so_terms":["SO:0001583"],"strand":"+","transcript":"NM_000771.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":8408,"classifications":[{"kind":"germline","text":"drug response; other","review_status":"criteria provided, multiple submitters, no conflicts"}]}]}}"#;
const CYP2C9_3_RS9999999999_GRCH38: &str = r#"{"input":"CYP2C9*3 rs9999999999","status":"ok","read_as":{"said":["The Clinical Pharmacogenetics Implementation Consortium lists CYP2C9*3 for this change. For the clinical function of CYP2C9*3 it says \"No function\"."],"star_name":{"name":"CYP2C9*3","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0","function":"No function"},"name":"NC_000010.11:g.94981296A>C","assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false,"numbers_beside":[{"number":"rs9999999999","listed_for":[]}]},"hgvs_g":"NC_000010.11:g.94981296A>C","address":"/variant/GRCh38-10-94981296-A-C","names":[{"canonical":true,"catalog":"refseq","consequence":"missense","gene":"CYP2C9","hgvs_c":"NM_000771.4:c.1075A>C","label":"mane_select","location":{"number":7,"region":"exon","total":9},"mane_ensembl":"ENST00000260682.8","protein":{"hgvs_p":"NP_000762.2:p.(Ile359Leu)","prediction":"known"},"so_terms":["SO:0001583"],"strand":"+","transcript":"NM_000771.4"}],"names_available":2,"clinvar":{"records":[{"variant_id":8408,"classifications":[{"kind":"germline","text":"drug response; other","review_status":"criteria provided, multiple submitters, no conflicts"}]}]}}"#;
const TPMT_3A_GRCH38: &str = r#"{"input":"TPMT*3A","status":"error","error":{"code":"invalid_input","details":{"star_name":{"changes":[{"address":"/variant/GRCh38-6-18130687-T-C","gene":"TPMT","hgvs_c":"NM_000367.5:c.719A>G","hgvs_g":"NC_000006.12:g.18130687T>C","hgvs_p":"NP_000358.1:p.(Tyr240Cys)"},{"address":"/variant/GRCh38-6-18138997-C-T","gene":"TPMT","hgvs_c":"NM_000367.5:c.460G>A","hgvs_g":"NC_000006.12:g.18138997C>T","hgvs_p":"NP_000358.1:p.(Ala154Thr)"}],"function":"No function","name":"TPMT*3A","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0"}},"message":"The Clinical Pharmacogenetics Implementation Consortium lists TPMT*3A for 2 changes together on one chromosome, not for one variant: `NM_000367.5:c.719A>G` and `NM_000367.5:c.460G>A`. For the clinical function of TPMT*3A it says \"No function\"."}}"#;
const CYP2C9_1_GRCH38: &str = r#"{"input":"CYP2C9*1","status":"error","error":{"code":"unsupported_syntax","details":{"star_name":{"function":"Normal function","name":"CYP2C9*1","source":"Clinical Pharmacogenetics Implementation Consortium v1.62.0"}},"message":"The Clinical Pharmacogenetics Implementation Consortium has CYP2C9*1 as its reference for CYP2C9, so that name stands for no change on GRCh38. For the clinical function of CYP2C9*1 it says \"Normal function\"."}}"#;
const CYP2C9_999_GRCH38: &str = r#"{"input":"CYP2C9*999","status":"error","error":{"code":"not_found","details":{},"message":"The Clinical Pharmacogenetics Implementation Consortium's list of December 9, 2026 doesn't have CYP2C9*999. The paper may also give an rs number. Try that number."}}"#;

fn recorded_json(raw: &str) -> Value {
    let mut value: Value = serde_json::from_str(raw).unwrap();
    if value["status"] == "ok" {
        value["canonical_set"] = json!("mane");
    }
    value
}

fn star_answer(name: &str) -> Value {
    match name {
        "CYP2C9*3" | "CYP2C9*3 rs112" => recorded_json(CYP2C9_3_GRCH38),
        "CYP2C9*2" => recorded_json(CYP2C9_2_GRCH38),
        "DPYD*2A" => recorded_json(DPYD_2A_GRCH38),
        "CYP2C9*3 rs1057910" => recorded_json(CYP2C9_3_RS1057910_GRCH38),
        "CYP2C9*3 rs6025" => recorded_json(CYP2C9_3_RS6025_GRCH38),
        "CYP2C9*3 rs9999999999" => recorded_json(CYP2C9_3_RS9999999999_GRCH38),
        "TPMT*3A" => recorded_json(TPMT_3A_GRCH38),
        "CYP2C9*1" => recorded_json(CYP2C9_1_GRCH38),
        "CYP2C9*999" => recorded_json(CYP2C9_999_GRCH38),
        _ => by_name(name),
    }
}

fn two_build_star_service(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let info = super::super::elsewhere::RECORDED["info"].clone();
    if call.path == "/info" {
        return (200, info.to_string(), Vec::new());
    }
    let asked: Value = serde_json::from_str(&call.body).unwrap();
    let assembly = asked["assembly"].as_str().unwrap_or("GRCh38");
    let build = info["assemblies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == assembly)
        .unwrap();
    let releases = build["releases"].clone();
    let mut rows = Vec::new();
    for name in asked["variants"].as_array().unwrap() {
        let text = name.as_str().unwrap();
        let mut row = if call.path == "/search" {
            if assembly == "GRCh37" && text == "CYP2C9*3" {
                recorded_json(CYP2C9_3_GRCH37)
            } else {
                star_answer(text)
            }
        } else {
            json!({"status": "ok", "hgvs_g": text, "gnomad": {"status": "not_seen"}})
        };
        if let Some(obj) = row.as_object_mut() {
            obj.remove("canonical_set");
            obj.insert("input".into(), name.clone());
        }
        rows.push(row);
    }
    let mut body = json!({
        "assembly": assembly,
        "releases": releases,
        "results": rows,
    });
    if call.path == "/annotate" {
        leave_out(&mut body, &asked_fields(&asked));
    } else {
        body["canonical_set"] = json!("mane");
        body["releases"].as_object_mut().unwrap().remove("gnomad");
    }
    (200, body.to_string(), Vec::new())
}

fn checked_star(typed: &str, find: fn(&str) -> Value) -> Vec<BTreeMap<String, String>> {
    checked_with(&["--dna-column", "Allele"], "GRCh38", typed, true, find)
}

fn sent_with(args: &[&str], typed: &str) -> (Vec<String>, String) {
    let service = serve_rows(true, |part, name| {
        if part == "search" {
            star_answer(name)
        } else {
            json!({
                "status": "ok",
                "assembly": "GRCh38",
                "hgvs_g": name,
                "gnomad": {"status": "not_seen"}
            })
        }
    });
    let args = [&["table", "-", "--assembly", "GRCh38"], args].concat();
    let (out, calls) = ask(service, &args, typed);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stderr}");
    let names = calls
        .iter()
        .filter(|call| call.path == "/search")
        .flat_map(|call| {
            let asked: Value = serde_json::from_str(&call.body).unwrap();
            serde_json::from_value::<Vec<String>>(asked["variants"].clone()).unwrap()
        })
        .collect();
    (names, stderr)
}

fn refused_table(args: &[&str], typed: &str) -> String {
    let args = [&["table", "-", "--assembly", "GRCh38"], args].concat();
    let (out, calls) = ask(serve_rows(true, |_, name| star_answer(name)), &args, typed);
    assert_eq!(
        out.status.code(),
        Some(2),
        "expected refusal for {typed:?}, got stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(calls.is_empty(), "refused table sent requests: {calls:?}");
    String::from_utf8(out.stderr).unwrap()
}

fn dry_run(args: &[&str], typed: &str) -> (Vec<String>, String) {
    let args = [&["table", "-", "--dry-run"], args].concat();
    let (out, calls) = ask(two_build_star_service, &args, typed);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{typed:?}: {stderr}");
    assert!(calls.is_empty(), "dry-run sent requests: {calls:?}");
    let names = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .skip(1)
        .map(|line| line.split('\t').nth(1).unwrap_or_default().to_owned())
        .collect();
    (names, stderr)
}

/// Point 1: CYP2C9*3, CYP2C9 *3, cyp2c9*3, *3 beside a gene column, and *2A all send canonical star names
/// and keep the service's full sentence in the row.
#[test]
fn a_cell_with_a_star_name_is_sent_and_keeps_the_service_sentence_whole() {
    for typed in [
        "Allele\nCYP2C9*3\n",
        "Allele\nCYP2C9 *3\n",
        "Allele\ncyp2c9*3\n",
        "Allele\ncyp2c9 *3\n",
        "Gene\tAllele\nCYP2C9\t*3\n",
    ] {
        let (names, _) = sent_with(&["--dna-column", "Allele"], typed);
        assert_eq!(names, ["CYP2C9*3"], "{typed:?}");
        let rows = checked_star(typed, star_answer);
        assert_eq!(rows.len(), 1, "{typed:?}");
        assert_eq!(rows[0]["hgvs_status"], "check", "{typed:?}: {rows:?}");
        assert_eq!(rows[0]["hgvs_read_as"], CYP2C9_3_G, "{typed:?}");
        assert_eq!(rows[0]["hgvs_gene"], "CYP2C9", "{typed:?}");
        assert_eq!(rows[0]["hgvs_c"], CYP2C9_3_C, "{typed:?}");
        assert_eq!(rows[0]["hgvs_p"], CYP2C9_3_P, "{typed:?}");
        assert_eq!(rows[0]["hgvs_g"], CYP2C9_3_G, "{typed:?}");
        assert_eq!(rows[0]["clinvar_id"], "8408", "{typed:?}");
        assert!(
            unquote(&rows[0]["hgvs_note"]).contains(CYP2C9_3_SAID),
            "{typed:?}: {}",
            rows[0]["hgvs_note"]
        );
    }

    // One letter after the number (e.g. *2A / *2a) works both joined and beside a gene column.
    for typed in [
        "Allele\nDPYD*2A\n",
        "Allele\ndpyd*2a\n",
        "Gene\tAllele\nDPYD\t*2A\n",
        "Gene\tAllele\nDPYD\t*2a\n",
    ] {
        let (names, _) = sent_with(&["--dna-column", "Allele"], typed);
        assert_eq!(names, ["DPYD*2A"], "{typed:?}");
        let rows = checked_star(typed, star_answer);
        assert_eq!(rows[0]["hgvs_status"], "check", "{rows:?}");
        assert_eq!(rows[0]["hgvs_c"], "NM_000110.4:c.1905+1G>A", "{rows:?}");
    }

    // Gene filled from row above works for bare star alleles too.
    let fill_down = "Gene\tAllele\nCYP2C9\t*2\n\t*3\n";
    let (names, _) = sent_with(&["--dna-column", "Allele"], fill_down);
    assert_eq!(names, ["CYP2C9*2", "CYP2C9*3"]);
    let rows = checked_star(fill_down, star_answer);
    assert_eq!(rows[0]["hgvs_c"], CYP2C9_2_C);
    assert_eq!(rows[1]["hgvs_c"], CYP2C9_3_C);
    assert!(
        rows[1]["hgvs_note"].contains("The gene is from a row above."),
        "{rows:?}"
    );
}

/// Point 2: several changes, none (reference), not in list, and older service refusal are all `not_read`
/// with the service's own sentence and never pick one of several.
#[test]
fn several_none_unlisted_and_older_service_refusals_are_not_read() {
    let typed = "Allele\nTPMT*3A\nCYP2C9*1\nCYP2C9*999\n";
    let rows = checked_star(typed, star_answer);
    for (row, expected) in rows.iter().zip([TPMT_3A_ERR, CYP2C9_1_ERR, UNLISTED_ERR]) {
        assert_eq!(row["hgvs_status"], "not_read", "{row:?}");
        assert_eq!(row["hgvs_c"], "", "{row:?}");
        assert_eq!(row["hgvs_g"], "", "{row:?}");
        assert_eq!(row["hgvs_read_as"], "", "{row:?}");
        assert!(unquote(&row["hgvs_note"]).contains(expected), "{row:?}");
    }

    // An older service that doesn't know star names shows its refusal sentence.
    let older = checked_star("Allele\nCYP2C9*3\n", |_| {
        json!({
            "assembly": "GRCh38",
            "status": "error",
            "error": {"code": "unsupported_syntax", "message": OLDER_SERVICE_ERR}
        })
    });
    assert_eq!(older[0]["hgvs_status"], "not_read", "{older:?}");
    assert!(
        older[0]["hgvs_note"].contains(OLDER_SERVICE_ERR),
        "{older:?}"
    );
}

#[test]
fn bed_columns_beside_a_star_keep_the_star_lookup_and_its_answer() {
    let table =
        "Gene\tAllele\tchrom\tstart\tend\tref\talt\nCYP2C9\t*3\tchr10\t94981295\t94981296\tA\tC\n";
    assert_eq!(
        sent_with(&["--dna-column", "Allele"], table).0,
        ["CYP2C9*3"]
    );
    let rows = checked_star(table, star_answer);
    assert_eq!(rows[0]["hgvs_status"], "check");
    assert_eq!(rows[0]["hgvs_c"], CYP2C9_3_C);
    assert_eq!(rows[0]["hgvs_g"], CYP2C9_3_G);
    assert!(rows[0]["hgvs_note"].contains("place beside the star name"));
}

/// Point 3: one-change star name is `check` alone, and `ok` only when confirmed by an rs number
/// beside it or alleles that agree. Never a false `ok`.
#[test]
fn star_name_is_check_alone_and_ok_with_rs_or_alleles() {
    let alone = checked_star("Allele\nCYP2C9*3\n", star_answer);
    assert_eq!(alone[0]["hgvs_status"], "check", "{alone:?}");
    assert!(
        unquote(&alone[0]["hgvs_note"]).contains(CYP2C9_3_SAID),
        "{alone:?}"
    );

    let with_gene = checked_star("Gene\tAllele\nCYP2C9\t*3\n", star_answer);
    assert_eq!(with_gene[0]["hgvs_status"], "check", "{with_gene:?}");

    let wrong_gene = checked_star("Gene\tAllele\nTPMT\tCYP2C9*3\n", star_answer);
    assert_eq!(wrong_gene[0]["hgvs_status"], "check", "{wrong_gene:?}");
    assert!(
        wrong_gene[0]["hgvs_note"].contains("The table says TPMT, but this is in CYP2C9."),
        "{wrong_gene:?}"
    );

    // An explicit choice keeps a separate rs column out of the question.
    for typed in [
        "Allele\trsID\nCYP2C9*3\trs1057910\n",
        "Gene\tAllele\trsID\nCYP2C9\t*3\trs1057910\n",
    ] {
        assert_eq!(
            sent_with(&["--dna-column", "Allele"], typed).0,
            ["CYP2C9*3"]
        );
        assert_eq!(sent_with(&[], typed).0, ["rs1057910"]);
    }
    for typed in [
        "Allele\nCYP2C9*3 rs1057910\n",
        "Gene\tAllele\nCYP2C9\t*3 rs1057910\n",
    ] {
        let (names, _) = sent_with(&["--dna-column", "Allele"], typed);
        assert_eq!(names, ["CYP2C9*3 rs1057910"], "{typed:?}");
        let rows = checked_star(typed, star_answer);
        assert_eq!(rows[0]["hgvs_status"], "ok", "{typed:?}: {rows:?}");
        assert!(
            unquote(&rows[0]["hgvs_note"]).contains(CYP2C9_3_RS_SAID),
            "{rows:?}"
        );
    }

    // Real disagreeing rs reply (numbers_beside without rsid_agrees): check with ClinVar contradiction,
    // without falsely claiming the service didn't say whether the rs number matches.
    let wrong_rs = checked_star("Allele\nCYP2C9*3 rs6025\n", star_answer);
    assert_eq!(wrong_rs[0]["hgvs_status"], "check", "{wrong_rs:?}");
    assert!(
        wrong_rs[0]["hgvs_note"].contains("ClinVar lists rs6025"),
        "{wrong_rs:?}"
    );
    assert!(
        !wrong_rs[0]["hgvs_note"].contains("didn't say whether"),
        "{wrong_rs:?}"
    );

    // Unlisted rs number (listed_for: []) or service omitting rsid_agrees and numbers_beside -> check.
    for typed in [
        "Allele\nCYP2C9*3 rs9999999999\n",
        "Allele\nCYP2C9*3 rs112\n",
    ] {
        let rows = checked_star(typed, star_answer);
        assert_eq!(rows[0]["hgvs_status"], "check", "{typed:?}: {rows:?}");
    }

    // Ref/Alt and Effect/Other alleles: agree -> ok; disagree or single allele -> check.
    for (typed, want) in [
        ("Allele\tRef\tAlt\nCYP2C9*3\tA\tC\n", "ok"),
        ("Gene\tAllele\tRef\tAlt\nCYP2C9\t*3\tA\tC\n", "ok"),
        (
            "Allele\tEffect allele\tOther allele\nCYP2C9*3\tC\tA\n",
            "ok",
        ),
        (
            "Gene\tAllele\tChr\tPos\tRef\tAlt\nCYP2C9\t*3\t10\t94981296\tA\tC\n",
            "ok",
        ),
        (
            "Gene\tAllele\tChr\tPos\tRef\tAlt\nCYP2C9\t*3\t10\t99999999\tA\tC\n",
            "check",
        ),
        ("Allele\tRef\tAlt\nCYP2C9*3\tA\tG\n", "check"),
        ("Allele\tRef\tAlt\nCYP2C9*3\tC\tA\n", "check"),
        (
            "Allele\tEffect allele\tOther allele\nCYP2C9*3\tG\tT\n",
            "check",
        ),
        ("Allele\tRef\nCYP2C9*3\tA\n", "check"),
        (
            "Gene\tAllele\tChr\tPos\nCYP2C9\t*3\t10\t94981296\n",
            "check",
        ),
        ("Gene\tAllele\tRef\tAlt\nTPMT\tCYP2C9*3\tA\tC\n", "check"),
    ] {
        let rows = checked_star(typed, star_answer);
        assert_eq!(rows[0]["hgvs_status"], want, "{typed:?}: {rows:?}");
    }
}

/// Point 3 (continued): protein, cDNA, or genomic place beside a star name confirms it only when
/// it agrees and nothing beside it contradicts or goes uncompared.
#[test]
fn star_name_is_confirmed_by_protein_or_dna_beside_it() {
    for (typed, want) in [
        ("Gene\tAllele\tProtein\nCYP2C9\t*3\tI359L\n", "ok"),
        ("Allele\tProtein\nCYP2C9*3\tp.Ile359Leu\n", "ok"),
        ("Gene\tAllele\tProtein\nCYP2C9\t*3\tR144C\n", "check"),
        ("Gene\tAllele\tProtein\nCYP2C9\t*3\tp.?\n", "check"),
        // Finding 3: contradicting second protein column is check; agreeing second protein is ok.
        (
            "Gene\tAllele\tProtein\tOther protein\nCYP2C9\t*3\tI359L\tR144C\n",
            "check",
        ),
        (
            "Gene\tAllele\tProtein\tOther protein\nCYP2C9\t*3\tI359L\tp.Ile359Leu\n",
            "ok",
        ),
    ] {
        let (names, _) = sent_with(&["--dna-column", "Allele"], typed);
        assert_eq!(names, ["CYP2C9*3"], "{typed:?}");
        let rows = checked_star(typed, star_answer);
        assert_eq!(rows[0]["hgvs_status"], want, "{typed:?}: {rows:?}");
    }

    // Finding 3 (empty first protein) and Finding 4 (p.= or p.? beside Ref/Alt): never ok.
    let empty_first = checked_star(
        "Gene\tAllele\tProtein\tOther protein\tRef\tAlt\nCYP2C9\t*2\tR144C\tR144C\tC\tT\nCYP2C9\t*3\t\tR144C\tA\tC\n",
        star_answer,
    );
    assert_eq!(empty_first[0]["hgvs_status"], "ok", "{empty_first:?}");
    assert_eq!(empty_first[1]["hgvs_status"], "check", "{empty_first:?}");

    for uncompared in ["p.=", "p.?"] {
        let typed = format!(
            "Gene\tAllele\tProtein\tRef\tAlt\nCYP2C9\t*2\tR144C\tC\tT\nCYP2C9\t*3\t{uncompared}\tA\tC\n"
        );
        let rows = checked_star(&typed, star_answer);
        assert_eq!(rows[0]["hgvs_status"], "ok", "{uncompared}: {rows:?}");
        assert_eq!(rows[1]["hgvs_status"], "check", "{uncompared}: {rows:?}");
    }

    // Finding 2: cDNA beside a star name via --dna-column confirms only on a matching transcript;
    // another transcript or conflicting cDNA beside Protein or Ref/Alt stays check.
    let dna_cases = [
        (
            format!("Gene\tAllele\tcDNA\nCYP2C9\t*3\t{CYP2C9_3_C}\n"),
            "ok",
        ),
        (
            format!("Gene\tAllele\tcDNA\nCYP2C9\t*3\t{CYP2C9_2_C}\n"),
            "check",
        ),
        (
            "Gene\tAllele\tProtein\tcDNA\nCYP2C9\t*3\tI359L\tNM_004333.6:c.1799T>A\n".to_owned(),
            "check",
        ),
        (
            "Gene\tAllele\tRef\tAlt\tcDNA\nCYP2C9\t*3\tA\tC\tNM_004333.6:c.1799T>A\n".to_owned(),
            "check",
        ),
        (
            format!("Gene\tAllele\tcDNA\nCYP2C9\t*3\t{CYP2C9_3_C}; NM_004333.6:c.1799T>A\n"),
            "check",
        ),
    ];
    for (typed, want) in dna_cases {
        let (out, calls) = ask(
            two_build_star_service,
            &[
                "table",
                "-",
                "--assembly",
                "GRCh38",
                "--dna-column",
                "Allele",
            ],
            &typed,
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let sent_names: Vec<String> = calls
            .iter()
            .filter(|c| c.path == "/search")
            .flat_map(|c| {
                let v: Value = serde_json::from_str(&c.body).unwrap();
                serde_json::from_value::<Vec<String>>(v["variants"].clone()).unwrap()
            })
            .collect();
        assert_eq!(sent_names, ["CYP2C9*3"]);
        let row = parse_sheet(&out.stdout, b'\t').remove(0);
        assert_eq!(row["hgvs_status"], want, "{typed:?}: {row:?}");
    }
}

/// Finding 5: a Place cell confirms a star row only when the fitting place itself is a change and
/// no other place in the cell contradicts on both genome builds.
#[test]
fn star_name_place_confirmation_rejects_contradicting_places_in_same_cell() {
    for (typed, want) in [
        ("Gene\tAllele\tPlace\nCYP2C9\t*3\t10:94981296A>C\n", "ok"),
        (
            "Gene\tAllele\tPlace\nCYP2C9\t*3\t10:96741053A>C, 10:94981296A>C\n",
            "ok",
        ),
        ("Gene\tAllele\tPlace\nCYP2C9\t*3\t10:94981296\n", "check"),
        (
            "Gene\tAllele\tPlace\nCYP2C9\t*3\t10:94981296, 10:99999999A>T\n",
            "check",
        ),
        (
            "Gene\tAllele\tRef\tAlt\tPlace\nCYP2C9\t*3\tA\tC\t10:94981296, 10:99999999A>T\n",
            "check",
        ),
        (
            "Gene\tAllele\tPlace\nCYP2C9\t*3\t10:94981296A>C, 10:99999999A>T\n",
            "check",
        ),
    ] {
        let (out, _) = ask(
            two_build_star_service,
            &[
                "table",
                "-",
                "--assembly",
                "GRCh38",
                "--dna-column",
                "Allele",
            ],
            typed,
        );
        assert!(
            out.status.success(),
            "{typed:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let row = parse_sheet(&out.stdout, b'\t').remove(0);
        assert_eq!(row["hgvs_status"], want, "{typed:?}: {row:?}");
    }
}

/// Point 4 (PRIVACY GUARD): pairs like *1/*3 or CYP2C9*1/*3 NEVER leave the computer, in no column,
/// by no option, also not as two names.
#[test]
fn a_star_pair_never_leaves_the_computer_in_any_column_or_option() {
    for pair in [
        "*1/*3",
        "*2A/*3C",
        "CYP2C9*1/*3",
        "CYP2C9 *1 / *3",
        "CYP2C9*1/CYP2C9*3",
        "*1|*3",
        "cyp2c9*1/*3",
        "*1/*2xN",
        "*1/*3 rs1057910",
    ] {
        let mixed = format!("Gene\tAllele\nCYP2C9\t*2\nCYP2C9\t*3\nCYP2C9\t{pair}\n");
        let (names, _) = sent_with(&["--dna-column", "Allele"], &mixed);
        assert_eq!(
            names,
            ["CYP2C9*2", "CYP2C9*3"],
            "pair {pair:?} leaked into request: {names:?}"
        );
        let rows = checked_star(&mixed, star_answer);
        assert_eq!(rows[0]["hgvs_status"], "check", "{pair:?}");
        assert_eq!(rows[1]["hgvs_status"], "check", "{pair:?}");
        assert_eq!(rows[2]["hgvs_status"], "not_read", "{pair:?}: {rows:?}");
        assert_eq!(rows[2]["hgvs_c"], "", "{pair:?}");
        let note = rows[2]["hgvs_note"].to_ascii_lowercase();
        assert!(
            note.contains("both copies") && note.contains("one at a time"),
            "missing pair explanation for {pair:?}: {rows:?}"
        );
    }

    // Pair-only and mostly-pair tables (in any column, including Protein, with or without options):
    // refused as a whole with ZERO requests.
    for (args, typed) in [
        (&[][..], "Gene\tAllele\nCYP2C9\t*1/*3\nCYP2C9\t*2/*3\n"),
        (&[], "Gene\tProtein\nCYP2C9\t*1/*3\n"),
        (&[], "Gene\tProtein\nCYP2C9\t*2A/*3C\n"),
        (&[], "Gene\tProtein\nCYP2C9\t*2A/*2C\n"),
        (&[], "Gene\tAllele\nHBA2\t*143Q/*143S\n"),
        (&[], "Variant\nCYP2C9*1/*3\nCYP2C9*2/*3\n"),
        (
            &[],
            "Gene\tDiplotype\nCYP2C9\t*1/*3\nCYP2C9\t*2/*3\nCYP2C9\t*3\n",
        ),
        (
            &[],
            "Gene\tAllele\nCYP2C9\t*1/*3\nCYP2C9\t*2/*3\nCYP2C9\t*3\n",
        ),
        (
            &["--dna-column", "Allele"],
            "Gene\tAllele\nCYP2C9\t*1/*3\nCYP2C9\t*2/*3\n",
        ),
        (
            &["--dna-column", "2"],
            "Gene\tAllele\nCYP2C9\t*1/*3\nCYP2C9\t*2/*3\n",
        ),
        (
            &["--dna-column", "B"],
            "Gene\tAllele\nCYP2C9\t*1/*3\nCYP2C9\t*2/*3\n",
        ),
        (&["--dna-column", "Variant"], "Variant\nCYP2C9*1/*3\n"),
        (
            &["--dna-column", "1", "--header-row", "1"],
            "Variant\nCYP2C9*1/*3\n",
        ),
        (
            &["--protein-column", "Allele"],
            "Gene\tAllele\nCYP2C9\t*1/*3\n",
        ),
        (
            &["--protein-column", "Protein"],
            "Gene\tProtein\nCYP2C9\t*2A/*3C\n",
        ),
    ] {
        let stderr = refused_table(args, typed);
        let lower = stderr.to_ascii_lowercase();
        assert!(
            lower.contains("both copies") && lower.contains("one at a time"),
            "{args:?} {typed:?}: {stderr}"
        );
    }

    // A pair column beside a DNA change column: DNA leads and no pair ever appears in any request body.
    let beside_dna = format!("Gene\tcDNA\tDiplotype\nCYP2C9\t{CYP2C9_3_C}\t*1/*3\n");
    let (_, calls) = ask(
        two_build_star_service,
        &["table", "-", "--assembly", "GRCh38"],
        &beside_dna,
    );
    for call in &calls {
        assert!(!call.body.contains("*1"), "{call:?}");
        assert!(!call.body.contains("*3"), "{call:?}");
    }
}

/// Point 5 & Careful: column finding, precedence, people/sample exclusion, and non-star `*` forms.
#[test]
fn column_detection_precedence_and_non_star_asterisks() {
    for heading in ["Allele", "Variant", "Star allele", "Marker", "Col1"] {
        let typed = format!("{heading}\nCYP2C9*3\n");
        let (names, stderr) = sent_with(&["--dna-column", heading], &typed);
        assert_eq!(names, ["CYP2C9*3"], "{heading}");
        assert!(
            stderr.contains(&format!("Star name: '{heading}' (1).")),
            "{heading}: {stderr}"
        );
        assert!(!stderr.contains("DNA change:"), "{heading}: {stderr}");
    }

    let dna_leads = "Gene\tAllele\tcDNA\nCYP2C9\t*3\tNM_004333.6:c.1799T>A\n";
    let (names, stderr) = sent_with(&[], dna_leads);
    assert_eq!(names, ["NM_004333.6:c.1799T>A"]);
    assert!(stderr.contains("DNA change: 'cDNA' (3)."), "{stderr}");

    for heading in ["Sample", "Patient Allele", "Person", "Subject Star"] {
        let typed = format!("{heading}\nCYP2C9*3\n");
        refused_table(&[], &typed);
        let stderr = refused_table(&["--dna-column", heading], &typed);
        assert!(
            stderr.contains("about people or samples"),
            "{heading}: {stderr}"
        );
    }
    let sample_beside_star = "Sample\tCol1\nCYP2C9*3\tCYP2C9*2\nCYP2C9*3\t\n";
    let (names, stderr) = sent_with(&["--dna-column", "Col1"], sample_beside_star);
    assert_eq!(names, ["CYP2C9*2"]);
    assert!(stderr.contains("Star name: 'Col1' (2)."), "{stderr}");

    for typed in [
        "Gene\tAllele\nCYP2D6\t*1xN\n",
        "Variant\nCYP2D6*4.001\n",
        "Variant\nHLA-B*57:01\n",
        "Gene\tP value\nCYP2C9\t0.01*\nCYP2C9\t0.001**\nCYP2C9\t*\nCYP2C9\t**\n",
        "Gene\tNote\nBRAF\tBRAF*\nHBB\trs334*\n",
        "Gene\tAllele\nCYP2C9\tA\nCYP2C9\tG\n",
        "Notes\n*3\n*2\n",
    ] {
        refused_table(&[], typed);
    }

    let mixed_forms = "Gene\tAllele\nCYP2C9\t*3\nCYP2D6\t*1xN\nCYP2D6\tCYP2D6*4.001\nHLA-B\tHLA-B*57:01\nBRAF\tBRAF*\nHBB\trs334*\nCYP2C9\t0.01*\nCYP2C9\t**\n";
    let (names, _) = sent_with(&["--dna-column", "Allele"], mixed_forms);
    assert_eq!(names, ["CYP2C9*3"], "non-star leaked: {names:?}");

    let stops = "Gene\tProtein\tP value\nTP53\tR175*\t0.01*\nBRCA1\tp.Arg97*\t**\n";
    let (names, _) = sent_with(&[], stops);
    assert_eq!(names, ["TP53 p.R175*", "BRCA1 p.Arg97*"]);

    let bases_beside_dna =
        "Gene\tAllele\tcDNA\nBRAF\tA\tNM_004333.6:c.1799T>A\nBRAF\tG\tNM_004333.6:c.1799T>A\n";
    let (names, stderr) = sent_with(&[], bases_beside_dna);
    assert_eq!(names, ["NM_004333.6:c.1799T>A"]);
    assert!(stderr.contains("DNA change: 'cDNA' (3)."), "{stderr}");

    let pval_beside_star = "Gene\tAllele\tP value\nCYP2C9\t*3\t0.01*\nCYP2C9\t*2\t**\n";
    let (names, _) = sent_with(&["--dna-column", "Allele"], pval_beside_star);
    assert_eq!(names, ["CYP2C9*3", "CYP2C9*2"]);

    let (names, stderr) = sent_with(
        &["--on", "CYP2C9", "--dna-column", "Allele"],
        "Allele\n*3\n",
    );
    assert_eq!(names, ["CYP2C9*3"]);
    assert!(stderr.contains("Star name: 'Allele' (1)."), "{stderr}");
    assert!(
        stderr.contains("1 star name goes to the service."),
        "{stderr}"
    );

    let (out, _) = ask(
        serve_rows(true, |_, name| star_answer(name)),
        &[
            "table",
            "-",
            "--assembly",
            "GRCh38",
            "--dna-column",
            "Allele",
            "--fail-on-item-error",
        ],
        "Allele\nCYP2C9*999\n",
    );
    assert_eq!(out.status.code(), Some(1));
    let rows = parse_sheet(&out.stdout, b'\t');
    assert_eq!(rows[0]["hgvs_status"], "not_read");
    assert!(rows[0]["hgvs_note"].contains(UNLISTED_ERR), "{rows:?}");

    let utr = "Gene\tcDNA\tP value\nF2\tc.*97G>A\t0.01*\n";
    let (names, _) = sent_with(&[], utr);
    assert_eq!(names, ["F2 c.*97G>A"]);

    let bad_c = "Gene\tcDNA\nKRAS\tc.76*\n";
    let (names, _) = sent_with(&[], bad_c);
    assert!(names.is_empty(), "{names:?}");
}

/// Findings 6, 7, 8, and 9: non-star tables choose the exact same columns as on main, stop-loss
/// protein lists stay readable, rs footnotes don't turn into star names, and valid star tables
/// work beside C-allele IDs, --gene-column, and gene titles.
#[test]
fn non_star_column_parity_stop_loss_rs_footnotes_and_star_edge_tables() {
    // Finding 6 + parity across existing column-finding table shapes (must match origin/main).
    for (args, typed, column_line, expected_names) in [
        (
            &[][..],
            "Gene\tPrimary\tSecond allele\nCFTR\tc.1521_1523del\tc.350G>A\n",
            "DNA change: 'Primary' (2).",
            vec!["CFTR c.1521_1523del"],
        ),
        (
            &[],
            "Gene\tPrimary\tHaplotype\nCFTR\tc.1521_1523del\tc.350G>A\n",
            "DNA change: 'Primary' (2).",
            vec!["CFTR c.1521_1523del"],
        ),
        (
            &[],
            "Gene\tAllele 1\tAllele 2\nCFTR\tc.1521_1523del\tc.1624G>T\nCFTR\tc.1521_1523del\t\n",
            "DNA change: 'Allele 1' (2).",
            vec!["CFTR c.1521_1523del", "CFTR c.1521_1523del"],
        ),
        (
            &[],
            "Variant\tx\nNM_004985.5:c.34G>A\t1\nKRAS:c.35G>A\t3\n",
            "DNA change: 'Variant' (1).",
            vec!["NM_004985.5:c.34G>A", "KRAS c.35G>A"],
        ),
        (
            &[],
            "Gene\tSymbol\tcDNA\nNA\tKRAS\tc.34G>A\nNA\tKRAS\tc.35G>A\n",
            "Gene: 'Symbol' (2). DNA change: 'cDNA' (3).",
            vec!["KRAS c.34G>A", "KRAS c.35G>A"],
        ),
        (
            &[],
            "Gene\tProtein\nBRAF\tV600E/K\nKRAS\tG12C, G12D\n",
            "Gene: 'Gene' (1). Protein change: 'Protein' (2).",
            vec!["BRAF p.V600E/K", "KRAS p.G12C/D"],
        ),
        // Finding 7: bare stop-loss protein changes separated by `/` in a Protein column stay readable.
        (
            &[],
            "Gene\tProtein\nHBA2\t*143Q/*143S\n",
            "Gene: 'Gene' (1). Protein change: 'Protein' (2).",
            vec!["HBA2 p.*143Q/S"],
        ),
        (
            &[],
            "Gene\tProtein\nHBA2\t*143Gln/*143Ser\n",
            "Gene: 'Gene' (1). Protein change: 'Protein' (2).",
            vec!["HBA2 p.*143Gln/Ser"],
        ),
        // Finding 8: footnote `*1` beside an rs number keeps rsID as an rs column and refuses row 2.
        (
            &[],
            "Gene\trsID\nHBB\trs334 *1\nHBB\trs6025\n",
            "rs number: 'rsID' (2).",
            vec!["", "rs6025"],
        ),
        (
            &[],
            "Gene\trsID\nHBB\t*1 rs334\nHBB\trs6025\n",
            "rs number: 'rsID' (2).",
            vec!["", "rs6025"],
        ),
        // Star allele followed by rs number in an Allele column still reads as a star name.
        (
            &["--dna-column", "Allele"],
            "Gene\tAllele\nCYP2C9\t*3 rs1057910\n",
            "Star name: 'Allele' (2).",
            vec!["CYP2C9*3 rs1057910"],
        ),
        // Finding 9(a): C-allele address in an unrelated ID column never blocks a star column.
        (
            &["--dna-column", "Allele"],
            "Gene\tAllele\tID\nCYP2C9\t*3\t10-94981296-A-C\n",
            "Star name: 'Allele' (2).",
            vec!["CYP2C9*3"],
        ),
        // Finding 9(b): --gene-column enables bare star alleles under an unfamiliar gene heading.
        (
            &["--dna-column", "Allele", "--gene-column", "Target"],
            "Target\tAllele\nCYP2C9\t*3\n",
            "Gene: 'Target' (1). Star name: 'Allele' (2).",
            vec!["CYP2C9*3"],
        ),
        (
            &["--dna-column", "Allele", "--gene-column", "1"],
            "Target\tAllele\nCYP2C9\t*3\n",
            "Gene: 'Target' (1). Star name: 'Allele' (2).",
            vec!["CYP2C9*3"],
        ),
        // Finding 9(c): a title row naming a gene above `Gene` still finds the gene column.
        (
            &["--dna-column", "Allele"],
            "CYP2C9 variants\t\nGene\tAllele\nCYP2C9\t*3\n",
            "Headings: row 2. Gene: 'Gene' (1). Star name: 'Allele' (2).",
            vec!["", "CYP2C9*3"],
        ),
    ] {
        let (names, stderr) = dry_run(args, typed);
        assert!(
            stderr.contains(column_line),
            "expected {column_line:?} for {args:?} {typed:?}, got:\n{stderr}"
        );
        assert_eq!(names, expected_names, "{args:?} {typed:?}");
    }
}

/// Point 6: what is said before sending counts star names by their own word (live and --dry-run).
#[test]
fn before_sending_counts_star_names_by_their_own_word() {
    for (typed, expected) in [
        ("Allele\nCYP2C9*3\n", "1 star name goes to the service."),
        (
            "Gene\tAllele\nCYP2C9\t*3\nCYP2C9\t*3\nCYP2C9\t*2\n",
            "2 star names go to the service.",
        ),
        (
            "Gene\tAllele\nCYP2C9\t*3\nCYP2C9\t*1/*3\n",
            "1 star name goes to the service.",
        ),
    ] {
        for flag in [&["--dry-run"][..], &[]] {
            let args = [
                &[
                    "table",
                    "-",
                    "--assembly",
                    "GRCh38",
                    "--dna-column",
                    "Allele",
                ],
                flag,
            ]
            .concat();
            let (out, calls) = ask(two_build_star_service, &args, typed);
            let stderr = String::from_utf8(out.stderr).unwrap();
            assert!(out.status.success(), "{stderr}");
            assert!(stderr.contains(expected), "{typed:?}: {stderr}");
            assert_eq!(calls.is_empty(), !flag.is_empty());
        }
    }
}

fn run_star_file(
    folder: &std::path::Path,
    name: &str,
    bytes: &[u8],
    extra: &[&str],
    out_name: Option<&str>,
) -> (Vec<u8>, String, Vec<String>) {
    let input = folder.join(name);
    std::fs::write(&input, bytes).unwrap();
    let output = out_name.map(|o| folder.join(o));
    let mut args = vec!["table", input.to_str().unwrap(), "--assembly", "GRCh38"];
    args.extend(["--dna-column", "Allele"]);
    args.extend(extra);
    if let Some(ref out_path) = output {
        args.extend(["-o", out_path.to_str().unwrap()]);
    }
    let (out, calls) = ask(two_build_star_service, &args, "");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{name}: {stderr}");
    let sent_names: Vec<String> = calls
        .iter()
        .filter(|call| call.path == "/search")
        .flat_map(|call| {
            let asked: Value = serde_json::from_str(&call.body).unwrap();
            serde_json::from_value::<Vec<String>>(asked["variants"].clone()).unwrap()
        })
        .collect();
    let written = match output {
        Some(path) => std::fs::read(path).unwrap(),
        None => out.stdout,
    };
    (written, stderr, sent_names)
}

/// CSV, TSV, JSON Lines, and --dna-column.
#[test]
fn star_names_work_in_csv_tsv_jsonl_and_dna_column() {
    let folder = std::env::temp_dir().join(format!("hgvs-star-text-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();

    let csv = "Gene,Allele,Note\nCYP2C9,*3,warfarin\nTPMT,*3A,thiopurine\n";
    let tsv = csv.replace(',', "\t");
    let jsonl = "{\"Gene\":\"CYP2C9\",\"Allele\":\"*3\",\"Note\":\"warfarin\"}\n{\"Gene\":\"TPMT\",\"Allele\":\"*3A\",\"Note\":\"thiopurine\"}\n";

    let (csv_out, csv_err, csv_sent) =
        run_star_file(&folder, "stars.csv", csv.as_bytes(), &[], None);
    assert_eq!(csv_sent, ["CYP2C9*3", "TPMT*3A"]);
    assert!(
        csv_err.contains("2 star names go to the service."),
        "{csv_err}"
    );
    let csv_rows = parse_sheet(&csv_out, b',');
    assert_eq!(csv_rows[0]["hgvs_c"], CYP2C9_3_C);
    assert!(
        csv_rows[0]["hgvs_note"].contains(CYP2C9_3_SAID),
        "{csv_rows:?}"
    );
    assert!(
        csv_rows[1]["hgvs_note"].contains(TPMT_3A_ERR),
        "{csv_rows:?}"
    );

    let (tsv_out, _, tsv_sent) = run_star_file(&folder, "stars.tsv", tsv.as_bytes(), &[], None);
    assert_eq!(tsv_sent, ["CYP2C9*3", "TPMT*3A"]);
    let tsv_rows = parse_sheet(&tsv_out, b'\t');
    assert!(
        tsv_rows[0]["hgvs_note"].contains(CYP2C9_3_SAID),
        "{tsv_rows:?}"
    );
    assert!(
        tsv_rows[1]["hgvs_note"].contains(TPMT_3A_ERR),
        "{tsv_rows:?}"
    );

    let (jsonl_out, jsonl_err, jsonl_sent) =
        run_star_file(&folder, "stars.jsonl", jsonl.as_bytes(), &[], None);
    assert_eq!(jsonl_sent, ["CYP2C9*3", "TPMT*3A"]);
    assert!(
        jsonl_err.contains("Star name: 'Allele' (2)."),
        "{jsonl_err}"
    );
    let lines: Vec<Value> = String::from_utf8(jsonl_out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["hgvs_status"], "check");
    assert_eq!(lines[0]["hgvs_c"], CYP2C9_3_C);
    assert_eq!(lines[1]["hgvs_status"], "not_read");
    assert!(
        lines[1]["hgvs_note"]
            .as_str()
            .unwrap()
            .contains(TPMT_3A_ERR)
    );

    let sparse = "Gene\tCol1\nCYP2C9\t*3\nCYP2C9\tsee text\nCYP2C9\tnote\n";
    let (names, stderr) = sent_with(&["--dna-column", "Col1"], sparse);
    assert_eq!(names, ["CYP2C9*3"]);
    assert!(stderr.contains("Star name: 'Col1' (2)."), "{stderr}");

    let _ = std::fs::remove_dir_all(&folder);
}

/// Multi-sheet Excel workbook picks the star-name sheet over README and writes our columns beside it.
#[test]
fn star_names_work_in_excel_workbooks_and_multi_sheet_ranking() {
    use crate::check_table::book;
    let folder = std::env::temp_dir().join(format!("hgvs-star-xlsx-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();

    let star_rows = book::rows(&[&["Gene", "Allele"], &["CYP2C9", "*3"], &["TPMT", "*3A"]]);
    let multi_xlsx = book::zipped(&book::parts(
        &[
            ("README", &book::rows(&[&["About"], &["Drug table"]])),
            ("PGx", &star_rows),
        ],
        "",
        "",
    ));
    let (xlsx_out, xlsx_err, xlsx_sent) =
        run_star_file(&folder, "pgx.xlsx", &multi_xlsx, &[], Some("pgx-out.xlsx"));
    assert_eq!(xlsx_sent, ["CYP2C9*3", "TPMT*3A"]);
    assert!(
        xlsx_err.starts_with(
            "Sheet: 'PGx'. Headings: row 1. Gene: 'Gene' (A). Star name: 'Allele' (B)."
        ),
        "{xlsx_err}"
    );
    let parts = book::unzipped(&xlsx_out);
    let sheet2 = book::text_of(&parts, "xl/worksheets/sheet2.xml");
    let cell_at = |xml: &str, place: &str| {
        book::cells(xml)
            .into_iter()
            .find(|(at, _, _)| at == place)
            .map(|(_, _, text)| text)
    };
    assert_eq!(cell_at(&sheet2, "C2").as_deref(), Some("check"), "{sheet2}");
    assert_eq!(
        cell_at(&sheet2, "G2").as_deref(),
        Some(CYP2C9_3_C),
        "{sheet2}"
    );
    assert_eq!(
        cell_at(&sheet2, "C3").as_deref(),
        Some("not_read"),
        "{sheet2}"
    );

    let _ = std::fs::remove_dir_all(&folder);
}

/// Help text requirement: write out the consortium name instead of the CPIC acronym.
#[test]
fn annotate_help_spells_out_the_consortium_name_without_cpic() {
    let out = command().args(["annotate", "--help"]).output().unwrap();
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    assert!(
        help.contains(
            "Drug statements from the Clinical Pharmacogenetics Implementation Consortium"
        ),
        "{help}"
    );
    assert!(
        !help.contains("CPIC"),
        "CPIC acronym still in help:\n{help}"
    );
}
