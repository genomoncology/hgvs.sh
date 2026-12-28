//! Outside-in checks for `hgvs vcf --filter` and `hgvs filter-fields` through the installed command.

use super::{command, row_of};
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    process::{Output, Stdio},
};

mod alleles;
mod columns;
mod counts;
mod diagram;
mod elsewhere;
mod empty;
mod family;
mod frequency;
mod generated;
mod handwritten;
mod in_a_page;
mod language;
mod laws;
mod lookups;
mod my_notes;
mod notes;
mod other_build;
mod output;
mod page;
mod people;
mod silent;
mod sort;
mod tumor_reads;
mod tumor_use;
mod two_hits;
mod uncounted;
mod without;

/// Invented rows on real alleles. The row names say which limit each one breaks.
const ONE_PERSON: &str = include_str!("one-person.vcf");
const LIMITS: &str = "pass and depth >= 20 and gq >= 30";
const HEADER: &str = "##fileformat=VCFv4.2\n##reference=GRCh38\n";

/// Answers any batch, so a test can look at what was asked. An allele whose base is N is refused.
fn service(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let results: Vec<Value> = body["variants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|variant| {
            if variant.as_str().is_some_and(|text| row_of(text).ends_with("|N")) {
                return json!({"status": "error", "input": variant, "error": {"code": "reference_mismatch", "message": "Mismatch"}});
            }
            json!({"status": "ok", "input": variant, "hgvs_g": "NC_000001.11:g.1A>T", "clinvar": {"status": "no_match"}})
        })
        .collect();
    let reply =
        json!({"assembly": "GRCh38", "releases": {"clinvar": "2026-01"}, "results": results});
    (200, reply.to_string(), Vec::new())
}

/// Pipes `vcf` into `hgvs vcf - ARGS` and returns the output and every request.
fn filter(vcf: &str, args: &[&str]) -> (Output, Vec<Call>) {
    in_a_page::agrees(&service, vcf, args);
    let shown: &[&str] = if args.contains(&"--out-format") {
        &["vcf", "-", "--fields", "clinvar"]
    } else {
        &["--json", "vcf", "-", "--fields", "clinvar"]
    };
    pipe(service, vcf, &[shown, args].concat())
}

fn pipe(
    service: impl Fn(&Call) -> (u16, String, Vec<(String, String)>) + Send + Sync,
    vcf: &str,
    args: &[&str],
) -> (Output, Vec<Call>) {
    serve(service, |url| {
        let mut child = command()
            .args(["--url", url])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let feed = vcf.to_owned();
        // The command may stop before it has read everything.
        let feeder = std::thread::spawn(move || drop(stdin.write_all(feed.as_bytes())));
        let output = child.wait_with_output()?;
        drop(feeder.join());
        Ok(output)
    })
    .unwrap()
}

fn rows(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn ids(output: &Output) -> Vec<String> {
    rows(output)
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect()
}

fn summary(output: &Output) -> Value {
    serde_json::from_slice(&output.stderr)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)))
}

/// The rows in each request, without their genome build. The tests of the notes look at the build, and
/// at the second question about a refused row.
fn asked(calls: &[Call]) -> Vec<Value> {
    calls
        .iter()
        .map(|call| {
            let body: Value = serde_json::from_str(&call.body).unwrap();
            let names = body["variants"].as_array().into_iter().flatten();
            names
                .map(|name| json!(row_of(name.as_str().unwrap())))
                .collect()
        })
        .collect()
}

#[test]
fn a_row_exactly_at_each_limit_stays_and_ruled_out_rows_are_never_sent() {
    let (out, calls) = filter(ONE_PERSON, &["--filter", LIMITS]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        ids(&out),
        ["ROW_LIMIT", "ROW_TWO", "ROW_SILENT", "ROW_NORECORD"]
    );
    assert_eq!(
        asked(&calls),
        [json!([
            "chr7|140753336|A|T",
            "chr17|7673776|G|A",
            "chr17|7673776|G|C",
            "chr1|942934|G|T",
            "chr1|10001|T|A"
        ])]
    );
    assert_eq!(
        summary(&out),
        json!({"rows_read": 8, "rows_kept": 4, "rows_unknown": 1, "alleles_matched": 5, "alleles_unknown": 1, "alleles_unknown_reasons": {"a value is missing": 1}, "alleles_looked_up": 5, "alleles_skipped_by_filter": 4, "alleles_not_looked_up": 0, "alleles_refused": 0})
    );
}

#[test]
fn an_unknown_row_is_counted_and_returned_when_asked() {
    let (out, calls) = filter(ONE_PERSON, &["--filter", LIMITS, "--keep-unknown"]);
    assert_eq!(out.status.code(), Some(0));
    let kept = rows(&out);
    assert_eq!(
        ids(&out),
        [
            "ROW_LIMIT",
            "ROW_NODEPTH",
            "ROW_TWO",
            "ROW_SILENT",
            "ROW_NORECORD"
        ]
    );
    assert_eq!(kept[0]["matched"], json!(["T"]));
    assert_eq!(kept[1]["matched"], json!([]), "unknown is not a match");
    assert_eq!(asked(&calls)[0].as_array().unwrap().len(), 6);
    assert_eq!(
        summary(&out),
        json!({"rows_read": 8, "rows_kept": 5, "rows_unknown": 1, "alleles_matched": 5, "alleles_unknown": 1, "alleles_unknown_reasons": {"a value is missing": 1}, "alleles_looked_up": 6, "alleles_skipped_by_filter": 3, "alleles_not_looked_up": 0, "alleles_refused": 0})
    );
}

#[test]
fn a_wrong_filter_stops_before_the_file_is_opened() {
    let (out, calls) = serve(service, |url| {
        command()
            .args(["--url", url, "--json", "vcf", "no-such-file.vcf"])
            .args(["--filter", "pass and dpeth >= 20"])
            .output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty() && calls.is_empty());
    let error = &summary(&out)["error"];
    assert_eq!(error["code"], "invalid_filter");
    assert_eq!(
        error["message"],
        "Unknown field 'dpeth' at character 10. Did you mean 'depth'?"
    );
    assert_eq!(
        error["details"],
        json!({"position": 10, "length": 5, "suggestion": "depth"})
    );

    let out = command()
        .args([
            "vcf",
            "no-such-file.vcf",
            "--filter",
            "pass and dpeth >= 20",
        ])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "invalid_filter: Unknown field 'dpeth' at character 10. Did you mean 'depth'?\n  pass and dpeth >= 20\n           ^^^^^\n"
    );
}

#[test]
fn without_a_lookup_no_connection_is_made_and_the_assembly_does_not_matter() {
    let mouse = ONE_PERSON.replace("length=248956422", "length=195471971");
    let (out, calls) = filter(&mouse, &["--filter", LIMITS, "--no-lookup"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(calls.is_empty(), "nothing may reach the service");
    assert_eq!(
        rows(&out)[1],
        json!({"row": 6, "chrom": "chr17", "pos": 7673776, "id": "ROW_TWO", "ref": "G", "matched": ["A", "C"], "alts": [
            {"alt": "A", "status": "not_looked_up", "reason": "lookup is off"},
            {"alt": "C", "status": "not_looked_up", "reason": "lookup is off"}
        ]})
    );
    assert_eq!(
        summary(&out),
        json!({"rows_read": 8, "rows_kept": 4, "rows_unknown": 1, "alleles_matched": 5, "alleles_unknown": 1, "alleles_unknown_reasons": {"a value is missing": 1}, "alleles_looked_up": 0, "alleles_skipped_by_filter": 4, "alleles_not_looked_up": 5, "alleles_refused": 0})
    );
}

#[test]
fn without_a_lookup_a_long_file_does_not_ask_for_the_limit() {
    let rows: String = (1..=2_000)
        .map(|pos| format!("chr1\t{pos}\t.\tG\tA\t50\tPASS\t.\n"))
        .collect();
    let vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n{rows}");
    for args in [&["--no-lookup"][..], &["--no-lookup", "--filter", "pass"]] {
        let (out, calls) = filter(&vcf, args);
        assert_eq!(
            out.stdout.iter().filter(|byte| **byte == b'\n').count(),
            2_000
        );
        assert!(
            calls.is_empty(),
            "nothing may reach the service, /info included"
        );
    }
}

#[test]
fn every_condition_must_hold_for_the_same_allele() {
    // A has 4 of 40 reads and C has 20 of 40, so only C has enough of them.
    let vcf = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n\
         chr17\t100\ttwo\tG\tA,C\t50\tPASS\t.\tGT:AD\t1/2:16,4,20\n"
    );
    let (out, calls) = filter(&vcf, &["--filter", "allele_fraction >= 0.5"]);
    assert_eq!(rows(&out)[0]["matched"], json!(["C"]));
    assert_eq!(asked(&calls), [json!(["chr17|100|G|C"])]);
    assert_eq!(
        rows(&out)[0]["alts"][0],
        json!({"alt": "A", "status": "not_looked_up", "reason": "ruled out by the filter"})
    );
    assert_eq!(summary(&out)["alleles_skipped_by_filter"], 1);
    assert_eq!(summary(&out)["alleles_not_looked_up"], 0);

    let (out, calls) = filter(&vcf, &["--filter", "alt = A and allele_fraction >= 0.5"]);
    assert!(
        out.stdout.is_empty() && calls.is_empty(),
        "no allele has both"
    );
    assert_eq!(summary(&out)["rows_kept"], 0);
}

#[test]
fn a_file_with_several_samples_needs_a_name() {
    let vcf = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tMOTHER\tCHILD\n\
         chr1\t100\tmother\tG\tA\t50\tPASS\t.\tGT:DP\t0/1:30\t0/0:10\n\
         chr1\t200\tchild\tG\tA\t50\tPASS\t.\tGT:DP\t0/0:10\t0/1:30\n"
    );
    for (name, kept) in [("MOTHER", "mother"), ("CHILD", "child")] {
        let args = ["--filter", "depth >= 20", "--sample", name, "--no-lookup"];
        assert_eq!(ids(&filter(&vcf, &args).0), [kept]);
    }
    for (args, message) in [
        (
            &["--filter", "depth >= 20"][..],
            "This file has 2 samples: MOTHER, CHILD. The filter reads one sample's values, so add --sample NAME.",
        ),
        (
            &["--filter", "depth >= 20", "--sample", "FATHER"],
            "This file has no sample 'FATHER'. It has MOTHER, CHILD.",
        ),
    ] {
        let (out, calls) = filter(&vcf, args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty() && calls.is_empty());
        assert_eq!(summary(&out)["error"]["message"], message);
    }
    // No condition reads a sample, so there is nothing to choose.
    let (out, _) = filter(&vcf, &["--filter", "position < 150", "--no-lookup"]);
    assert_eq!(ids(&out), ["mother"]);
}

#[test]
fn a_failure_names_the_row_in_the_file_not_the_row_in_the_output() {
    let vcf = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n\
         chr1\t1\ta\tG\tA\t1\tPASS\t.\n\
         chr1\t2\tb\tG\tA\t50\tPASS\t.\n\
         chr1\t3\tc\tG\tA\t1\tPASS\t.\n\
         chr1\tbad\td\tG\tA\t50\tPASS\t.\n"
    );
    let args = ["--filter", "quality >= 20", "--batch-size", "1"];
    let (out, calls) = filter(&vcf, &args);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(ids(&out), ["b"], "finished rows stay");
    assert_eq!(asked(&calls), [json!(["chr1|2|G|A"])]);
    assert_eq!(summary(&out)["first_unfinished"], 4);
}

#[test]
fn answers_go_back_to_their_own_rows_when_rows_between_them_are_dropped() {
    let mut vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n");
    for row in 1..=900 {
        let alt = if row % 9 == 0 { "N" } else { "A" };
        vcf.push_str(&format!(
            "chr1\t{row}\tr{row}\tG\t{alt}\t{}\tPASS\t.\n",
            row % 3
        ));
    }
    let args = ["--filter", "quality = 0", "--batch-size", "7"];
    let (out, _) = filter(&vcf, &args);
    let kept = rows(&out);
    assert_eq!(kept.len(), 300);
    for (index, row) in kept.iter().enumerate() {
        let number = (index + 1) * 3;
        assert_eq!(row["row"], number);
        let expected = if number % 9 == 0 { "error" } else { "ok" };
        assert_eq!(row["alts"][0]["status"], expected, "row {number}");
    }
    assert_eq!(summary(&out)["alleles_refused"], 100);
}
