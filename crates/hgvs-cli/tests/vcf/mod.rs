//! Outside-in checks for local VCF annotation through the installed binary.

use super::{close_after_one_line, command};
use flate2::{Compression, write::GzEncoder};
use hgvs_loopback::{Call, scripted, serve};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

mod zipped;

const CONFIG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/profiles/hgvs/config.toml"
);
const GRCH38_HEADER: &str = "\
##fileformat=VCFv4.2
##FILTER=<ID=PASS,Description=\"All filters passed\">
##INFO=<ID=DP,Number=1,Type=Integer,Description=\"Read depth\">
##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">
##contig=<ID=chr1,length=248956422>
##contig=<ID=chrX,length=156040895>
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tSECRET_SAMPLE
";

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> io::Result<Self> {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("hgvs-cli-vcf-{label}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn write(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let path = self.0.join(name);
        fs::write(&path, bytes)?;
        Ok(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn gzip_bytes(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data)?;
    encoder.finish()
}

fn multi_block_gzip_bytes(chunks: &[&[u8]]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend_from_slice(&gzip_bytes(chunk)?);
    }
    // Include an empty trailing gzip member matching BGZF EOF blocks.
    out.extend_from_slice(&gzip_bytes(&[])?);
    Ok(out)
}

fn sample_name() -> Value {
    json!({
        "transcript": "NM_004333.6",
        "catalog": "refseq",
        "gene": "BRAF",
        "strand": "-",
        "canonical": true,
        "label": "mane_select",
        "hgvs_c": "NM_004333.6:c.1799T>A",
        "protein": {"prediction": "known", "hgvs_p": "NP_004324.2:p.(Val600Glu)"},
        "location": {"region": "exon", "number": 15, "total": 18}
    })
}

fn batch_both(results: Value) -> String {
    json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23", "clinvar": "2026-01"},
        "results": results
    })
    .to_string()
}

fn batch_clinvar(results: Value) -> String {
    json!({
        "assembly": "GRCh38",
        "releases": {"clinvar": "2026-01"},
        "results": results
    })
    .to_string()
}

fn default_ok(variant: &str, variant_id: u64) -> Value {
    json!({
        "status": "ok",
        "input": variant,
        "hgvs_g": "NC_000001.11:g.942934G>T",
        "names": [sample_name()],
        "names_available": 1,
        "clinvar": {"records": [{"variant_id": variant_id, "classifications": []}]}
    })
}

fn default_no_match(variant: &str) -> Value {
    json!({
        "status": "ok",
        "input": variant,
        "hgvs_g": "NC_012920.1:m.100A>G",
        "names": [sample_name()],
        "names_available": 1,
        "clinvar": {"status": "no_match"}
    })
}

fn clinvar_records_ok(variant: &str, records: Value) -> Value {
    json!({
        "status": "ok",
        "input": variant,
        "hgvs_g": "NC_000001.11:g.942934G>T",
        "clinvar": {"records": records}
    })
}

fn clinvar_only_no_match(variant: &str) -> Value {
    json!({
        "status": "ok",
        "input": variant,
        "hgvs_g": "NC_000001.11:g.942934G>T",
        "clinvar": {"status": "no_match"}
    })
}

fn cls(text: Option<&str>) -> Value {
    json!({"kind": "germline", "text": text})
}

fn refusal_row(input: &str, code: &str, message: &str) -> Value {
    json!({
        "status": "error",
        "input": input,
        "error": {"code": code, "message": message}
    })
}

fn run_vcf(args: &[&str], replies: &[(u16, &str)]) -> io::Result<(Output, Vec<Call>)> {
    scripted(replies, |url| {
        command()
            .args(["--url", url])
            .args(args)
            .stdin(Stdio::null())
            .output()
    })
}

fn run_vcf_stdin(
    args: &[&str],
    stdin: &[u8],
    replies: &[(u16, &str)],
) -> io::Result<(Output, Vec<Call>)> {
    scripted(replies, |url| {
        let mut child = command()
            .args(["--url", url])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin);
        }
        child.wait_with_output()
    })
}

fn json_lines(bytes: &[u8]) -> io::Result<Vec<Value>> {
    std::str::from_utf8(bytes)
        .map_err(io::Error::other)?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(io::Error::other))
        .collect()
}

fn assert_no_vcf_leaks(calls: &[Call], forbidden: &[&str]) {
    for call in calls {
        assert_eq!(call.method, "POST", "VCF lookup must use POST");
        assert_eq!(call.path, "/annotate", "VCF lookup must call /annotate");
        assert!(
            !call.authorized,
            "anonymous lookup must send no auth header"
        );
        for secret in forbidden {
            assert!(
                !call.body.contains(secret),
                "request body leaked {secret:?}: {}",
                call.body
            );
        }
    }
}

#[test]
fn plain_gzip_bgzf_and_stdin_produce_identical_ndjson_and_never_leak_metadata() {
    let dir = TempDir::new("formats").unwrap();
    let row1 = "chr1\t942934\trsSecret1\tG\tT\t99\tPASS\tDP=42;SECRET_INFO=yes\tGT\t0/1\n";
    let row2 = "MT\t100\trsSecret2\tA\tG\t50\tPASS\tDP=10\tGT\t1/1\n\n";
    let content = format!("{GRCH38_HEADER}{row1}{row2}");

    // Deliberately use misleading extensions to prove magic-byte detection.
    let plain = dir
        .write("looks-compressed.vcf.gz", content.as_bytes())
        .unwrap();
    let gz = dir
        .write("looks-plain.vcf", &gzip_bytes(content.as_bytes()).unwrap())
        .unwrap();
    let bgzf = dir
        .write(
            "blocks.txt",
            &multi_block_gzip_bytes(&[GRCH38_HEADER.as_bytes(), row1.as_bytes(), row2.as_bytes()])
                .unwrap(),
        )
        .unwrap();

    let reply = batch_both(json!([
        default_ok("chr1|942934|G|T", 1_120_563),
        default_no_match("chrMT|100|A|G")
    ]));
    let expected_req = json!({
        "variants": ["chr1|942934|G|T|GRCh38", "chrMT|100|A|G|GRCh38"],
        "assembly": "GRCh38",
        "transcripts": "canonical",
        "fields": ["names", "clinvar"]
    });
    let forbidden = [
        "fileformat",
        "contig",
        "rsSecret1",
        "rsSecret2",
        "SECRET_INFO",
        "SECRET_SAMPLE",
        "0/1",
    ];

    let (plain_out, plain_calls) =
        run_vcf(&["vcf", plain.to_str().unwrap()], &[(200, &reply)]).unwrap();
    assert_eq!(plain_out.status.code(), Some(0), "plain VCF failed");
    assert_eq!(plain_calls.len(), 1, "expected one request for plain VCF");
    assert_no_vcf_leaks(&plain_calls, &forbidden);
    assert_eq!(
        serde_json::from_str::<Value>(&plain_calls[0].body).unwrap(),
        expected_req,
        "unexpected default VCF request body"
    );

    let rows = json_lines(&plain_out.stdout).unwrap();
    assert_eq!(
        rows.len(),
        2,
        "expected 2 NDJSON rows (trailing blank ignored)"
    );
    assert_eq!(rows[0]["row"], 1, "row 1 must be one-based");
    assert_eq!(rows[0]["chrom"], "chr1", "row 1 chrom mismatch");
    assert_eq!(rows[0]["pos"], 942_934, "row 1 pos mismatch");
    assert_eq!(rows[0]["id"], "rsSecret1", "row 1 id mismatch");
    assert_eq!(rows[0]["ref"], "G", "row 1 ref mismatch");
    assert_eq!(rows[0]["alts"][0]["alt"], "T", "row 1 alt mismatch");
    assert_eq!(rows[0]["alts"][0]["status"], "ok", "row 1 status mismatch");
    assert_eq!(
        rows[0]["alts"][0]["result"]["clinvar"]["records"][0]["variant_id"], 1_120_563,
        "row 1 clinvar variant_id mismatch"
    );
    assert_eq!(rows[1]["row"], 2, "row 2 number mismatch");
    assert_eq!(
        rows[1]["chrom"], "MT",
        "original MT chrom must stay unchanged"
    );
    assert_eq!(rows[1]["alts"][0]["status"], "ok", "no_match is still ok");

    for (label, path) in [("gzip", &gz), ("bgzf", &bgzf)] {
        let (out, calls) = run_vcf(&["vcf", path.to_str().unwrap()], &[(200, &reply)]).unwrap();
        assert_eq!(out.status.code(), Some(0), "{label} VCF failed");
        assert_eq!(calls.len(), 1, "expected one request for {label}");
        assert_eq!(out.stdout, plain_out.stdout, "{label} stdout mismatch");
        assert_eq!(out.stderr, plain_out.stderr, "{label} stderr mismatch");
        assert_eq!(calls[0].body, plain_calls[0].body, "{label} body mismatch");
    }

    for (label, bytes) in [
        ("stdin-plain", content.as_bytes().to_vec()),
        (
            "stdin-bgzf",
            multi_block_gzip_bytes(&[content.as_bytes()]).unwrap(),
        ),
    ] {
        let (out, calls) = run_vcf_stdin(&["vcf", "-"], &bytes, &[(200, &reply)]).unwrap();
        assert_eq!(out.status.code(), Some(0), "{label} failed");
        assert_eq!(calls.len(), 1, "expected one request for {label}");
        assert_eq!(out.stdout, plain_out.stdout, "{label} stdout differed");
        assert_eq!(out.stderr, plain_out.stderr, "{label} stderr differed");
    }
}

fn assert_vcf_header_has_info(header_block: &[&str], key: &str) {
    let prefix = format!("##INFO=<ID={key},Number=A,");
    assert!(
        header_block.iter().any(|l| l.starts_with(&prefix)),
        "missing {key} ##INFO line in {header_block:?}"
    );
}

#[test]
fn vcf_output_preserves_header_and_rows_adds_number_a_info_and_percent_encodes() {
    let dir = TempDir::new("vcf-out").unwrap();
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t100\trs1\tG\tT,*\t99\tPASS\tDP=42\tGT\t0/1\n\
chr1\t200\t.\tA\tC,G\t50\tPASS\t.\tGT\t1/2\n"
    );
    let path = dir.write("in.vcf", vcf_text.as_bytes()).unwrap();
    let refused = refusal_row("chr1|200|A|G", "reference_mismatch", "Mismatch");
    // The command asks about it once more, without its build.
    let again = batch_clinvar(json!([refused]));
    let reply = batch_clinvar(json!([
        clinvar_records_ok(
            "chr1|100|G|T",
            json!([{"variant_id": 42, "classifications": [
                cls(Some("Pathogenic; 100%, a=b|c\tmore")),
                cls(Some("Likely pathogenic"))
            ]}])
        ),
        clinvar_only_no_match("chr1|200|A|C"),
        refused
    ]));

    let (out, calls) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--out-format",
            "vcf",
            "--fields",
            "clinvar.records.variant_id,clinvar.records.classifications",
        ],
        &[(200, &reply), (200, &again)],
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "VCF output run failed");
    assert_eq!(
        calls.len(),
        2,
        "expected one batch request, and one for the refused"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variants": ["chr1|100|G|T|GRCh38", "chr1|200|A|C|GRCh38", "chr1|200|A|G|GRCh38"],
            "assembly": "GRCh38",
            "transcripts": "canonical",
            "fields": ["clinvar.records.variant_id", "clinvar.records.classifications"]
        }),
        "wrong explicit selection body"
    );

    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let chrom_idx = lines
        .iter()
        .position(|line| line.starts_with("#CHROM\t"))
        .expect("missing #CHROM header line");
    let header_block = &lines[..chrom_idx];
    for key in [
        "HGVS_status",
        "HGVS_clinvar_records_variant_id",
        "HGVS_clinvar_records_classifications",
    ] {
        assert_vcf_header_has_info(header_block, key);
    }
    let germline_header = header_block
        .iter()
        .find(|line| line.starts_with("##INFO=<ID=HGVS_clinvar_records_classifications,"))
        .expect("missing classifications ##INFO header");
    assert!(
        germline_header.contains('|'),
        "##INFO description must state that '|' separates several values: {germline_header}"
    );
    assert_eq!(lines[0], "##fileformat=VCFv4.2", "header order altered");
    assert_eq!(
        lines[chrom_idx], "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tSECRET_SAMPLE",
        "#CHROM line must stay unchanged"
    );

    let data = &lines[chrom_idx + 1..];
    assert_eq!(data.len(), 2, "expected 2 output VCF data rows");
    let cols1: Vec<&str> = data[0].split('\t').collect();
    assert_eq!(
        cols1[0..7],
        ["chr1", "100", "rs1", "G", "T,*", "99", "PASS"],
        "row 1 fixed cols altered"
    );
    assert_eq!(cols1[8..], ["GT", "0/1"], "row 1 sample cols altered");
    assert_eq!(
        cols1[7],
        "DP=42;HGVS_status=ok,not_looked_up;HGVS_clinvar_records_variant_id=42,.;HGVS_clinvar_records_classifications=germline:Pathogenic%3B%20100%25%2C%20a%3Db%7Cc%09more&germline:Likely%20pathogenic,.",
        "row 1 INFO encoding mismatch"
    );

    let cols2: Vec<&str> = data[1].split('\t').collect();
    assert_eq!(
        cols2[7],
        "HGVS_status=ok,error:reference_mismatch;HGVS_clinvar_records_variant_id=.,.;HGVS_clinvar_records_classifications=.,.",
        "row 2 INFO with original '.' mismatch"
    );
}

fn clinvar_align_reply() -> String {
    batch_clinvar(json!([
        clinvar_records_ok(
            "chr1|100|G|T",
            json!([
                {"variant_id": 120, "classifications": []},
                {"variant_id": 121, "classifications": [cls(Some("Benign"))]}
            ])
        ),
        clinvar_records_ok(
            "chr1|200|A|C",
            json!([
                {"variant_id": 120, "classifications": [cls(Some("Pathogenic"))]},
                {"variant_id": 121, "classifications": [cls(None)]}
            ])
        ),
        clinvar_records_ok(
            "chr1|300|C|G",
            json!([
                {"variant_id": 120, "classifications": [cls(Some("Pathogenic & risk")), cls(None), cls(Some("Likely pathogenic"))]},
                {"variant_id": 121, "classifications": [cls(Some("Benign"))]}
            ])
        ),
        clinvar_records_ok(
            "chr1|400|T|A",
            json!([
                {"variant_id": 13961, "classifications": [cls(Some("Pathogenic"))]}
            ])
        ),
        clinvar_records_ok(
            "chr1|500|G|A",
            json!([
                {"variant_id": 200, "classifications": []},
                {"variant_id": 201, "classifications": []}
            ])
        ),
        clinvar_records_ok(
            "chr1|500|G|C",
            json!([
                {"variant_id": 202, "classifications": [cls(Some("Benign"))]}
            ])
        )
    ]))
}

#[test]
fn vcf_output_aligns_clinvar_classifications_with_records_and_encodes_ampersand() {
    let dir = TempDir::new("vcf-clinvar-align").unwrap();
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t100\t.\tG\tT\t99\tPASS\t.\n\
chr1\t200\t.\tA\tC\t99\tPASS\t.\n\
chr1\t300\t.\tC\tG\t99\tPASS\t.\n\
chr1\t400\t.\tT\tA\t99\tPASS\t.\n\
chr1\t500\t.\tG\tA,C\t99\tPASS\t.\n"
    );
    let path = dir.write("align.vcf", vcf_text.as_bytes()).unwrap();
    let reply = clinvar_align_reply();

    let (out, calls) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--out-format",
            "vcf",
            "--fields",
            "clinvar.records.variant_id,clinvar.records.classifications",
        ],
        &[(200, &reply)],
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "VCF alignment run failed");
    assert_eq!(calls.len(), 1, "expected one batch request");

    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let chrom_idx = lines
        .iter()
        .position(|line| line.starts_with("#CHROM\t"))
        .expect("missing #CHROM line");
    let germline_header = lines[..chrom_idx]
        .iter()
        .find(|line| line.starts_with("##INFO=<ID=HGVS_clinvar_records_classifications,"))
        .expect("missing classifications ##INFO header");
    assert!(
        germline_header.contains('|') && germline_header.contains('&'),
        "##INFO description must explain '|' for records and '&' within one record: {germline_header}"
    );

    let data = &lines[chrom_idx + 1..];
    assert_eq!(data.len(), 5, "expected 5 output VCF rows");
    let info = |row: usize| data[row].split('\t').nth(7).unwrap();
    assert_eq!(
        info(0),
        "HGVS_status=ok;HGVS_clinvar_records_variant_id=120|121;HGVS_clinvar_records_classifications=|germline:Benign",
        "empty first record must leave leading '|' in VCF INFO"
    );
    assert_eq!(
        info(1),
        "HGVS_status=ok;HGVS_clinvar_records_variant_id=120|121;HGVS_clinvar_records_classifications=germline:Pathogenic|germline:",
        "null text must keep kind: in VCF INFO"
    );
    assert_eq!(
        info(2),
        "HGVS_status=ok;HGVS_clinvar_records_variant_id=120|121;HGVS_clinvar_records_classifications=germline:Pathogenic%20%26%20risk&germline:&germline:Likely%20pathogenic|germline:Benign",
        "entries in one record must join with '&', keep kind: for null, and percent-encode literal '&'"
    );
    assert_eq!(
        info(3),
        "HGVS_status=ok;HGVS_clinvar_records_variant_id=13961;HGVS_clinvar_records_classifications=germline:Pathogenic",
        "single record with one value must look unchanged"
    );
    assert_eq!(
        info(4),
        "HGVS_status=ok,ok;HGVS_clinvar_records_variant_id=200|201,202;HGVS_clinvar_records_classifications=.,germline:Benign",
        "allele with no classifications across any record must emit '.' rather than '|'"
    );
}

#[test]
fn reannotating_vcf_with_same_options_is_idempotent() {
    let dir = TempDir::new("reannotate-idem").unwrap();
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t100\trs1\tG\tT,*\t99\tPASS\tDP=42\tGT\t0/1\n\
chr1\t200\t.\tA\tC\t50\tPASS\t.\tGT\t1/1\n"
    );
    let first_in = dir.write("first.vcf", vcf_text.as_bytes()).unwrap();
    let reply = batch_clinvar(json!([
        clinvar_records_ok(
            "chr1|100|G|T",
            json!([{"variant_id": 42, "classifications": [cls(Some("Pathogenic|drug"))]}])
        ),
        clinvar_records_ok(
            "chr1|200|A|C",
            json!([{"variant_id": 99, "classifications": [cls(Some("Benign"))]}])
        )
    ]));
    let flags = [
        "--out-format",
        "vcf",
        "--fields",
        "clinvar.records.variant_id,clinvar.records.classifications",
    ];

    let mut first_args = vec!["vcf", first_in.to_str().unwrap()];
    first_args.extend_from_slice(&flags);
    let (out1, _) = run_vcf(&first_args, &[(200, &reply)]).unwrap();
    assert_eq!(out1.status.code(), Some(0), "first VCF annotation failed");

    let second_in = dir.write("second.vcf", &out1.stdout).unwrap();
    let mut second_args = vec!["vcf", second_in.to_str().unwrap()];
    second_args.extend_from_slice(&flags);
    let (out2, _) = run_vcf(&second_args, &[(200, &reply)]).unwrap();
    assert_eq!(out2.status.code(), Some(0), "second VCF annotation failed");
    assert_eq!(
        String::from_utf8_lossy(&out2.stdout),
        String::from_utf8_lossy(&out1.stdout),
        "running hgvs vcf on its own output with the same options must be byte-for-byte identical"
    );
}

#[test]
fn reannotating_vcf_replaces_written_keys_and_preserves_other_hgvs_keys() {
    let dir = TempDir::new("reannotate-partial").unwrap();
    let kept_germline_meta = "##INFO=<ID=HGVS_clinvar_records_classifications,Number=A,Type=String,Description=\"Keep this untouched\">";
    let kept_custom_meta =
        "##INFO=<ID=HGVS_custom,Number=1,Type=String,Description=\"Custom user HGVS_ key\">";
    let partial_vcf = format!(
        "##fileformat=VCFv4.2\n\
##INFO=<ID=DP,Number=1,Type=Integer,Description=\"Read depth\">\n\
##INFO=<ID=HGVS_status,Number=A,Type=String,Description=\"Stale status\">\n\
{kept_germline_meta}\n\
##INFO=<ID=HGVS_clinvar_records_variant_id,Number=A,Type=String,Description=\"Stale id\">\n\
{kept_custom_meta}\n\
##contig=<ID=chr1,length=248956422>\n\
##contig=<ID=chrX,length=156040895>\n\
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n\
chr1\t100\trs1\tG\tT\t99\tPASS\tDP=42;HGVS_status=error;HGVS_clinvar_records_classifications=Benign;HGVS_custom=keep%3Bme;FLAG;HGVS_clinvar_records_variant_id=777;NOTE=HGVS_status=1\n\
chr1\t200\t.\tA\tC\t50\tPASS\tHGVS_status=ok;HGVS_clinvar_records_variant_id=888\n"
    );
    let partial_in = dir.write("partial.vcf", partial_vcf.as_bytes()).unwrap();
    let partial_reply = batch_clinvar(json!([
        clinvar_records_ok("chr1|100|G|T", json!([{"variant_id": 42}])),
        clinvar_records_ok("chr1|200|A|C", json!([{"variant_id": 43}]))
    ]));
    let (partial_out, _) = run_vcf(
        &[
            "vcf",
            partial_in.to_str().unwrap(),
            "--out-format",
            "vcf",
            "--fields",
            "clinvar.records.variant_id",
        ],
        &[(200, &partial_reply)],
    )
    .unwrap();
    assert_eq!(
        partial_out.status.code(),
        Some(0),
        "partial re-annotation failed"
    );
    let text = String::from_utf8(partial_out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let chrom_idx = lines
        .iter()
        .position(|line| line.starts_with("#CHROM\t"))
        .expect("missing #CHROM header");
    let header_block = &lines[..chrom_idx];
    assert_eq!(
        header_block
            .iter()
            .filter(|l| l.starts_with("##INFO=<ID=HGVS_status,"))
            .count(),
        1,
        "HGVS_status ##INFO must appear once: {header_block:?}"
    );
    assert_eq!(
        header_block
            .iter()
            .filter(|l| l.starts_with("##INFO=<ID=HGVS_clinvar_records_variant_id,"))
            .count(),
        1,
        "HGVS_clinvar_records_variant_id ##INFO must appear once: {header_block:?}"
    );
    assert!(
        !header_block.iter().any(|l| l.contains("Stale")),
        "stale ##INFO lines must be dropped: {header_block:?}"
    );
    assert!(
        header_block.contains(&kept_germline_meta),
        "unwritten HGVS_ ##INFO line must stay byte for byte: {header_block:?}"
    );
    assert!(
        header_block.contains(&kept_custom_meta),
        "custom HGVS_ ##INFO line must stay byte for byte: {header_block:?}"
    );

    let data = &lines[chrom_idx + 1..];
    assert_eq!(data.len(), 2, "expected 2 rows after partial re-annotation");
    let row1_info = data[0].split('\t').nth(7).unwrap();
    assert_eq!(
        row1_info,
        "DP=42;HGVS_clinvar_records_classifications=Benign;HGVS_custom=keep%3Bme;FLAG;NOTE=HGVS_status=1;HGVS_status=ok;HGVS_clinvar_records_variant_id=42",
        "row 1 must drop written keys and keep all other INFO entries byte for byte"
    );
    let row2_info = data[1].split('\t').nth(7).unwrap();
    assert_eq!(
        row2_info, "HGVS_status=ok;HGVS_clinvar_records_variant_id=43",
        "row 2 with only written keys must not leave a leading semicolon"
    );
}

#[test]
fn vcf_output_writes_a_known_protein_and_a_dot_for_an_absent_one() {
    let dir = TempDir::new("protein").unwrap();
    let vcf_text = format!("{GRCH38_HEADER}chr7\t140753336\t.\tA\tT,C\t.\tPASS\t.\n");
    let path = dir.write("in.vcf", vcf_text.as_bytes()).unwrap();
    let protein = |alt: &str, prot: Value| {
        json!({
            "status": "ok",
            "input": format!("chr7|140753336|A|{alt}"),
            "hgvs_g": format!("NC_000007.14:g.140753336A>{alt}"),
            "names": [{
                "transcript": "NM_004333.6",
                "gene": "BRAF",
                "canonical": true,
                "hgvs_c": "NM_004333.6:c.1799T>A",
                "protein": prot
            }],
            "names_available": 1
        })
    };
    let reply = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-01"},
        "results": [
            protein("T", json!({"prediction": "known", "hgvs_p": "NP_004324.2:p.(Val600=)"})),
            protein("C", json!({"prediction": "absent"}))
        ]
    })
    .to_string();
    let (out, _) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--out-format",
            "vcf",
            "--fields",
            "names.protein.hgvs_p",
        ],
        &[(200, &reply)],
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "protein annotation failed");
    let text = String::from_utf8(out.stdout).unwrap();
    let row = text.lines().last().unwrap();
    assert_eq!(
        row.split('\t').nth(7).unwrap(),
        "HGVS_status=ok,ok;HGVS_names_protein_hgvs_p=NP_004324.2:p.(Val600%3D),.",
        "an absent protein must be '.' and a known one its encoded name"
    );
}

fn all_vcf_paths_reply() -> String {
    batch_both(json!([{
        "status": "ok",
        "input": "chr7|140753336|A|T",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "names": [
            {
                "transcript": "NM_004333.6",
                "catalog": "refseq",
                "gene": "BRAF",
                "strand": "-",
                "canonical": true,
                "label": "mane_select",
                "mane_ensembl": "ENST00000646891.2",
                "chosen_version": "NM_004333.7",
                "hgvs_c": "NM_004333.6:c.1799T>A",
                "protein": {"prediction": "known", "hgvs_p": "NP_004324.2:p.(Val600Glu)"},
                "consequence": "missense",
                "so_terms": ["SO:0001583", "SO:0001630"],
                "location": {"region": "exon", "number": 15, "total": 18}
            },
            {
                "transcript": "NM_900000003.1",
                "catalog": "refseq",
                "gene": "BRAF",
                "strand": "-",
                "canonical": false,
                "error": {"code": "placement_failed", "message": "Outside alignment."}
            },
            {
                "transcript": "NM_001374258.1",
                "catalog": "refseq",
                "gene": "BRAF",
                "strand": "-",
                "canonical": false,
                "hgvs_c": "NM_001374258.1:c.1919T>A",
                "protein": {"prediction": "absent"},
                "consequence": "start_codon",
                "so_terms": [],
                "location": {"region": "exon", "number": 15, "total": 19}
            }
        ],
        "names_available": 3,
        "clinvar": {
            "records": [
                {
                    "variant_id": 120,
                    "classifications": [
                        {"kind": "germline", "text": "Pathogenic", "review_status": "expert panel"},
                        {"kind": "oncogenicity", "text": null},
                        {"kind": "somatic_clinical_impact", "text": "Likely pathogenic", "review_status": "single submitter"}
                    ]
                },
                {
                    "variant_id": 121,
                    "classifications": [{"kind": "germline", "text": "Benign"}]
                }
            ]
        }
    }]))
}

#[test]
fn vcf_output_formats_every_names_and_clinvar_field_path_and_aligns_rows() {
    let dir = TempDir::new("all-vcf-paths").unwrap();
    let vcf_text = format!("{GRCH38_HEADER}chr7\t140753336\t.\tA\tT\t.\tPASS\t.\n");
    let path = dir.write("in.vcf", vcf_text.as_bytes()).unwrap();
    let reply = all_vcf_paths_reply();
    let expected = [
        (
            "names",
            "BRAF&NM_004333.6&NM_004333.6:c.1799T>A&NP_004324.2:p.(Val600Glu)|BRAF&NM_900000003.1&&|BRAF&NM_001374258.1&NM_001374258.1:c.1919T>A&",
        ),
        (
            "names.transcript",
            "NM_004333.6|NM_900000003.1|NM_001374258.1",
        ),
        ("names.catalog", "refseq|refseq|refseq"),
        ("names.gene", "BRAF|BRAF|BRAF"),
        ("names.strand", "-|-|-"),
        ("names.canonical", "true|false|false"),
        ("names.label", "mane_select||"),
        ("names.mane_ensembl", "ENST00000646891.2||"),
        ("names.chosen_version", "NM_004333.7||"),
        (
            "names.hgvs_c",
            "NM_004333.6:c.1799T>A||NM_001374258.1:c.1919T>A",
        ),
        ("names.protein", "NP_004324.2:p.(Val600Glu)||"),
        ("names.protein.prediction", "known||absent"),
        ("names.protein.hgvs_p", "NP_004324.2:p.(Val600Glu)||"),
        ("names.consequence", "missense||start_codon"),
        ("names.so_terms", "SO:0001583&SO:0001630||"),
        ("names.location", "exon:15/18||exon:15/19"),
        ("names.location.region", "exon||exon"),
        ("names.location.number", "15||15"),
        ("names.location.total", "18||19"),
        ("clinvar", "120|121"),
        ("clinvar.records", "120|121"),
        ("clinvar.records.variant_id", "120|121"),
        (
            "clinvar.records.classifications",
            "germline:Pathogenic&oncogenicity:&somatic_clinical_impact:Likely%20pathogenic|germline:Benign",
        ),
        (
            "clinvar.records.classifications.kind",
            "germline&oncogenicity&somatic_clinical_impact|germline",
        ),
        (
            "clinvar.records.classifications.text",
            "Pathogenic&&Likely%20pathogenic|Benign",
        ),
        (
            "clinvar.records.classifications.review_status",
            "expert%20panel&&single%20submitter|",
        ),
    ];
    let fields = expected
        .iter()
        .map(|(path, _)| *path)
        .collect::<Vec<_>>()
        .join(",");
    let (out, _) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--out-format",
            "vcf",
            "--transcripts",
            "all",
            "--fields",
            &fields,
        ],
        &[(200, &reply)],
    )
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "all-paths VCF failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let row = text.lines().last().unwrap();
    let info: std::collections::BTreeMap<&str, &str> = row
        .split('\t')
        .nth(7)
        .unwrap()
        .split(';')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    for (field, want) in expected {
        let key = format!("HGVS_{}", field.replace('.', "_"));
        assert_eq!(info[key.as_str()], want, "mismatch for {field}");
    }
}

#[test]
fn vcf_keeps_empty_so_terms_apart_from_missing_ones() {
    let dir = TempDir::new("vcf-empty-so-terms").unwrap();
    let vcf_text = format!("{GRCH38_HEADER}chr7\t140753336\t.\tA\tT\t.\tPASS\t.\n");
    let path = dir.write("in.vcf", vcf_text.as_bytes()).unwrap();
    let full: Value = serde_json::from_str(&all_vcf_paths_reply()).unwrap();
    for (sent, want) in [
        (
            true,
            "HGVS_names_consequence=start_codon|start_codon;HGVS_names_so_terms=|",
        ),
        (false, "HGVS_names_consequence=.;HGVS_names_so_terms=."),
    ] {
        let mut reply = full.clone();
        reply["releases"].as_object_mut().unwrap().remove("clinvar");
        let result = reply["results"][0].as_object_mut().unwrap();
        result.remove("clinvar");
        let mut names = Vec::new();
        for transcript in ["NM_004333.6", "NM_001374258.1"] {
            let mut name = json!({
                "transcript": transcript,
                "gene": "BRAF",
                "canonical": false,
                "hgvs_c": format!("{transcript}:c.1A>G")
            });
            if sent {
                name["consequence"] = json!("start_codon");
                name["so_terms"] = json!([]);
            }
            names.push(name);
        }
        result.insert("names".to_owned(), json!(names));
        let (out, _) = run_vcf(
            &[
                "vcf",
                path.to_str().unwrap(),
                "--out-format",
                "vcf",
                "--transcripts",
                "all",
                "--fields",
                "names.consequence,names.so_terms",
            ],
            &[(200, &reply.to_string())],
        )
        .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        let info = text.lines().last().unwrap().split('\t').nth(7).unwrap();
        assert_eq!(info, format!("HGVS_status=ok;{want}"));
    }
}

#[test]
fn vcf_output_formats_refused_protein() {
    let dir = TempDir::new("refused-protein").unwrap();
    let vcf_text = format!("{GRCH38_HEADER}chr17\t7676381\t.\tC\tT\t.\tPASS\t.\n");
    let path = dir.write("in.vcf", vcf_text.as_bytes()).unwrap();
    let reply = json!({
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23"},
        "results": [{
            "status": "ok",
            "input": "chr17|7676381|C|T",
            "hgvs_g": "NC_000017.11:g.7676381C>T",
            "names": [{
                "transcript": "NM_000546.6",
                "catalog": "refseq",
                "gene": "TP53",
                "strand": "-",
                "canonical": true,
                "label": "mane_select",
                "hgvs_c": "NM_000546.6:c.96+1=",
                "protein": {
                    "prediction": "refused",
                    "error": {
                        "code": "unsupported_syntax",
                        "message": "This change has no supported protein description."
                    }
                },
                "location": {"region": "intron", "number": 3, "total": 10}
            }],
            "names_available": 1
        }]
    })
    .to_string();
    let (out, _) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--out-format",
            "vcf",
            "--fields",
            "names,names.protein.prediction,names.protein.hgvs_p",
        ],
        &[(200, &reply)],
    )
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "refused-protein VCF failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let row = text.lines().last().unwrap();
    let info: std::collections::BTreeMap<&str, &str> = row
        .split('\t')
        .nth(7)
        .unwrap()
        .split(';')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    assert_eq!(
        info["HGVS_names"],
        "TP53&NM_000546.6&NM_000546.6:c.96+1%3D&"
    );
    assert_eq!(info["HGVS_names_protein_prediction"], "refused");
    assert_eq!(info["HGVS_names_protein_hgvs_p"], ".");
}

#[test]
fn config_and_profile_select_fields_like_annotate() {
    let dir = TempDir::new("profile").unwrap();
    let path = dir
        .write(
            "in.vcf",
            format!("{GRCH38_HEADER}chr1\t942934\t.\tG\tT\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let reply = batch_clinvar(json!([clinvar_records_ok(
        "chr1|942934|G|T",
        json!([{"variant_id": 7, "classifications": [cls(Some("Benign"))]}])
    )]));

    let (out, calls) = run_vcf(
        &[
            "--config",
            CONFIG,
            "--profile",
            "germline",
            "vcf",
            path.to_str().unwrap(),
        ],
        &[(200, &reply)],
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "profile run failed");
    assert_eq!(calls.len(), 1, "expected one request for profile run");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({
            "variants": ["chr1|942934|G|T|GRCh38"],
            "assembly": "GRCh38",
            "transcripts": "canonical",
            "fields": ["clinvar.records.classifications"]
        }),
        "profile selection did not reach /annotate"
    );
}

#[test]
fn conditions_and_submissions_come_as_json_and_are_refused_for_a_table_or_a_vcf() {
    const FIELD: &str = "clinvar.records.submissions";
    let dir = TempDir::new("evidence").unwrap();
    let path = dir
        .write(
            "in.vcf",
            format!("{GRCH38_HEADER}chr1\t942934\t.\tG\tT\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let path = path.to_str().unwrap();
    let record = json!([{"variant_id": 1120563, "submissions": [{
        "submitter": "Labcorp Genetics (formerly Invitae), Labcorp",
        "classifications": [cls(Some("Likely benign"))],
        "origins": ["germline"],
        "conditions": ["not provided"]
    }]}]);
    let reply = batch_clinvar(json!([clinvar_records_ok(
        "chr1|942934|G|T",
        record.clone()
    )]));
    let (out, _) = run_vcf(&["vcf", path, "--fields", FIELD], &[(200, &reply)]).unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = json_lines(&out.stdout).unwrap();
    assert!(
        lines[0].to_string().contains(&record[0].to_string()),
        "{}",
        lines[0]
    );

    for format in ["tsv", "vcf"] {
        let (out, calls) = run_vcf(
            &["vcf", path, "--fields", FIELD, "--out-format", format],
            &[],
        )
        .unwrap();
        assert_eq!(out.status.code(), Some(2), "{format}");
        assert!(calls.is_empty() && out.stdout.is_empty(), "{format}");
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(
            message.contains("submissions") && message.contains("--out-format ndjson"),
            "{format}: {message}"
        );
    }
}

#[test]
fn mitochondrial_rows_require_the_right_reference_sequence() {
    // See `docs/decisions/which-mitochondrial-rows-does-hgvs-vcf-look-up.md`. UCSC hg19 chrM (hg19.chrom.sizes) differs from NC_012920.1.
    const M: &str = "chrM\t3272\t.\tT\tC\t.\tPASS\t";
    const MT: &str = "MT\t3272\t.\tT\tC\t.\tPASS\t";
    const ONE: &str = "chr1\t100\t.\tG\tT\t.\tPASS\t";
    const OK: &str = "HGVS_status=ok;HGVS_clinvar_records_variant_id=42";
    const SKIP: &str = "HGVS_status=not_looked_up;HGVS_clinvar_records_variant_id=.";
    const SENT: &str = "1 row read, 1 allele looked up, 0 not looked up, 0 refused\n";
    const OLD: &str = "1 row read, 0 alleles looked up, 1 not looked up, 0 refused\n1 mitochondrial row not looked up: chrM in this file is 16,571 bases, not NC_012920.1.\n";
    const UNKNOWN: &str = "1 row read, 0 alleles looked up, 1 not looked up, 0 refused\n1 mitochondrial row not looked up: on GRCh37, chrM can mean an older sequence. Add ##contig=<ID=chrM,length=16569> if the file uses NC_012920.1.\n";
    let good = "##contig=<ID=chrM,length=16569>\n";
    let bare = "M\t3272\t.\tT\tC\t.\tPASS\t";
    let old_mt = "##contig=<ID=MT,length=16571>\n";
    let old = "##contig=<ID=chrM,length=16571>\n";
    let single = "##contig=<ID=chr1,length=248956422>\n";
    let multi = "M\t100\t.\tA\tG,T\t.\tPASS\t";
    let mito = Some("chrMT|3272|T|C");
    let ordinary = Some("chr1|100|G|T");
    for (assembly, header, rows, variant, summary) in [
        ("GRCh37", old, vec![(M, SKIP)], None, OLD),
        ("GRCh38", old_mt, vec![(MT, SKIP)], None, OLD),
        ("GRCh37", good, vec![(M, OK)], mito, SENT),
        ("GRCh38", good, vec![(M, OK)], mito, SENT),
        ("GRCh37", "", vec![(M, SKIP)], None, UNKNOWN),
        ("GRCh37", "", vec![(bare, SKIP)], None, UNKNOWN),
        ("GRCh37", "", vec![(MT, OK)], mito, SENT),
        ("GRCh38", "", vec![(M, OK)], mito, SENT),
        ("GRCh38", single, vec![(ONE, OK)], ordinary, SENT),
        (
            "GRCh37",
            "##contig=<ID=M,length=16570>\n",
            vec![
                (ONE, OK),
                (
                    multi,
                    "HGVS_status=not_looked_up,not_looked_up;HGVS_clinvar_records_variant_id=.,.",
                ),
                (M, SKIP),
            ],
            ordinary,
            "3 rows read, 1 allele looked up, 3 not looked up, 0 refused\n2 mitochondrial rows not looked up: chrM in this file is 16,570 bases, not NC_012920.1.\n",
        ),
    ] {
        let mut args = vec![
            "vcf",
            "-",
            "--out-format",
            "vcf",
            "--fields",
            "clinvar.records.variant_id",
        ];
        if header != single {
            args.extend(["--assembly", assembly]);
        }
        let mut input = format!(
            "##fileformat=VCFv4.2\n{header}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n"
        );
        let mut expected = Vec::new();
        for (row, info) in rows {
            input.push_str(&format!("{row}.\n"));
            expected.push(format!("{row}{info}"));
        }
        let reply = json!({
            "assembly": assembly, "releases": {"clinvar": "2026-01"},
            "results": [clinvar_records_ok(variant.unwrap_or_default(), json!([{"variant_id": 42}]))]
        }).to_string();
        let (out, calls) = run_vcf_stdin(&args, input.as_bytes(), &[(200, &reply)]).unwrap();
        assert_eq!(
            calls.len(),
            usize::from(variant.is_some()),
            "{assembly} {input}"
        );
        assert_no_vcf_leaks(&calls, &[]);
        if let Some(wire) = variant {
            assert_eq!(
                serde_json::from_str::<Value>(&calls[0].body).unwrap(),
                json!({"variants":[format!("{wire}|{assembly}")],"assembly":assembly,"transcripts":"canonical","fields":["clinvar.records.variant_id"]}),
                "{input}"
            );
        }
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{stderr}");
        let output = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            output
                .lines()
                .filter(|s| !s.starts_with('#'))
                .collect::<Vec<_>>(),
            expected,
            "{input}"
        );
        assert_eq!(stderr, summary, "{assembly} {input}");
    }
}

#[test]
fn assembly_detection_accepts_grch38_and_refuses_other_builds() {
    let dir = TempDir::new("assembly-build").unwrap();
    let row = "chr1\t942934\t.\tG\tT\t.\tPASS\t.\n";
    let reply = batch_both(json!([default_ok("chr1|942934|G|T", 1)]));

    // Row 1: >= 2 GRCh38 contig lengths (1..22, X) -> runs.
    let two_grch38 = dir
        .write(
            "two38.vcf",
            format!("##fileformat=VCFv4.2\n##contig=<ID=1,length=248956422>\n##contig=<ID=22,length=50818468>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}")
                .as_bytes(),
        )
        .unwrap();
    let (out, calls) = run_vcf(&["vcf", two_grch38.to_str().unwrap()], &[(200, &reply)]).unwrap();
    assert_eq!(out.status.code(), Some(0), "2 GRCh38 contigs must run");
    assert_eq!(calls.len(), 1, "2 GRCh38 contigs must make 1 request");

    // Row 2a: any length not GRCh38 (GRCh37) -> refuses before any request, names build, exit 2.
    let grch37_len = dir
        .write(
            "b37.vcf",
            format!("##fileformat=VCFv4.2\n##contig=<ID=chr1,length=249250621>\n##contig=<ID=chr2,length=243199373>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}")
                .as_bytes(),
        )
        .unwrap();
    let (out, calls) = run_vcf(&["vcf", grch37_len.to_str().unwrap()], &[]).unwrap();
    assert!(calls.is_empty(), "GRCh37 contig must not send requests");
    assert_eq!(out.status.code(), Some(2), "wrong length must exit 2");
    assert!(out.stdout.is_empty(), "refused build must not write stdout");
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("GRCh37"), "must name GRCh37, got {err:?}");

    // Row 2b: ##reference names another build -> refuses before any request, names build, exit 2.
    let ref_hg19 = dir
        .write(
            "hg19.vcf",
            format!("##fileformat=VCFv4.2\n##reference=file:///refs/hg19.fa\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}")
                .as_bytes(),
        )
        .unwrap();
    let (out, calls) = run_vcf(&["vcf", ref_hg19.to_str().unwrap()], &[]).unwrap();
    assert!(calls.is_empty(), "hg19 reference must not send requests");
    assert_eq!(out.status.code(), Some(2), "hg19 reference must exit 2");
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("hg19") || err.contains("GRCh37"),
        "hg19 reference must name the build found, got {err:?}"
    );
}

/// Headers of files made for other genomes, with the name that a message gives them.
pub(super) const OTHER_GENOMES: [(&str, &str); 4] = [
    ("##contig=<ID=chr1,length=247249719>", "unrecognized build"),
    ("##reference=file:///refs/hg18.fa", "hg18"),
    ("##contig=<ID=chr1,length=248387328>", "T2T-CHM13"),
    ("##reference=file:///refs/chm13v2.0.fa", "T2T-CHM13"),
];

#[test]
fn a_file_made_for_another_genome_is_refused_whatever_a_person_says() {
    let dir = TempDir::new("other-genome").unwrap();
    for (number, (header, name)) in OTHER_GENOMES.iter().enumerate() {
        let text = format!(
            "##fileformat=VCFv4.2\n{header}\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr1\t942934\t.\tG\tT\t.\tPASS\t.\n"
        );
        let file = dir
            .write(&format!("{number}.vcf"), text.as_bytes())
            .unwrap();
        for said in [None, Some("GRCh38"), Some("GRCh37")] {
            let mut args = vec!["vcf", file.to_str().unwrap()];
            args.extend(said.iter().flat_map(|build| ["--assembly", build]));
            let (out, calls) = run_vcf(&args, &[]).unwrap();
            assert!(calls.is_empty(), "{args:?} sent a request");
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert!(out.stdout.is_empty(), "{args:?}");
            let message = String::from_utf8(out.stderr).unwrap();
            assert!(message.contains(name), "{args:?}: {message}");
        }
    }
}

#[test]
fn a_service_that_stays_busy_ends_the_run_without_a_file() {
    let dir = TempDir::new("stays-busy").unwrap();
    let rows =
        "chr1\t942934\t.\tG\tT\t.\tPASS\t.\n".to_owned() + "chr1\t942935\t.\tC\tG\t.\tPASS\t.\n";
    let file = dir
        .write("two.vcf", format!("{GRCH38_HEADER}{rows}").as_bytes())
        .unwrap();
    let file = file.to_str().unwrap();
    let place = dir.path().join("out.vcf");
    let first = batch_both(json!([default_ok("chr1|942934|G|T", 1)]));
    for (status, code, name) in [(429, 3, "rate_limited"), (503, 4, "service_unavailable")] {
        let busy = json!({"error": {"code": name, "message": "Busy"}}).to_string();
        let replies = [(200, first.as_str()), (status, &busy), (status, &busy)];
        let settings = ["--batch-size", "1", "--parallel", "1", "--max-retries", "1"];
        let mut args = vec!["vcf", file];
        args.extend(settings);
        let (out, calls) = run_vcf(&args, &replies).unwrap();
        assert_eq!(
            (out.status.code(), calls.len()),
            (Some(code), 3),
            "{status}"
        );
        assert_eq!(String::from_utf8(out.stdout).unwrap().lines().count(), 1);
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.contains("stopped before row 2"), "{message}");
        args.extend(["--out-format", "vcf", "-o", place.to_str().unwrap()]);
        let (out, _) = run_vcf(&args, &replies).unwrap();
        assert_eq!(out.status.code(), Some(code), "{status}");
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.contains("No file was written."), "{message}");
        assert!(!place.exists());
    }
}

#[test]
fn a_missing_file_and_a_folder_are_refused_by_name() {
    let dir = TempDir::new("no-file").unwrap();
    let missing = dir.path().join("nowhere.vcf");
    for (path, reason) in [
        (missing.as_path(), "Check the path"),
        (dir.path(), "is a directory"),
    ] {
        let path = path.to_str().unwrap();
        let (out, calls) = run_vcf(&["vcf", path], &[]).unwrap();
        assert!(calls.is_empty() && out.stdout.is_empty(), "{path}");
        assert_eq!(out.status.code(), Some(2), "{path}");
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(
            message.contains(path) && message.contains(reason),
            "{message}"
        );
    }
}

#[test]
fn assembly_detection_handles_reference_names_and_explicit_override() {
    let dir = TempDir::new("assembly-ref").unwrap();
    let row = "chr1\t942934\t.\tG\tT\t.\tPASS\t.\n";
    let reply = batch_both(json!([default_ok("chr1|942934|G|T", 1)]));

    // Row 3: no usable length, ##reference names GRCh38, hg38, or Homo_sapiens_assembly38 -> runs.
    for (idx, reference) in ["GRCh38", "hg38", "Homo_sapiens_assembly38.fasta"]
        .iter()
        .enumerate()
    {
        let f = dir
            .write(
                &format!("ref38-{idx}.vcf"),
                format!("##fileformat=VCFv4.2\n##reference={reference}\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}")
                    .as_bytes(),
            )
            .unwrap();
        let (out, calls) = run_vcf(&["vcf", f.to_str().unwrap()], &[(200, &reply)]).unwrap();
        assert_eq!(out.status.code(), Some(0), "##reference={reference} failed");
        assert_eq!(calls.len(), 1, "##reference={reference} expected 1 call");
    }

    // Row 4: neither says -> refuses with --assembly GRCh38 hint, runs when flag is given.
    let unknown = dir
        .write(
            "unknown.vcf",
            format!("##fileformat=VCFv4.2\n##contig=<ID=chrM,length=16569>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{row}")
                .as_bytes(),
        )
        .unwrap();
    let (out, calls) = run_vcf(&["vcf", unknown.to_str().unwrap()], &[]).unwrap();
    assert!(calls.is_empty(), "ambiguous header must not send requests");
    assert_eq!(out.status.code(), Some(2), "ambiguous header must exit 2");
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("--assembly GRCh38"),
        "ambiguous header must suggest --assembly GRCh38, got {err:?}"
    );

    let (out, calls) = run_vcf(
        &["vcf", unknown.to_str().unwrap(), "--assembly", "GRCh38"],
        &[(200, &reply)],
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "--assembly GRCh38 failed");
    assert_eq!(calls.len(), 1, "--assembly GRCh38 expected 1 call");
}

#[test]
fn allele_filtering_table_marks_every_skipped_reason_and_sends_valid_alleles() {
    let dir = TempDir::new("filters").unwrap();
    let long_seq = "A".repeat(1_001);
    let max_ok_seq = "C".repeat(1_000);
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t10\t.\tG\t*\t.\tPASS\t.\n\
chr1\t20\t.\tG\t.\t.\tPASS\t.\n\
chr1\t30\t.\tG\t<DEL>\t.\tPASS\t.\n\
chr1\t40\t.\tG\tG]17:198982],.A\t.\tPASS\t.\n\
chr1\t50\t.\t{long_seq}\tA\t.\tPASS\t.\n\
chr1\t60\t.\tA\t{long_seq}\t.\tPASS\t.\n\
chr1\t70\t.\tY\tA\t.\tPASS\t.\n\
chr1\t80\t.\tA\tR,S,W,K,M,B,D,H,v\t.\tPASS\t.\n\
chrUn_KI270442v1\t90\t.\tG\tT\t.\tPASS\t.\n\
chr1\t95\t.\tN\tA\t.\tPASS\t.\n\
chr1\t96\t.\tA\tn\t.\tPASS\t.\n\
chrM\t100\t.\tA\t{max_ok_seq}\t.\tPASS\t.\n"
    );
    let path = dir.write("filters.vcf", vcf_text.as_bytes()).unwrap();
    let expected_wire = format!("chrMT|100|A|{max_ok_seq}");
    let reply = batch_both(json!([
        default_ok("chr1|95|N|A", 997),
        default_ok("chr1|96|A|N", 998),
        default_ok(&expected_wire, 999)
    ]));

    let (out, calls) =
        run_vcf(&["--json", "vcf", path.to_str().unwrap()], &[(200, &reply)]).unwrap();
    assert_eq!(out.status.code(), Some(0), "allele filter run failed");
    assert_eq!(
        calls.len(),
        1,
        "only the valid alleles (including N) should be requested"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap()["variants"],
        json!(["chr1|95|N|A|GRCh38", "chr1|96|A|N|GRCh38", expected_wire]),
        "N must be sent while skipped alleles must never be sent. The longest one has no room for its build."
    );

    let rows = json_lines(&out.stdout).unwrap();
    assert_eq!(rows.len(), 12, "all 12 rows must be emitted in order");
    let expected_reasons: Vec<(usize, usize, &str)> = [
        (0, 0, "spanning deletion"),
        (1, 0, "no alternate allele"),
        (2, 0, "symbolic allele"),
        (3, 0, "breakend"),
        (3, 1, "breakend"),
        (4, 0, "longer than 1,000 bases"),
        (5, 0, "longer than 1,000 bases"),
        (6, 0, "ambiguous base"),
        (8, 0, "unsupported contig"),
    ]
    .into_iter()
    .chain((0..9).map(|alt_idx| (7, alt_idx, "ambiguous base")))
    .collect();
    for (row_idx, alt_idx, reason) in expected_reasons {
        let entry = &rows[row_idx]["alts"][alt_idx];
        assert_eq!(
            entry["status"],
            "not_looked_up",
            "row {} alt {} must be not_looked_up",
            row_idx + 1,
            alt_idx
        );
        assert_eq!(
            entry["reason"],
            reason,
            "row {} alt {} wrong reason",
            row_idx + 1,
            alt_idx
        );
    }
    assert_eq!(
        rows[9]["alts"][0]["status"], "ok",
        "REF N allele must be sent and succeed"
    );
    assert_eq!(
        rows[10]["alts"][0]["status"], "ok",
        "ALT N allele must be sent and succeed"
    );
    assert_eq!(
        rows[11]["alts"][0]["status"], "ok",
        "1000-base chrM allele must succeed"
    );

    let summary: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(
        summary,
        json!({
            "rows_read": 12,
            "alleles_looked_up": 3,
            "alleles_not_looked_up": 18,
            "alleles_refused": 0
        }),
        "JSON summary counts mismatch"
    );
}

#[test]
fn row_with_more_alternates_than_batch_size_and_summary_modes() {
    let dir = TempDir::new("wide-row").unwrap();
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t10\t.\tA\tC\t.\tPASS\t.\n\
chr1\t20\t.\tG\tA,C,T,AA,CC,*\t.\tPASS\t.\n\
chr1\t30\t.\tT\tG\t.\tPASS\t.\n"
    );
    let path = dir.write("wide.vcf", vcf_text.as_bytes()).unwrap();
    let r1 = batch_both(json!([
        default_ok("chr1|10|A|C", 1),
        default_ok("chr1|20|G|A", 2)
    ]));
    let mut refused = refusal_row("chr1|20|G|C", "invalid_input", "Invalid input");
    refused["new_field"] = json!({"depth": 1});
    let r2 = batch_both(json!([refused, default_ok("chr1|20|G|T", 4)]));
    // The command asks about the refused one once more, without its build.
    let r2_again = batch_both(json!([refused]));
    let r3 = batch_both(json!([
        default_ok("chr1|20|G|AA", 5),
        default_ok("chr1|20|G|CC", 6)
    ]));
    let r4 = batch_both(json!([default_ok("chr1|30|T|G", 7)]));
    let replies = [
        (200, r1.as_str()),
        (200, &r2),
        (200, &r2_again),
        (200, &r3),
        (200, &r4),
    ];

    let (out, calls) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--parallel",
            "1",
            "--batch-size",
            "2",
        ],
        &replies,
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "wide row run failed");
    assert_eq!(
        calls.len(),
        5,
        "7 looked-up alleles at batch-size 2 need 4 requests, and one is refused"
    );

    let rows = json_lines(&out.stdout).unwrap();
    assert_eq!(rows.len(), 3, "expected 3 emitted rows");
    let alts = rows[1]["alts"].as_array().unwrap();
    assert_eq!(alts.len(), 6, "row 2 must keep all 6 alternates in order");
    let statuses: Vec<&str> = alts.iter().map(|a| a["status"].as_str().unwrap()).collect();
    assert_eq!(
        statuses,
        ["ok", "error", "ok", "ok", "ok", "not_looked_up"],
        "row 2 alternate statuses mismatch"
    );
    assert_eq!(
        alts[1]["error"]["code"], "invalid_input",
        "alt 1 error code"
    );
    assert_eq!(alts[1]["more"], json!({"new_field": {"depth": 1}}));

    let summary_text = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        summary_text.lines().count(),
        1,
        "text summary must be one line, got {summary_text:?}"
    );
    for needle in ["3", "7", "1"] {
        assert!(
            summary_text.contains(needle),
            "text summary missing count {needle}: {summary_text:?}"
        );
    }

    // Quiet mode suppresses summary; --fail-on-item-error exits 1 on refusal.
    let (quiet_out, _) = run_vcf(
        &[
            "-q",
            "vcf",
            path.to_str().unwrap(),
            "--parallel",
            "1",
            "--batch-size",
            "2",
            "--fail-on-item-error",
        ],
        &replies,
    )
    .unwrap();
    assert_eq!(
        quiet_out.status.code(),
        Some(1),
        "--fail-on-item-error must exit 1 on refused allele"
    );
    assert!(
        quiet_out.stderr.is_empty(),
        "-q must suppress summary line, got {:?}",
        String::from_utf8_lossy(&quiet_out.stderr)
    );
}

#[test]
fn broken_later_request_keeps_finished_rows_and_reports_stop_row() {
    let dir = TempDir::new("broken").unwrap();
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t10\t.\tA\tC\t.\tPASS\t.\n\
chr1\t20\t.\tG\tT\t.\tPASS\t.\n\
chr1\t30\t.\tC\tA\t.\tPASS\t.\n\
chr1\t40\t.\tT\tG\t.\tPASS\t.\n"
    );
    let path = dir.write("broken.vcf", vcf_text.as_bytes()).unwrap();
    let refused = refusal_row("chr1|20|G|T", "invalid_input", "Bad");
    let chunk1 = batch_both(json!([default_ok("chr1|10|A|C", 1), refused]));
    // The command asks about the refused row once more, without its build.
    let again = batch_both(json!([refused]));
    let err_503 = json!({"error":{"code":"service_unavailable","message":"Down"}}).to_string();
    let replies = [
        (200, chunk1.as_str()),
        (200, &again),
        (503, err_503.as_str()),
    ];

    let (out, calls) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--parallel",
            "1",
            "--batch-size",
            "2",
            "--max-retries",
            "0",
        ],
        &replies,
    )
    .unwrap();
    assert_eq!(calls.len(), 3, "must stop after failed second chunk");
    assert_eq!(out.status.code(), Some(4), "503 must exit 4");
    assert_eq!(
        json_lines(&out.stdout).unwrap().len(),
        2,
        "must keep first 2 finished rows"
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("stopped before row 3"),
        "stderr must say 'stopped before row 3', got {stderr:?}"
    );

    let (json_out, _) = run_vcf(
        &[
            "--json",
            "vcf",
            path.to_str().unwrap(),
            "--parallel",
            "1",
            "--batch-size",
            "2",
            "--max-retries",
            "0",
        ],
        &replies,
    )
    .unwrap();
    assert_eq!(json_out.status.code(), Some(4), "JSON 503 must exit 4");
    let err: Value = serde_json::from_slice(&json_out.stderr).unwrap();
    assert_eq!(
        err["first_unfinished"], 3,
        "JSON interruption must report first_unfinished row 3"
    );
}

#[test]
fn atomic_output_renames_on_success_cleans_up_on_failure_and_refuses_input() {
    let dir = TempDir::new("atomic").unwrap();
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t10\t.\tA\tC\t.\tPASS\t.\n\
chr1\t20\t.\tG\tT\t.\tPASS\t.\n\
chr1\t30\t.\tC\tA\t.\tPASS\t.\n\
chr1\t40\t.\tT\tG\t.\tPASS\t.\n"
    );
    let path = dir.write("in.vcf", vcf_text.as_bytes()).unwrap();
    let chunk1 = batch_both(json!([
        default_ok("chr1|10|A|C", 1),
        default_ok("chr1|20|G|T", 2)
    ]));
    let chunk2 = batch_both(json!([
        default_ok("chr1|30|C|A", 3),
        default_ok("chr1|40|T|G", 4)
    ]));
    let err_503 = json!({"error":{"code":"service_unavailable","message":"Down"}}).to_string();

    let out_dir = TempDir::new("atomic-out").unwrap();
    let out_file = out_dir.path().join("result.ndjson");
    let (fail_out, _) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--parallel",
            "1",
            "--batch-size",
            "2",
            "--max-retries",
            "0",
            "-o",
            out_file.to_str().unwrap(),
        ],
        &[(200, chunk1.as_str()), (503, err_503.as_str())],
    )
    .unwrap();
    assert_eq!(fail_out.status.code(), Some(4), "503 with -o must exit 4");
    assert!(!out_file.exists(), "-o after failure must leave no file");
    let leftovers: Vec<_> = fs::read_dir(out_dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(
        leftovers.is_empty(),
        "-o after failure left temp files: {leftovers:?}"
    );

    let (ok_out, _) = run_vcf(
        &[
            "vcf",
            path.to_str().unwrap(),
            "--parallel",
            "1",
            "--batch-size",
            "2",
            "-o",
            out_file.to_str().unwrap(),
        ],
        &[(200, chunk1.as_str()), (200, chunk2.as_str())],
    )
    .unwrap();
    assert_eq!(ok_out.status.code(), Some(0), "-o success run failed");
    assert!(ok_out.stdout.is_empty(), "-o must leave stdout empty");
    assert_eq!(
        json_lines(&fs::read(&out_file).unwrap()).unwrap().len(),
        4,
        "-o file must have all 4 rows"
    );

    let (same_out, same_calls) = run_vcf(
        &["vcf", path.to_str().unwrap(), "-o", path.to_str().unwrap()],
        &[],
    )
    .unwrap();
    assert!(
        same_calls.is_empty(),
        "same-file refusal must send no requests"
    );
    assert_eq!(
        same_out.status.code(),
        Some(2),
        "refusing to overwrite input must exit 2"
    );
}

#[test]
fn atomic_output_renames_complete_file_on_item_error_and_row_fault() {
    let dir = TempDir::new("atomic-complete").unwrap();
    let vcf_text = format!(
        "{GRCH38_HEADER}\
chr1\t10\t.\tA\tC\t.\tPASS\t.\n\
chr1\t20\t.\tG\tT\t.\tPASS\t.\n\
chr1\t30\t.\tC\tA\t.\tPASS\t.\n\
chr1\t40\t.\tT\tG\t.\tPASS\t.\n"
    );
    let path = dir.write("in.vcf", vcf_text.as_bytes()).unwrap();
    let chunk1 = batch_both(json!([
        default_ok("chr1|10|A|C", 1),
        default_ok("chr1|20|G|T", 2)
    ]));
    let out_dir = TempDir::new("atomic-complete-out").unwrap();

    let cases = [
        (
            "refused.ndjson",
            vec!["--fail-on-item-error"],
            refusal_row("chr1|40|T|G", "reference_mismatch", "Mismatch"),
            1,
        ),
        (
            "fault.ndjson",
            vec![],
            refusal_row("chr1|40|T|G", "timeout", "Backend timed out"),
            4,
        ),
    ];
    for (name, extra, row4_reply, expected_code) in cases {
        let out_file = out_dir.path().join(name);
        let chunk2 = batch_both(json!([default_ok("chr1|30|C|A", 3), row4_reply]));
        let again = batch_both(json!([row4_reply]));
        let mut args = vec![
            "vcf",
            path.to_str().unwrap(),
            "--parallel",
            "1",
            "--batch-size",
            "2",
        ];
        args.extend(extra);
        args.extend(["-o", out_file.to_str().unwrap()]);
        // Only a refused row is asked about once more, without its build.
        let replies = [(200, chunk1.as_str()), (200, &chunk2), (200, &again)];
        let asked = 2 + usize::from(expected_code == 1);
        let (out, calls) = run_vcf(&args, &replies[..asked]).unwrap();
        assert_eq!(calls.len(), asked, "{name}");
        assert_eq!(
            out.status.code(),
            Some(expected_code),
            "{name}: unexpected exit code"
        );
        assert!(
            out_file.exists(),
            "{name}: -o must rename the complete file on exit {expected_code}"
        );
        let rows = json_lines(&fs::read(&out_file).unwrap()).unwrap();
        assert_eq!(rows.len(), 4, "{name}: complete -o file must have 4 rows");
        assert_eq!(
            rows[3]["alts"][0]["status"], "error",
            "{name}: complete -o file must record the error status"
        );
    }
    let files: Vec<_> = fs::read_dir(out_dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        files.len(),
        2,
        "renamed -o runs must leave no temp files: {files:?}"
    );
}

#[test]
fn malformed_rows_and_oversized_line_stop_and_name_row() {
    let dir = TempDir::new("malformed").unwrap();
    let missing_cols = dir
        .write(
            "short.vcf",
            format!("{GRCH38_HEADER}chr1\t10\t.\tA\tC\n").as_bytes(),
        )
        .unwrap();
    let bad_pos = dir
        .write(
            "badpos.vcf",
            format!("{GRCH38_HEADER}chr1\t10\t.\tA\tC\t.\tPASS\t.\nchr1\tnotanumber\t.\tG\tT\t.\tPASS\t.\n")
                .as_bytes(),
        )
        .unwrap();
    let bad_ref = dir
        .write(
            "badref.vcf",
            format!("{GRCH38_HEADER}chr1\t10\t.\tZ\tC\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let bad_ref_dot = dir
        .write(
            "badrefdot.vcf",
            format!("{GRCH38_HEADER}chr1\t10\t.\t.\tC\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let bad_alt = dir
        .write(
            "badalt.vcf",
            format!(
                "{GRCH38_HEADER}chr1\t10\t.\tA\tC\t.\tPASS\t.\nchr1\t20\t.\tG\tZ\t.\tPASS\t.\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let bad_alt_second = dir
        .write(
            "badalt2.vcf",
            format!(
                "{GRCH38_HEADER}chr1\t10\t.\tA\tC\t.\tPASS\t.\nchr1\t20\t.\tG\tT,.Z\t.\tPASS\t.\n"
            )
            .as_bytes(),
        )
        .unwrap();

    for (path, expected_row) in [
        (&missing_cols, "row 1"),
        (&bad_pos, "row 2"),
        (&bad_ref, "row 1"),
        (&bad_ref_dot, "row 1"),
        (&bad_alt, "row 2"),
        (&bad_alt_second, "row 2"),
    ] {
        let (out, calls) = run_vcf(&["vcf", path.to_str().unwrap()], &[]).unwrap();
        assert!(
            calls.is_empty(),
            "malformed input should stop before sending chunk"
        );
        assert_eq!(out.status.code(), Some(2), "malformed row must exit 2");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(
            stderr.contains(expected_row),
            "malformed row diagnostic must name {expected_row}, got {stderr:?}"
        );
    }

    // Over 64 MiB uncompressed line (tiny when gzipped).
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(GRCH38_HEADER.as_bytes()).unwrap();
    gz.write_all(b"chr1\t10\t.\tA\tC\t.\tPASS\tDP=").unwrap();
    let block = vec![b'1'; 1024 * 1024];
    for _ in 0..65 {
        gz.write_all(&block).unwrap();
    }
    gz.write_all(b"\n").unwrap();
    let huge = dir.write("huge.vcf.gz", &gz.finish().unwrap()).unwrap();
    let (out, calls) = run_vcf(&["vcf", huge.to_str().unwrap()], &[]).unwrap();
    assert!(calls.is_empty(), "oversized line must not send requests");
    assert_eq!(out.status.code(), Some(2), "oversized line must exit 2");
    assert!(
        out.stdout.is_empty(),
        "oversized line must not write stdout"
    );
}

#[test]
fn closed_reader_pipe_exits_quietly_without_sending_remaining_chunks() {
    let rows = |from: usize, to: usize| -> String {
        (from..=to)
            .map(|pos| format!("chr1\t{pos}\t.\tA\tC\t.\tPASS\t.\n"))
            .collect()
    };
    let head = format!("{GRCH38_HEADER}{}", rows(1, 2));
    let rest = rows(3, 8);
    let chunk = |a: usize, b: usize| {
        batch_both(json!([
            default_ok(&format!("chr1|{a}|A|C"), a as u64),
            default_ok(&format!("chr1|{b}|A|C"), b as u64)
        ]))
    };
    let r1 = chunk(1, 2);
    let r2 = chunk(3, 4);
    let r3 = chunk(5, 6);
    let r4 = chunk(7, 8);

    let ((first, stderr), calls) =
        scripted(&[(200, &r1), (200, &r2), (200, &r3), (200, &r4)], |url| {
            close_after_one_line(
                &[
                    "--url",
                    url,
                    "vcf",
                    "-",
                    "--parallel",
                    "1",
                    "--batch-size",
                    "2",
                ],
                head.as_bytes(),
                rest.as_bytes(),
            )
        })
        .unwrap();

    assert!(
        first.contains("\"row\":1"),
        "first row must arrive immediately: {first:?}"
    );
    assert_eq!(
        stderr, "exit 0\n",
        "closed pipe must exit 0 and print nothing"
    );
    assert!(
        calls.len() <= 2,
        "must stop sending chunks after pipe closes, sent {}",
        calls.len()
    );
}

fn write_two_hundred_thousand_row_vcf(path: &Path) -> io::Result<Vec<String>> {
    let padding = "X".repeat(160);
    let mut replies = Vec::new();
    let mut writer = io::BufWriter::new(fs::File::create(path)?);
    writer.write_all(GRCH38_HEADER.as_bytes())?;
    let mut group = Vec::new();
    for row in 1..=200_000usize {
        if (row - 1) % 25_000 < 25 {
            writeln!(
                writer,
                "chr1\t{row}\t.\tG\tT\t60\tPASS\tDP={row};PAD={padding}\tGT\t0/1"
            )?;
            group.push(default_ok(&format!("chr1|{row}|G|T"), row as u64));
            if group.len() == 25 {
                replies.push(batch_both(Value::Array(group)));
                group = Vec::new();
            }
        } else {
            writeln!(
                writer,
                "chr1\t{row}\t.\tG\t*\t60\tPASS\tDP={row};PAD={padding}\tGT\t0/1"
            )?;
        }
    }
    writer.flush()?;
    Ok(replies)
}

/// The scripted replies carry 25 rows each.
const SCRIPTED: [&str; 2] = ["--batch-size", "25"];

fn spawn_memory_bounded_vcf(
    url: &str,
    path: &Path,
    stdin: Stdio,
    options: &[&str],
) -> io::Result<std::process::Child> {
    let binary =
        std::env::var_os("HGVS_TEST_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_hgvs").into());
    let mut cmd = if cfg!(target_os = "linux") {
        let mut sh = Command::new("/bin/sh");
        sh.env_clear()
            .env("HGVS_API_KEY", "")
            .args(["-c", "ulimit -v 131072 && exec \"$@\"", "--"])
            .arg(&binary);
        sh
    } else if cfg!(target_os = "macos") {
        let mut time = Command::new("/usr/bin/time");
        time.env_clear()
            .env("HGVS_API_KEY", "")
            .arg("-l")
            .arg(&binary);
        time
    } else {
        command()
    };
    cmd.args(["--url", url, "--json", "vcf"])
        .args(options)
        .arg(path)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn assert_macos_rss_under_limit(stderr: &str) {
    if cfg!(target_os = "macos") {
        let max_rss = stderr
            .lines()
            .find_map(|line| {
                let mut parts = line.split_whitespace();
                let bytes: u64 = parts.next()?.parse().ok()?;
                let rest: Vec<&str> = parts.collect();
                (rest == ["maximum", "resident", "set", "size"]).then_some(bytes)
            })
            .expect("missing macOS /usr/bin/time -l maximum resident set size");
        assert!(
            max_rss < 64 * 1024 * 1024,
            "macOS peak RSS exceeded 64 MiB: {max_rss} bytes"
        );
    }
}

#[test]
fn two_hundred_thousand_rows_stream_within_a_small_memory_limit() {
    let dir = TempDir::new("large").unwrap();
    let path = dir.path().join("two-hundred-k.vcf");
    let replies_owned = write_two_hundred_thousand_row_vcf(&path).unwrap();
    let replies: Vec<(u16, &str)> = replies_owned
        .iter()
        .map(|body| (200, body.as_str()))
        .collect();

    let ((status, row_count, stderr), calls) = scripted(&replies, |url| {
        let mut child = spawn_memory_bounded_vcf(url, &path, Stdio::null(), &SCRIPTED)?;
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        let mut count = 0usize;
        while stdout.read_line(&mut line)? > 0 {
            count += 1;
            line.clear();
        }
        let mut err = String::new();
        child.stderr.take().unwrap().read_to_string(&mut err)?;
        let status = child.wait()?;
        Ok((status, count, err))
    })
    .unwrap();

    assert_eq!(status.code(), Some(0), "200k VCF failed, stderr: {stderr}");
    assert_eq!(
        calls.len(),
        8,
        "expected 8 batch requests for 200 looked-up rows"
    );
    assert_eq!(row_count, 200_000, "all 200,000 rows must be emitted");
    let summary: Value = serde_json::from_str(stderr.lines().next().unwrap_or("")).unwrap();
    assert_eq!(
        summary,
        json!({
            "rows_read": 200_000,
            "alleles_looked_up": 200,
            "alleles_not_looked_up": 199_800,
            "alleles_refused": 0
        }),
        "200k summary mismatch"
    );
    assert_macos_rss_under_limit(&stderr);
}

/// Peak memory in use by a Linux process that is still running.
fn peak_bytes(pid: u32) -> u64 {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let peak = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .expect("a running process reports its peak");
    peak.trim_end_matches("kB").trim().parse::<u64>().unwrap() * 1024
}

#[test]
fn full_requests_keep_memory_in_use_small() {
    const ROWS: u64 = 60_000;
    let dir = TempDir::new("full-requests").unwrap();
    let path = dir.path().join("dense.vcf");
    let mut writer = io::BufWriter::new(fs::File::create(&path).unwrap());
    writer.write_all(GRCH38_HEADER.as_bytes()).unwrap();
    for row in 1..=ROWS {
        writeln!(writer, "chr1\t{row}\t.\tG\tT\t60\tPASS\t.\tGT\t0/1").unwrap();
    }
    writer.into_inner().unwrap();

    let service = |call: &Call| {
        let reply = if call.path == "/info" {
            json!({"version": "test", "limits": {"max_batch_size": 10_000}}).to_string()
        } else {
            let body: Value = serde_json::from_str(&call.body).unwrap();
            let rows = body["variants"].as_array().unwrap();
            batch_both(
                rows.iter()
                    .map(|v| default_ok(v.as_str().unwrap(), 1))
                    .collect(),
            )
        };
        (200, reply, Vec::new())
    };
    let ((status, stderr), calls) = serve(service, |url| {
        let mut child = if cfg!(target_os = "linux") {
            command()
                .args(["--url", url, "--json", "vcf"])
                .arg(&path)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?
        } else {
            spawn_memory_bounded_vcf(url, &path, Stdio::null(), &[])?
        };
        let mut read = 0;
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            read += 1;
            let row: Value = serde_json::from_str(&line?).map_err(io::Error::other)?;
            assert_eq!(row["row"], read, "each row once, in order");
            // The rows still to come don't fit in the pipe, so the command is still running.
            if cfg!(target_os = "linux") && read % 1_000 == 0 && read < ROWS {
                let peak = peak_bytes(child.id());
                assert!(peak < 64 * 1024 * 1024, "{peak} bytes in use by row {read}");
            }
        }
        assert_eq!(read, ROWS);
        let mut stderr = String::new();
        child.stderr.take().unwrap().read_to_string(&mut stderr)?;
        Ok((child.wait()?, stderr))
    })
    .unwrap();

    assert_eq!(status.code(), Some(0), "stderr: {stderr}");
    assert_macos_rss_under_limit(&stderr);
    // Three requests of 25, the question, then 1,000 at a time.
    assert_eq!(calls.len(), 3 + 1 + 60);
}

#[test]
fn two_hundred_thousand_rows_stream_from_stdin_within_memory_limit() {
    let dir = TempDir::new("large-stdin").unwrap();
    let path = dir.path().join("two-hundred-k.vcf");
    let replies_owned = write_two_hundred_thousand_row_vcf(&path).unwrap();
    let replies: Vec<(u16, &str)> = replies_owned
        .iter()
        .map(|body| (200, body.as_str()))
        .collect();

    let ((status, row_count, stderr), calls) = scripted(&replies, |url| {
        let mut child = spawn_memory_bounded_vcf(url, Path::new("-"), Stdio::piped(), &SCRIPTED)?;
        let mut child_stdin = child.stdin.take().unwrap();
        let feed_path = path.clone();
        let feeder = std::thread::spawn(move || -> io::Result<()> {
            let mut file = fs::File::open(feed_path)?;
            io::copy(&mut file, &mut child_stdin)?;
            Ok(())
        });
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        let mut count = 0usize;
        while stdout.read_line(&mut line)? > 0 {
            count += 1;
            line.clear();
        }
        let mut err = String::new();
        child.stderr.take().unwrap().read_to_string(&mut err)?;
        let status = child.wait()?;
        feeder
            .join()
            .map_err(|_| io::Error::other("stdin feeder thread panicked"))??;
        Ok((status, count, err))
    })
    .unwrap();

    assert_eq!(
        status.code(),
        Some(0),
        "200k stdin VCF failed, stderr: {stderr}"
    );
    assert_eq!(
        calls.len(),
        8,
        "expected 8 batch requests for 200 looked-up stdin rows"
    );
    assert_eq!(row_count, 200_000, "all 200,000 stdin rows must be emitted");
    let summary: Value = serde_json::from_str(stderr.lines().next().unwrap_or("")).unwrap();
    assert_eq!(
        summary,
        json!({
            "rows_read": 200_000,
            "alleles_looked_up": 200,
            "alleles_not_looked_up": 199_800,
            "alleles_refused": 0
        }),
        "200k stdin summary mismatch"
    );
    assert_macos_rss_under_limit(&stderr);
}

#[test]
fn row_service_fault_exits_four_and_offline_docs_include_vcf() {
    let dir = TempDir::new("fault").unwrap();
    let path = dir
        .write(
            "fault.vcf",
            format!("{GRCH38_HEADER}chr1\t10\t.\tG\tT,A\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let mut unfamiliar = default_ok("chr1|10|G|A", 2);
    unfamiliar["status"] = json!("deferred");
    for (row, code) in [
        (
            refusal_row("chr1|10|G|A", "timeout", "Backend timed out"),
            "timeout",
        ),
        (unfamiliar, "invalid_response"),
    ] {
        let reply = batch_both(json!([default_ok("chr1|10|G|T", 1), row]));
        let (out, calls) =
            run_vcf(&["--json", "vcf", path.to_str().unwrap()], &[(200, &reply)]).unwrap();
        assert_eq!(calls.len(), 1, "expected one request");
        assert_eq!(out.status.code(), Some(4), "{code} must exit 4");
        assert_eq!(
            json_lines(&out.stdout).unwrap().len(),
            1,
            "row with {code} must still be emitted"
        );
        assert!(
            String::from_utf8_lossy(&out.stdout).contains(code),
            "the row must say {code}"
        );
        let summary: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(summary["faults"], 1, "summary must count {code}");
    }

    let help = command().args(["vcf", "--help"]).output().unwrap();
    assert!(help.status.success(), "hgvs vcf --help failed");
    let help_text = String::from_utf8(help.stdout).unwrap();
    for needle in [
        "Usage: hgvs vcf",
        "--out-format",
        "--assembly",
        "--transcripts",
        "--fields",
        "'|'",
    ] {
        assert!(
            help_text.contains(needle),
            "vcf --help missing {needle}: {help_text}"
        );
    }
}

fn check_vcf_header_only_and_skipped(dir: &TempDir, out_dir: &TempDir) {
    let empty_vcf = dir.write("empty.vcf", GRCH38_HEADER.as_bytes()).unwrap();
    let (empty_out, calls) = run_vcf(
        &["vcf", empty_vcf.to_str().unwrap(), "--out-format", "vcf"],
        &[],
    )
    .unwrap();
    assert!(calls.is_empty(), "empty VCF must send zero requests");
    assert_eq!(empty_out.status.code(), Some(0), "empty VCF must exit 0");
    let empty_text = String::from_utf8(empty_out.stdout).unwrap();
    assert!(
        empty_text.contains("##INFO=<ID=HGVS_status,") && empty_text.contains("#CHROM\tPOS\t"),
        "empty VCF must still get its annotated header: {empty_text}"
    );

    let empty_dest = out_dir.path().join("empty-out.vcf");
    let (empty_file_out, calls) = run_vcf(
        &[
            "vcf",
            empty_vcf.to_str().unwrap(),
            "--out-format",
            "vcf",
            "-o",
            empty_dest.to_str().unwrap(),
        ],
        &[],
    )
    .unwrap();
    assert!(calls.is_empty(), "empty -o VCF must send zero requests");
    assert_eq!(
        empty_file_out.status.code(),
        Some(0),
        "empty -o VCF must exit 0"
    );
    let written = fs::read_to_string(&empty_dest).unwrap();
    assert_eq!(written, empty_text, "empty -o VCF must match stdout");

    let skipped_vcf = dir
        .write(
            "skipped.vcf",
            format!("{GRCH38_HEADER}chr1\t10\t.\tG\t*\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let (skip_out, calls) = run_vcf(
        &["vcf", skipped_vcf.to_str().unwrap(), "--out-format", "vcf"],
        &[],
    )
    .unwrap();
    assert!(calls.is_empty(), "skipped-only VCF must send zero requests");
    assert_eq!(
        skip_out.status.code(),
        Some(0),
        "skipped-only VCF must exit 0"
    );
    let skip_text = String::from_utf8(skip_out.stdout).unwrap();
    assert!(
        skip_text.contains("##INFO=<ID=HGVS_status,")
            && skip_text.contains("HGVS_status=not_looked_up"),
        "skipped-only VCF must get its header and row: {skip_text}"
    );
}

fn check_vcf_refused_connection_holds_header(vcf_one: &Path, out_dir: &TempDir) {
    // Nobody listens there, and the system never gives this port to a test server.
    let closed_url = "http://127.0.0.1:1";
    let out_refused = command()
        .args([
            "--url",
            closed_url,
            "--max-retries",
            "0",
            "vcf",
            vcf_one.to_str().unwrap(),
            "--out-format",
            "vcf",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        out_refused.status.code(),
        Some(4),
        "refused connection must exit 4"
    );
    assert!(
        out_refused.stdout.is_empty(),
        "refused connection must print no VCF header to stdout, got: {}",
        String::from_utf8_lossy(&out_refused.stdout)
    );

    let refused_file = out_dir.path().join("refused.vcf");
    let out_refused_file = command()
        .args([
            "--url",
            closed_url,
            "--max-retries",
            "0",
            "vcf",
            vcf_one.to_str().unwrap(),
            "--out-format",
            "vcf",
            "-o",
            refused_file.to_str().unwrap(),
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        out_refused_file.status.code(),
        Some(4),
        "refused connection with -o must exit 4"
    );
    assert!(
        out_refused_file.stdout.is_empty(),
        "refused connection with -o must leave stdout empty"
    );
    assert!(
        !refused_file.exists(),
        "refused connection with -o must leave no file"
    );
}

#[test]
fn vcf_format_holds_header_until_first_batch_succeeds_and_empty_keeps_header() {
    let dir = TempDir::new("vcf-hold-header").unwrap();
    let vcf_one = dir
        .write(
            "one.vcf",
            format!("{GRCH38_HEADER}chr1\t942934\t.\tG\tT\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let out_dir = TempDir::new("vcf-hold-out").unwrap();
    check_vcf_refused_connection_holds_header(&vcf_one, &out_dir);

    // 500 error and malformed reply -> stdout and -o both emit nothing.
    let err_500 = json!({"error": {"code": "internal_error", "message": "Boom"}}).to_string();
    for (label, status, body) in [
        ("500", 500u16, err_500.as_str()),
        ("malformed", 200u16, "not-json"),
    ] {
        let (out, calls) = run_vcf(
            &[
                "--max-retries",
                "0",
                "vcf",
                vcf_one.to_str().unwrap(),
                "--out-format",
                "vcf",
            ],
            &[(status, body)],
        )
        .unwrap();
        assert_eq!(calls.len(), 1, "{label} expected one request");
        assert_eq!(out.status.code(), Some(4), "{label} must exit 4");
        assert!(
            out.stdout.is_empty(),
            "{label} must print no VCF header to stdout, got: {}",
            String::from_utf8_lossy(&out.stdout)
        );

        let dest = out_dir.path().join(format!("{label}.vcf"));
        let (file_out, calls) = run_vcf(
            &[
                "--max-retries",
                "0",
                "vcf",
                vcf_one.to_str().unwrap(),
                "--out-format",
                "vcf",
                "-o",
                dest.to_str().unwrap(),
            ],
            &[(status, body)],
        )
        .unwrap();
        assert_eq!(calls.len(), 1, "{label} -o expected one request");
        assert_eq!(file_out.status.code(), Some(4), "{label} -o must exit 4");
        assert!(
            file_out.stdout.is_empty(),
            "{label} -o must leave stdout empty"
        );
        assert!(!dest.exists(), "{label} -o must leave no output file");
    }
    let leftovers: Vec<_> = fs::read_dir(out_dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(
        leftovers.is_empty(),
        "failed -o runs left temp files: {leftovers:?}"
    );

    check_vcf_header_only_and_skipped(&dir, &out_dir);
}

#[test]
fn closed_stderr_summary_write_does_not_fail_vcf_output_file() {
    let dir = TempDir::new("vcf-closed-stderr").unwrap();
    let in_vcf = dir
        .write(
            "in.vcf",
            format!("{GRCH38_HEADER}chr1\t10\t.\tG\tT\t.\tPASS\t.\n").as_bytes(),
        )
        .unwrap();
    let out_vcf = dir.path().join("out.vcf");
    let mut child = command()
        .args([
            "vcf",
            in_vcf.to_str().unwrap(),
            "--no-lookup",
            "--out-format",
            "vcf",
            "-o",
            out_vcf.to_str().unwrap(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stderr.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "closed stderr while writing summary must not fail committed -o file"
    );
    assert!(
        fs::read_to_string(&out_vcf)
            .unwrap()
            .contains("chr1\t10\t.\tG\tT\t"),
        "committed output file must be intact"
    );

    // A row fault with closed stderr must keep exit 4 (neither 0 nor 5), both to -o and stdout.
    let fault_reply = batch_both(json!([refusal_row(
        "chr1|10|G|T",
        "timeout",
        "Backend timed out"
    )]));
    let out_ndjson = dir.path().join("fault.ndjson");
    for extra in [&[][..], &["-o", out_ndjson.to_str().unwrap()][..]] {
        let (code, _) = scripted(&[(200, &fault_reply)], |url| {
            let mut child = command()
                .args(["--url", url, "--json", "vcf", in_vcf.to_str().unwrap()])
                .args(extra)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            drop(child.stderr.take());
            Ok(child.wait_with_output()?.status.code())
        })
        .unwrap();
        assert_eq!(
            code,
            Some(4),
            "closed stderr during summary must preserve exit 4 for {extra:?}"
        );
    }
    assert!(
        fs::read_to_string(&out_ndjson)
            .unwrap()
            .contains("\"timeout\""),
        "committed fault output file must be intact"
    );
}

#[test]
fn crlf_last_sample_and_saved_bytes_survive_a_long_unicode_path() {
    let dir = TempDir::new("paths").unwrap();
    let mut folder = dir.path().to_owned();
    for _ in 0..12 {
        folder.push("Größe 日本 supplementary");
    }
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("résumé 一.vcf");
    let saved = folder.join("résumé 二.vcf");
    let text = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tlast\nchr7\t100000001\t.\tA\tT\t.\tPASS\t.\tGT\t0/1\n";
    fs::write(&path, text.replace('\n', "\r\n")).unwrap();
    fs::write(&saved, "previous").unwrap();
    let result = command()
        .args([
            "vcf",
            "--no-lookup",
            "--out-format",
            "vcf",
            "--sample",
            "last",
            "--filter",
            "genotype = het",
        ])
        .arg(&path)
        .arg("-o")
        .arg(&saved)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let expected = text.replace("#CHROM", "##INFO=<ID=HGVS_matched,Number=A,Type=Integer,Description=\"1 if the allele meets the hgvs filter, 0 if not, '.' if a value the filter needs is missing\">\n#CHROM")
        .replace("PASS\t.\tGT", "PASS\tHGVS_matched=1\tGT");
    assert_eq!(fs::read(&saved).unwrap(), expected.as_bytes());
}

#[cfg(windows)]
#[test]
fn refuse_device_names_instead_of_discarding_data() {
    for name in ["nul", "NUL.vcf", "COM1.txt", "out.vcf:stream"] {
        let dir = TempDir::new("devices").unwrap();
        let input = dir.write("input.vcf", GRCH38_HEADER.as_bytes()).unwrap();
        let out = command()
            .args(["vcf", "--no-lookup", "--out-format", "vcf"])
            .arg(input)
            .arg("-o")
            .arg(dir.path().join(name))
            .output()
            .unwrap();
        assert!(!out.status.success(), "{name}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("Windows"), "{name}: {error}");
    }
}

#[test]
fn why_finds_each_allele_and_names_nearby_variants() -> Result<(), Box<dyn std::error::Error>> {
    let text = format!(
        "{GRCH38_HEADER}chr1\t1000\t.\tA\tT,C\t30\tPASS\t.\tGT\t0/1\nchr1\t1000\t.\tG\tA\t.\tPASS\t.\tGT\t1/1\nchr1\t1011\t.\tT\tA\t60\tPASS\t.\tGT\t0/1\n"
    );
    let dir = TempDir::new("why")?;
    let path = dir.write("sample.vcf.gz", &gzip_bytes(text.as_bytes())?)?;
    let args = [
        "--why",
        "1:1,000",
        "--filter",
        "genotype != ref and quality >= 25",
        "--json",
    ];
    let out = command().arg("vcf").arg(&path).args(args).output()?;
    assert!(out.status.success(), "{:?}", out);
    let (pipe, calls) = run_vcf_stdin(&[&["vcf", "-"][..], &args].concat(), text.as_bytes(), &[])?;
    assert_eq!(out.stdout, pipe.stdout);
    assert!(calls.is_empty(), "local questions stay local");
    let mut sites = json!([
        {"row":1,"chromosome":"chr1","position":1000,"reference":"A","alternate":"T"},
        {"row":1,"chromosome":"chr1","position":1000,"reference":"A","alternate":"C"},
        {"row":2,"chromosome":"chr1","position":1000,"reference":"G","alternate":"A"}
    ]);
    let near = command()
        .arg("vcf")
        .arg(&path)
        .args(["--why", "chr1:990 G>T", "--json"])
        .output()?;
    assert_eq!(
        serde_json::from_slice::<Value>(&near.stdout)?,
        json!({"asked":"chr1:990 G>T","variants":[],"near":sites})
    );
    for i in 0..3 {
        sites[i]["answer"] = json!(if i == 0 { "listed" } else { "hidden" });
        sites[i]["conditions"] = match i {
            0 => json!([]),
            1 => json!([{"text":"genotype != ref","value":"ref","why":"fails"}]),
            _ => json!([{"text":"quality >= 25","value":"","why":"missing"}]),
        };
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout)?,
        json!({"asked":"1:1,000","variants":sites,"near":[]})
    );
    for (asked, options, line) in [
        ("chr1:1000 a>t", vec![], "Row 1, chr1:1000 A>T, is listed."),
        (
            "3",
            vec!["--filter", "quality < 40"],
            "Row 3, chr1:1011 T>A, is hidden by one condition: quality < 40. It has 60.",
        ),
        ("9,999", vec![], "The file has 3 rows."),
        ("2:1000", vec![], "The file doesn't have 2:1000."),
        (
            "3",
            vec!["--filter", "gene = BRAF", "--no-lookup"],
            "Row 3, chr1:1011 T>A, waits for a look-up: gene = BRAF.",
        ),
    ] {
        let out = command()
            .arg("vcf")
            .arg(&path)
            .args(["--why", asked])
            .args(options)
            .output()?;
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8(out.stdout)?.trim(), line);
    }
    for bad in ["1:xx", "1:2 A>Q", "1:1,00", "0", "1:12 A>", "1:12 A>T C"] {
        let out = command()
            .arg("vcf")
            .arg(&path)
            .args(["--why", bad])
            .output()?;
        assert_eq!(out.status.code(), Some(2), "{bad}");
        assert!(
            String::from_utf8(out.stderr)?.contains("row number"),
            "{bad}"
        );
    }
    Ok(())
}

#[test]
fn why_finds_a_gene_after_lookup() -> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{GRCH38_HEADER}chr1\t942934\t.\tG\tT\t30\tPASS\t.\tGT\t0/1\n");
    let reply = batch_both(json!([default_ok("chr1|942934|G|T", 1)]));
    let (out, calls) = run_vcf_stdin(
        &["vcf", "-", "--why", "BRAF", "--filter", "quality > 90"],
        text.as_bytes(),
        &[(200, &reply)],
    )?;
    assert!(out.status.success(), "{out:?}");
    assert_no_vcf_leaks(&calls, &["SECRET_SAMPLE", "BRAF"]);
    assert_eq!(
        String::from_utf8(out.stdout)?.trim(),
        "Row 1, chr1:942934 G>T, is hidden by one condition: quality > 90. It has 30."
    );
    Ok(())
}

#[test]
fn why_a_place_does_not_send_neighbors() -> Result<(), Box<dyn std::error::Error>> {
    let text = format!(
        "{GRCH38_HEADER}chr1\t942933\t.\tC\tA\t10\tPASS\t.\tGT\t0/1\nchr1\t942934\t.\tG\tT\t30\tPASS\t.\tGT\t0/1\n"
    );
    let reply = batch_both(json!([default_ok("chr1|942934|G|T", 1)]));
    let (out, calls) = run_vcf_stdin(
        &["vcf", "-", "--why", "1:942934", "--filter", "gene = TP53"],
        text.as_bytes(),
        &[(200, &reply)],
    )?;
    assert_no_vcf_leaks(&calls, &["942933", "SECRET_SAMPLE", "TP53"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout)?.trim(),
        "Row 2, chr1:942934 G>T, is hidden by one condition: gene = TP53. It has BRAF."
    );
    Ok(())
}

#[test]
fn why_matches_changed_bases_across_padding_but_keeps_the_file_spelling()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!(
        "{GRCH38_HEADER}chr1\t88\t.\tCCCCCCCCCCCCAG\tCCCCCCCCCCCCAT,CCCCCCCCCCCCTG\t30\tPASS\t.\tGT\t0/2\nchr1\t99\t.\tGAC\tGC\t60\tPASS\t.\tGT\t0/1\n"
    );
    for (query, expected) in [
        (
            "1:100 a>t",
            "Row 1, chr1:88 CCCCCCCCCCCCAG>CCCCCCCCCCCCTG, is listed.",
        ),
        ("1:99 GA>G", "Row 2, chr1:99 GAC>GC, is listed."),
        (
            "1:99 GT>G",
            "The file doesn't have 1:99 GT>G.\nNearby:\n  Row 2, chr1:99 GAC>GC.",
        ),
    ] {
        let (out, _) = run_vcf_stdin(&["vcf", "-", "--why", query], text.as_bytes(), &[])?;
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8(out.stdout)?.trim(), expected);
    }
    Ok(())
}

#[test]
fn why_a_known_gene_survives_a_skipped_frequency_lookup() -> Result<(), Box<dyn std::error::Error>>
{
    let text = format!("{GRCH38_HEADER}chr1\t942934\t.\tG\tT\t30\tPASS\t.\tGT\t0/1\n");
    let reply = batch_both(json!([default_ok("chr1|942934|G|T", 1)]));
    let (out, _) = run_vcf_stdin(
        &[
            "vcf",
            "-",
            "--json",
            "--why",
            "BRAF",
            "--filter",
            "quality > 90 and gnomad_max_af < 0.01",
        ],
        text.as_bytes(),
        &[(200, &reply)],
    )?;
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout)?["variants"],
        json!([{"row":1,"chromosome":"chr1","position":942934,"reference":"G","alternate":"T",
        "answer":"hidden","conditions":[
            {"text":"quality > 90","value":"30","why":"fails"},
            {"text":"gnomad_max_af < 0.01","value":"","why":"waits"}
        ]}])
    );
    Ok(())
}

#[test]
fn why_json_warns_of_unknown_genes_and_counts_matches_beyond_ten()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!(
        "{GRCH38_HEADER}{}chr1\t942935\t.\tG\t<DEL>\t30\tPASS\t.\tGT\t0/1\n",
        "chr1\t942934\t.\tG\tT\t30\tPASS\t.\tGT\t0/1\n".repeat(12)
    );
    let reply = batch_both(json!([default_ok("chr1|942934|G|T", 1)]));
    let (out, _) = run_vcf_stdin(
        &["vcf", "-", "--json", "--why", "BRAF"],
        text.as_bytes(),
        &[(200, &reply)],
    )?;
    assert!(out.status.success(), "{out:?}");
    let data = serde_json::from_slice::<Value>(&out.stdout)?;
    assert_eq!(data["variants"][9]["row"], 10);
    assert_eq!(data["variants"][10], Value::Null);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr)?,
        json!({"more":2,"incomplete":true})
    );
    Ok(())
}

#[test]
fn why_skips_unasked_lookups_only_in_text() -> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{GRCH38_HEADER}chr7\t140753336\t.\tA\tG\t30\tPASS\t.\tGT\t0/0\n");
    let ask = |filter: &str, extra: &[&str]| -> Result<String, Box<dyn std::error::Error>> {
        let args = [&["vcf", "-", "--why", "1", "--filter", filter][..], extra].concat();
        let (out, calls) = run_vcf_stdin(&args, text.as_bytes(), &[])?;
        assert!(calls.is_empty());
        assert!(out.status.success(), "{out:?}");
        Ok(String::from_utf8(out.stdout)?)
    };
    let gene = "gene = BRAF";
    let json: Value = serde_json::from_str(&ask(gene, &["--json"])?)?;
    assert_eq!(
        json["variants"][0]["conditions"],
        json!([
            {"text":gene,"why":"waits","value":""},
            {"text":"carried by the sample","why":"fails","value":"ref"}
        ])
    );
    assert_eq!(
        ask(gene, &[])?,
        "Row 1, chr7:140753336 A>G, is hidden because the sample doesn't carry it.\n"
    );
    assert_eq!(
        ask("quality > 40 and gene = BRAF", &["--no-lookup"])?,
        "Row 1, chr7:140753336 A>G, is hidden by 2 conditions:\n  quality > 40. It has 30.\n  carried by the sample. It has ref.\n"
    );
    Ok(())
}

#[test]
fn why_lists_nearby_alleles_once_under_one_heading() -> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{GRCH38_HEADER}chr7\t12\t.\tA\tG,C\t30\tPASS\t.\tGT\t0/1\n");
    for (asked, expected) in [
        (
            "7:13",
            "The file doesn't have 7:13.\nNearby:\n  Row 1, chr7:12 A>G.\n  Row 1, chr7:12 A>C.\n",
        ),
        ("99", "The file has 1 row.\n"),
    ] {
        let (out, _) = run_vcf_stdin(&["vcf", "-", "--why", asked], text.as_bytes(), &[])?;
        assert_eq!(String::from_utf8(out.stdout)?, expected);
    }
    Ok(())
}
