//! The same filtered rows as VCF, as a table and in the text summary.

use super::{HEADER, LIMITS, ONE_PERSON, asked, filter, service};
use crate::command;
use hgvs_loopback::serve;

const TWO_ROWS: &str = "\
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS
chr1\t100\tlow\tG\tA\t9\tPASS\tDP=5\tGT:AD\t0/1:9,1
chr1\t200\ttwo\tG\tA,C\t50\tPASS\tDP=5;HGVS_status=old\tGT:AD\t0/1:5,5,0
chr1\t300\tblank\tG\tA\t50\tPASS\t.\tGT:AD\t0/1:.
";
const HALF: &str = "allele_fraction >= 0.5";

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn vcf_output_marks_the_alleles_that_matched() {
    let vcf = format!("{HEADER}{TWO_ROWS}");
    let args = ["--filter", HALF, "--keep-unknown", "--out-format", "vcf"];

    let (out, calls) = filter(&vcf, &args);
    let written = text(&out.stdout);
    let data: Vec<_> = written.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(
        data,
        [
            "chr1\t200\ttwo\tG\tA,C\t50\tPASS\tDP=5;HGVS_matched=1,0;HGVS_status=ok,not_looked_up;HGVS_clinvar=.,.\tGT:AD\t0/1:5,5,0",
            "chr1\t300\tblank\tG\tA\t50\tPASS\tHGVS_matched=.;HGVS_status=ok;HGVS_clinvar=.\tGT:AD\t0/1:.",
        ]
    );
    assert_eq!(
        written
            .matches("##INFO=<ID=HGVS_matched,Number=A,Type=Integer,")
            .count(),
        1
    );
    assert_eq!(asked(&calls)[0].as_array().unwrap().len(), 2);

    // Without a lookup the row gains only the match, and keeps what an earlier run wrote.
    let (out, calls) = filter(&vcf, &[&args[..], &["--no-lookup"]].concat());
    let written = text(&out.stdout);
    let data: Vec<_> = written.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(
        data,
        [
            "chr1\t200\ttwo\tG\tA,C\t50\tPASS\tDP=5;HGVS_status=old;HGVS_matched=1,0\tGT:AD\t0/1:5,5,0",
            "chr1\t300\tblank\tG\tA\t50\tPASS\tHGVS_matched=.\tGT:AD\t0/1:.",
        ]
    );
    assert!(!written.contains("ID=HGVS_status") && calls.is_empty());

    // With neither a filter nor a lookup there is nothing to add.
    let (out, _) = filter(&vcf, &["--no-lookup", "--out-format", "vcf"]);
    assert_eq!(text(&out.stdout), vcf);
}

fn table(vcf: &str, args: &[&str]) -> Vec<Vec<String>> {
    let dir =
        std::env::temp_dir().join(format!("hgvs-filter-{}-{}", std::process::id(), args.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("in.vcf");
    std::fs::write(&path, vcf).unwrap();
    let (out, _) = serve(service, |url| {
        command()
            .args(["--url", url, "--tsv", "vcf"])
            .arg(&path)
            .args(["--fields", "clinvar"])
            .args(args)
            .output()
    })
    .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    text(&out.stdout)
        .lines()
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

#[test]
fn a_table_has_one_line_for_each_allele_that_matches() {
    let vcf = format!("{HEADER}{TWO_ROWS}").replace("\tA,C\t", "\tA,<DEL>\t");
    let lines = table(&vcf, &["--filter", HALF, "--keep-unknown", "--no-lookup"]);
    assert_eq!(
        lines,
        [
            [
                "row",
                "chrom",
                "pos",
                "id",
                "ref",
                "alt",
                "matched",
                "allele_fraction"
            ],
            ["2", "chr1", "200", "two", "G", "A", "yes", "0.5"],
            ["3", "chr1", "300", "blank", "G", "A", "unknown", ""],
        ]
    );

    let lines = table(&vcf, &["--filter", "quality >= 20"]);
    assert_eq!(
        lines[0][..9],
        [
            "row", "chrom", "pos", "id", "ref", "alt", "matched", "input", "status"
        ]
    );
    let error = lines[0]
        .iter()
        .position(|name| *name == "error_message")
        .unwrap();
    let found: Vec<_> = lines[1..]
        .iter()
        .map(|line| {
            [
                &line[0],
                &line[5],
                &line[6],
                &line[7],
                &line[8],
                &line[error],
            ]
        })
        .collect();
    assert_eq!(
        found,
        [
            ["2", "A", "yes", "chr1|200|G|A", "ok", ""],
            ["2", "<DEL>", "yes", "", "not_looked_up", "symbolic allele"],
            ["3", "A", "yes", "chr1|300|G|A", "ok", ""],
        ]
    );
    assert!(lines.iter().all(|line| line.len() == lines[0].len()));

    // An allele nobody can decide shows beside one that matched only when it is asked for.
    let undecided = vcf.replace("GT:AD\t0/1:5,5,0", "GT:AF\t0/1:0.5,.");
    let args = ["--filter", HALF, "--no-lookup", "--keep-unknown"];
    let lines = table(&undecided, &args);
    assert_eq!(table(&undecided, &args[..3]), lines[..2]);
    assert_eq!(
        lines[1..],
        [
            ["2", "chr1", "200", "two", "G", "A", "yes", "0.5"],
            ["2", "chr1", "200", "two", "G", "<DEL>", "unknown", ""],
            ["3", "chr1", "300", "blank", "G", "A", "unknown", ""],
        ]
    );

    // Every allele, and no `matched` column, when there is no filter.
    let lines = table(&vcf, &["--no-lookup"]);
    assert_eq!(lines.len(), 1 + 4);
    assert_eq!(lines[0].len(), 6);
}

#[test]
fn two_formats_on_one_line_are_refused() {
    for (flag, out_format) in [
        ("--tsv", "vcf"),
        ("--tsv", "ndjson"),
        ("--json", "vcf"),
        ("--json", "tsv"),
        ("--json", "xlsx"),
        ("--tsv", "xlsx"),
    ] {
        let out = command()
            .args([flag, "vcf", "no-such-file.vcf", "--out-format", out_format])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "{flag} + --out-format {out_format} must exit 2, stderr={}",
            text(&out.stderr)
        );
        assert!(
            text(&out.stderr).contains(&format!("Choose {flag} or --out-format {out_format}")),
            "{flag} + --out-format {out_format}: {}",
            text(&out.stderr)
        );
    }
}

#[test]
fn the_summary_accounts_for_every_row_and_says_how_to_see_the_unknown_ones() {
    let run = |args: &[&str]| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/filter/one-person.vcf");
        let out = command()
            .args(["vcf", path, "--no-lookup", "--filter", LIMITS])
            .args(args)
            .output()
            .unwrap();
        text(&out.stderr)
    };
    assert!(
        ONE_PERSON.contains("ROW_NODEPTH"),
        "the file has an unknown row"
    );
    assert_eq!(
        run(&[]),
        "8 rows read, 4 kept, 3 left out, 1 unknown, 5 alleles match\n1 allele couldn't be judged: a value is missing. Add --keep-unknown to see it.\n"
    );
    assert_eq!(
        run(&["--keep-unknown"]),
        "8 rows read, 5 kept (1 of them unknown), 3 left out, 5 alleles match\n1 allele couldn't be judged: a value is missing.\n"
    );
    assert_eq!(
        run(&["-q"]),
        "1 row was left out because it couldn't be judged. 1 allele couldn't be judged: a value is missing. Add --keep-unknown to see it.\n"
    );
    assert_eq!(run(&["-q", "--keep-unknown"]), "");
    let mixed = command()
        .args([
            "vcf",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/filter/one-person.vcf"),
        ])
        .args(["--no-lookup", "--filter", "pass or gq > 1 and depth > 1"])
        .output()
        .unwrap();
    assert_eq!(
        text(&mixed.stderr),
        "Filter read as: pass or (gq > 1 and depth > 1)\n8 rows read, 8 kept, 0 left out, 0 unknown, 9 alleles match\n"
    );
}
