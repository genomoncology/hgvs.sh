//! Files and lists whose positions are from the other genome build than the one asked for.
//!
//! The bases are those of the two reference genomes (UCSC hg19 and hg38). `chr7:140453136` is
//! *BRAF* V600E on GRCh37, and `chr17:7577538` *TP53* R248Q, whose base fits on GRCh38 by chance.

use super::{command, in_a_page, in_a_page::Page, pipe, row_of, summary};
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::process::Output;

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
/// What a pipeline writes when it's told the wrong genome.
const WRONG: &str =
    "##fileformat=VCFv4.2\n##reference=GRCh38\n##contig=<ID=chr7,length=159345973>\n";
const PATHOGENIC: &str = "clinvar has (\"Pathogenic\", \"Likely pathogenic\")";
const MISFITS: &str = "6 of 7 variants don't fit GRCh38 but fit GRCh37. If this file is on GRCh37, the other answers may be about other places.";

/// A variant, and the base of GRCh37 and of GRCh38 at its place.
const PLACES: [(&str, &str, &str); 18] = [
    ("chr7|140453136|A|T", "A", "T"),
    ("chr17|7577538|C|T", "C", "C"),
    ("chr17|7577120|C|T", "C", "G"),
    ("chr17|7578406|C|T", "C", "A"),
    ("chr12|25398284|C|T", "C", "G"),
    ("chr13|32914438|T|G", "T", "A"),
    ("chr1|115256529|T|C", "T", "A"),
    ("chr7|140753336|A|T", "T", "A"),
    ("chr17|7674220|C|T", "T", "C"),
    ("chr17|7673802|C|T", "T", "C"),
    ("chr17|7675088|C|T", "G", "C"),
    ("chr12|25245350|C|T", "T", "C"),
    // Wrong rows, which fit neither.
    ("chr7|140753336|C|G", "T", "A"),
    ("chr17|7674220|G|A", "T", "C"),
    ("chr17|7673802|G|A", "T", "C"),
    ("chr12|25245350|G|A", "T", "C"),
    (ODD, "T", "A"),
    // The same place on both.
    ("chr9|5073770|G|T", "G", "G"),
];
const ODD: &str = "chr1|115256529|C|G";
const ON_GRCH37: [&str; 7] = [
    "chr7|140453136|A|T",
    "chr17|7577538|C|T",
    "chr17|7577120|C|T",
    "chr17|7578406|C|T",
    "chr12|25398284|C|T",
    "chr13|32914438|T|G",
    "chr1|115256529|T|C",
];
const ON_GRCH38: [&str; 5] = [
    "chr7|140753336|A|T",
    "chr17|7674220|C|T",
    "chr17|7673802|C|T",
    "chr17|7675088|C|T",
    "chr12|25245350|C|T",
];

fn answer(call: &Call, holds_both: bool) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let build = body["assembly"].as_str().unwrap_or("GRCh38");
    let answer = |variant: &str| {
        let own = row_of(variant);
        let row = |name: &str| name.rsplit_once('|').unwrap().0.to_owned();
        let place = PLACES.iter().find(|(name, ..)| row(name) == row(own));
        let (_, old, new) = place.unwrap_or_else(|| panic!("{variant} has no bases here"));
        let written = variant.split('|').nth(2).unwrap();
        let (here, there) = if build == "GRCh37" {
            (old, new)
        } else {
            (new, old)
        };
        if *here != written {
            let mut details = json!({"expected_ref": written, "observed_ref": here});
            // It says so only for a row without its build.
            if holds_both && *there == written && own == variant {
                let other = if build == "GRCh37" {
                    "GRCh38"
                } else {
                    "GRCh37"
                };
                details["matching_assembly"] = json!(other);
            }
            let message = format!("You wrote {written}. The reference here is {here}.");
            return json!({"status": "error", "input": variant, "error": {"code": "reference_mismatch", "message": message, "details": details}});
        }
        let is_real = if build == "GRCh37" {
            &ON_GRCH37[..]
        } else {
            &ON_GRCH38[..]
        };
        let clinvar = if is_real.contains(&own) {
            json!({"records": [super::lookups::record(1, "germline", "Pathogenic", super::lookups::TWO_STARS)]})
        } else {
            json!({"status": "no_match"})
        };
        json!({"status": "ok", "input": variant, "hgvs_g": "NC_000001.11:g.1A>T", "clinvar": clinvar})
    };
    if let Some(variant) = body["variant"].as_str() {
        let mut row = answer(variant);
        if row["status"] == "error" {
            return (422, row.to_string(), Vec::new());
        }
        row["assembly"] = json!(build);
        row["releases"] = json!({"clinvar": "2026-01"});
        return (200, row.to_string(), Vec::new());
    }
    let variants = body["variants"].as_array().into_iter().flatten();
    let mut results: Vec<_> = variants
        .map(|variant| answer(variant.as_str().unwrap()))
        .collect();
    let mut releases = json!({"clinvar": "2026-01"});
    if body["fields"].to_string().contains("names") {
        releases["names"] = json!("test");
        for row in results.iter_mut().filter(|r| r["status"] == "ok") {
            row["names"] = json!([]);
            row["names_available"] = json!(0);
        }
    }
    let reply = json!({"assembly": build, "releases": releases, "results": results});
    (200, reply.to_string(), Vec::new())
}

fn both_builds(call: &Call) -> (u16, String, Vec<(String, String)>) {
    answer(call, true)
}

fn one_build(call: &Call) -> (u16, String, Vec<(String, String)>) {
    answer(call, false)
}

fn file<'a>(header: &str, variants: impl IntoIterator<Item = &'a &'a str>) -> String {
    let mut vcf = format!("{header}{COLUMNS}");
    for variant in variants {
        let [chrom, pos, reference, alt] = variant.split('|').collect::<Vec<_>>()[..] else {
            panic!("{variant}");
        };
        vcf += &format!("{chrom}\t{pos}\t.\t{reference}\t{alt}\t60\tPASS\t.\n");
    }
    vcf
}

/// `hgvs FORM vcf - ARGS`, and the page asked the same if it can be.
fn ask(vcf: &str, form: &[&str], args: &[&str]) -> Output {
    let shown = [form, &["vcf", "-", "--fields", "clinvar"], args].concat();
    pipe(both_builds, vcf, &shown).0
}

fn said(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn printed(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn a_file_on_the_other_build_never_looks_like_nothing_was_found() {
    let vcf = file(WRONG, &ON_GRCH37);
    let line = format!("{MISFITS} Add --force-assembly GRCh37.");
    for filter in [&[][..], &["--filter", PATHOGENIC]] {
        for quiet in [&[][..], &["--quiet"]] {
            for form in ["ndjson", "vcf"] {
                let args = [filter, &["--out-format", form]].concat();
                let out = ask(&vcf, quiet, &args);
                let said = said(&out);
                let what = format!("{quiet:?} {args:?}: {said}");
                assert_eq!(out.status.code(), Some(1), "{what}");
                assert_eq!(said.matches(&line).count(), 1, "{what}");
                let quiet_lines = if filter.is_empty() { 1 } else { 2 };
                let is_short = said.lines().count() == quiet_lines;
                assert_eq!(is_short, !quiet.is_empty(), "{what}");
            }
        }
        in_a_page::agrees(&both_builds, &vcf, &["--filter", PATHOGENIC]);
    }
    let found = json!({"assembly": "GRCh37", "misfits": 6, "compared": 7, "likely": true, "note": MISFITS, "add": "--force-assembly GRCh37"});
    for form in ["--json", "--tsv"] {
        let args = ["--filter", PATHOGENIC];
        let out = ask(&vcf, &[form], &args);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(summary(&out)["other_assembly"], found);
        assert_eq!(summary(&out)["rows_kept"], 0);
        let out = ask(&vcf, &[form, "--quiet"], &args);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(
            summary(&out),
            json!({"other_assembly": found, "rows_unknown": 6, "alleles_unknown": 6, "alleles_unknown_reasons": {"refused by the service": 6}})
        );
    }
}

/// What a filter says about rows that the service refused, also when quiet.
fn left_out(rows: usize) -> String {
    let (were, alleles, them) = if rows == 1 {
        ("row was left out because it", "allele", "it")
    } else {
        ("rows were left out because they", "alleles", "them all")
    };
    format!(
        "{rows} {were} couldn't be judged. {rows} {alleles} couldn't be judged: refused by the service. Add --keep-unknown to see {them}.\n"
    )
}

#[test]
fn the_build_that_was_asked_for_is_the_only_one_asked() {
    let vcf = file(WRONG, &ON_GRCH37);
    let (out, calls) = pipe(both_builds, &vcf, &["vcf", "-", "--fields", "clinvar"]);
    assert_eq!(printed(&out).lines().count(), 7, "every row is still there");
    assert!(calls.iter().all(|call| !call.body.contains("GRCh37")));
}

#[test]
fn the_option_named_is_one_that_works() {
    // The header names nothing, so --assembly is enough, in both directions.
    let bare = "##fileformat=VCFv4.2\n";
    for (variants, asked, other) in [
        (&ON_GRCH37[..], "GRCh38", "GRCh37"),
        (&ON_GRCH38[..], "GRCh37", "GRCh38"),
    ] {
        let vcf = file(bare, variants);
        let out = ask(&vcf, &[], &["--assembly", asked]);
        assert_eq!(out.status.code(), Some(1));
        assert!(
            said(&out).contains(&format!("--assembly {other}")),
            "{}",
            said(&out)
        );
        assert!(!said(&out).contains("--force"), "{}", said(&out));
        let out = ask(&vcf, &[], &["--assembly", other]);
        assert_eq!(out.status.code(), Some(0), "{}", said(&out));
        assert!(!said(&out).contains("GRCh"), "{}", said(&out));
    }
}

#[test]
fn a_right_file_with_an_odd_row_has_a_note_and_no_failure() {
    let odd = ["chr7|140453136|A|T"];
    let vcf = file(WRONG, ON_GRCH38.iter().chain(&odd));
    let args = ["--filter", PATHOGENIC];
    let out = ask(&vcf, &[], &args);
    assert_eq!(out.status.code(), Some(0));
    let line = "1 of 6 variants doesn't fit GRCh38 but fits GRCh37, perhaps by chance. If this file is on GRCh37, add --force-assembly GRCh37.";
    assert!(
        said(&out).lines().any(|said| said == line),
        "{}",
        said(&out)
    );
    assert!(in_a_page::agrees(&both_builds, &vcf, &args));
    // Nothing is said about a right file.
    let out = ask(&file(WRONG, &ON_GRCH38), &["--json"], &args);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(summary(&out).get("other_assembly"), None);
}

#[test]
fn a_few_misfits_are_named_but_can_be_chance() {
    // Four bases that are wrong for another reason all fit by chance in 1 of 270 files.
    let sentences = [
        "1 of 1 variants doesn't fit GRCh38 but fits GRCh37. If this file is on GRCh37, add --force-assembly GRCh37.\n",
        "1 of 2 variants doesn't fit GRCh38 but fits GRCh37. If this file is on GRCh37, the other answers may be about other places. Add --force-assembly GRCh37.\n",
        "2 of 3 variants don't fit GRCh38 but fit GRCh37. If this file is on GRCh37, the other answers may be about other places. Add --force-assembly GRCh37.\n",
        "3 of 4 variants don't fit GRCh38 but fit GRCh37. If this file is on GRCh37, the other answers may be about other places. Add --force-assembly GRCh37.\n",
    ];
    for (rows, sentence) in (1..).zip(sentences) {
        let vcf = file(WRONG, &ON_GRCH37[..rows]);
        let args = ["--filter", PATHOGENIC];
        let out = ask(&vcf, &["--quiet"], &args);
        assert_eq!(out.status.code(), Some(i32::from(rows == 4)), "{rows}");
        let wrong = sentence.split(' ').next().unwrap().parse().unwrap();
        assert_eq!(said(&out), format!("{sentence}{}", left_out(wrong)));
        let found = summary(&ask(&vcf, &["--json"], &args));
        assert_eq!(found["other_assembly"]["likely"], false, "{rows}");
        assert!(in_a_page::agrees(&both_builds, &vcf, &args));
    }
}

#[test]
fn a_file_with_many_wrong_bases_fails_whatever_the_reason() {
    // On GRCh38 each of these has the base of its other strand, and none fits GRCh37.
    let strand = [
        "chr7|140753336|C|G",
        "chr17|7674220|G|A",
        "chr17|7673802|G|A",
        "chr12|25245350|G|A",
    ];
    let right = |rows: usize| {
        ON_GRCH38
            .iter()
            .copied()
            .cycle()
            .take(rows)
            .collect::<Vec<_>>()
    };
    let with = |rows: usize, bad: usize| [&right(rows - bad)[..], &strand[..bad]].concat();
    let cases = [
        ("four rows on the other build", ON_GRCH37[..4].to_vec(), 1),
        ("four rows from the other strand", strand.to_vec(), 1),
        ("one bad row of five", with(5, 1), 0),
        ("two bad rows of five", with(5, 2), 0),
        ("two bad rows and nothing else", strand[..2].to_vec(), 0),
        ("three bad rows of five", with(5, 3), 1),
        ("three bad rows of twelve", with(12, 3), 1),
        ("three bad rows of thirteen", with(13, 3), 0),
        ("three bad rows of a hundred", with(100, 3), 0),
    ];
    for (what, variants, code) in cases {
        let vcf = file(WRONG, &variants);
        for args in [&[][..], &["--filter", PATHOGENIC]] {
            let out = ask(&vcf, &["--quiet"], args);
            assert_eq!(out.status.code(), Some(code), "{what}: {}", said(&out));
            let lines = if args.is_empty() { 1 } else { 2 };
            assert_eq!(said(&out).lines().count(), lines, "{what}: {}", said(&out));
        }
        assert!(
            in_a_page::agrees(&both_builds, &vcf, &["--filter", PATHOGENIC]),
            "{what}"
        );
        let list = variants.join("\n");
        let (out, _) = pipe(
            both_builds,
            &list,
            &["annotate", "-", "--fields", "clinvar"],
        );
        assert_eq!(
            out.status.code(),
            Some(code),
            "{what} as a list: {}",
            said(&out)
        );
    }
}

#[test]
fn a_row_with_several_alleles_counts_once() {
    let odd = "chr7\t140453136\t.\tA\tC,G,T\t60\tPASS\t.\n";
    let vcf = file(WRONG, &ON_GRCH38) + odd;
    let out = ask(&vcf, &["--quiet"], &["--filter", PATHOGENIC]);
    assert_eq!(out.status.code(), Some(0));
    assert!(
        said(&out)
            .starts_with("1 of 6 variants doesn't fit GRCh38 but fits GRCh37, perhaps by chance."),
        "{}",
        said(&out)
    );
    assert!(in_a_page::agrees(
        &both_builds,
        &vcf,
        &["--filter", PATHOGENIC]
    ));
}

#[test]
fn a_row_is_wrong_if_one_allele_is_whichever_comes_first() {
    let service = |call: &Call| {
        let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
        let variants = body["variants"].as_array().into_iter().flatten();
        let results = variants.map(|variant| {
            if !row_of(variant.as_str().unwrap()).ends_with("|T") {
                return json!({"status": "ok", "input": variant, "hgvs_g": "NC_000001.11:g.1A>C", "clinvar": {"status": "no_match"}});
            }
            json!({"status": "error", "input": variant, "error": {"code": "reference_mismatch", "message": "Mismatch.", "details": {"expected_ref": "A", "observed_ref": "G"}}})
        });
        let results: Vec<_> = results.collect();
        let reply =
            json!({"assembly": "GRCh38", "releases": {"clinvar": "2026-01"}, "results": results});
        (200, reply.to_string(), Vec::new())
    };
    for alts in ["C,T", "T,C"] {
        let vcf = format!("{WRONG}{COLUMNS}chr1\t1000\t.\tA\t{alts}\t60\tPASS\t.\n");
        let form = ["--quiet", "vcf", "-", "--fields", "clinvar"];
        let args = ["--filter", PATHOGENIC];
        let (out, _) = pipe(service, &vcf, &[&form[..], &args].concat());
        assert!(
            said(&out).starts_with("1 of 1 variants doesn't have the reference's bases."),
            "{alts}: {}",
            said(&out)
        );
        assert!(in_a_page::agrees(&service, &vcf, &args), "{alts}");
    }
}

/// The base of a made-up genome.
fn base(build: &str, position: u64) -> usize {
    let mut mixed = position * 2 + u64::from(build == "GRCh37");
    for _ in 0..3 {
        mixed = (mixed ^ (mixed >> 31)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    usize::try_from(mixed >> 62).unwrap()
}

/// Knows two genomes that have nothing to do with each other.
fn random_genomes(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let build = body["assembly"].as_str().unwrap_or("GRCh38");
    let other = if build == "GRCh37" {
        "GRCh38"
    } else {
        "GRCh37"
    };
    let variants = body["variants"].as_array().into_iter().flatten();
    let results = variants.map(|variant| {
        let name = variant.as_str().unwrap();
        let mut parts = name.split('|').skip(1);
        let position = parts.next().unwrap().parse().unwrap();
        let written = parts.next().unwrap();
        let fits = |build| BASES[base(build, position)] == written;
        if fits(build) {
            return json!({"status": "ok", "input": variant, "hgvs_g": "NC_000001.11:g.1A>T", "clinvar": {"status": "no_match"}});
        }
        let mut details = json!({"expected_ref": written});
        if fits(other) && row_of(name) == name {
            details["matching_assembly"] = json!(other);
        }
        json!({"status": "error", "input": variant, "error": {"code": "reference_mismatch", "message": "Mismatch.", "details": details}})
    });
    let results: Vec<_> = results.collect();
    let reply = json!({"assembly": build, "releases": {"clinvar": "2026-01"}, "results": results});
    (200, reply.to_string(), Vec::new())
}

/// Each stands across from its complement.
const BASES: [&str; 4] = ["A", "C", "G", "T"];

#[test]
fn only_the_other_build_is_taken_for_the_other_build() {
    let kinds = [
        "right",
        "other build",
        "other strand",
        "swapped",
        "half other strand",
    ];
    for kind in kinds {
        for rows in [4, 20, 100] {
            for number in 0..10 {
                let mut misfits = 0;
                let mut vcf = format!("{WRONG}{COLUMNS}");
                for row in 0..rows {
                    let position = 1_000 + number * 1_000 + row * 7;
                    let here = base("GRCh38", position);
                    let written = match kind {
                        "other build" => base("GRCh37", position),
                        "other strand" => 3 - here,
                        "swapped" => (here + 1) % 4,
                        "half other strand" if row % 2 == 0 => 3 - here,
                        _ => here,
                    };
                    misfits += u64::from(written != here);
                    let alt = if kind == "swapped" {
                        here
                    } else {
                        (written + 1) % 4
                    };
                    vcf += &format!(
                        "chr1\t{position}\t.\t{}\t{}\t60\tPASS\t.\n",
                        BASES[written], BASES[alt]
                    );
                }
                let (out, _) = pipe(
                    random_genomes,
                    &vcf,
                    &["--json", "vcf", "-", "--fields", "clinvar"],
                );
                let found = summary(&out);
                let what = format!("{kind}, {rows} rows, file {number}: {found}");
                let is_other = kind == "other build" && rows > 4;
                let fails = misfits >= 3 && misfits * 4 >= rows;
                assert_eq!(out.status.code(), Some(i32::from(fails)), "{what}");
                assert_eq!(
                    found["other_assembly"]["likely"] == true,
                    is_other,
                    "{what}"
                );
                assert!(
                    found.get("other_assembly").is_none() || found.get("wrong_bases").is_none(),
                    "{what}"
                );
                if kind == "right" {
                    assert_eq!(found["alleles_refused"], 0, "{what}");
                } else if rows > 4 {
                    assert_eq!(found.get("wrong_bases").is_none(), is_other, "{what}");
                }
            }
        }
    }
}

#[test]
fn a_bad_row_in_a_file_on_the_other_build_leaves_both_possibilities() {
    let vcf = file(WRONG, ON_GRCH37.iter().chain(&[ODD]));
    let note = "7 of 8 variants don't fit GRCh38, and 6 of them fit GRCh37. Check whether this file is on GRCh37. If not, check whether the bases are from the gene's other strand, or REF and ALT are swapped.";
    let args = ["--filter", PATHOGENIC];
    let out = ask(&vcf, &["--quiet"], &args);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(said(&out), format!("{note}\n{}", left_out(7)));
    let found = summary(&ask(&vcf, &["--json"], &args));
    assert_eq!(
        found["wrong_bases"],
        json!({"misfits": 7, "fit_neither": 1, "compared": 8, "note": note})
    );
    assert_eq!(found.get("other_assembly"), None);
    assert!(in_a_page::agrees(&both_builds, &vcf, &args));
}

#[test]
fn bases_that_fit_neither_build_say_what_to_check() {
    // Each C is a G on the other strand. One of them fits GRCh37.
    let strand = [
        "chr17|7674220|G|A",
        "chr17|7673802|G|A",
        "chr17|7675088|G|A",
    ];
    let places = strand.map(|variant| (variant, "T", "C"));
    let service = move |call: &Call| {
        let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
        let results = body["variants"].as_array().into_iter().flatten().map(|variant| {
            let row = row_of(variant.as_str().unwrap());
            assert!(places.iter().any(|(name, ..)| row == *name));
            let mut details = json!({"expected_ref": "G", "observed_ref": "C"});
            if variant == strand[2] {
                details["matching_assembly"] = json!("GRCh37");
            }
            json!({"status": "error", "input": variant, "error": {"code": "reference_mismatch", "message": "Mismatch.", "details": details}})
        });
        let results: Vec<_> = results.collect();
        (
            200,
            json!({"assembly": "GRCh38", "releases": {"clinvar": "2026-01"}, "results": results})
                .to_string(),
            Vec::new(),
        )
    };
    let vcf = file(WRONG, &strand);
    let (out, _) = pipe(
        service,
        &vcf,
        &["--quiet", "vcf", "-", "--fields", "clinvar"],
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        said(&out),
        "3 of 3 variants don't fit GRCh38, and 2 of them don't fit GRCh37 either. Check whether the bases are from the gene's other strand, or REF and ALT are swapped.\n"
    );
}

#[test]
fn a_service_with_one_build_says_nothing_about_the_other() {
    let vcf = file(WRONG, &ON_GRCH37);
    let args = ["--json", "vcf", "-", "--fields", "clinvar"];
    let (out, _) = pipe(one_build, &vcf, &args);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(summary(&out)["alleles_refused"], 6);
    assert!(!printed(&out).contains("GRCh37") && !said(&out).contains("GRCh37"));
    let note = "6 of 7 variants don't have the reference's bases. Check whether the bases are from the gene's other strand, or REF and ALT are swapped.";
    assert_eq!(
        summary(&out)["wrong_bases"],
        json!({"misfits": 6, "compared": 7, "note": note})
    );
}

#[test]
fn a_list_on_the_other_build_says_so_too() {
    let list = ON_GRCH37.join("\n");
    let line = "6 of 7 variants don't fit GRCh38 but fit GRCh37. If this list is on GRCh37, the other answers may be about other places.";
    let args = ["annotate", "-", "--fields", "clinvar"];
    for quiet in [&[][..], &["--quiet"]] {
        let (out, _) = pipe(both_builds, &list, &[quiet, &args].concat());
        assert_eq!(out.status.code(), Some(1));
        let last = said(&out).lines().last().unwrap().to_owned();
        assert_eq!(last, format!("{line} Add --assembly GRCh37."));
    }
    let (out, _) = pipe(both_builds, &list, &[&["--json"], &args[..]].concat());
    assert_eq!(out.status.code(), Some(1));
    let counts = summary(&out);
    assert_eq!(
        (&counts["failed"], &counts["other_assembly"]["note"]),
        (&json!(6), &json!(line))
    );
    // -q --json and -q --tsv silence failure counts but keep the wrong-build warning.
    for fmt in ["--json", "--tsv"] {
        let (out, _) = pipe(both_builds, &list, &[&["-q", fmt], &args[..]].concat());
        assert_eq!(out.status.code(), Some(1));
        let quiet_summary = summary(&out);
        assert_eq!(quiet_summary.get("failed"), None);
        assert_eq!(quiet_summary.get("faults"), None);
        assert_eq!(quiet_summary["other_assembly"]["note"], json!(line));
    }
    let (out, _) = pipe(one_build, &list, &[&["-q", "--json"], &args[..]].concat());
    assert_eq!(out.status.code(), Some(1));
    let quiet_wrong = summary(&out);
    assert_eq!(quiet_wrong.get("failed"), None);
    assert!(
        quiet_wrong["wrong_bases"]["note"]
            .as_str()
            .is_some_and(|n| n.contains("6 of 7 variants"))
    );
    // One odd row among right ones.
    let list = [&ON_GRCH38[..], &["chr17|7577120|C|T"]].concat().join("\n");
    let (out, _) = pipe(both_builds, &list, &args);
    assert_eq!(out.status.code(), Some(0));
    assert!(said(&out).contains("1 of 6 variants doesn't fit GRCh38"));
}

#[test]
fn a_list_to_search_for_says_so_too() {
    let list = [&ON_GRCH37[..1], &ON_GRCH37[2..]].concat().join("\n");
    let (out, _) = pipe(both_builds, &list, &["--quiet", "search", "-"]);
    assert_eq!(out.status.code(), Some(1));
    let line = "6 of 6 variants don't fit GRCh38 but fit GRCh37. If this list is on GRCh37, add --assembly GRCh37.";
    assert_eq!(said(&out).lines().last(), Some(line), "{}", said(&out));
}

#[test]
fn a_single_refusal_names_the_build_that_fits() {
    let ask = |service: fn(&Call) -> _, variant: &str| {
        serve(service, |url| {
            let args = ["--url", url, "annotate", variant, "--fields", "clinvar"];
            command().args(args).output()
        })
        .unwrap()
        .0
    };
    let out = ask(both_builds, "chr7|140453136|A|T");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        said(&out),
        "reference_mismatch: You wrote A. The reference here is T. It fits GRCh37. If you mean GRCh37, ask for that build.\n"
    );
    let out = ask(one_build, "chr7|140453136|A|T");
    assert_eq!(
        said(&out),
        "reference_mismatch: You wrote A. The reference here is T.\n"
    );
}

#[test]
fn a_message_that_names_the_build_already_is_left_alone() {
    let message =
        "You wrote A. The reference here is T. On GRCh37 this place has the base you wrote.";
    let service = |_: &Call| {
        let error = json!({"code": "reference_mismatch", "message": message, "details": {"matching_assembly": "GRCh37"}});
        (
            422,
            json!({"status": "error", "error": error}).to_string(),
            Vec::new(),
        )
    };
    let (out, _) = serve(service, |url| {
        command()
            .args(["--url", url, "annotate", "chr7|140453136|A|T"])
            .output()
    })
    .unwrap();
    assert_eq!(said(&out), format!("reference_mismatch: {message}\n"));
}

#[test]
fn a_header_that_contradicts_the_build_says_what_helps() {
    let reference = |build: &str| format!("##fileformat=VCFv4.2\n##reference={build}\n");
    let both = "##fileformat=VCFv4.2\n##reference=GRCh37\n##contig=<ID=chr1,length=248956422>\n";
    let cases = [
        (
            reference("GRCh37"),
            None,
            "VCF ##reference names GRCh37, not GRCh38. Add --assembly GRCh37.",
        ),
        (
            reference("GRCh37"),
            Some("GRCh38"),
            "VCF ##reference names GRCh37, not GRCh38. Use --assembly GRCh37, or --force-assembly GRCh38 if the header is wrong.",
        ),
        (
            WRONG.to_owned(),
            Some("GRCh37"),
            "VCF contig lengths indicate GRCh38, not GRCh37. Use --assembly GRCh38, or --force-assembly GRCh37 if the header is wrong.",
        ),
        (
            both.to_owned(),
            None,
            "VCF ##reference names GRCh37, not GRCh38. Add --force-assembly GRCh38 or --force-assembly GRCh37, whichever this file uses.",
        ),
    ];
    for (header, asked, message) in cases {
        let vcf = file(&header, &ON_GRCH37);
        let args = asked.map_or(vec![], |build| vec!["--assembly", build]);
        let (out, calls) = pipe(both_builds, &vcf, &[&["vcf", "-"], &args[..]].concat());
        assert!(calls.is_empty());
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(said(&out), format!("unsupported_assembly: {message}\n"));
    }
}

#[test]
fn a_person_can_overrule_a_wrong_header() {
    let vcf = file(WRONG, &ON_GRCH37);
    let force = ["--force-assembly", "GRCh37"];
    let note = "Read as GRCh37, though its header says GRCh38.";
    let args = [&["--filter", PATHOGENIC], &force[..]].concat();
    let out = ask(&vcf, &[], &args);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_eq!(printed(&out).lines().count(), 7);
    assert_eq!(said(&out).matches(note).count(), 1);
    assert!(!said(&out).contains("fit"), "{}", said(&out));
    let out = ask(&vcf, &["--quiet"], &args);
    assert_eq!(said(&out), format!("{note}\n"), "also when quiet");
    let counts = summary(&ask(&vcf, &["--json"], &args));
    assert_eq!(
        counts["read_as"],
        json!({"assembly": "GRCh37", "header_says": "GRCh38"})
    );
    // It overrules nothing where the header agrees or is silent.
    for header in [
        "##fileformat=VCFv4.2\n",
        "##fileformat=VCFv4.2\n##reference=hg19\n",
    ] {
        let out = ask(&file(header, &ON_GRCH37), &["--json"], &args);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(summary(&out).get("read_as"), None);
    }
    let both = [&force[..], &["--assembly", "GRCh37"]].concat();
    assert_eq!(ask(&vcf, &[], &both).status.code(), Some(2));
}

#[test]
fn a_saved_file_that_was_overruled_does_not_start_the_mistake_again() {
    let vcf = file(WRONG, &ON_GRCH37);
    let force = ["--force-assembly", "GRCh37", "--out-format", "vcf"];
    let saved = printed(&ask(&vcf, &[], &force));
    let sign = "##HGVS_read_as=<ID=GRCh37,Description=\"Positions were read as GRCh37, though this header says GRCh38\">\n";
    assert_eq!(saved.matches(sign).count(), 1, "{saved}");
    let out = ask(&saved, &[], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        said(&out),
        "unsupported_assembly: VCF ##HGVS_read_as names GRCh37, not GRCh38. Add --assembly GRCh37.\n"
    );
    let again = ask(
        &saved,
        &[],
        &["--assembly", "GRCh37", "--out-format", "vcf"],
    );
    assert_eq!(again.status.code(), Some(0), "{}", said(&again));
    assert_eq!(printed(&again).matches(sign).count(), 1);
    // Somebody may change their mind. Then the rest of the header is right again.
    let back = ask(
        &saved,
        &[],
        &["--force-assembly", "GRCh38", "--out-format", "vcf"],
    );
    let note = "Read as GRCh38, though its header says GRCh37.";
    assert!(said(&back).contains(note), "{}", said(&back));
    let back = printed(&back);
    assert!(
        back.contains("##reference=GRCh38") && !back.contains("##HGVS_read_as"),
        "{back}"
    );
    // Said twice, it stays as it was.
    let twice = printed(&ask(&saved, &[], &force));
    assert_eq!(twice.matches("##HGVS_read_as").count(), 1);
    assert!(twice.contains(sign), "{twice}");
}

#[test]
fn an_overruled_header_says_nothing_about_the_mitochondrial_sequence() {
    let header = format!("{WRONG}##contig=<ID=chrM,length=16569>\n");
    let vcf = file(&header, &["chrM|3243|A|G"]);
    let (out, calls) = pipe(
        both_builds,
        &vcf,
        &["vcf", "-", "--force-assembly", "GRCh37"],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(calls.is_empty());
    let line = "1 mitochondrial row not looked up: on GRCh37, chrM can mean an older sequence. Call it MT if the file uses NC_012920.1.";
    assert!(said(&out).contains(line), "{}", said(&out));
}

/// A page with the file open, before anything is looked up.
fn open<'a>(vcf: &'a str, assembly: Option<&str>, over_header: bool) -> Result<Page<'a>, Value> {
    let mut page = Page::start(&both_builds, vcf, &json!({}), None)?;
    page.ask(&json!({"do": "open", "size": vcf.len(), "assembly": assembly, "overHeader": over_header, "ask": {}}))?;
    page.read()?;
    Ok(page)
}

#[test]
fn a_page_counts_the_misfits_of_the_shown_rows_while_they_come() {
    let vcf = file(WRONG, &ON_GRCH37);
    let mut page = open(&vcf, None, false).unwrap();
    assert_eq!(page.progress()["summary"].get("other_assembly"), None);
    page.wait(&json!({"do": "page", "from": 0, "count": 7}))
        .unwrap();
    let mut seen = Vec::new();
    while page.look_up(1) {
        page.read().unwrap();
        let found = page.progress()["summary"]["other_assembly"].clone();
        seen.push((
            found["misfits"].clone(),
            found["compared"].clone(),
            found["likely"].clone(),
        ));
    }
    // A row that doesn't fit is asked about twice, and only the second answer has the other build.
    seen.dedup();
    assert_eq!(seen.remove(0), (json!(null), json!(null), json!(null)));
    let count = |misfits: u64, all: u64| (json!(misfits), json!(all), json!(misfits > 4));
    let counts = [(1, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (6, 7)];
    assert_eq!(seen, counts.map(|(misfits, all)| count(misfits, all)));
    let progress = page.progress();
    assert_eq!(progress["summary"]["other_assembly"]["note"], MISFITS);
    let notes = progress["notes"].as_array().unwrap();
    assert!(notes.contains(&json!(format!("{MISFITS} Add --force-assembly GRCh37."))));
}

#[test]
fn a_page_can_overrule_a_wrong_header_when_a_person_says_so() {
    let vcf = file(WRONG, &ON_GRCH37);
    let fault = open(&vcf, Some("GRCh37"), false).err().unwrap();
    assert_eq!(fault["code"], "assembly_conflict");
    assert_eq!(
        fault["message"],
        "VCF contig lengths indicate GRCh38, not GRCh37."
    );
    assert_eq!(open(&vcf, None, true).err().unwrap()["code"], "usage");
    let mut page = open(&vcf, Some("GRCh37"), true).unwrap();
    let read_as = json!({"assembly": "GRCh37", "header_says": "GRCh38"});
    assert_eq!(page.progress()["summary"]["read_as"], read_as);
    let header = page.ask(&json!({"do": "header"})).unwrap();
    assert_eq!(header["assembly"], "GRCh37");
    // Another question keeps it.
    page.ask(&json!({"do": "ask", "ask": {"filter": PATHOGENIC}}))
        .unwrap();
    page.work().unwrap();
    let progress = page.progress();
    assert_eq!(progress["results"], 7);
    assert_eq!(progress["summary"]["read_as"], read_as);
    assert_eq!(progress["summary"].get("other_assembly"), None);
    let saved = page.save("vcf").unwrap();
    assert!(saved.contains("##HGVS_read_as=<ID=GRCh37,"), "{saved}");
    let fault = open(&saved, Some("GRCh38"), false).err().unwrap();
    assert_eq!(fault["code"], "assembly_conflict");
    let mut again = open(&saved, None, false).unwrap();
    let header = again.ask(&json!({"do": "header"})).unwrap();
    assert_eq!(header["assembly"], "GRCh37");
}

#[test]
fn reports_without_a_connection_exit_four() {
    for args in [&["--counts"][..], &["--why", "BRAF"]] {
        let out = command()
            .args([
                "--url",
                "http://127.0.0.1:1",
                "--max-retries",
                "0",
                "--json",
            ])
            .args(["vcf", "tests/filter/one-person.vcf", "--assembly", "GRCh38"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(4), "{args:?} {}", said(&out));
        assert!(out.stdout.is_empty());
        assert_eq!(super::summary(&out)["error"]["code"], "connection_error");
    }
}

#[test]
fn reports_fail_when_too_many_bases_are_wrong() {
    for args in [&["--counts"][..], &["--why", "BRAF"]] {
        for (variants, code) in [(&ON_GRCH37[..3], 0), (&ON_GRCH37[..], 1)] {
            let out = pipe(
                both_builds,
                &file(WRONG, variants),
                &[&["vcf", "-"], args].concat(),
            )
            .0;
            assert_eq!(out.status.code(), Some(code), "{args:?} {}", said(&out));
            if code == 1 {
                assert!(said(&out).contains(MISFITS), "{}", said(&out));
            }
        }
    }
}

#[test]
fn reports_still_exit_three_when_the_service_limits_requests() {
    let busy = json!({"error": {"code": "rate_limited", "message": "Too many requests"}});
    let (out, _) = pipe(
        move |_| (429, busy.to_string(), Vec::new()),
        &file(WRONG, &ON_GRCH37),
        &["--max-retries", "0", "vcf", "-", "--counts"],
    );
    assert_eq!(out.status.code(), Some(3), "{}", said(&out));
    assert!(said(&out).contains("Too many requests"));
}
