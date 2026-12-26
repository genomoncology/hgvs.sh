//! Outside-in regression check: 170 handwritten filter lines checked against fixed expected row IDs
//! from main's docs/commands.md carried-only rule across every `--sample` and without `--sample`.

use super::command;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;
use std::process::Stdio;

/// 10-row family VCF with K (child), F (father), M (mother), O (other).
/// Row indices 0..=9 map to `FAMILY_IDS`.
const FAMILY_VCF: &str = "\
##fileformat=VCFv4.2
##reference=GRCh38
##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">
##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">
##FORMAT=<ID=AD,Number=R,Type=Integer,Description=\"Reads\">
##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Quality\">
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\tO
chr1\t101\tf_k_only\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/0:40:40,0:80\t0/0:40:40,0:80\t0/0:40:40,0:80
chr1\t102\tf_kf\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/1:40:20,20:80\t0/0:40:40,0:80\t0/0:40:40,0:80
chr1\t103\tf_km\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/0:40:40,0:80\t0/1:40:20,20:80\t0/0:40:40,0:80
chr1\t104\tf_all3\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t1/1:40:0,40:80\t0/1:40:20,20:80\t0/1:40:20,20:80\t0/1:40:20,20:80
chr1\t105\tf_f_only\tG\tA\t99\tLowQual\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/1:40:20,20:80\t0/0:40:40,0:80\t0/0:40:40,0:80
chr1\t106\tf_m_only\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/0:40:40,0:80\t0/1:40:20,20:80\t0/0:40:40,0:80
chr1\t107\tf_fm\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/1:40:20,20:80\t0/1:40:20,20:80\t0/0:40:40,0:80
chr1\t108\tf_miss_k\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t./.:.:.:.\t0/0:40:40,0:80\t0/0:40:40,0:80\t0/1:40:20,20:80
chr1\t109\tf_all_ref\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/0:40:40,0:80\t0/0:40:40,0:80\t0/1:40:20,20:80
chrX\t50000000\tf_x_mom\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t1/1:40:0,40:80\t0/0:40:40,0:80\t0/1:40:20,20:80\t0/0:40:40,0:80
";

const FAMILY_IDS: [&str; 10] = [
    "f_k_only",
    "f_kf",
    "f_km",
    "f_all3",
    "f_f_only",
    "f_m_only",
    "f_fm",
    "f_miss_k",
    "f_all_ref",
    "f_x_mom",
];

/// 8-row tumor/normal VCF with T1, N1, O.
/// Row indices 0..=7 map to `TUMOR_IDS`.
const TUMOR_VCF: &str = "\
##fileformat=VCFv4.2
##reference=GRCh38
##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">
##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">
##FORMAT=<ID=AD,Number=R,Type=Integer,Description=\"Reads\">
##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Quality\">
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tN1\tT1\tO
chr7\t201\tt_som1\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/1:40:20,20:80\t0/0:40:40,0:80
chr7\t202\tt_som2\tG\tA\t99\tweak_evidence\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/1:10:8,2:40\t0/0:40:40,0:80
chr7\t203\tt_both\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/1:40:20,20:80\t0/0:40:40,0:80
chr7\t204\tt_both_hom\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t1/1:40:0,40:80\t0/1:40:20,20:80
chr7\t205\tt_norm\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/0:40:40,0:80\t0/0:40:40,0:80
chr7\t206\tt_miss_n\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t./.:.:.:.\t0/1:40:20,20:80\t0/0:40:40,0:80
chr7\t207\tt_miss_t\tG\tA\t99\t.\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t./.:.:.:.\t0/1:40:20,20:80
chr7\t208\tt_none\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/0:40:40,0:80\t0/1:40:20,20:80
";

const TUMOR_IDS: [&str; 8] = [
    "t_som1",
    "t_som2",
    "t_both",
    "t_both_hom",
    "t_norm",
    "t_miss_n",
    "t_miss_t",
    "t_none",
];

fn serve_handwritten(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap();
    let assembly = body["assembly"].as_str().unwrap_or("GRCh38");
    let wants_gnomad = body["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|f| f.starts_with("gnomad"));
    let results: Vec<Value> = body["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let input = v.as_str().unwrap();
            let pos: u64 = input.split('|').nth(1).unwrap().parse().unwrap();
            let gene = if pos == 103 || pos == 204 { "GXB" } else { "GXA" };
            let csq = if pos % 2 == 1 { "missense" } else { "nonsense" };
            let rare = pos != 105 && pos != 205;
            let (ac, af) = if rare { (1, 0.0001) } else { (500, 0.05) };
            let cln = if pos == 101 || pos == 201 {
                json!({"records": [{"variant_id": pos, "classifications": [{"kind": "germline", "text": "Pathogenic", "review_status": "criteria provided, single submitter"}]}]})
            } else {
                json!({"status": "no_match"})
            };
            let chrom = if input.starts_with("chrX") {
                "NC_000023.11"
            } else if input.starts_with("chr7") {
                "NC_000007.14"
            } else {
                "NC_000001.11"
            };
            let mut row = json!({
                "input": input,
                "status": "ok",
                "hgvs_g": format!("{chrom}:g.{pos}G>A"),
                "names_available": 1,
                "names": [{
                    "gene": gene,
                    "transcript": "NM_000001.1",
                    "canonical": true,
                    "hgvs_c": format!("NM_000001.1:c.{pos}G>A"),
                    "consequence": csq,
                    "catalog": "refseq",
                    "strand": "+",
                    "location": {"region": "exon", "number": 1, "total": 9}
                }],
                "clinvar": cln,
            });
            if wants_gnomad {
                row["gnomad"] = json!({
                    "status": "seen",
                    "allele_count": ac,
                    "allele_number": 10000,
                    "frequency": af,
                    "homozygotes": 0,
                    "highest": {"group": "nfe", "allele_count": ac, "allele_number": 10000, "frequency": af, "homozygotes": 0},
                    "groups": [{"group": "nfe", "allele_count": ac, "allele_number": 10000, "frequency": af, "homozygotes": 0}],
                    "warnings": []
                });
            }
            row
        })
        .collect();
    let mut releases = serde_json::Map::new();
    releases.insert("names".into(), json!("test"));
    releases.insert("clinvar".into(), json!("test"));
    if wants_gnomad {
        releases.insert("gnomad".into(), json!("test"));
    }
    let reply = json!({"assembly": assembly, "releases": releases, "results": results});
    (200, reply.to_string(), Vec::new())
}

fn run_ids(url: &str, vcf: &str, extra_args: &[&str], filter_line: &str) -> BTreeSet<String> {
    let mut cmd = command();
    cmd.args([
        "vcf",
        "-",
        "--url",
        url,
        "--allow-insecure-http",
        "--quiet",
        "--filter",
        filter_line,
    ])
    .args(extra_args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(vcf.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "filter `{filter_line}` args={extra_args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn decode_ids(indices: &str, table: &[&str]) -> BTreeSet<String> {
    indices
        .bytes()
        .map(|b| table[usize::from(b - b'0')].to_owned())
        .collect()
}

/// Fixed expected row-index lists for `[None, K, F, M, O]` on `FAMILY_VCF` under main's rule.
const FAMILY_CASES: &[(&str, [&str; 5])] = &[
    ("gene = GXA", ["0139", "0139", "1346", "3569", "378"]),
    ("gene = GXB", ["2", "2", "", "2", ""]),
    (
        "gene in (GXA, GXB)",
        ["01239", "01239", "1346", "23569", "378"],
    ),
    ("rare", ["01239", "01239", "136", "23569", "378"]),
    ("not rare", ["", "", "4", "", ""]),
    ("consequence = missense", ["02", "02", "46", "26", "8"]),
    ("consequence = nonsense", ["139", "139", "13", "359", "37"]),
    (
        "consequence in (missense, nonsense)",
        ["01239", "01239", "1346", "23569", "378"],
    ),
    ("clinvar = \"Pathogenic\"", ["0", "0", "", "", ""]),
    (
        "clinvar = missing",
        ["1239", "1239", "1346", "23569", "378"],
    ),
    (
        "gene = GXA and rare",
        ["0139", "0139", "136", "3569", "378"],
    ),
    (
        "gene = GXA and consequence = missense",
        ["0", "0", "46", "6", "8"],
    ),
    (
        "gene = GXA and pass",
        ["0139", "0139", "136", "3569", "378"],
    ),
    ("gene = GXA and not pass", ["", "", "4", "", ""]),
    ("rare and pass", ["01239", "01239", "136", "23569", "378"]),
    (
        "gene = GXA and well_read",
        ["0139", "0139", "1346", "3569", "38"],
    ),
    ("gene = GXA and not well_read", ["", "", "", "", ""]),
    ("gene = GXA and well_read = missing", ["", "", "", "", "7"]),
    ("gene = GXA and new_in_child", ["0", "0", "", "", ""]),
    (
        "gene = GXA and not new_in_child",
        ["139", "139", "1346", "3569", "38"],
    ),
    (
        "gene = GXA and new_in_child = missing",
        ["", "", "", "", "7"],
    ),
    (
        "gene = GXA and new_in_child and well_read",
        ["0", "0", "", "", ""],
    ),
    ("gene = GXA and both_copies", ["3", "3", "3", "3", "3"]),
    (
        "gene = GXA and not both_copies",
        ["019", "019", "146", "569", "78"],
    ),
    ("gene = GXA and both_copies = missing", ["", "", "", "", ""]),
    (
        "gene = GXA and both_copies and well_read",
        ["3", "3", "3", "3", "3"],
    ),
    ("gene = GXA and x_from_mother", ["9", "9", "", "9", ""]),
    (
        "gene = GXA and not x_from_mother",
        ["013", "013", "1346", "356", "378"],
    ),
    (
        "gene = GXA and x_from_mother = missing",
        ["", "", "", "", ""],
    ),
    (
        "gene = GXA and x_from_mother and well_read",
        ["9", "9", "", "9", ""],
    ),
    (
        "rare and well_read",
        ["01239", "01239", "136", "23569", "38"],
    ),
    ("rare and new_in_child", ["0", "0", "", "", ""]),
    ("rare and both_copies", ["3", "3", "3", "3", "3"]),
    ("rare and x_from_mother", ["9", "9", "", "9", ""]),
    (
        "rare and new_in_child and well_read",
        ["0", "0", "", "", ""],
    ),
    ("rare and not well_read", ["", "", "", "", ""]),
    (
        "consequence = missense and well_read",
        ["02", "02", "46", "26", "8"],
    ),
    (
        "consequence = missense and new_in_child",
        ["0", "0", "", "", ""],
    ),
    (
        "consequence = nonsense and both_copies",
        ["3", "3", "3", "3", "3"],
    ),
    (
        "clinvar = \"Pathogenic\" and new_in_child",
        ["0", "0", "", "", ""],
    ),
    (
        "gene = GXA or new_in_child",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA or both_copies",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA or x_from_mother",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA or well_read",
        ["01239", "01239", "1346", "23569", "378"],
    ),
    (
        "rare or new_in_child",
        ["01239", "01239", "136", "23569", "378"],
    ),
    (
        "rare or well_read",
        ["01239", "01239", "1346", "23569", "378"],
    ),
    (
        "gene = GXB or (gene = GXA and well_read)",
        ["01239", "01239", "1346", "23569", "38"],
    ),
    (
        "not (gene = GXB) and well_read",
        ["0139", "0139", "1346", "3569", "38"],
    ),
    (
        "not (new_in_child) and gene = GXA",
        ["139", "139", "1346", "3569", "38"],
    ),
    ("not (well_read) and rare", ["", "", "", "", ""]),
    (
        "gene = GXA and child.genotype = het",
        ["01", "01", "1", "", ""],
    ),
    (
        "gene = GXA and child.genotype = hom",
        ["39", "39", "3", "39", "3"],
    ),
    (
        "gene = GXA and child.genotype = ref",
        ["4568", "4568", "46", "56", "8"],
    ),
    (
        "gene = GXA and child.genotype = missing",
        ["7", "7", "", "", "7"],
    ),
    (
        "gene = GXA and child.genotype in (het, hom)",
        ["0139", "0139", "13", "39", "3"],
    ),
    (
        "gene = GXA and not child.genotype = het",
        ["39", "39", "346", "3569", "38"],
    ),
    (
        "gene = GXA and child.genotype != ref",
        ["0139", "0139", "13", "39", "3"],
    ),
    (
        "gene = GXA or child.genotype = het",
        ["01239", "01239", "1346", "23569", "378"],
    ),
    (
        "gene = GXA or child.genotype = hom",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA or child.genotype = ref",
        ["013456789", "013456789", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and father.genotype = het",
        ["13", "13", "1346", "36", "3"],
    ),
    (
        "gene = GXA and father.genotype = ref",
        ["09", "09", "05789", "59", "78"],
    ),
    (
        "gene = GXA and father.genotype in (het, hom)",
        ["13", "13", "1346", "36", "3"],
    ),
    (
        "gene = GXA and not father.genotype = het",
        ["09", "09", "", "59", "78"],
    ),
    (
        "gene = GXA and mother.genotype = het",
        ["39", "39", "36", "3569", "3"],
    ),
    (
        "gene = GXA and mother.genotype = ref",
        ["01", "01", "14", "01478", "78"],
    ),
    (
        "gene = GXA and mother.genotype in (het, hom)",
        ["39", "39", "36", "3569", "3"],
    ),
    (
        "gene = GXA and child.genotype in (het, hom) and father.genotype = ref and mother.genotype = ref",
        ["0", "0", "0", "0", ""],
    ),
    (
        "gene = GXA and child.genotype = ref and father.genotype in (het, hom) and mother.genotype = ref",
        ["4", "4", "4", "4", ""],
    ),
    (
        "gene = GXA and child.genotype = ref and father.genotype = ref and mother.genotype in (het, hom)",
        ["5", "5", "5", "5", ""],
    ),
    (
        "gene = GXA and child.genotype = ref and father.genotype = ref and mother.genotype = ref",
        ["8", "8", "8", "8", "8"],
    ),
    (
        "rare and child.genotype = het",
        ["012", "012", "1", "2", ""],
    ),
    (
        "rare and child.genotype = hom",
        ["39", "39", "3", "39", "3"],
    ),
    (
        "rare and child.genotype = ref",
        ["568", "568", "6", "56", "8"],
    ),
    ("rare and child.genotype = missing", ["7", "7", "", "", "7"]),
    (
        "rare and child.genotype in (het, hom)",
        ["01239", "01239", "13", "239", "3"],
    ),
    (
        "rare and father.genotype = het",
        ["13", "13", "136", "36", "3"],
    ),
    (
        "rare and mother.genotype = het",
        ["239", "239", "36", "23569", "3"],
    ),
    (
        "consequence = missense and child.genotype = het",
        ["02", "02", "", "2", ""],
    ),
    (
        "consequence = nonsense and child.genotype = hom",
        ["39", "39", "3", "39", "3"],
    ),
    (
        "consequence = missense and child.genotype = ref",
        ["468", "468", "46", "6", "8"],
    ),
    (
        "consequence = missense and father.genotype = het",
        ["", "", "46", "6", ""],
    ),
    (
        "consequence = missense and mother.genotype = het",
        ["2", "2", "6", "26", ""],
    ),
    (
        "gene = GXA and genotype = het",
        ["01", "01", "1346", "3569", "378"],
    ),
    ("gene = GXA and genotype = hom", ["39", "39", "", "", ""]),
    (
        "gene = GXA and genotype in (het, hom)",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and not genotype = ref",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and not genotype = missing",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and genotype != ref",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and genotype != missing",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and genotype = ref",
        ["4568", "4568", "05789", "01478", "014569"],
    ),
    ("gene = GXA and genotype = missing", ["7", "7", "", "", ""]),
    (
        "gene = GXA and genotype in (het, ref)",
        ["014568", "014568", "013456789", "013456789", "013456789"],
    ),
    (
        "gene = GXA and genotype in (hom, missing)",
        ["379", "379", "", "", ""],
    ),
    (
        "gene = GXA and (genotype = ref or genotype = missing)",
        ["45678", "45678", "05789", "01478", "014569"],
    ),
    (
        "rare and genotype = ref",
        ["568", "568", "025789", "0178", "012569"],
    ),
    ("rare and genotype = missing", ["7", "7", "", "", ""]),
    (
        "rare and genotype = het",
        ["012", "012", "136", "23569", "378"],
    ),
    (
        "rare and not genotype = ref",
        ["01239", "01239", "136", "23569", "378"],
    ),
    (
        "gene = GXA and depth >= 10",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and child.depth >= 10",
        ["0139", "0139", "1346", "3569", "38"],
    ),
    (
        "gene = GXA and father.depth >= 10",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and mother.depth >= 10",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and gq >= 50",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and child.gq >= 50",
        ["0139", "0139", "1346", "3569", "38"],
    ),
    (
        "gene = GXA and allele_fraction >= 0.4",
        ["0139", "0139", "1346", "3569", "378"],
    ),
    (
        "gene = GXA and child.allele_fraction >= 0.4",
        ["0139", "0139", "13", "39", "3"],
    ),
    (
        "rare and depth >= 20 and pass",
        ["01239", "01239", "136", "23569", "378"],
    ),
    (
        "rare and child.depth >= 20 and father.depth >= 20",
        ["01239", "01239", "136", "23569", "38"],
    ),
];

/// Fixed expected row-index lists for `[None, T1, N1, O]` on `TUMOR_VCF` under main's rule.
const TUMOR_CASES: &[(&str, [&str; 4])] = &[
    ("gene = GXA", ["0125", "0125", "24", "67"]),
    ("gene = GXB", ["3", "3", "3", "3"]),
    ("rare", ["01235", "01235", "23", "367"]),
    ("not rare", ["", "", "4", ""]),
    ("consequence = missense", ["02", "02", "24", "6"]),
    ("consequence = nonsense", ["135", "135", "3", "37"]),
    ("clinvar = \"Pathogenic\"", ["0", "0", "", ""]),
    ("gene = GXA and rare", ["0125", "0125", "2", "67"]),
    ("gene = GXA and pass", ["025", "025", "24", "7"]),
    ("gene = GXA and not pass", ["1", "1", "", ""]),
    ("gene = GXA and pass = missing", ["", "", "", "6"]),
    ("rare and pass", ["0235", "0235", "23", "37"]),
    (
        "gene = GXA and tumor.genotype = het",
        ["0125", "0125", "2", ""],
    ),
    ("gene = GXA and tumor.genotype = hom", ["", "", "", ""]),
    (
        "gene = GXA and tumor.genotype = ref",
        ["47", "47", "4", "7"],
    ),
    (
        "gene = GXA and tumor.genotype = missing",
        ["6", "6", "", "6"],
    ),
    (
        "gene = GXA and tumor.genotype in (het, hom)",
        ["0125", "0125", "2", ""],
    ),
    (
        "gene = GXA and not tumor.genotype = het",
        ["", "", "4", "7"],
    ),
    (
        "gene = GXA and tumor.genotype != ref",
        ["0125", "0125", "2", ""],
    ),
    (
        "gene = GXA or tumor.genotype = het",
        ["0125", "0125", "24", "67"],
    ),
    (
        "gene = GXA or tumor.genotype = hom",
        ["01235", "01235", "234", "367"],
    ),
    (
        "gene = GXA or tumor.genotype = ref",
        ["0124567", "0124567", "24", "67"],
    ),
    ("gene = GXA and normal.genotype = het", ["2", "2", "24", ""]),
    (
        "gene = GXA and normal.genotype = ref",
        ["01", "01", "0167", "67"],
    ),
    (
        "gene = GXA and normal.genotype = missing",
        ["5", "5", "5", ""],
    ),
    (
        "gene = GXA and normal.genotype in (het, hom)",
        ["2", "2", "24", ""],
    ),
    (
        "gene = GXA and not normal.genotype = het",
        ["01", "01", "", "67"],
    ),
    (
        "gene = GXA and tumor.genotype in (het, hom) and normal.genotype = ref",
        ["01", "01", "01", ""],
    ),
    (
        "gene = GXA and tumor.genotype in (het, hom) and normal.genotype = ref and pass",
        ["0", "0", "0", ""],
    ),
    (
        "gene = GXA and tumor.genotype in (het, hom) and normal.genotype in (het, hom)",
        ["2", "2", "2", ""],
    ),
    (
        "gene = GXA and tumor.genotype = ref and normal.genotype in (het, hom)",
        ["4", "4", "4", ""],
    ),
    (
        "gene = GXA and tumor.genotype = ref and normal.genotype = ref",
        ["7", "7", "7", "7"],
    ),
    ("rare and tumor.genotype = het", ["0125", "0125", "2", ""]),
    ("rare and tumor.genotype = hom", ["3", "3", "3", "3"]),
    ("rare and tumor.genotype = ref", ["7", "7", "", "7"]),
    ("rare and tumor.genotype = missing", ["6", "6", "", "6"]),
    (
        "rare and tumor.genotype in (het, hom)",
        ["01235", "01235", "23", "3"],
    ),
    ("rare and normal.genotype = ref", ["01", "01", "0167", "67"]),
    ("rare and normal.genotype = het", ["23", "23", "23", "3"]),
    (
        "consequence = missense and tumor.genotype = het",
        ["02", "02", "2", ""],
    ),
    (
        "consequence = nonsense and tumor.genotype = het",
        ["15", "15", "", ""],
    ),
    (
        "consequence = missense and normal.genotype = ref",
        ["0", "0", "06", "6"],
    ),
    (
        "consequence = missense and tumor.genotype in (het, hom) and normal.genotype = ref",
        ["0", "0", "0", ""],
    ),
    (
        "clinvar = \"Pathogenic\" and tumor.genotype = het",
        ["0", "0", "", ""],
    ),
    (
        "gene = GXA and genotype = het",
        ["0125", "0125", "24", "67"],
    ),
    ("gene = GXA and genotype = hom", ["", "", "", ""]),
    (
        "gene = GXA and genotype in (het, hom)",
        ["0125", "0125", "24", "67"],
    ),
    (
        "gene = GXA and not genotype = ref",
        ["0125", "0125", "24", "67"],
    ),
    (
        "gene = GXA and not genotype = missing",
        ["0125", "0125", "24", "67"],
    ),
    (
        "gene = GXA and genotype = ref",
        ["47", "47", "0167", "01245"],
    ),
    ("gene = GXA and genotype = missing", ["6", "6", "5", ""]),
    (
        "gene = GXA and genotype in (het, ref)",
        ["012457", "012457", "012467", "0124567"],
    ),
    ("rare and genotype = ref", ["7", "7", "0167", "0125"]),
    ("rare and genotype = missing", ["6", "6", "5", ""]),
    ("gene = GXA and depth >= 20", ["025", "025", "24", "67"]),
    (
        "gene = GXA and tumor.depth >= 20",
        ["025", "025", "24", "7"],
    ),
    (
        "gene = GXA and normal.depth >= 20",
        ["012", "012", "24", "67"],
    ),
    (
        "gene = GXA and allele_fraction >= 0.4",
        ["025", "025", "24", "67"],
    ),
    (
        "gene = GXA and tumor.allele_fraction >= 0.4",
        ["025", "025", "2", ""],
    ),
    (
        "gene = GXA and normal.alt_reads = 0",
        ["01", "01", "", "67"],
    ),
    (
        "rare and tumor.depth >= 20 and normal.alt_reads = 0",
        ["0", "0", "", "7"],
    ),
];

fn check_cases<const N: usize>(
    url: &str,
    vcf: &str,
    roles: &[&str],
    samples: [Option<&str>; N],
    ids: &[&str],
    cases: &[(&str, [&str; N])],
) {
    for (line, expected) in cases {
        for (chosen, want_indices) in samples.into_iter().zip(expected) {
            let mut args: Vec<&str> = roles.to_vec();
            if let Some(s) = chosen {
                args.extend(["--sample", s]);
            }
            let got = run_ids(url, vcf, &args, line);
            let want = decode_ids(want_indices, ids);
            assert_eq!(
                got, want,
                "line `{line}` sample={chosen:?}: got {got:?}, want {want:?}"
            );
        }
    }
}

/// 170 handwritten filter lines (109 family + 61 tumor/normal), each run with every `--sample` and
/// without `--sample`, checked against fixed row IDs matching main's docs/commands.md rule.
#[test]
fn handwritten_filters_match_main_rule_row_by_row() {
    assert!(
        FAMILY_CASES.len() + TUMOR_CASES.len() >= 150,
        "need at least 150 handwritten filter lines"
    );
    serve(serve_handwritten, |url| {
        check_cases(
            url,
            FAMILY_VCF,
            &[
                "--child", "K", "--father", "F", "--mother", "M", "--sex", "male",
            ],
            [None, Some("K"), Some("F"), Some("M"), Some("O")],
            &FAMILY_IDS,
            FAMILY_CASES,
        );
        check_cases(
            url,
            TUMOR_VCF,
            &["--tumor", "T1", "--normal", "N1"],
            [None, Some("T1"), Some("N1"), Some("O")],
            &TUMOR_IDS,
            TUMOR_CASES,
        );
        Ok(())
    })
    .unwrap();
}
