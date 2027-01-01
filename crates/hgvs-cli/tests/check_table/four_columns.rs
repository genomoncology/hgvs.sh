//! Tables with only chromosome, position, Ref and Alt columns.
//! The replies in `four_columns.json` are a real service's.

use super::{
    Reply, ask,
    book::{cells, parts, rows as xlsx_rows, simple, text_of, unzipped, zipped},
    command, recording, refused, rows, sent, text,
};
use hgvs_loopback::{Call, serve};
use hgvs_sh::table::Sheet;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

static FOUR_RECORDED: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("four_columns.json")).unwrap());

/// Real service replies recorded in `four_columns.json`. Any unrecorded name panics immediately.
fn service(call: &Call) -> Reply {
    if call.path == "/info" {
        return (200, FOUR_RECORDED["info"].to_string(), Vec::new());
    }
    let asked: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let kind = recording(&call.path, &asked);
    let mut reply = FOUR_RECORDED[kind].clone();
    let known = reply["results"].as_array().unwrap().clone();
    let answer = |name: &Value| {
        known
            .iter()
            .find(|row| row["input"] == *name)
            .unwrap_or_else(|| panic!("{name} isn't recorded in four_columns.json ({kind})"))
            .clone()
    };
    let variants = asked["variants"].as_array().unwrap().iter();
    reply["results"] = variants.map(answer).collect();
    (200, reply.to_string(), Vec::new())
}

/// Variants sent in the primary `/search` request (excluding OtherBuild follow-ups).
fn primary_sent(calls: &[Call]) -> Vec<String> {
    let call = calls
        .iter()
        .find(|call| call.path == "/search")
        .expect("no /search call");
    let body: Value = serde_json::from_str(&call.body).unwrap();
    serde_json::from_value(body["variants"].clone()).unwrap()
}

#[test]
fn four_columns_alone_send_address_and_match_genomic_hgvs() {
    let four = b"CHROM\tPOS\tREF\tALT\n7\t140753336\tA\tT\n";
    let hgvs = b"Variant\nchr7:g.140753336A>T\n";
    let (out, calls) = ask(service, &["-"], four);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(primary_sent(&calls), ["7-140753336-A-T"]);
    assert!(
        text(&out.stderr).contains(
            "Genomic address: 'CHROM' (1). Genomic address: 'POS' (2). Genomic address: 'REF' (3). Genomic address: 'ALT' (4)."
        ),
        "stderr was: {}",
        text(&out.stderr)
    );
    let (explicit_out, explicit_calls) = ask(service, &["--assembly", "GRCh38", "-"], four);
    assert_eq!(
        explicit_out.status.code(),
        Some(0),
        "{}",
        text(&explicit_out.stderr)
    );
    assert_eq!(sent(&explicit_calls), ["7-140753336-A-T"]);
    let (ref_out, _) = ask(service, &["-"], hgvs);
    assert_eq!(ref_out.status.code(), Some(0), "{}", text(&ref_out.stderr));
    let got = &rows(&out, '\t')[0];
    let want = &rows(&ref_out, '\t')[0];
    for col in hgvs_sh::table::HEADINGS {
        if col == "hgvs_read_as" {
            assert_eq!(got[col], "7|140753336|A|T");
        } else {
            assert_eq!(got[col], want[col], "column {col}");
        }
    }
    assert_eq!(got["hgvs_status"], "ok");
    assert_eq!(got["hgvs_c"], "NM_004333.6:c.1799T>A");
}

#[test]
fn strict_headings_chr_prefix_gene_and_non_competing_neighbors_work() {
    let accepted: &[&[u8]] = &[
        b"CHROM\tPOS\tREF\tALT\nchr7\t140753336\ta\tt\n",
        b"#CHROM\tPOS\tID\tREF\tALT\n7\t140753336\t.\tA\tT\n",
        b"Gene\tCHROM\tPOS\tREF\tALT\nBRAF\t7\t140753336\tA\tT\n",
        b"Chr\tStart\tEnd\tRef\tAlt\nchr7\t140753336\t140753336\tA\tT\n",
        b"chrom\tchromStart\tchromEnd\tref\talt\nchr7\t140753336\t140753336\tA\tT\n",
        b"Chr\tChr_Start\tChr_End\tRef\tAlt\n7\t140753336\t140753336\tA\tT\n",
        b"Chromosome\tStart_Position\tEnd_Position\tReference_Allele\tAlternate_Allele\tCytoband\n7\t140753336\t140753336\tA\tT\t7q34\n",
        b"CHROM\tPOS\tcDNA_position\tStart_Date\tChr_Band\tREF\tALT\n7\t140753336\t1799\t2026-01-01\t7q34\tA\tT\n",
        b"CHROM\tPOS\tREF\tALT\tEffect_allele\tEffect allele\n7\t140753336\tA\tT\tT\tT\n",
        b"CHROM\tPos_hg38\tREF\tALT\n7\t140753336\tA\tT\n",
        b"CHROM\tPosition GRCh38\tREF\tALT\n7\t140753336\tA\tT\n",
        b"CHROM\tPOS (hg38)\tREF\tALT\n7\t140753336\tA\tT\n",
    ];
    for &typed in accepted {
        let (out, calls) = ask(service, &["-"], typed);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}: {}",
            text(typed),
            text(&out.stderr)
        );
        assert_eq!(primary_sent(&calls), ["7-140753336-A-T"], "{}", text(typed));
        let got = &rows(&out, '\t')[0];
        assert_eq!(got["hgvs_status"], "ok", "{got:?}");
        assert_eq!(got["hgvs_c"], "NM_004333.6:c.1799T>A");
    }

    // A disagreeing Gene column is compared as beside a DNA column.
    let wrong_gene = b"Gene\tCHROM\tPOS\tREF\tALT\nKRAS\t7\t140753336\tA\tT\n";
    let (out, calls) = ask(service, &["-"], wrong_gene);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(primary_sent(&calls), ["7-140753336-A-T"]);
    let got = &rows(&out, '\t')[0];
    assert_eq!(got["hgvs_status"], "check", "{got:?}");
    assert!(
        got["hgvs_note"].contains("KRAS") && got["hgvs_note"].contains("BRAF"),
        "{got:?}"
    );
}

#[test]
fn tables_that_main_reads_are_untouched() {
    // A table with a DNA column keeps empty rows as no_variant, even with POS (hg19).
    for mixed in [
        "Gene\tcDNA\tCHROM\tPOS\tREF\tALT\nBRAF\tNM_004333.6:c.1799T>A\t7\t140753336\tA\tT\nBRAF\t\t7\t140753336\tA\tT\n",
        "Gene\tcDNA\tCHROM\tPOS (hg19)\tREF\tALT\nBRAF\tNM_004333.6:c.1799T>A\t7\t140453136\tA\tT\nBRAF\t\t7\t140453136\tA\tT\n",
    ] {
        let (out, calls) = ask(service, &["-"], mixed.as_bytes());
        assert_eq!(out.status.code(), Some(0), "{mixed}: {}", text(&out.stderr));
        assert_eq!(primary_sent(&calls), ["NM_004333.6:c.1799T>A"]);
        let got = rows(&out, '\t');
        assert_eq!(got[0]["hgvs_status"], "ok", "{got:?}");
        assert_eq!(got[1]["hgvs_status"], "no_variant", "{got:?}");
    }

    // A table with a protein column stays on the protein column as on main.
    let with_protein = b"Gene\tCHROM\tPOS\tREF\tALT\tProtein\nBRAF\t7\t140753336\tA\tT\tV600E\n";
    let (out_p, calls_p) = ask(service, &["-"], with_protein);
    assert_eq!(out_p.status.code(), Some(0), "{}", text(&out_p.stderr));
    assert_eq!(sent(&calls_p), ["BRAF p.V600E"]);
    assert_eq!(rows(&out_p, '\t')[0]["hgvs_status"], "check");

    // A table with an rs column keeps `.` rows as no_variant as on main.
    let with_rs =
        b"CHROM\tPOS\tREF\tALT\trsID\n7\t140753336\tA\tT\trs113488022\n7\t140753336\tA\tT\t.\n";
    let (out_rs, calls_rs) = ask(service, &["-"], with_rs);
    assert_eq!(out_rs.status.code(), Some(0), "{}", text(&out_rs.stderr));
    assert_eq!(primary_sent(&calls_rs), ["7-140753336-A-T rs113488022"]);
    let got_rs = rows(&out_rs, '\t');
    assert_eq!(got_rs[0]["hgvs_status"], "ok", "{got_rs:?}");
    assert_eq!(got_rs[1]["hgvs_status"], "no_variant", "{got_rs:?}");

    // Existing DNA column `Variant\nMT-3243-A-G` stays `check` without --assembly.
    let (out_printed, _) = ask(service, &["-"], b"Variant\nMT-3243-A-G\n");
    assert_eq!(rows(&out_printed, '\t')[0]["hgvs_status"], "check");

    // Naming --dna-column or --protein-column stops four-column fallback.
    let four = b"CHROM\tPOS\tREF\tALT\n7\t140753336\tA\tT\n";
    assert!(refused(&["--dna-column", "POS", "-"], four).contains("no column with DNA"));
    assert!(refused(&["--protein-column", "ALT", "-"], four).contains("no column with DNA"));
}

#[test]
fn careful_invalid_cells_and_non_variant_rows_work() {
    let bad_rows: &[(&str, &str, &str, &str, &str, &str)] = &[
        ("7", "140753336", "-", "T", "'REF'", "'-'"),
        ("7", "140753336", "A", "-", "'ALT'", "'-'"),
        ("7", "140753336", "A", "T,G", "'ALT'", "'T,G'"),
        ("7", "140753336", "N", "T", "'REF'", "'N'"),
        ("7", "140753336", "A", "N", "'ALT'", "'N'"),
        ("7", "140753336", "A", "*", "'ALT'", "'*'"),
        ("7", "140753336", "A", "<DEL>", "'ALT'", "'<DEL>'"),
        ("7", "140753336", "A", "", "'ALT'", "is empty"),
        ("7", "140753336", ".", "T", "'REF'", "'.'"),
        ("7", "140,753,336", "A", "T", "'POS'", "'140,753,336'"),
        ("7", "140753336.0", "A", "T", "'POS'", "'140753336.0'"),
        ("7", "0", "A", "T", "'POS'", "'0'"),
        ("7", "1000000000", "A", "T", "'POS'", "'1000000000'"),
        ("23", "140753336", "A", "T", "'CHROM'", "'23'"),
        ("Un", "140753336", "A", "T", "'CHROM'", "'Un'"),
        (
            "chr1_random",
            "140753336",
            "A",
            "T",
            "'CHROM'",
            "'chr1_random'",
        ),
        ("chrchr7", "140753336", "A", "T", "'CHROM'", "'chrchr7'"),
        ("chrchrM", "3243", "A", "G", "'CHROM'", "'chrchrM'"),
    ];
    let mut tsv = String::from("CHROM\tPOS\tREF\tALT\tNotes\n7\t140753336\tA\tT\tvalid\n");
    for &(chr, pos, before, after, _, _) in bad_rows {
        tsv.push_str(&format!("{chr}\t{pos}\t{before}\t{after}\tbad\n"));
    }
    tsv.push_str("\t\t\t\tempty\n");
    tsv.push_str("CHROM\tPOS\tREF\tALT\tNotes\n");
    tsv.push_str("chrom\tpos\tref\talt\tnotes\n");
    tsv.push_str("Pathogenic variants\t\t\t\t\n");

    let (out, calls) = ask(service, &["--assembly", "GRCh38", "-"], tsv.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(sent(&calls), ["7-140753336-A-T"]);
    let got = rows(&out, '\t');
    assert_eq!(got[0]["hgvs_status"], "ok");
    for (i, &(chr, pos, before, after, want_col, want_val)) in bad_rows.iter().enumerate() {
        let row = &got[i + 1];
        assert_eq!(
            row["hgvs_status"], "not_read",
            "row {chr} {pos} {before} {after}: {row:?}"
        );
        assert!(
            row["hgvs_note"].contains(want_col) && row["hgvs_note"].contains(want_val),
            "row {chr} {pos} {before} {after} note was {:?}",
            row["hgvs_note"]
        );
    }
    let tail = bad_rows.len() + 1;
    for offset in 0..4 {
        assert_eq!(got[tail + offset]["hgvs_status"], "no_variant");
    }

    // Metadata lines starting with `##` do not count toward the 50-row header scan.
    let mut vcf_like = String::new();
    for i in 1..=60 {
        vcf_like.push_str(&format!("##contig=<ID=chr{i}>\n"));
    }
    vcf_like.push_str("#CHROM\tPOS\tID\tREF\tALT\n7\t140753336\t.\tA\tT\n");
    let (out_vcf, calls_vcf) = ask(service, &["--assembly", "GRCh38", "-"], vcf_like.as_bytes());
    assert_eq!(out_vcf.status.code(), Some(0), "{}", text(&out_vcf.stderr));
    assert_eq!(sent(&calls_vcf), ["7-140753336-A-T"]);
    assert!(text(&out_vcf.stdout).contains("\tok\t"));
}

#[test]
fn mitochondrial_rows_match_dna_cells_on_both_builds() {
    let mt = b"CHROM\tPOS\tREF\tALT\nMT\t3243\tA\tG\nM\t3243\tA\tG\nchrM\t3243\tA\tG\n";
    let hgvs_mt = b"Variant\nchrM:3243A>G\n";
    let (out_mt, calls_mt) = ask(service, &["-"], mt);
    let (out_ref, _) = ask(service, &["-"], hgvs_mt);
    assert_eq!(out_mt.status.code(), Some(0), "{}", text(&out_mt.stderr));
    assert_eq!(sent(&calls_mt), ["MT-3243-A-G", "chrM:3243:A:G"]);
    let want = &rows(&out_ref, '\t')[0];
    for row in rows(&out_mt, '\t') {
        assert_eq!(row["hgvs_status"], "ok", "{row:?}");
        assert_eq!(row["hgvs_g"], want["hgvs_g"]);
    }

    // On GRCh37, chrM matches chrM:3243A>G (`not_read` with the GRCh37 chrM warning), while MT is `ok`.
    let chrm_only = b"CHROM\tPOS\tREF\tALT\nchrM\t3243\tA\tG\n";
    let (out_only, calls_only) = ask(service, &["--assembly", "GRCh37", "-"], chrm_only);
    let (out_37_ref, _) = ask(service, &["--assembly", "GRCh37", "-"], hgvs_mt);
    assert_eq!(
        out_only.status.code(),
        Some(0),
        "{}",
        text(&out_only.stderr)
    );
    assert_eq!(sent(&calls_only), ["chrM:3243:A:G"]);
    let got_only = &rows(&out_only, '\t')[0];
    let want_37_chrm = &rows(&out_37_ref, '\t')[0];
    assert_eq!(got_only["hgvs_status"], want_37_chrm["hgvs_status"]);
    assert_eq!(got_only["hgvs_note"], want_37_chrm["hgvs_note"]);

    let mt_37 = b"CHROM\tPOS\tREF\tALT\nMT\t3243\tA\tG\n";
    let (out_37_mt, calls_37_mt) = ask(service, &["--assembly", "GRCh37", "-"], mt_37);
    assert_eq!(
        out_37_mt.status.code(),
        Some(0),
        "{}",
        text(&out_37_mt.stderr)
    );
    assert_eq!(sent(&calls_37_mt), ["MT-3243-A-G"]);
    assert_eq!(rows(&out_37_mt, '\t')[0]["hgvs_status"], "ok");
}

#[test]
fn wrong_ref_build_guards_and_competing_columns_work() {
    let wrong_ref = b"CHROM\tPOS\tREF\tALT\n7\t140753336\tT\tA\n";
    let (out_bad, calls_bad) = ask(
        service,
        &["--assembly", "GRCh38", "--fail-on-item-error", "-"],
        wrong_ref,
    );
    assert_eq!(out_bad.status.code(), Some(1), "{}", text(&out_bad.stderr));
    assert_eq!(primary_sent(&calls_bad), ["7-140753336-T-A"]);
    let got_bad = &rows(&out_bad, '\t')[0];
    assert_eq!(got_bad["hgvs_status"], "not_read", "{got_bad:?}");
    assert!(
        got_bad["hgvs_note"].contains("The reference here is A"),
        "{got_bad:?}"
    );
    let many_wrong = "\
        CHROM\tPOS\tREF\tALT\n\
        7\t140753336\tT\tA\n\
        7\t140753336\tT\tA\n\
        7\t140753336\tT\tA\n\
        7\t140753336\tA\tT\n";
    let (out_many, _) = ask(
        service,
        &["--assembly", "GRCh38", "-"],
        many_wrong.as_bytes(),
    );
    assert_eq!(
        out_many.status.code(),
        Some(1),
        "{}",
        text(&out_many.stderr)
    );
    assert!(
        text(&out_many.stderr).contains("3 of 4 variants don't fit GRCh38"),
        "{}",
        text(&out_many.stderr)
    );

    // Fits both builds without --assembly -> check; with --assembly or POS (hg38) -> ok.
    let both = b"CHROM\tPOS\tREF\tALT\n9\t5073770\tG\tT\n";
    assert_eq!(
        rows(&ask(service, &["-"], both).0, '\t')[0]["hgvs_status"],
        "check"
    );
    assert_eq!(
        rows(&ask(service, &["--assembly", "GRCh38", "-"], both).0, '\t')[0]["hgvs_status"],
        "ok"
    );
    let hg38_col = b"CHROM\tPOS (hg38)\tREF\tALT\n9\t5073770\tG\tT\n";
    assert_eq!(
        rows(&ask(service, &["-"], hg38_col).0, '\t')[0]["hgvs_status"],
        "ok"
    );

    // Heading, title, or merged heading naming the other build stops with the g. refusal.
    let hg19_col = b"CHROM\tPOS (hg19)\tREF\tALT\n7\t140453136\tA\tT\n";
    let err = refused(&["-"], hg19_col);
    assert!(
        err.contains("GRCh37") && err.contains("--assembly GRCh37"),
        "{err}"
    );
    let (out_37, calls_37) = ask(service, &["--assembly", "GRCh37", "-"], hg19_col);
    assert_eq!(out_37.status.code(), Some(0), "{}", text(&out_37.stderr));
    assert_eq!(sent(&calls_37), ["7-140453136-A-T"]);
    assert_eq!(rows(&out_37, '\t')[0]["hgvs_status"], "ok");
    assert!(
        refused(
            &["-"],
            b"Cohort (hg19)\nCHROM\tPOS\tREF\tALT\n7\t140453136\tA\tT\n"
        )
        .contains("GRCh37")
    );
    assert!(
        refused(
            &["-"],
            b"\thg19\t\t\t\nGene\tCHROM\tPOS\tREF\tALT\nBRAF\t7\t140453136\tA\tT\n"
        )
        .contains("GRCh37")
    );

    // Competing columns stop and name both columns, even if one of the two is empty.
    for competing in [
        b"CHROM\tPos_hg19\tPos_hg38\tREF\tALT\n7\t140453136\t140753336\tA\tT\n".as_slice(),
        b"CHROM\tPos_hg19\tPos_hg38\tREF\tALT\n7\t140453136\t\tA\tT\n",
        b"CHROM\tPos_hg19\tPos_hg38\tREF\tALT\n7\t\t140753336\tA\tT\n",
    ] {
        let err = refused(&["-"], competing);
        assert!(
            err.contains("Pos_hg19") && err.contains("Pos_hg38") && err.contains("compete"),
            "{}: {err}",
            text(competing)
        );
    }
}

#[test]
fn four_columns_work_in_csv_jsonl_and_dry_run() {
    let dir = std::env::temp_dir().join(format!("hgvs-four-csv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let csv = b"CHROM,POS,REF,ALT\n7,140753336,A,T\n7,\"140,753,336\",A,T\n";
    let (out_csv, calls_csv) = ask(service, &["--assembly", "GRCh38", "-"], csv);
    assert_eq!(out_csv.status.code(), Some(0), "{}", text(&out_csv.stderr));
    assert_eq!(sent(&calls_csv), ["7-140753336-A-T"]);
    let sheet = Sheet::read(out_csv.stdout, b',').unwrap();
    assert_eq!(sheet.row(1)[4], "ok");
    assert_eq!(sheet.row(1)[10], "NC_000007.14:g.140753336A>T");
    assert_eq!(sheet.row(2)[4], "not_read");
    assert!(sheet.row(2)[5].contains("140,753,336"));

    // Dry-run names the four columns and shows the address without sending.
    let (dry, dry_calls) = ask(service, &["--dry-run", "-"], csv);
    assert_eq!(dry.status.code(), Some(0), "{}", text(&dry.stderr));
    assert!(dry_calls.is_empty());
    assert!(text(&dry.stdout).contains("7-140753336-A-T"));
    assert!(
        text(&dry.stderr).contains(
            "Genomic address: 'CHROM' (1). Genomic address: 'POS' (2). Genomic address: 'REF' (3). Genomic address: 'ALT' (4)."
        ),
        "{}",
        text(&dry.stderr)
    );

    let jsonl_in = dir.join("four.jsonl");
    let jsonl = format!(
        "{}\n{}\n{}\n",
        json!({"CHROM": 7, "POS": 140753336, "REF": "A", "ALT": "T"}),
        json!({"CHROM": "chr7", "POS": "140753336", "REF": "A", "ALT": "T"}),
        json!({"CHROM": "7", "POS": 140753336.0, "REF": "A", "ALT": "T"}),
    );
    std::fs::write(&jsonl_in, &jsonl).unwrap();
    let (out_jsonl, calls_jsonl) = serve(service, |url| {
        command()
            .args(["--url", url, "table", "--assembly", "GRCh38"])
            .arg(&jsonl_in)
            .output()
    })
    .unwrap();
    assert_eq!(
        out_jsonl.status.code(),
        Some(0),
        "{}",
        text(&out_jsonl.stderr)
    );
    assert_eq!(sent(&calls_jsonl), ["7-140753336-A-T"]);
    let lines: Vec<Value> = text(&out_jsonl.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["hgvs_status"], "ok");
    assert_eq!(lines[0]["hgvs_g"], "NC_000007.14:g.140753336A>T");
    assert_eq!(lines[1]["hgvs_status"], "ok");
    assert_eq!(lines[2]["hgvs_status"], "not_read");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn four_columns_work_in_excel_single_sheet() {
    let dir = std::env::temp_dir().join(format!("hgvs-four-xlsx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let numeric_sheet = "<sheetData>\
        <row r=\"1\">\
          <c r=\"A1\" t=\"inlineStr\"><is><t>CHROM</t></is></c>\
          <c r=\"B1\" t=\"inlineStr\"><is><t>POS</t></is></c>\
          <c r=\"C1\" t=\"inlineStr\"><is><t>REF</t></is></c>\
          <c r=\"D1\" t=\"inlineStr\"><is><t>ALT</t></is></c>\
        </row>\
        <row r=\"2\">\
          <c r=\"A2\"><v>7</v></c>\
          <c r=\"B2\"><v>140753336</v></c>\
          <c r=\"C2\" t=\"inlineStr\"><is><t>A</t></is></c>\
          <c r=\"D2\" t=\"inlineStr\"><is><t>T</t></is></c>\
        </row>\
        <row r=\"3\">\
          <c r=\"A3\" t=\"inlineStr\"><is><t>7</t></is></c>\
          <c r=\"B3\" t=\"inlineStr\"><is><r><t>140753336</t></r><r><rPr><vertAlign val=\"superscript\"/></rPr><t>1</t></r></is></c>\
          <c r=\"C3\" t=\"inlineStr\"><is><t>A</t></is></c>\
          <c r=\"D3\" t=\"inlineStr\"><is><t>T</t></is></c>\
        </row>\
      </sheetData>";
    let xlsx_in = dir.join("four.xlsx");
    let xlsx_out = dir.join("four_out.xlsx");
    std::fs::write(&xlsx_in, simple(numeric_sheet)).unwrap();
    let (out_xlsx, calls_xlsx) = ask(
        service,
        &[
            "--assembly",
            "GRCh38",
            xlsx_in.to_str().unwrap(),
            "-o",
            xlsx_out.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(
        out_xlsx.status.code(),
        Some(0),
        "{}",
        text(&out_xlsx.stderr)
    );
    assert_eq!(sent(&calls_xlsx), ["7-140753336-A-T"]);
    let book_parts = unzipped(&std::fs::read(&xlsx_out).unwrap());
    let map: BTreeMap<_, _> = cells(&text_of(&book_parts, "xl/worksheets/sheet1.xml"))
        .into_iter()
        .map(|(at, _, val)| (at, val.replace("&gt;", ">")))
        .collect();
    assert_eq!(map.get("E2").map(String::as_str), Some("ok"));
    assert_eq!(
        map.get("K2").map(String::as_str),
        Some("NC_000007.14:g.140753336A>T")
    );
    assert_eq!(map.get("E3").map(String::as_str), Some("not_read"));
    let raised_note = map.get("F3").map(String::as_str).unwrap_or("");
    assert!(
        raised_note.contains("raised or lowered") && !raised_note.contains("was read"),
        "raised note must not claim it was read: {raised_note:?}"
    );
    assert!(
        text(&out_xlsx.stderr).contains(
            "Genomic address: 'CHROM' (A). Genomic address: 'POS' (B). Genomic address: 'REF' (C). Genomic address: 'ALT' (D)."
        ),
        "{}",
        text(&out_xlsx.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn four_columns_work_in_excel_multi_sheet_without_overtaking_main_sheets() {
    let dir = std::env::temp_dir().join(format!("hgvs-four-multi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let readme = xlsx_rows(&[&["Notes"], &["Project summary"]]);
    let variants = xlsx_rows(&[
        &["CHROM", "POS", "REF", "ALT"],
        &["7", "140753336", "A", "T"],
    ]);
    let multi_in = dir.join("multi.xlsx");
    let multi_out = dir.join("multi_out.xlsx");
    std::fs::write(
        &multi_in,
        zipped(&parts(
            &[("README", &readme), ("Variants", &variants)],
            "",
            "",
        )),
    )
    .unwrap();
    let (out_multi, calls_multi) = ask(
        service,
        &[
            "--assembly",
            "GRCh38",
            multi_in.to_str().unwrap(),
            "-o",
            multi_out.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(
        out_multi.status.code(),
        Some(0),
        "{}",
        text(&out_multi.stderr)
    );
    assert_eq!(sent(&calls_multi), ["7-140753336-A-T"]);

    // Proteins + FourCol stays on Proteins, as main does.
    let proteins = xlsx_rows(&[&["Gene", "Protein"], &["BRAF", "p.Val600Glu"]]);
    let keep_in = dir.join("keep_main.xlsx");
    let keep_out = dir.join("keep_main_out.xlsx");
    std::fs::write(
        &keep_in,
        zipped(&parts(
            &[("Proteins", &proteins), ("FourCol", &variants)],
            "",
            "",
        )),
    )
    .unwrap();
    let (out_keep, calls_keep) = ask(
        service,
        &[
            "--assembly",
            "GRCh38",
            keep_in.to_str().unwrap(),
            "-o",
            keep_out.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(
        out_keep.status.code(),
        Some(0),
        "{}",
        text(&out_keep.stderr)
    );
    assert_eq!(sent(&calls_keep), ["BRAF p.Val600Glu"]);
    let _ = std::fs::remove_dir_all(&dir);
}

const STRICT_BOUNDARY_TRAPS: &[(&str, &str)] = &[
    (
        "exon-start",
        "Gene\tChr\tExon_Start\tExon_End\tRef\tAlt\nBRAF\t7\t140753275\t140753393\tC\tT\n",
    ),
    (
        "cdna-position",
        "Chr\tcDNA_position\tRef\tAlt\nMT\t3243\tA\tG\n",
    ),
    (
        "gene-start",
        "Chr\tGene_Start\tRef\tAlt\n7\t140753336\tA\tT\n",
    ),
    (
        "start-date",
        "Chr\tStart_Date\tRef\tAlt\n7\t140753336\tA\tT\n",
    ),
    (
        "bp-heading",
        "Patient_Name\tChr\tBP\tRef\tAlt\nAda Example\t7\t120\tA\tT\n",
    ),
    (
        "well-position",
        "Chr\tWell_Position\tRef\tAlt\n7\t140753336\tA\tT\n",
    ),
    ("chrom-end", "Chr\tchromEnd\tRef\tAlt\n7\t140753336\tA\tT\n"),
    (
        "effect-allele-only",
        "Chr\tPos\tRef\tEffect_allele\n7\t140753336\tA\tT\n",
    ),
    (
        "protein-position",
        "Chr\tProtein_Position\tRef\tAlt\n7\t600\tA\tT\n",
    ),
    ("aa-pos", "Chr\tAA_Pos\tRef\tAlt\n7\t600\tA\tT\n"),
    (
        "tissue-b38-not-build",
        "Chr\tPos_B38\tRef\tAlt\n7\t140753336\tA\tT\n",
    ),
    (
        "mixed-builds-in-brackets",
        "Chr\tPosition (GRCh37/38)\tRef\tAlt\n7\t140753336\tA\tT\n",
    ),
    (
        "people-no-chr",
        "Name\tPosition\tRef\tAlt\nAlice\t140753336\tA\tT\n",
    ),
    (
        "freezer-no-chr",
        "Freezer\tRack\tPosition\tRef\tAlt\nFRZ80\tR1\t5\tA\tT\n",
    ),
    (
        "primer-syntax",
        "Primer\tChr\tPos\tRef\tAlt\nP1\t7\t140753336\t5'-ACGT\t3'-TGCA\n",
    ),
    (
        "read-counts",
        "CHROM\tPOS\tREF\tALT\n7\t140753336\t120\t45\n",
    ),
    (
        "other-species",
        "CHROM\tPOS\tREF\tALT\nchrI\t140753\tA\tT\nchr2L\t220100\tG\tC\n",
    ),
    (
        "sample-headings",
        "Sample_Chr\tSample_Pos\tSample_Ref\tSample_Alt\n7\t140753336\tA\tT\n",
    ),
];

/// Boundary traps outside the strict heading list and non-variant tables must send nothing.
#[test]
fn strict_heading_boundary_traps_send_nothing() {
    for &(label, table) in STRICT_BOUNDARY_TRAPS {
        let (out, calls) = ask(service, &["-"], table.as_bytes());
        assert_eq!(
            (out.status.code(), calls.len()),
            (Some(2), 0),
            "trap {label} was not refused before sending: {}",
            text(&out.stderr)
        );
    }

    let protein_table = b"Gene\tProtein\tPosition\tRef\tAlt\nBRAF\tp.Val600Glu\t600\tV\tE\n";
    let (out, calls) = ask(service, &["-"], protein_table);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(sent(&calls), ["BRAF p.Val600Glu"]);
}

const ANNOVAR: &str = "Chr\tStart\tEnd\tRef\tAlt\n";
const MAF: &str = "Hugo_Symbol\tNCBI_Build\tChromosome\tStart_Position\tEnd_Position\tStrand\tReference_Allele\tTumor_Seq_Allele1\tTumor_Seq_Allele2\n";
const ON_GRCH38: [&str; 3] = ["--assembly", "GRCh38", "-"];

#[test]
fn a_dash_is_read_as_a_deletion_or_an_insertion() {
    let annovar =
        format!("{ANNOVAR}13\t32340301\t32340301\tT\t-\n7\t55181318\t55181318\t-\tGCCAGCGTG\n");
    let maf = format!(
        "{MAF}BRCA2\tGRCh38\t13\t32340301\t32340301\t+\tT\tT\t-\nEGFR\tGRCh38\t7\t55181318\t55181319\t+\t-\t-\tGCCAGCGTG\nKRAS\tGRCh38\t13\t32340301\t32340301\t+\tT\tT\t-\n"
    );
    for table in [&annovar, &maf] {
        let (out, calls) = ask(service, &["-"], table.as_bytes());
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert!(!text(&out.stderr).contains("wasn't looked up"), "{table}");
        let names = [
            "chr13:g.32340301delT",
            "chr7:g.55181318_55181319insGCCAGCGTG",
        ];
        assert_eq!(primary_sent(&calls), names);
        let got = rows(&out, '\t');
        assert_eq!(got[0]["hgvs_status"], "ok", "{got:?}");
        assert_eq!(got[0]["hgvs_c"], "NM_000059.4:c.5946del");
        assert_eq!(got[1]["hgvs_status"], "ok", "{got:?}");
        assert_eq!(
            got[1]["hgvs_g"],
            "NC_000007.14:g.55181318_55181319insGCCAGCGTG"
        );
        if let Some(wrong_gene) = got.get(2) {
            assert_eq!(wrong_gene["hgvs_status"], "check", "{wrong_gene:?}");
            assert!(wrong_gene["hgvs_note"].contains("KRAS"), "{wrong_gene:?}");
        }
    }

    let said = text(&ask(service, &["-"], maf.as_bytes()).0.stderr).to_owned();
    let uses = "'End_Position' (5). Build: 'NCBI_Build' (2). Only checked: 'Strand' (6). Only checked: 'Tumor_Seq_Allele1' (8).\n";
    assert!(said.contains(uses), "{said}");

    // An insertion names no base of the reference, so nothing says which build it is on.
    let alone = format!("{ANNOVAR}7\t55181318\t55181318\t-\tGCCAGCGTG\n");
    let status = |args: &[&str]| {
        rows(&ask(service, args, alone.as_bytes()).0, '\t')[0]["hgvs_status"].clone()
    };
    assert_eq!(status(&["-"]), "check");
    assert_eq!(status(&ON_GRCH38), "ok");
}

#[test]
fn the_end_is_checked_locally_and_part_of_the_address_beside_a_dash() {
    let whole = "13\t32340301\t32340303\tTTC\t-\n";
    let one = "7\t140753336\t140753336\tA\tT\n";
    for (rows, has_dash) in [(whole, true), (one, false), (&[one, whole].concat(), true)] {
        let table = format!("{ANNOVAR}{rows}");
        let (out, calls) = ask(super::private::agreeable, &ON_GRCH38, table.as_bytes());
        let role = if has_dash {
            "Genomic address"
        } else {
            "Only checked"
        };
        let said = text(&out.stderr);
        assert!(said.contains(&format!("{role}: 'End' (3).")), "{said}");
        let name = "chr13:g.32340301_32340303delTTC".to_owned();
        assert_eq!(primary_sent(&calls).contains(&name), has_dash);
    }
    // Such a column was also said not to be compared.
    let table = format!("Chr\tStart\tEnd_Pos\tRef\tAlt\n{whole}");
    let (out, _) = ask(super::private::agreeable, &ON_GRCH38, table.as_bytes());
    let said = text(&out.stderr);
    assert!(
        said.contains("'End_Pos' (3)") && !said.contains("wasn't"),
        "{said}"
    );
}

/// The place and bases of a VCF row as ANNOVAR and MAF write them: Start, End, Ref and Alt.
fn dashed([position, before, after]: [&str; 3], is_maf: bool) -> String {
    let anchor: usize = position.parse().unwrap();
    if after.len() == 1 {
        let (start, end) = (anchor + 1, anchor + before.len() - 1);
        return format!("{start}\t{end}\t{}\t-", &before[1..]);
    }
    let end = anchor + usize::from(is_maf);
    format!("{anchor}\t{end}\t-\t{}", &after[1..])
}

#[test]
fn dashes_give_the_change_of_the_vcf_row() {
    // Rows of ClinVar's VCF, with the name that ClinVar gives, most of them in a repeat.
    let on_grch38: &[([&str; 4], &str)] = &[
        (["1", "1213110", "TG", "T"], "NC_000001.11:g.1213117del"),
        (["17", "43115774", "TC", "T"], "NC_000017.11:g.43115776del"),
        (
            ["10", "43114493", "CGAGCTG", "C"],
            "NC_000010.11:g.43114494_43114499del",
        ),
        (
            ["X", "32448609", "TTC", "T"],
            "NC_000023.11:g.32448611_32448612del",
        ),
        (["2", "47414393", "C", "CA"], "NC_000002.12:g.47414394dup"),
        (["3", "41233443", "A", "AG"], "NC_000003.12:g.41233445dup"),
        (
            ["20", "63359884", "T", "TGC"],
            "NC_000020.11:g.63359885_63359886dup",
        ),
    ];
    // ClinVar's file for this build was not at hand, only its places and bases.
    let on_grch37: &[([&str; 4], &str)] = &[
        (["17", "19566800", "GC", "G"], ""),
        (["X", "9733669", "GGA", "G"], ""),
        (["9", "100449400", "A", "AT"], ""),
        (["18", "20601783", "C", "CTT"], ""),
    ];
    for (build, variants) in [("GRCh38", on_grch38), ("GRCh37", on_grch37)] {
        let mut vcf = "CHROM\tPOS\tREF\tALT\n".to_owned();
        let (mut annovar, mut maf) = (ANNOVAR.to_owned(), MAF.to_owned());
        for ([chromosome, position, before, after], _) in variants {
            vcf += &format!("{chromosome}\t{position}\t{before}\t{after}\n");
            let row = [*position, *before, *after];
            annovar += &format!("{chromosome}\t{}\n", dashed(row, false));
            let cells = dashed(row, true);
            let cells: Vec<_> = cells.split('\t').collect();
            let [start, end, before, after] = cells[..] else {
                panic!("{cells:?}")
            };
            maf += &format!(
                "\t{build}\t{chromosome}\t{start}\t{end}\t+\t{before}\t{before}\t{after}\n"
            );
        }
        let answers = |table: &str| {
            let (out, _) = ask(service, &["--assembly", build, "-"], table.as_bytes());
            let got = rows(&out, '\t').into_iter();
            got.map(|row| row["hgvs_g"].clone()).collect::<Vec<_>>()
        };
        let want = answers(&vcf);
        assert_eq!(want.len(), variants.len());
        for (got, (row, by_clinvar)) in want.iter().zip(variants) {
            assert!(!got.is_empty(), "{row:?}");
            assert!(by_clinvar.is_empty() || got == by_clinvar, "{row:?}: {got}");
        }
        assert_eq!(answers(&annovar), want, "{annovar}");
        assert_eq!(answers(&maf), want, "{maf}");
    }
}

#[test]
fn a_dash_that_does_not_fit_is_refused_with_its_cell() {
    let refused_rows = [
        ("13\t32340301\t32340302\tT\t-", "'32340302' in 'End'"),
        ("13\t32340301\t32340300\tT\t-", "'32340300' in 'End'"),
        ("7\t55181318\t55181317\t-\tG", "'55181317' in 'End'"),
        ("7\t55181318\t55181320\t-\tG", "'55181320' in 'End'"),
        // Under other headings a range can count from zero, so only MAF may give the next place.
        ("7\t55181318\t55181319\t-\tG", "'55181319' in 'End'"),
        ("13\t32340301\t32340301.0\tT\t-", "plain digits"),
        ("13\t32340301\t32,340,301\tT\t-", "plain digits"),
        ("7\t55181318\t\t-\tG", "'End' is empty"),
        ("7\t55181318\t55181318\t-\t-", "'-' in 'Ref'"),
        ("7\t55181318\t55181318\t-\tN", "'N' in 'Alt'"),
        ("7\t55181318\t55181318\t-\t", "'Alt' is empty"),
        ("7\t55181318\t55181318\tN\t-", "'N' in 'Ref'"),
        ("7\t55181318\t55181318\tG\t--", "'--' in 'Alt'"),
        ("7\t55181318\t55181318\tG\t\u{2013}", "in 'Alt'"),
        ("7\t55181318\t55181318\tG\t.", "'.' in 'Alt'"),
    ];
    let mut table = format!("{ANNOVAR}7\t140753336\t140753336\tA\tT\n");
    refused_rows
        .iter()
        .for_each(|(row, _)| table += &format!("{row}\n"));
    // Without an End column, or with two, nobody can tell how the position is counted.
    let without_end = "CHROM\tPOS\tREF\tALT\n7\t140753336\tA\tT\n13\t32340301\tT\t-\n";
    let two_ends = "Chr\tStart\tEnd\tchromEnd\tRef\tAlt\n7\t140753336\t140753336\t140753336\tA\tT\n13\t32340301\t32340301\t32340301\tT\t-\n";
    // The strand of a MAF file counts for each row, and elsewhere only beside a dash.
    let strand = "Chr\tStart\tEnd\tRef\tAlt\tStrand\n7\t140753336\t140753336\tA\tT\t-\n13\t32340301\t32340301\tT\t-\t-\n";
    let maf = format!(
        "{MAF}\t\t7\t140753336\t140753336\t+\tA\tA\tT\n\t\t7\t140753336\t140753336\t-\tA\tA\tT\n"
    );
    let few = [
        (table.as_str(), refused_rows.map(|(_, note)| note).to_vec()),
        (without_end, vec!["'-' in 'ALT'"]),
        (two_ends, vec!["'-' in 'Alt'"]),
        (strand, vec!["'-' in 'Strand'"]),
        (&maf, vec!["'-' in 'Strand'"]),
    ];
    for (table, notes) in few {
        let (out, calls) = ask(service, &ON_GRCH38, table.as_bytes());
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(sent(&calls), ["7-140753336-A-T"], "{table}");
        let got = rows(&out, '\t');
        assert_eq!(got[0]["hgvs_status"], "ok", "{got:?}");
        assert_eq!(got.len(), notes.len() + 1);
        for (row, note) in got[1..].iter().zip(notes) {
            assert_eq!(row["hgvs_status"], "not_read", "{row:?}");
            assert!(row["hgvs_note"].contains(note), "{note}: {row:?}");
        }
    }
}

#[test]
fn the_build_cells_of_a_maf_file_count_as_a_heading_does() {
    let table = |rows: &[(&str, &str)]| {
        let row = |(build, position): &(&str, &str)| {
            format!("BRAF\t{build}\t7\t{position}\t{position}\t+\tA\tA\tT\n")
        };
        MAF.to_owned() + &rows.iter().map(row).collect::<String>()
    };
    for build in ["GRCh37", "hg19", "37"] {
        let older = table(&[(build, "140453136")]);
        for args in [&["-"][..], &ON_GRCH38] {
            let err = refused(args, older.as_bytes());
            let said = "'NCBI_Build' names GRCh37, and GRCh38 would be read. Add --assembly GRCh37";
            assert!(err.contains(said), "{err}");
        }
        let (out, _) = ask(service, &["--assembly", "GRCh37", "-"], older.as_bytes());
        assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "ok");
    }
    let mixed = table(&[("GRCh37", "140453136"), ("38", "140753336")]);
    assert!(
        refused(&["-"], mixed.as_bytes())
            .contains("names GRCh37, and GRCh38 would be read. Other cells name another build")
    );

    // The cells say it too where the column of the new bases is only called Alt.
    let plain = "NCBI_Build\tChr\tStart\tEnd\tRef\tAlt\nGRCh37\t7\t140453136\t140453136\tA\tT\n";
    assert!(refused(&ON_GRCH38, plain.as_bytes()).contains("names GRCh37, and GRCh38"));

    // This place has the same base on both builds, so only the cells can settle it.
    let both = |build: &str| {
        let row = format!("{MAF}JAK2\t{build}\t9\t5073770\t5073770\t+\tG\tG\tT\n");
        let (out, _) = ask(service, &["-"], row.as_bytes());
        rows(&out, '\t')[0]["hgvs_status"].clone()
    };
    for build in ["GRCh38", "hg38", "38"] {
        assert_eq!(both(build), "ok", "{build}");
    }
    assert_eq!(both("38.0"), "ok");
    assert_eq!(both(""), "check");
}

/// Each row of a table on GRCh38: whether it is read, or what its note says.
fn each_row(table: &str, wanted: &[Option<&str>]) {
    let (out, calls) = ask(service, &ON_GRCH38, table.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{table}{}", text(&out.stderr));
    let got = rows(&out, '\t');
    assert_eq!(got.len(), wanted.len());
    for (row, wanted) in got.iter().zip(wanted) {
        let status = if wanted.is_some() { "not_read" } else { "ok" };
        assert_eq!(row["hgvs_status"], status, "{row:?}");
        let note = wanted.unwrap_or_default();
        assert!(row["hgvs_note"].contains(note), "{note}: {row:?}");
    }
    assert_eq!(sent(&calls).is_empty(), wanted.iter().all(Option::is_some));
}

const INSERTION: &str = "7\t55181318\t55181318\t-\tGCCAGCGTG";

#[test]
fn a_cell_that_names_no_known_build_refuses_its_row() {
    for heading in [
        "NCBI_Build",
        "Genome_Build",
        "Build",
        "Assembly",
        "Genome_Assembly",
        "Reference_Genome",
    ] {
        let mut table = format!("{}\t{heading}\n", ANNOVAR.trim_end());
        for build in [
            "GRCh38",
            "38.0",
            "",
            "mm10",
            "unknown",
            "hg19/hg38",
            "GRCm38",
        ] {
            table += &format!("{INSERTION}\t{build}\n");
        }
        let cells = ["'mm10'", "'unknown'", "'hg19/hg38'", "'GRCm38'"];
        let notes = cells.map(|cell| format!("{cell} in '{heading}'"));
        let refused_rows = notes.iter().map(|note| Some(note.as_str()));
        each_row(
            &table,
            &[None; 3]
                .into_iter()
                .chain(refused_rows)
                .collect::<Vec<_>>(),
        );

        let older = format!("{}\t{heading}\n{INSERTION}\t37.0\n", ANNOVAR.trim_end());
        assert!(refused(&ON_GRCH38, older.as_bytes()).contains("names GRCh37, and GRCh38"));
    }
    // Of two such columns, both count.
    let two = format!(
        "{}\tNCBI_Build\tAssembly\n{INSERTION}\t",
        ANNOVAR.trim_end()
    );
    each_row(&format!("{two}GRCh38\thg38\n"), &[None]);
    let err = refused(&ON_GRCH38, format!("{two}GRCh38\thg19\n").as_bytes());
    assert!(err.contains("'Assembly' names GRCh37"), "{err}");
}

#[test]
fn only_the_plus_strand_is_read_and_the_first_strand_column_counts() {
    let mut table = format!("{}\tStrand\tExon\tSTRAND\n", ANNOVAR.trim_end());
    let fine = ["+", "1", "+1", "", "."];
    let others = ["-", "-1", "\u{2212}", "\u{2013}", "minus", "-1.0", "\u{ad}"];
    for strand in fine.iter().chain(&others) {
        table += &format!("{INSERTION}\t{strand}\t20\t-1\n");
    }
    let wanted = fine.iter().map(|_| None);
    let wanted = wanted.chain(others.iter().map(|_| Some("in 'Strand' isn't '+'")));
    each_row(&table, &wanted.collect::<Vec<_>>());
}

#[test]
fn another_change_in_the_first_tumor_allele_refuses_the_row() {
    let row = |place: &str, [before, first, second]: [&str; 3]| {
        format!("\t\t{place}\t+\t{before}\t{first}\t{second}\n")
    };
    let braf = |alleles| row("7\t140753336\t140753336", alleles);
    let brca2 = |alleles| row("13\t32340301\t32340301", alleles);
    let table = [
        MAF.to_owned(),
        braf(["A", "A", "T"]),
        braf(["A", "t", "T"]),
        braf(["A", "", "T"]),
        brca2(["T", "-", "-"]),
        braf(["A", "T", "A"]),
        braf(["A", "G", "T"]),
        brca2(["T", "-", "T"]),
    ];
    let changes = ["'T'", "'G'", "'-'"].map(|cell| format!("{cell} in 'Tumor_Seq_Allele1'"));
    let refused_rows = changes.iter().map(|note| Some(note.as_str()));
    let wanted = [None; 4].into_iter().chain(refused_rows);
    each_row(&table.concat(), &wanted.collect::<Vec<_>>());
}

#[test]
fn end_pos_is_an_end_too() {
    let table = "Chr\tStart\tEnd_Pos\tRef\tAlt\n13\t32340301\t32340301\tT\t-\n";
    each_row(table, &[None]);
}

#[test]
fn a_maf_file_with_changes_is_read_by_them_and_alt_goes_before_tumor_allele() {
    let with_changes = "Hugo_Symbol\tHGVSc\tNCBI_Build\tChromosome\tStart_Position\tEnd_Position\tReference_Allele\tTumor_Seq_Allele2\nBRAF\tNM_004333.6:c.1799T>A\tGRCh37\t7\t140453136\t140453136\tA\tT\n";
    let (out, calls) = ask(service, &["-"], with_changes.as_bytes());
    assert_eq!(primary_sent(&calls), ["NM_004333.6:c.1799T>A"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));

    let with_alt = "Chr\tStart\tRef\tAlt\tTumor_Seq_Allele2\n7\t140753336\tA\tT\tG\n";
    let (_, calls) = ask(service, &ON_GRCH38, with_alt.as_bytes());
    assert_eq!(sent(&calls), ["7-140753336-A-T"]);

    let first_only = "Chr\tStart\tReference_Allele\tTumor_Seq_Allele1\n7\t140753336\tA\tT\n";
    assert!(refused(&["-"], first_only.as_bytes()).contains("no column with DNA"));
}

fn only_info(call: &Call) -> Reply {
    assert_eq!(call.path, "/info", "unexpected lookup {}", call.body);
    super::recorded(call)
}

#[test]
fn end_must_fit_start_and_ref_in_each_file_and_on_the_page() {
    let dir = std::env::temp_dir().join(format!("hgvs-ends-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("ends.xlsx");
    // Both KRAS positions have C. The reference alone can't distinguish G12D from G12S.
    for (header, change, end) in [
        (
            "chrom\tstart\tend\tref\talt",
            "chr12\t25245350\t25245351\tC\tT",
            "25245351",
        ),
        (
            MAF.trim_end(),
            "KRAS\tGRCh38\t12\t25245350\t25245351\t+\tC\tC\tT",
            "25245351",
        ),
        (
            ANNOVAR.trim_end(),
            "12\t25245350\t25245349\tC\tT",
            "25245349",
        ),
    ] {
        let table = format!("{header}\n{change}\n");
        let output = dir.join(format!("ends-{}-{end}.tsv", header.len()));
        let heads: Vec<_> = header.split('\t').collect();
        let values: Vec<_> = change.split('\t').collect();
        let book = simple(&xlsx_rows(&[&heads, &values]));
        std::fs::write(&input, book).unwrap();
        for form in ["csv", "tsv", "xlsx"] {
            let (out, calls) = match form {
                "csv" => ask(only_info, &ON_GRCH38, table.replace('\t', ",").as_bytes()),
                "tsv" => ask(only_info, &ON_GRCH38, table.as_bytes()),
                _ => ask(
                    only_info,
                    &[
                        input.to_str().unwrap(),
                        "--assembly",
                        "GRCh38",
                        "-o",
                        output.to_str().unwrap(),
                    ],
                    b"",
                ),
            };
            assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
            let bytes = if form == "xlsx" {
                std::fs::read(&output).unwrap()
            } else {
                out.stdout
            };
            let sheet = Sheet::read(bytes, if form == "csv" { b',' } else { b'\t' }).unwrap();
            let row = sheet.row(1);
            assert_eq!(&row[..heads.len()], values);
            assert!(sent(&calls).is_empty());
            assert_eq!(row[heads.len()], "not_read", "{form} {row:?}");
            let note = &row[heads.len() + 1];
            assert!(
                note.contains(end) && note.contains("Start and Ref") && note.contains("25245350"),
                "{note}"
            );
            assert!(row[heads.len() + 4].is_empty() && row[heads.len() + 6].is_empty());
            assert_eq!(note.contains("count from 0"), end == "25245351", "{note}");
        }
    }
}

#[test]
fn end_counts_reference_bases_and_distinguishes_a_mixed_table() {
    for heading in ["End", "Chr_End", "chromEnd", "End_Position", "End_Pos"] {
        let table = format!(
            "Chr\tStart\t{heading}\tRef\tAlt\n1\t1213110\t1213111\tTG\tT\n7\t140753336\t140753337\tA\tT\n"
        );
        let (out, calls) = ask(service, &ON_GRCH38, table.as_bytes());
        assert_eq!(sent(&calls), ["1-1213110-TG-T"]);
        let got = rows(&out, '\t');
        assert_eq!(got.len(), 2);
        assert_eq!(got[0]["hgvs_g"], "NC_000001.11:g.1213117del");
        for row in &got[1..] {
            assert_eq!(row["hgvs_status"], "not_read", "{row:?}");
            let note = &row["hgvs_note"];
            assert!(note.contains(heading) && note.contains("Ref"), "{note}");
            assert!(!note.contains("count from 0"), "{note}");
        }
    }
}

#[test]
fn end_can_be_empty_or_unrelated_to_the_change() {
    for end in ["", ".", "2026-12-31", "12:30", "exon 3"] {
        each_row(&format!("{ANNOVAR}7\t140753336\t{end}\tA\tT\n"), &[None]);
    }
}

#[test]
fn end_still_counts_when_the_address_goes_with_an_rs_number() {
    let table = b"Chr\tStart\tEnd\tRef\tAlt\trsID\n7\t140753336\t140753337\tA\tT\trs113488022\n";
    let (out, calls) = ask(only_info, &ON_GRCH38, table);
    assert!(sent(&calls).is_empty());
    assert!(
        text(&out.stderr).contains("Only checked: 'End' (3)."),
        "{}",
        text(&out.stderr)
    );
    let got = rows(&out, '\t');
    assert_eq!(got[0]["hgvs_status"], "not_read");
    assert!(got[0]["hgvs_note"].contains("140753337"));
}

#[test]
fn end_explains_a_table_even_when_it_begins_at_zero() {
    let table = format!("{ANNOVAR}7\t0\t1\tA\tT\n");
    let (out, calls) = ask(only_info, &ON_GRCH38, table.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(sent(&calls).is_empty());
    let got = rows(&out, '\t');
    assert_eq!(got[0]["hgvs_status"], "not_read");
    assert!(got[0]["hgvs_note"].contains("add 1 to Start and leave End unchanged"));
    let deletion = format!("{ANNOVAR}13\t32340301\t32340302\tT\t-\n");
    assert!(refused(&["-"], deletion.as_bytes()).contains("no column with DNA"));
}

#[test]
fn end_as_a_spreadsheet_number_can_still_contradict_start() {
    for end in [
        "140,753,337",
        "140753337.0",
        "140753337.00",
        "1.40753337E8",
        "'140753337",
        "-1",
    ] {
        let table = format!("{ANNOVAR}7\t140753336\t{end}\tA\tT\n");
        let (out, calls) = ask(only_info, &ON_GRCH38, table.as_bytes());
        assert!(sent(&calls).is_empty());
        let got = rows(&out, '\t');
        assert_eq!(got[0]["hgvs_status"], "not_read");
        assert!(got[0]["hgvs_note"].contains("140753336"));
    }
}

#[test]
fn bed_columns_beside_a_name_leave_its_request_and_answer_alone() {
    for (heading, name, positions, expected, status) in [
        ("cDNA", "c.35G>A", "start,end", "KRAS c.35G>A", "check"),
        (
            "Protein",
            "p.Gly12Asp",
            "start,end",
            "KRAS p.Gly12Asp",
            "ok",
        ),
        (
            "rsID",
            "rs121913529",
            "chromStart,chromEnd",
            "rs121913529",
            "check",
        ),
    ] {
        let table = format!(
            "Gene,{heading},chrom,{positions},ref,alt\nKRAS,{name},chr12,25245349,25245350,C,T\n"
        );
        let (out, calls) = ask(super::private::agreeable, &ON_GRCH38, table.as_bytes());
        assert_eq!(sent(&calls), [expected], "{table}");
        let sheet = Sheet::read(out.stdout, b',').unwrap();
        let row = sheet.row(1);
        assert_eq!(row[7], status, "{row:?}");
        assert_eq!(row[11], "NM_004985.5:c.35G>A");
        assert_eq!(row[13], "NC_000012.12:g.25245350C>T");
        assert!(!row[8].contains("Start and Ref"), "{row:?}");
    }
}

#[test]
fn only_the_numbers_that_fit_the_place_count_as_end() {
    for table in [
        "chrom,start,end,ref,alt,end_hg19\n12,25245350,25245350,C,T,25398284\n",
        "chrom,pos,ref,alt,target,end\n12,25245350,C,T,KRAS_ex2,25245395\n",
        "chrom,pos,ref,alt,end\n12,25245350,C,T,30\n",
        "chrom,start,stop,ref,alt,end\n12,25245350,25245350,C,T,25245349\n",
    ] {
        let (out, calls) = ask(super::private::agreeable, &ON_GRCH38, table.as_bytes());
        assert_eq!(sent(&calls), ["12-25245350-C-T"], "{table}");
        let sheet = Sheet::read(out.stdout, b',').unwrap();
        let row = sheet.row(1);
        let columns = table.lines().next().unwrap().split(',').count();
        assert_eq!(row[columns], "ok", "{row:?}");
        assert_eq!(row[columns + 4], "NM_004985.5:c.35G>A");
    }
}

#[test]
fn a_shifted_column_holds_back_even_rows_with_no_end() {
    for heading in [
        "end",
        "stop",
        "Stop_Position",
        "chromosome_end",
        "chrom_stop",
        "chr_stop",
        "genomic_end",
        "to",
        "",
        "last",
    ] {
        let table = format!(
            "chrom\tstart\t{heading}\tref\talt\nchr7\t140753335\t140753336\tA\tT\nchr17\t7674219\t7674220\tC\tT\nchr12\t25245350\t\tC\tT\nchr12\t25245350\tNA\tC\tT\nchr12\t25245350\t25245351\tC\tT\n"
        );
        let (out, calls) = ask(only_info, &ON_GRCH38, table.as_bytes());
        assert!(sent(&calls).is_empty(), "{heading}");
        let got = rows(&out, '\t');
        assert_eq!(got.len(), 5);
        for row in got {
            assert_eq!(row["hgvs_status"], "not_read");
            assert!(
                row["hgvs_note"].contains("add 1 to Start and leave End unchanged"),
                "{row:?}"
            );
            assert_eq!(row["hgvs_c"], "");
        }
    }
}

#[test]
fn bad_bases_keep_their_reason_and_cannot_hide_a_shift() {
    let mut table = String::from("chrom\tstart\tend\tref\talt\n12\t25245350\t25245351\tC\tT\n");
    for value in ["<DEL>", "N", "."] {
        table +=
            &format!("7\t140753336\t140753336\t{value}\tA\n7\t140753336\t140753336\tA\t{value}\n");
    }
    let (out, calls) = ask(only_info, &ON_GRCH38, table.as_bytes());
    assert!(sent(&calls).is_empty());
    let got = rows(&out, '\t');
    assert_eq!(got.len(), 7);
    assert!(got[0]["hgvs_note"].contains("count from 0"), "{got:?}");
    for (row, column) in got[1..].iter().zip(["ref", "alt"].into_iter().cycle()) {
        assert_eq!(row["hgvs_status"], "not_read");
        assert!(
            row["hgvs_note"].contains(&format!("in '{column}'")),
            "{row:?}"
        );
    }
}

#[test]
fn a_single_offset_on_chrm_is_enough_to_ask() {
    let (out, calls) = ask(
        only_info,
        &ON_GRCH38,
        b"chrom,start,to,ref,alt\nchrM,30,31,A,G\n",
    );
    assert!(sent(&calls).is_empty());
    let sheet = Sheet::read(out.stdout, b',').unwrap();
    assert!(sheet.row(1)[6].contains("count from 0"));
}

#[test]
fn a_shift_also_blocks_valid_dashes_but_keeps_a_dash_error() {
    let table = format!(
        "{ANNOVAR}7\t140753335\t140753336\tA\tT\n13\t32340301\t32340301\tT\t-\n7\t55181318\t55181318\t-\tGCCAGCGTG\n7\t55181318\t55181320\t-\tG\n"
    );
    let (out, calls) = ask(only_info, &ON_GRCH38, table.as_bytes());
    assert!(sent(&calls).is_empty());
    let got = rows(&out, '\t');
    assert_eq!(got.len(), 4);
    for row in &got[..3] {
        assert_eq!(row["hgvs_status"], "not_read");
        assert!(row["hgvs_note"].contains("count from 0"), "{row:?}");
    }
    assert!(got[3]["hgvs_note"].contains("'55181320' in 'End'"));
}

#[test]
fn a_stop_before_start_counts_only_without_a_better_column() {
    for head in [
        "Stop",
        "End",
        "End_Position",
        "End_Pos",
        "ChrEnd",
        "ChromEnd",
    ] {
        let table = format!(
            "chrom\tstart\t{head}\tref\talt\n7\t140753336\t140753335\tA\tT\n7\t140753336\t140753339\tA\tT\n7\t140753336\t30\tA\tT\n"
        );
        let (out, calls) = ask(service, &ON_GRCH38, table.as_bytes());
        assert_eq!(sent(&calls), ["7-140753336-A-T"]);
        let got = rows(&out, '\t');
        assert!(got[0]["hgvs_note"].contains("140753335"));
        assert_eq!(got[0]["hgvs_status"], "not_read");
        assert_eq!(got[1]["hgvs_status"], "ok");
        assert_eq!(got[2]["hgvs_status"], "ok");
    }
}

#[test]
fn a_stop_beside_a_dash_does_not_replace_its_end() {
    let stop = b"Chr\tStart\tStop\tRef\tAlt\n13\t32340301\t32340301\tT\t-\n";
    assert!(refused(&["-"], stop).contains("no column with DNA"));
    let both = b"Chr\tStart\tEnd\tRef\tAlt\tStop\n13\t32340301\t32340301\tT\t-\t32340400\n";
    let (out, calls) = ask(service, &ON_GRCH38, both);
    assert_eq!(sent(&calls), ["chr13:g.32340301delT"]);
    assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "ok");
}

#[test]
fn a_shift_does_not_fill_in_an_empty_change() {
    let table=b"chrom\tstart\tstop\tref\talt\tnote\nchr12\t25245350\t25245351\tC\tT\tone\nchr12\t.\t.\t.\t.\ttwo\n";
    let (out, calls) = ask(only_info, &ON_GRCH38, table);
    assert!(sent(&calls).is_empty());
    let got = rows(&out, '\t');
    assert_eq!(got[0]["hgvs_status"], "not_read");
    assert_eq!(got[1]["hgvs_status"], "no_variant");
    assert!(!got[1]["hgvs_note"].contains("count from 0"));
}

#[test]
fn one_odd_number_does_not_hide_the_shift() {
    for odd in ["0", "5", "25245349", "3.2E+07", "31000000"] {
        let table = format!(
            "chrom\tstart\tStop\tref\talt\nchr12\t25245350\t25245351\tC\tT\n17\t31330415\t{odd}\tC\tG\n17\t31330415\t31330415\tC\tCT\n12\t25245350\tNA\tC\tT\n"
        );
        let (out, calls) = ask(only_info, &ON_GRCH38, table.as_bytes());
        assert!(sent(&calls).is_empty());
        let got = rows(&out, '\t');
        assert_eq!(got.len(), 4);
        for row in got {
            assert_eq!(row["hgvs_status"], "not_read");
            assert!(row["hgvs_note"].contains("count from 0"), "{row:?}");
        }
    }
}

#[test]
fn an_exact_end_outvotes_a_flank_in_either_order() {
    for (head, values) in [
        ("end\tflank_end", "25245350\t25245351"),
        ("End\tchromEnd", "25245351\t25245350"),
    ] {
        let table = format!("chrom\tstart\tref\talt\t{head}\n12\t25245350\tC\tT\t{values}\n");
        let (out, calls) = ask(super::private::agreeable, &ON_GRCH38, table.as_bytes());
        assert_eq!(sent(&calls), ["12-25245350-C-T"]);
        assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "ok");
        let checked = if head.starts_with("end") {
            "'end' (5)"
        } else {
            "'chromEnd' (6)"
        };
        let err = text(&out.stderr);
        assert!(err.contains(&format!("Only checked: {checked}.")), "{err}");
        assert_eq!(err.matches("Only checked:").count(), 1);
    }
}

#[test]
fn insertions_alone_cannot_establish_the_origin() {
    for stop in ["31330415", "31330416", "31330417"] {
        let table = format!("chrom\tstart\tStop\tref\talt\n17\t31330415\t{stop}\tC\tCT\n");
        let (out, calls) = ask(super::private::agreeable, &ON_GRCH38, table.as_bytes());
        assert_eq!(sent(&calls), ["17-31330415-C-CT"]);
        assert!(!text(&out.stderr).contains("Only checked: 'Stop'"));
        assert!(!rows(&out, '\t')[0]["hgvs_note"].contains("count from 0"));
    }
}

#[test]
fn a_mixed_end_holds_only_the_shifted_rows() {
    let table=b"chrom\tstart\tStop\tref\talt\n12\t25245350\t25245350\tC\tT\n12\t25245350\t25245351\tC\tT\n17\t31330415\t31330416\tC\tCT\n17\t31330415\t31330417\tC\tCT\n7\t140753336\t0\tA\tT\n7\t140753336\t200000000\tA\tT\n";
    let (out, calls) = ask(super::private::agreeable, &ON_GRCH38, table);
    assert_eq!(
        sent(&calls),
        ["12-25245350-C-T", "17-31330415-C-CT", "7-140753336-A-T"]
    );
    let got = rows(&out, '\t');
    assert_eq!(got.len(), 6);
    for (i, row) in got.iter().enumerate() {
        assert_eq!(
            row["hgvs_status"] == "not_read",
            matches!(i, 1 | 3),
            "{row:?}"
        );
        assert!(!row["hgvs_note"].contains("count from 0"));
    }
}

#[test]
fn a_minority_of_matches_cannot_make_a_column_an_end() {
    let table=b"chrom\tstart\tto\tref\talt\n7\t140753336\t140753337\tA\tT\n7\t140753336\t30\tA\tT\n7\t140753336\t40\tA\tT\n";
    let (out, calls) = ask(service, &ON_GRCH38, table);
    assert_eq!(sent(&calls), ["7-140753336-A-T"]);
    assert!(rows(&out, '\t').iter().all(|r| r["hgvs_status"] == "ok"));
    assert!(!text(&out.stderr).contains("Only checked: 'to'"));
}

#[test]
fn an_insertion_two_bases_ahead_votes_beside_a_substitution() {
    let table =
        b"chrom\tstart\tto\tref\talt\n17\t31330414\t31330416\tC\tCT\n12\t25245350\t0\tC\tT\n";
    let (out, calls) = ask(only_info, &ON_GRCH38, table);
    assert!(sent(&calls).is_empty());
    let got = rows(&out, '\t');
    assert_eq!(got.len(), 2);
    assert!(
        got.iter()
            .all(|row| row["hgvs_note"].contains("count from 0"))
    );
}

fn shifted_end_wins(table: &str, heading: &str, column: usize) {
    let (out, calls) = ask(only_info, &ON_GRCH38, table.as_bytes());
    assert!(sent(&calls).is_empty(), "{table}");
    let err = text(&out.stderr);
    assert!(
        err.contains(&format!("Only checked: '{heading}' ({column}).")),
        "{err}"
    );
    let got = rows(&out, '\t');
    assert_eq!(got.len(), table.lines().count() - 1, "{err}");
    for row in got {
        assert_eq!(row["hgvs_status"], "not_read", "{row:?}");
        assert!(row["hgvs_note"].contains("count from 0"), "{row:?}");
        assert!(row["hgvs_note"].contains(heading), "{row:?}");
    }
}

#[test]
fn bed_uses_chrom_end_even_when_thick_start_repeats_start() {
    shifted_end_wins(
        "chrom\tchromStart\tchromEnd\tname\tscore\tstrand\tthickStart\tthickEnd\tref\talt\nchr12\t25245350\t25245351\tv1\t0\t+\t25245350\t25245351\tC\tT\n",
        "chromEnd",
        3,
    );
}

#[test]
fn a_copy_of_start_cannot_overrule_a_qualifying_end_or_stop() {
    for heading in [
        "end",
        "CHr_End",
        "Chrom-End",
        "End_Position",
        "end pos",
        "sToP",
    ] {
        let table = format!(
            "chrom\tstart\t{heading}\tref\talt\tstart0\nchr12\t25245350\t25245351\tC\tT\t25245350\n"
        );
        shifted_end_wins(&table, heading, 3);
    }
}

#[test]
fn a_target_matching_half_the_rows_cannot_overrule_end() {
    shifted_end_wins(
        "chrom\tstart\ttarget_end\tref\talt\tend\nchr12\t25245350\t25245350\tC\tT\t25245351\nchr7\t140753335\t140753400\tA\tT\t140753336\n",
        "end",
        6,
    );
}

#[test]
fn an_end_with_too_few_votes_cannot_overrule_an_unnamed_one() {
    shifted_end_wins(
        "chrom\tstart\tend\tref\talt\tto\nchr12\t25245350\t25245350\tC\tT\t25245351\nchr7\t140753335\t140753400\tA\tT\t140753336\nchr17\t7674219\t7674300\tC\tT\t7674220\n",
        "to",
        6,
    );
}
