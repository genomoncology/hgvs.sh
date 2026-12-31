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
