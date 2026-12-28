//! `hgvs vcf --sort`: the same results in another order.

use super::{HEADER, generated::Dice, ids, lookups, pipe, service, summary};
use crate::command;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::process::Output;

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO";

/// Rows of one sample. Each has a name, a chromosome and values.
fn file(rows: &[(&str, &str, &str, &str, &str)]) -> String {
    let mut vcf = format!("{HEADER}{COLUMNS}\tFORMAT\tS\n");
    for (id, chrom, alts, format, values) in rows {
        vcf.push_str(&format!(
            "{chrom}\t100\t{id}\tG\t{alts}\t50\tPASS\t.\t{format}\t{values}\n"
        ));
    }
    vcf
}

/// The names of the rows as `--sort` puts them, once for each line of the table and of the JSON.
fn order(vcf: &str, sort: &str) -> [String; 2] {
    let lines = |form: &[&str]| {
        let args = [form, &["vcf", "-", "--no-lookup", "--sort", sort]].concat();
        let out = pipe(service, vcf, &args).0;
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{sort}: {stderr}");
        out
    };
    let table = String::from_utf8(lines(&["--tsv"]).stdout).unwrap();
    let mut cells = table.lines().map(|line| line.split('\t').nth(3).unwrap());
    assert_eq!(cells.next(), Some("id"), "the header comes first");
    let table: Vec<_> = cells.collect();
    [table.join(" "), ids(&lines(&["--json"])).join(" ")]
}

fn same(text: &str) -> [String; 2] {
    [text.to_owned(), text.to_owned()]
}

#[test]
fn a_missing_value_comes_last_and_ties_keep_the_files_order() {
    let vcf = file(&[
        ("none", "chr1", "A", "GT", "0/1"),
        ("nine", "chr1", "A", "GQ", "9"),
        ("ten", "chr1", "A", "GQ", "10"),
        ("dot", "chr1", "A", "GQ", "."),
        ("nine_too", "chr1", "A", "GQ", "9.0"),
        ("hundred", "chr1", "A", "GQ", "1e2"),
    ]);
    assert_eq!(
        order(&vcf, "gq desc"),
        same("hundred ten nine nine_too none dot")
    );
    for ascending in ["gq", "GQ Asc"] {
        assert_eq!(
            order(&vcf, ascending),
            same("nine nine_too ten hundred none dot")
        );
    }
}

#[test]
fn chromosomes_have_their_usual_order() {
    let names = [
        "chrUn_KI270302v1",
        "chrM",
        "chrY",
        "chr10",
        "HLA-A",
        "chrX",
        "chr2",
        "22",
        "chr1",
    ];
    let vcf = file(&names.map(|name| (name, name, "A", "GQ", "1")));
    assert_eq!(
        order(&vcf, "chromosome"),
        same("chr1 chr2 chr10 22 chrX chrY chrM HLA-A chrUn_KI270302v1")
    );
    assert_eq!(
        order(&vcf, "chromosome desc"),
        same("chrUn_KI270302v1 HLA-A chrM chrY chrX 22 chr10 chr2 chr1")
    );
}

#[test]
fn later_fields_settle_ties() {
    let vcf = file(&[
        ("a", "chr2", "A", "GQ:DP", "5:1"),
        ("b", "chr1", "A", "GQ:DP", "5:1"),
        ("c", "chr2", "A", "GQ:DP", "9:1"),
        ("d", "chr1", "A", "GQ:DP", "5:7"),
    ]);
    assert_eq!(
        order(&vcf, "chromosome desc, gq desc,depth"),
        same("c a b d")
    );
    assert_eq!(order(&vcf, "gq, depth desc"), same("d a b c"));
}

#[test]
fn a_json_row_sorts_by_its_best_allele_and_a_table_sorts_its_lines() {
    let vcf = file(&[
        ("both", "chr1", "A,C", "AF", "0.1,0.9"),
        ("middle", "chr1", "A,C", "AF", "0.5,0.4"),
    ]);
    let table = |sort: &str| order(&vcf, sort)[0].clone();
    let json = |sort: &str| order(&vcf, sort)[1].clone();
    assert_eq!(json("allele_fraction desc"), "both middle");
    assert_eq!(json("allele_fraction"), "both middle");
    assert_eq!(table("allele_fraction desc"), "both middle middle both");
    assert_eq!(table("allele_fraction"), "both middle middle both");

    // Only the alleles that the filter kept count, or the unknown ones when it could settle none.
    let kept = |sort: &str, filter: &str| {
        let args = ["--json", "vcf", "-", "--no-lookup", "--keep-unknown"];
        let more = ["--sort", sort, "--filter", filter];
        ids(&pipe(service, &vcf, &[&args[..], &more].concat()).0).join(" ")
    };
    assert_eq!(kept("allele_fraction desc", "alt = A"), "middle both");
    assert_eq!(kept("allele_fraction", "alt = C"), "middle both");
    assert_eq!(
        kept("allele_fraction desc", "alt = A and depth > 1"),
        "middle both"
    );
}

/// The order of the table's lines as pairs of row name and gene, and of the JSON's rows.
fn looked_up(vcf: &str, args: &[&str]) -> (Vec<String>, String, Vec<Call>) {
    let run = |form: &str| {
        let shown = [form, "vcf", "-"];
        let (out, calls) = pipe(lookups::service, vcf, &[&shown[..], args].concat());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
        (out, calls)
    };
    let table = String::from_utf8(run("--tsv").0.stdout).unwrap();
    let mut lines = table
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let head = lines.next().unwrap();
    let gene = head.iter().position(|name| *name == "gene");
    let lines = lines.map(|cells| match gene {
        Some(gene) => format!("{}:{}", cells[3], cells[gene]),
        None => cells[3].to_owned(),
    });
    let lines = lines.collect();
    let (json, calls) = run("--json");
    (lines, ids(&json).join(" "), calls)
}

/// `two` lies in the genes LEFT and RIGHT.
const GENES: &str = "\
chr17\t7673776\ttp53\tG\tC\t50\tPASS\t.
chr1\t10001\tnothing\tT\tA\t50\tPASS\t.
chr2\t1\ttwo\tG\tT\t60\tPASS\t.
chr7\t140753336\tbraf\tA\tT\t50\tPASS\t.
chr2\t1\ttwo_too\tG\tT\t70\tPASS\t.
";

#[test]
fn genes_sort_by_letter_with_every_line_in_its_own_place() {
    let vcf = format!("{HEADER}{COLUMNS}\n{GENES}");
    let (table, json, _) = looked_up(
        &vcf,
        &[
            "--fields",
            "names.consequence",
            "--sort",
            "gene, quality desc",
        ],
    );
    assert_eq!(
        table,
        [
            "braf:BRAF",
            "two_too:LEFT",
            "two:LEFT",
            "two_too:RIGHT",
            "two:RIGHT",
            "tp53:TP53",
            "nothing:"
        ]
    );
    assert_eq!(json, "braf two_too two tp53 nothing");
    let (_, json, _) = looked_up(
        &vcf,
        &["--fields", "names.consequence", "--sort", "gene desc"],
    );
    assert_eq!(json, "tp53 two two_too braf nothing");

    // The gene decides the order even when the output doesn't show it.
    let hidden = ["--fields", "clinvar.records.variant_id", "--sort", "gene"];
    let (table, json, calls) = looked_up(&vcf, &hidden);
    assert_eq!(table, ["braf", "two", "two_too", "tp53", "nothing"]);
    assert_eq!(json, "braf two two_too tp53 nothing");
    let body: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(
        body["fields"],
        json!(["clinvar.records.variant_id", "names.gene"])
    );

    // A listed transcript that the variant doesn't reach has no gene here.
    let list = "NM_004333.6,NM_000546.6";
    for more in [&[][..], &["--filter", "not transcript = NM_1"][..]] {
        let args = [
            "--fields",
            "names.consequence",
            "--transcripts",
            list,
            "--sort",
            "gene",
        ];
        let (_, json, _) = looked_up(&vcf, &[&args[..], more].concat());
        assert_eq!(json, "braf tp53 nothing two two_too");
    }
}

#[test]
fn stars_sort_by_the_classification_in_their_name() {
    let vcf = format!("{HEADER}{COLUMNS}\n{GENES}");
    let order = |sort: &str, more: &[&str]| {
        let args = ["--fields", "clinvar", "--sort", sort];
        looked_up(&vcf, &[&args[..], more].concat()).1
    };
    // Four for the best record of `two`, three for TP53, and one for BRAF's inherited one.
    let inherited = "clinvar_stars desc";
    assert_eq!(order(inherited, &[]), "two two_too tp53 braf nothing");
    // Whatever the filter asks about. Only BRAF has a tumor classification.
    let filter = ["--filter", "clinvar_tumor = Oncogenic or gene = TP53"];
    assert_eq!(order(inherited, &filter), "tp53 braf");
    let tumor = "clinvar_tumor_stars desc";
    assert_eq!(order(tumor, &filter), "braf tp53");
    assert_eq!(order(tumor, &[]), "braf tp53 nothing two two_too");
}

#[test]
fn sorting_changes_neither_the_lines_nor_the_summary() {
    let mut dice = Dice(0x5eed_1e55_0f50_f7aa);
    let columns = format!("{HEADER}{COLUMNS}\tFORMAT\tS\n");
    // A full table also gets the columns it is sorted by, so there only its usual cells are the same.
    let lines = |out: &Output, sorts: bool, usual: usize| {
        let text = String::from_utf8(out.stdout.clone()).unwrap();
        let cut = |line: &str| line.split('\t').take(usual).collect::<Vec<_>>().join("\t");
        let mut lines: Vec<_> = text.lines().map(cut).collect();
        if sorts {
            lines.sort();
        }
        lines
    };
    for _ in 0..40 {
        let mut vcf = columns.clone();
        for number in 1..=60 {
            let alts = ["\tA\t", "\tA,C\t", "\tC,*,<DEL>\t"][number % 3];
            vcf.push_str(&dice.row(number).replace("\tA\t", alts));
            vcf.push('\n');
        }
        let fields = [
            "gq",
            "depth desc",
            "quality",
            "allele_fraction desc",
            "position",
            "chromosome desc",
        ];
        let sort = [dice.pick(&fields), dice.pick(&fields)].join(", ");
        let filter = dice.line(2);
        let chosen = "row,alt,chrom,gq,depth,quality,allele_fraction,genotype,filter,pass";
        let marked = format!("matched,{chosen}");
        let filtered = ["--keep-unknown", "--filter", &filter];
        for (form, usual, more) in [
            (&["--json"][..], usize::MAX, &[][..]),
            (&["--json"], usize::MAX, &filtered),
            (&["--tsv", "--columns", chosen], usize::MAX, &[]),
            (&["--tsv", "--columns", &marked], usize::MAX, &filtered),
            (&["--tsv"], 6, &[]),
            (&["--tsv"], 7, &filtered),
        ] {
            {
                let plain = [&form[..1], &["vcf", "-", "--no-lookup"], &form[1..]].concat();
                let args = [&plain[..], more].concat();
                let (as_read, _) = pipe(service, &vcf, &args);
                let args = [&args[..], &["--sort", &sort]].concat();
                let (sorted, _) = pipe(service, &vcf, &args);
                assert_eq!(sorted.status.code(), Some(0), "{args:?}");
                let found = lines(&sorted, true, usual);
                assert_eq!(found, lines(&as_read, true, usual), "{args:?}");
                let first = lines(&sorted, false, usual).first().cloned();
                let is_header = first.is_some_and(|line| line.contains("row\t"));
                assert_eq!(is_header, form[0] == "--tsv", "{args:?}");
                assert_eq!(summary(&sorted), summary(&as_read), "{args:?}");
            }
        }
    }
}

fn refusal(args: &[&str]) -> Value {
    let (out, calls) = serve(service, |url| {
        command()
            .args(["--url", url, "--json", "vcf", "no-such-file.vcf"])
            .args(args)
            .output()
    })
    .unwrap();
    assert!(out.stdout.is_empty() && calls.is_empty(), "{args:?}");
    assert_eq!(out.status.code(), Some(2), "{args:?}");
    summary(&out)["error"].clone()
}

#[test]
fn a_wrong_sort_is_refused_before_the_file_is_opened() {
    let list = "The fields to sort by are depth, gq, allele_fraction, caller_fraction, alt_reads, quality, chromosome, position, gene, clinvar_stars, clinvar_tumor_stars, clinvar_id, gnomad_max_af, gnomad_max_an, gnomad_any_group_af, gnomad_af, gnomad_hom, gnomad_hemi and gnomad_left_out_af.";
    for (sort, message) in [
        (
            "",
            "Nothing to sort by. Name a field, such as gq desc.".to_owned(),
        ),
        (
            "gq desc,",
            "Expected a field after ',', but the sort ends.".to_owned(),
        ),
        (
            "gq,,depth",
            "Expected a field at character 4, found ','.".to_owned(),
        ),
        (
            "DP desc",
            "Unknown field 'DP' at character 1. Did you mean 'depth'?".to_owned(),
        ),
        (
            "gq, zygosity",
            format!("Unknown field 'zygosity' at character 5. {list}"),
        ),
        (
            "clinvar",
            format!("'clinvar' at character 1 has no order of its own. {list}"),
        ),
        (
            "gq desc, consequence",
            format!("'consequence' at character 10 has no order of its own. {list}"),
        ),
        (
            "gq down",
            "Expected asc, desc or a comma at character 4, found 'down'.".to_owned(),
        ),
        (
            "gq desc depth",
            "Expected a comma at character 9, found 'depth'.".to_owned(),
        ),
    ] {
        let error = refusal(&["--sort", sort, "--no-lookup"]);
        assert_eq!(error["code"], "invalid_sort", "{sort}");
        assert_eq!(error["message"], message, "{sort}");
    }
    let error = refusal(&["--sort", "gq, dp"]);
    assert_eq!(
        error["details"],
        json!({"position": 5, "length": 2, "suggestion": "depth"})
    );
    let (out, calls) = serve(service, |url| {
        command()
            .args([
                "--url",
                url,
                "vcf",
                "no-such-file.vcf",
                "--sort",
                "gq",
                "--out-format",
                "vcf",
            ])
            .output()
    })
    .unwrap();
    assert!(out.stdout.is_empty() && calls.is_empty());
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "usage: VCF output keeps the file's order, because the tools that index a VCF need it. Leave out --sort, or choose --tsv or --out-format ndjson.\n"
    );
    let error = refusal(&["--sort", "quality, gene", "--no-lookup"]);
    assert_eq!(
        error["message"],
        "The sort asks about gene, which has to be looked up. Leave out --no-lookup."
    );
}

#[test]
fn a_sort_reads_the_sample_that_was_chosen() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\tFORMAT\tMOTHER\tCHILD\n\
         chr1\t1\tfirst\tG\tA\t50\tPASS\t.\tGQ\t1\t9\n\
         chr1\t2\tsecond\tG\tA\t50\tPASS\t.\tGQ\t9\t1\n"
    );
    let run = |args: &[&str]| {
        let shown = ["--json", "vcf", "-", "--no-lookup"];
        pipe(service, &vcf, &[&shown[..], args].concat()).0
    };
    for (sample, expected) in [("MOTHER", "second first"), ("CHILD", "first second")] {
        let out = run(&["--sort", "gq desc", "--sample", sample]);
        assert_eq!(ids(&out).join(" "), expected);
    }
    let out = run(&["--sort", "gq desc"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        summary(&out)["error"]["message"],
        "This file has 2 samples: MOTHER, CHILD. The sort reads one sample's values, so add --sample NAME."
    );
    assert_eq!(
        ids(&run(&["--sort", "position desc"])).join(" "),
        "second first"
    );
}

const NOTHING: &str = "Nothing was written, because --sort writes at the end.";

#[test]
fn a_failure_while_reading_writes_nothing() {
    // The first request is answered, and the second is refused as a whole.
    let vcf = format!("{HEADER}{COLUMNS}\n{GENES}chr1\t1\tstop\tG\tT\t50\tPASS\t.\n");
    let stops = |call: &Call| {
        if call.body.contains("chr1|1|") {
            let refusal = json!({"error": {"code": "invalid_input", "message": "No more."}});
            return (400, refusal.to_string(), Vec::new());
        }
        lookups::service(call)
    };
    let args = [
        "--parallel",
        "1",
        "vcf",
        "-",
        "--batch-size",
        "1",
        "--fields",
        "clinvar",
        "--sort",
        "position",
    ];
    let as_read = pipe(stops, &vcf, &args[..args.len() - 2]).0;
    for form in ["--json", "--tsv"] {
        let out = pipe(stops, &vcf, &[&[form][..], &args].concat()).0;
        assert_eq!(
            out.status.code(),
            as_read.status.code(),
            "the exit code is as before"
        );
        assert!(out.stdout.is_empty(), "not even a header");
        let body = summary(&out);
        assert_eq!(body["error"]["message"], format!("No more. {NOTHING}"));
        assert_eq!(body["first_unfinished"], Value::Null, "no row was finished");
    }

    // A file named with -o isn't left behind.
    let path = std::env::temp_dir().join(format!("hgvs-sort-{}.tsv", std::process::id()));
    let to_file = ["--tsv", "-o", path.to_str().unwrap()];
    let out = pipe(stops, &vcf, &[&args[..], &to_file].concat()).0;
    assert_eq!(out.status.code(), as_read.status.code());
    assert!(!path.exists());

    // So does a row that can't be read.
    let vcf = format!("{HEADER}{COLUMNS}\n{GENES}chr1\tx\tbad\tG\tT\t50\tPASS\t.\n");
    let out = pipe(
        service,
        &vcf,
        &["vcf", "-", "--no-lookup", "--sort", "position"],
    )
    .0;
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(
        said.ends_with(&format!("invalid position 'x'. {NOTHING}\n")),
        "{said}"
    );
}

#[test]
fn filter_fields_says_which_fields_sort() {
    let run = |args: &[&str]| {
        let out = command().args(args).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let rows: Vec<Value> = run(&["--json", "filter-fields"])
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let sorts: Vec<_> = rows
        .iter()
        .filter(|row| row["sorts"] == true)
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        sorts.join(" "),
        "depth gq allele_fraction caller_fraction alt_reads quality chromosome position gene clinvar_stars clinvar_tumor_stars clinvar_id gnomad_max_af gnomad_max_an gnomad_any_group_af gnomad_af gnomad_hom gnomad_hemi gnomad_left_out_af"
    );
    assert!(rows.iter().all(|row| row["sorts"].is_boolean()));
    let table = run(&["--tsv", "filter-fields"]);
    let yes = table
        .lines()
        .filter(|line| line.split('\t').nth(5) == Some("yes"))
        .count();
    assert!(table.starts_with("name\ttype\tvalues\tmeaning\texample\tsorts\tcolumn\twithout\n"));
    assert_eq!(yes, sorts.len());
    let text = run(&["filter-fields"]);
    assert_eq!(text.matches("Works with --sort too.").count(), sorts.len());
}
