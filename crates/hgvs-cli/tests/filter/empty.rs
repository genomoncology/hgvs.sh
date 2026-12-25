//! A result with few rows or none says why.

use super::{HEADER, generated::Dice, ids, lookups, pipe, summary};
use hgvs_loopback::Call;
use serde_json::{Value, json};

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO";

/// `two` lies in the genes LEFT and RIGHT, and `broken` in one where the change has no name.
const GENES: &str = "\
chr17\t7673776\ttp53\tG\tC\t50\tPASS\t.
chr7\t140753336\tbraf\tA\tT\t50\tPASS\t.
chr2\t1\ttwo\tG\tT\t50\tPASS\t.
chr2\t2\tbroken\tG\tT\t50\tPASS\t.
chr2\t3\tnodefault\tG\tT\t5\tPASS\t.
";

/// The JSON summary and the lines of the text one, after the first.
fn said(args: &[&str]) -> (Value, String) {
    let vcf = format!("{HEADER}{COLUMNS}\n{GENES}");
    let run = |form: &[&str]| {
        let shown = [form, &["vcf", "-", "--fields", "clinvar"], args].concat();
        let (out, _) = pipe(lookups::service, &vcf, &shown);
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
        (out, stderr)
    };
    let text = run(&[]).1;
    let notes = text.split_once('\n').unwrap().1.to_owned();
    (summary(&run(&["--json"]).0), notes)
}

#[test]
fn a_gene_that_no_lookup_found_is_named() {
    const HINT: &str =
        "Check the spelling. A gene without a variant among those looked up gives the same result.";
    for (line, missing, note) in [
        (
            "gene = TP35",
            json!(["TP35"]),
            "No lookup found the gene TP35.",
        ),
        (
            "gene in (tp53, tp35, BRAC1, TP35)",
            json!(["tp35", "BRAC1"]),
            "No lookup found the genes tp35, BRAC1.",
        ),
        // Leaving out a gene that isn't there leaves out nothing.
        (
            "not gene = BARF",
            json!(["BARF"]),
            "No lookup found the gene BARF.",
        ),
        // It is there, whatever else the filter asks of it.
        ("gene in (RIGHT, BROKEN, NODEFAULT)", json!([]), ""),
        ("gene = TP53 and clinvar = \"Benign\"", json!([]), ""),
    ] {
        let (json, text) = said(&["--filter", line]);
        assert_eq!(json["genes_not_found"], missing, "{line}");
        assert_eq!(json["transcripts_not_found"], Value::Null, "{line}");
        let notes: Vec<_> = text
            .lines()
            .filter(|l| l.contains("lookup found"))
            .collect();
        let expected = (!note.is_empty()).then(|| format!("{note} {HINT}"));
        assert_eq!(notes, Vec::from_iter(expected), "{line}");
    }

    // With nothing looked up there is nothing to say about a gene.
    for line in ["quality > 90 and gene = TP35", "clinvar = \"Benign\""] {
        let (json, text) = said(&["--filter", line]);
        assert_eq!(json["genes_not_found"], Value::Null, "{line}");
        assert!(!text.contains("lookup found"), "{text}");
    }

    // A list of transcripts says nothing about the other genes that a variant is in.
    let (json, text) = said(&["--transcripts", "NM_004333.6", "--filter", "gene = TP53"]);
    assert_eq!(json["genes_not_found"], json!(["TP53"]));
    let note = "No lookup found the gene TP53 on the transcripts that --transcripts lists.";
    assert!(text.contains(&format!("{note} {HINT}")), "{text}");
}

#[test]
fn a_gene_may_be_among_the_lookups_that_failed() {
    // N is refused, and every lookup on chr9 fails.
    for (rows, note) in [
        (
            "chr1\t5\t.\tG\tN\t.\t.\t.\n",
            "1 lookup was refused or failed, and the gene may be there.",
        ),
        (
            "chr1\t5\t.\tG\tN\t.\t.\t.\nchr9\t1\t.\tG\tT\t.\t.\t.\n",
            "2 lookups were refused or failed, and the gene may be there.",
        ),
    ] {
        let vcf = format!("{HEADER}{COLUMNS}\n{GENES}{rows}");
        let args = ["vcf", "-", "--fields", "clinvar", "--filter", "gene = TP35"];
        let (out, _) = pipe(lookups::service, &vcf, &args);
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(
            text.ends_with(&format!(" gives the same result. {note}\n")),
            "{text}"
        );
    }
}

#[test]
fn a_transcript_that_no_lookup_found_is_named() {
    let line = "transcript in (NM_000546, NM_004333.5, nm_1.1) and gene = BRAF";
    let (json, text) = said(&["--filter", line]);
    assert_eq!(json["transcripts_not_found"], json!(["NM_004333.5"]));
    assert_eq!(json["genes_not_found"], json!([]));
    let note = "No lookup found the transcript NM_004333.5. Check the spelling and the version. A transcript without a variant among those looked up gives the same result.\n";
    assert!(text.contains(note), "{text}");
}

#[test]
fn a_long_list_of_genes_is_cut_short_in_the_text_only() {
    let genes: Vec<_> = (1..=30).map(|number| format!("NOGENE{number}")).collect();
    let (json, text) = said(&["--filter", &format!("gene in ({})", genes.join(", "))]);
    assert_eq!(json["genes_not_found"], json!(genes));
    assert!(text.contains("NOGENE20, and 10 more."), "{text}");
}

#[test]
fn the_summary_counts_what_the_filter_ruled_out_before_a_lookup() {
    let vcf = format!("{HEADER}{COLUMNS}\n{GENES}");
    let run = |line: &str| {
        let args = ["vcf", "-", "--fields", "clinvar", "--filter", line];
        let text = pipe(lookups::service, &vcf, &args).0.stderr;
        String::from_utf8(text).unwrap()
    };
    assert_eq!(
        run("quality < 30"),
        "5 rows read, 1 kept, 4 left out, 0 unknown, 1 allele matches, 1 allele looked up, 4 skipped because of the filter, 0 not looked up, 0 refused\n"
    );
}

/// Every allele of a file has one place in the summary, and so has every row.
#[test]
fn the_counts_add_up_to_the_whole_file() {
    let mut dice = Dice(0x0dd5_a11e_1e5a_dd11);
    let mut skipped = 0;
    for _ in 0..60 {
        let mut vcf = format!("{HEADER}{COLUMNS}\tFORMAT\tS\n");
        let mut alleles = 0;
        for number in 1..=60 {
            let alts = ["\tA\t", "\tA,C\t", "\tC,*,<DEL>,N\t"][number % 3];
            let row = dice.row(number).replace("\tA\t", alts);
            alleles += row.split('\t').nth(4).unwrap().split(',').count() as u64;
            vcf.push_str(&row);
            vcf.push('\n');
        }
        let line = dice.line(2);
        let looked_up = format!("({line}) and not clinvar = \"Benign\"");
        for line in [&line, &looked_up] {
            for more in [&[][..], &["--keep-unknown"], &["--no-lookup"]] {
                if more.contains(&"--no-lookup") && line.contains("clinvar") {
                    continue;
                }
                let args = [
                    "--json", "vcf", "-", "--fields", "clinvar", "--filter", line,
                ];
                let (out, calls) = pipe(lookups::service, &vcf, &[&args[..], more].concat());
                let counts = summary(&out);
                let count = |name: &str| counts[name].as_u64().unwrap_or_default();
                // A refused allele is asked about twice, the second time without its build.
                let sent: usize = calls
                    .iter()
                    .map(|call| call.body.matches("|GRCh38").count())
                    .sum();
                assert_eq!(count("alleles_looked_up"), sent as u64, "{line}");
                assert_eq!(
                    count("alleles_looked_up")
                        + count("alleles_not_looked_up")
                        + count("alleles_not_carried")
                        + count("alleles_skipped_by_filter"),
                    alleles,
                    "{line} {more:?}: {counts}"
                );
                assert_eq!(count("rows_kept"), ids(&out).len() as u64);
                skipped += count("alleles_skipped_by_filter");
            }
        }
    }
    assert!(skipped > 1_000);
}

/// Our words, and the Sequence Ontology's name and code for each.
const ONTOLOGY: [(&str, &str, &str); 14] = [
    ("missense", "missense_variant", "SO:0001583"),
    ("nonsense", "stop_gained", "SO:0001587"),
    ("frameshift", "frameshift_variant", "SO:0001589"),
    ("splice_donor", "splice_donor_variant", "SO:0001575"),
    ("splice_acceptor", "splice_acceptor_variant", "SO:0001574"),
    ("splice_region", "splice_region_variant", "SO:0001630"),
    ("stop_loss", "stop_lost", "SO:0001578"),
    ("inframe_deletion", "inframe_deletion", "SO:0001822"),
    ("inframe_insertion", "inframe_insertion", "SO:0001821"),
    ("synonymous", "synonymous_variant", "SO:0001819"),
    ("five_prime_utr", "5_prime_UTR_variant", "SO:0001623"),
    ("three_prime_utr", "3_prime_UTR_variant", "SO:0001624"),
    ("intronic", "intron_variant", "SO:0001627"),
    ("noncoding", "non_coding_transcript_variant", "SO:0001619"),
];

#[test]
fn a_consequence_goes_by_its_sequence_ontology_name_too() {
    // The row at position N has the Nth word.
    let service = |call: &Call| {
        let body: Value = serde_json::from_str(&call.body).unwrap();
        let variants = body["variants"].as_array().unwrap().iter();
        let results: Vec<_> = variants
            .map(|variant| {
                let place = variant.as_str().unwrap().split('|').nth(1).unwrap();
                let (word, ..) = ONTOLOGY[place.parse::<usize>().unwrap() - 1];
                json!({"status": "ok", "input": variant, "hgvs_g": "NC_000001.11:g.1A>T", "names_available": 1,
                    "names": [{"transcript": "NM_1.1", "gene": "ONE", "canonical": true, "hgvs_c": "NM_1.1:c.1A>T", "consequence": word}]})
            })
            .collect();
        let reply = json!({"assembly": "GRCh38", "releases": {"names": "1"}, "results": results});
        (200, reply.to_string(), Vec::new())
    };
    let mut vcf = format!("{HEADER}{COLUMNS}\n");
    for (place, (word, ..)) in ONTOLOGY.iter().enumerate() {
        vcf.push_str(&format!("chr1\t{}\t{word}\tG\tA\t.\t.\t.\n", place + 1));
    }
    let kept = |line: &str| {
        let args = [
            "--json",
            "vcf",
            "-",
            "--fields",
            "names.consequence",
            "--filter",
            line,
        ];
        let (out, _) = pipe(service, &vcf, &args);
        assert_eq!(out.status.code(), Some(0), "{line}: {}", summary(&out));
        ids(&out).join(" ")
    };
    for (word, name, code) in ONTOLOGY {
        let shout = name.to_uppercase();
        for spelling in [word, name, code, &shout] {
            assert_eq!(kept(&format!("consequence = {spelling}")), word);
        }
    }
    assert_eq!(
        kept("consequence in (stop_gained, missense)"),
        "missense nonsense"
    );
}

#[test]
fn a_wider_ontology_name_is_refused_with_the_words_it_covers() {
    for (name, message, suggestion) in [
        (
            "splice_site_variant",
            "'splice_site_variant' at character 15 covers more than one word here. Write those you mean, as in consequence in (splice_donor, splice_acceptor).",
            Value::Null,
        ),
        (
            "utr_variant",
            "'utr_variant' at character 15 covers more than one word here. Write those you mean, as in consequence in (five_prime_utr, three_prime_utr).",
            Value::Null,
        ),
        (
            "inframe_indel",
            "'inframe_indel' at character 15 covers more than one word here. Write those you mean, as in consequence in (inframe_deletion, inframe_insertion, complex_deletion, complex_insertion).",
            Value::Null,
        ),
        // The service has no ontology term for this word, so the name isn't taken for it.
        (
            "start_lost",
            "Unknown consequence 'start_lost' at character 15. Did you mean 'start_codon'?",
            json!("start_codon"),
        ),
    ] {
        let line = format!("consequence = {name}");
        let args = ["--json", "vcf", "no-such-file.vcf", "--filter", &line];
        let out = super::command().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{name}");
        let error = summary(&out)["error"].clone();
        assert_eq!(error["code"], "invalid_filter");
        assert_eq!(error["message"], message);
        assert_eq!(error["details"]["position"], 15);
        assert_eq!(error["details"]["suggestion"], suggestion);
    }
}
