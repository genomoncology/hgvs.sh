//! Alleles that nobody could judge, beside others of the same row that match. A table and its
//! counts leave them out and say so. JSON and VCF keep each row whole.

use super::{
    HEADER,
    in_a_page::{Page, agrees, complete},
    pipe, service, summary,
};
use hgvs_loopback::Call;
use serde_json::{Value, json};

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n";
/// The service refuses an allele whose base is N, and finds the others in no ClinVar record.
const ROWS: &str = "chr1\t1\t.\tG\tA,*\t.\tPASS\t.\tGT:DP\t1/2:30
chr1\t2\t.\tG\tA,<NON_REF>\t.\tPASS\t.\tGT:DP\t0/1:30
chr1\t3\t.\tG\tA,N\t.\tPASS\t.\tGT:DP\t1/2:30
chr1\t4\t.\tG\tT\t.\tPASS\t.\tGT:DP\t0/1:30
chr1\t5\t.\tG\t*\t.\tPASS\t.\tGT:DP\t0/1:30
";
const FILTERS: [&str; 3] = [
    "not clinvar = \"Benign\"",
    "not clinvar = \"Benign\" and depth >= 20",
    "clinvar = \"Benign\" or not clinvar = \"Benign\"",
];
const MATCHING: [&str; 4] = ["1\tA\tyes", "2\tA\tyes", "3\tA\tyes", "4\tT\tyes"];
const WITH_UNKNOWN: [&str; 7] = [
    "1\tA\tyes",
    "1\t*\tunknown",
    "2\tA\tyes",
    "3\tA\tyes",
    "3\tN\tunknown",
    "4\tT\tyes",
    "5\t*\tunknown",
];

fn file(rows: &str) -> String {
    [HEADER, COLUMNS, rows].concat()
}

/// The rows of a table without its header, and what stood beside it on the error stream.
fn table(vcf: &str, args: &[&str]) -> (Vec<String>, String) {
    let out = pipe(service, vcf, &[&["vcf", "-"], args].concat()).0;
    let [table, said] = [out.stdout, out.stderr].map(|text| String::from_utf8(text).unwrap());
    let lines = table.lines().skip(1).map(str::to_owned).collect();
    (lines, said)
}

fn check(
    vcf: &str,
    filter: &str,
    matching: &[&str],
    with_unknown: &[&str],
    why: &str,
    advice: &str,
) {
    let (yes, unknown) = (matching.len(), with_unknown.len() - matching.len());
    for (keeps, lines) in [(false, matching), (true, with_unknown)] {
        let what = format!("{filter}, {keeps}");
        let option: &[_] = if keeps { &["--keep-unknown"] } else { &[] };
        let args = |more: &[&'static str]| [&["--tsv", "--filter", filter], option, more].concat();

        let (written, said) = table(vcf, &args(&["--columns", "position,alt,matched"]));
        assert_eq!(written, lines, "{what}");
        let counts: Value = said
            .lines()
            .find_map(|line| serde_json::from_str(line).ok())
            .unwrap();
        assert_eq!(counts["alleles_matched"], yes, "{what}");
        assert_eq!(counts["alleles_unknown"], unknown, "{what}");
        let (written, _) = table(vcf, &args(&["--columns", "position,alt"]));
        assert_eq!(written.len(), lines.len(), "{what}");
        let backwards = [
            "--columns",
            "position,alt,matched",
            "--sort",
            "position desc",
        ];
        let (mut written, _) = table(vcf, &args(&backwards));
        let mut wanted = lines.to_vec();
        written.sort();
        wanted.sort_unstable();
        assert_eq!(written, wanted, "sorted: {what}");

        let ask = json!({"filter": filter, "keepUnknown": keeps, "columns": ["position", "alt", "matched"]});
        let mut page = Page::open(&service, vcf, &ask).unwrap();
        let progress = page.progress();
        assert_eq!(progress["results"], yes, "{what}");
        assert_eq!(progress["unknown"], unknown, "{what}");
        assert_eq!(progress["listed"], lines.len(), "{what}");
        assert_eq!(progress["summary"], counts, "{what}");
        let saved = page.save("tsv").unwrap();
        assert!(saved.lines().skip(1).eq(lines.iter().copied()), "{saved}");

        // Also the VCF that a page saves.
        agrees(&service, vcf, &[&["--filter", filter], option].concat());

        let ask = ["vcf", "-", "--fields", "clinvar", "--filter", filter];
        let said = pipe(service, vcf, &[&ask[..], option].concat()).0;
        let said = String::from_utf8(said.stderr).unwrap();
        let advice = if keeps { "" } else { advice };
        let sentence = format!("{unknown} alleles couldn't be judged: {why}.{advice}");
        assert!(
            said.lines().any(|line| line == sentence),
            "{sentence}\n{said}"
        );
    }
}

#[test]
fn only_the_alleles_that_match_are_listed_and_counted() {
    for filter in FILTERS {
        let why = "spanning deletion (2), refused by the service (1)";
        let advice = " Add --keep-unknown to see them all.";
        check(&file(ROWS), filter, &MATCHING, &WITH_UNKNOWN, why, advice);
    }
}

#[test]
fn a_missing_genotype_is_no_match() {
    let rows = "chr1\t6\t.\tG\tA,C\t.\tPASS\t.\tGT:DP\t./.:30\n\
        chr1\t7\t.\tG\tT\t.\tPASS\t.\tGT:DP\t0/1:30\n";
    for filter in FILTERS {
        let lines = ["7\tT\tyes"];
        let all = ["6\tA\tunknown", "6\tC\tunknown", "7\tT\tyes"];
        // Nobody asks about them, because no answer could make them a match.
        let advice = " That is an upper limit, because not every allele was looked up. \
            Add --keep-unknown to look them all up and see those that are left.";
        check(
            &file(rows),
            filter,
            &lines,
            &all,
            "a value is missing",
            advice,
        );
    }
}

#[test]
fn json_and_vcf_keep_each_row_whole() {
    let vcf = file(ROWS);
    let ask = ["--filter", FILTERS[0]];
    let out = pipe(
        service,
        &vcf,
        &[&["--json", "vcf", "-", "--fields", "clinvar"], &ask[..]].concat(),
    )
    .0;
    let rows: Vec<_> = super::rows(&out)
        .iter()
        .map(|row| {
            (
                row["matched"].clone(),
                row["alts"].as_array().unwrap().len(),
            )
        })
        .collect();
    let wanted = [
        (json!(["A"]), 2),
        (json!(["A"]), 2),
        (json!(["A"]), 2),
        (json!(["T"]), 1),
    ];
    assert_eq!(rows, wanted);
    let counts = summary(&out);
    assert_eq!(
        counts["alleles_unknown_reasons"],
        json!({"refused by the service": 1, "spanning deletion": 2})
    );

    let args = [&["vcf", "-", "--out-format", "vcf"], &ask[..]].concat();
    let whole = |call: &Call| complete(&service, call);
    let out = pipe(whole, &vcf, &args).0;
    let written = String::from_utf8(out.stdout).unwrap();
    let rows: Vec<_> = written
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    let marks = [
        "HGVS_matched=1,.",
        "HGVS_matched=1,0",
        "HGVS_matched=1,.",
        "HGVS_matched=1",
    ];
    assert_eq!(rows.len(), marks.len(), "{written}");
    for (row, mark) in rows.iter().zip(marks) {
        let info = row.split('\t').nth(7).unwrap();
        assert!(
            info.split(';').any(|field| field == mark),
            "{mark} in {row}"
        );
    }
}
