//! `hgvs vcf --columns`: which columns a table has.

use super::{HEADER, command, lookups, pipe, service, summary};
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO";
const TODAY: &str = "row\tchrom\tpos\tid\tref\talt";

const ROWS: &str = "\
chr17\t7673776\ttp53\tG\tA,C\t50\tPASS\t.\tGT:DP:GQ:AD\t1/2:31:.:1,10,20
chr2\t1\ttwo\tG\tT\t.\tq10;s50\t.\tGT:DP:GQ:AF\t./1:x:1e1:0.10
chr7\t140753336\tbraf\tA\tT\t60.50\t.\t.\tGT:DP:GQ\t1/1:40:99
";

fn file() -> String {
    format!("{HEADER}{COLUMNS}\tFORMAT\tS\n{ROWS}")
}

/// The table and the requests.
fn table(vcf: &str, args: &[&str]) -> (String, Vec<Call>) {
    let (out, calls) = pipe(
        lookups::service,
        vcf,
        &[&["--tsv", "vcf", "-"], args].concat(),
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
    (String::from_utf8(out.stdout).unwrap(), calls)
}

fn fields(calls: &[Call]) -> Vec<Value> {
    let body = |call: &Call| serde_json::from_str::<Value>(&call.body).unwrap();
    calls
        .iter()
        .map(|call| body(call)["fields"].clone())
        .collect()
}

#[test]
fn three_genes_with_what_the_file_says_in_view() {
    let wanted = "gene,hgvs_c,protein,clinvar,quality,depth,genotype,gq";
    let args = [
        "--filter",
        "gene in (TP53, BRAF, BRCA1)",
        "--sort",
        "gene, quality desc",
    ];
    let (text, calls) = table(&file(), &[&args[..], &["--columns", wanted]].concat());
    assert_eq!(
        text,
        "gene\thgvs_c\tprotein\tclinvar\tquality\tdepth\tgenotype\tgq\n\
         BRAF\tNM_004333.6:c.1A>T\tNP_000001.1:p.(Val600Glu)\tConflicting classifications of pathogenicity\t60.50\t40\thom\t99\n\
         TP53\tNM_000546.6:c.1A>T\tNP_000001.1:p.(Arg282Trp)\tPathogenic/Likely pathogenic\t50\t31\thet\t\n\
         TP53\tNM_000546.6:c.1A>T\tNP_000001.1:p.(Arg282Gly)\tPathogenic\t50\t31\thet\t\n"
    );
    assert_eq!(
        fields(&calls),
        [json!([
            "names.gene",
            "names.hgvs_c",
            "names.protein.hgvs_p",
            "clinvar.records.classifications.text"
        ])]
    );
}

#[test]
fn the_header_is_what_was_typed_and_both_names_give_the_same() {
    let cells = |columns: &str| {
        let text = table(&file(), &["--columns", columns]).0;
        let (header, rest) = text.split_once('\n').unwrap();
        assert_eq!(header.replace('\t', ","), columns.replace(' ', ""));
        rest.to_owned()
    };
    let one = cells("clinvar_id, protein,position,chromosome,row");
    assert_eq!(
        one,
        "12364\tNP_000001.1:p.(Arg282Trp)\t7673776\tchr17\t1\n\
         142536\tNP_000001.1:p.(Arg282Gly)\t7673776\tchr17\t1\n\
         5|6\tNP_000001.1:p.(Val1Ter)\t1\tchr2\t2\n\
         5|6\tNP_000001.1:p.(Val1=)\t1\tchr2\t2\n\
         13961\tNP_000001.1:p.(Val600Glu)\t140753336\tchr7\t3\n"
    );
    assert_eq!(
        cells("clinvar.records.variant_id,protein.hgvs_p,pos,chrom,row"),
        one
    );
    assert_eq!(cells("Clinvar_ID,PROTEIN,Pos,Chrom,Row"), one);
}

#[test]
fn values_from_the_file_are_as_written_and_a_missing_one_is_empty() {
    let columns = "id,alt,pass,filter,depth,gq,genotype,allele_fraction,quality";
    let (text, calls) = table(&file(), &["--columns", columns]);
    let expected = format!(
        "{}\n\
         tp53\tA\ttrue\tPASS\t31\t\thet\t{}\t50\n\
         tp53\tC\ttrue\tPASS\t31\t\thet\t{}\t50\n\
         two\tT\tfalse\tq10;s50\t\t1e1\t\t0.10\t\n\
         braf\tT\t\t\t40\t99\thom\t\t60.50\n",
        columns.replace(',', "\t"),
        10.0 / 31.0,
        20.0 / 31.0
    );
    assert_eq!(text, expected);
    assert!(calls.is_empty(), "nothing here has to be looked up");
    let (same, _) = table(&file(), &["--columns", columns, "--no-lookup"]);
    assert_eq!(same, expected);
}

#[test]
fn clinvar_columns_keep_the_kinds_apart() {
    let columns = "alt,clinvar,clinvar_tumor,clinvar_stars,clinvar_tumor_stars,clinvar.records.classifications";
    let (text, calls) = table(&file(), &["--columns", columns]);
    let lines: Vec<_> = text.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "A\tPathogenic/Likely pathogenic\t\t2\t\tgermline:Pathogenic/Likely pathogenic",
            "C\tPathogenic\t\t3\t\tgermline:Pathogenic",
            "T\tPathogenic|Benign\t\t0|4\t\tgermline:Pathogenic|germline:Benign",
            "T\tConflicting classifications of pathogenicity\tTier I - Strong&Oncogenic\t1\t2&1\tgermline:Conflicting classifications of pathogenicity&somatic_clinical_impact:Tier I - Strong&oncogenicity:Oncogenic",
        ]
    );
    assert_eq!(
        fields(&calls),
        [json!([
            "clinvar.records.classifications.text",
            "clinvar.records.classifications.review_status"
        ])]
    );
    // Each kind of stars stands for its own classification, whatever the filter asks about.
    let columns = "id,clinvar_stars,clinvar_tumor_stars";
    for line in [
        "clinvar_tumor = Oncogenic",
        "clinvar_tumor = Oncogenic and clinvar_tumor_stars >= 2",
        "clinvar = \"Conflicting classifications of pathogenicity\"",
    ] {
        let (text, _) = table(&file(), &["--filter", line, "--columns", columns]);
        assert_eq!(text.lines().nth(1), Some("braf\t1\t2&1"), "{line}");
    }
    let (_, calls) = table(&file(), &["--columns", "clinvar_tumor_stars"]);
    assert_eq!(
        fields(&calls),
        [json!(["clinvar.records.classifications.review_status"])]
    );
}

#[test]
fn asks_only_for_what_the_columns_the_filter_and_the_sort_need() {
    let asked = |args: &[&str]| fields(&table(&file(), args).1);
    // One line for each allele, because no column belongs to a transcript.
    let args = ["--columns", "id,gq", "--filter", "gene in (LEFT, RIGHT)"];
    let (text, calls) = table(&file(), &args);
    assert_eq!(text, "id\tgq\n");
    let args = ["--columns", "id,gq", "--filter", "gene = TP53"];
    assert_eq!(table(&file(), &args).0, "id\tgq\ntp53\t\ntp53\t\n");
    assert_eq!(fields(&calls), [json!(["names.gene"])]);
    assert_eq!(
        asked(&["--columns", "consequence", "--sort", "gene"]),
        [json!(["names.consequence", "names.gene"])]
    );
    let nothing: [Value; 0] = [];
    assert_eq!(
        asked(&["--columns", "pos,gq", "--filter", "gq > 5"]),
        nothing
    );
    // Any reply has these, so the smallest will do.
    assert_eq!(
        asked(&["--columns", "status,hgvs_g,error_code"]),
        [json!(["clinvar.records.variant_id"])]
    );
}

#[test]
fn a_saved_default_for_fields_does_not_matter() {
    let dir = std::env::temp_dir().join(format!("hgvs-columns-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("in.vcf");
    std::fs::write(&path, file()).unwrap();
    let (out, calls) = serve(lookups::service, |url| {
        command()
            .env("HGVS_FIELDS", "names.strand")
            .args(["--url", url, "--tsv", "vcf", path.to_str().unwrap()])
            .args(["--columns", "gene"])
            .output()
    })
    .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(out.stdout, b"gene\nTP53\nTP53\nLEFT\nRIGHT\nBRAF\n");
    assert_eq!(fields(&calls), [json!(["names.gene"])]);
}

#[test]
fn a_refused_allele_has_its_reason_when_asked() {
    let vcf = file().replace("\tA,C\t", "\tN,<DEL>\t");
    let args = ["--columns", "alt,gene,quality,status,error_message"];
    let (text, _) = table(&vcf, &args);
    let lines: Vec<_> = text.lines().skip(1).take(2).collect();
    assert_eq!(
        lines,
        [
            "N\t\t50\terror\tMismatch",
            "<DEL>\t\t50\tnot_looked_up\tsymbolic allele"
        ]
    );
}

#[test]
fn without_columns_the_table_adds_what_the_filter_and_the_sort_name() {
    let line = "not quality < 5 and (gene = BRAF or position > 9 and depth > 1 or chromosome = 1)";
    let args = [
        "--fields",
        "names.gene",
        "--filter",
        line,
        "--sort",
        "gq desc, gene",
    ];
    let (text, _) = table(&file(), &args);
    let mut lines = text.lines();
    let head = lines.next().unwrap();
    assert!(
        head.starts_with(&format!("{TODAY}\tmatched\tinput\tstatus\t")),
        "{head}"
    );
    assert!(
        head.ends_with("\treleases\terror_code\terror_message\tdepth\tgq\tquality\twarnings"),
        "{head}"
    );
    let ends: Vec<_> = lines
        .map(|line| {
            assert_eq!(line.split('\t').count(), head.split('\t').count());
            line.rsplit('\t')
                .skip(1)
                .take(3)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(ends, ["60.50 99 40", "50  31", "50  31"]);

    let args = ["--no-lookup", "--sort", "position"];
    assert_eq!(
        table(&file(), &args).0.lines().next(),
        Some(TODAY),
        "it has that one"
    );
    let args = ["--no-lookup", "--sort", "quality"];
    let (text, _) = table(&file(), &args);
    assert!(text.starts_with(&format!(
        "{TODAY}\tquality\n1\tchr17\t7673776\ttp53\tG\tA\t50\n"
    )));
}

#[test]
fn a_table_reads_the_sample_that_was_chosen() {
    let vcf =
        format!("{HEADER}{COLUMNS}\tFORMAT\tMOTHER\tCHILD\nchr1\t1\t.\tG\tA\t.\t.\t.\tDP\t1\t9\n");
    let run = |args: &[&str]| pipe(service, &vcf, &[&["--tsv", "vcf", "-"], args].concat()).0;
    let chosen = ["--columns", "depth", "--sample", "CHILD"];
    assert_eq!(run(&chosen).stdout, b"depth\n9\n");
    let out = run(&["--columns", "depth"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        summary(&out)["error"]["message"],
        "This file has 2 samples: MOTHER, CHILD. The table reads one sample's values, so add --sample NAME."
    );
    assert_eq!(run(&["--columns", "pos"]).stdout, b"pos\n1\n");
}

/// The error for a file that isn't there, so the command must stop before it looks.
fn refusal(args: &[&str]) -> Value {
    let args = [&["vcf", "no-such-file.vcf"], args].concat();
    let out = command().args(args).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    summary(&out)["error"].clone()
}

#[test]
fn somatic_suggests_the_tumor_fields() {
    for (word, field) in [
        ("somatic", "clinvar_tumor"),
        ("somatic_stars", "clinvar_tumor_stars"),
        ("somatic_use", "clinvar_tumor_use"),
    ] {
        let error = refusal(&["--json", "--filter", &format!("{word} = missing")]);
        assert_eq!(error["details"]["suggestion"], field);
    }
}

#[test]
fn the_inherited_stars_never_stand_alone_beside_the_tumor_text() {
    let error = refusal(&["--tsv", "--columns", "clinvar_tumor,clinvar_stars"]);
    assert_eq!(
        error["details"],
        json!({"position": 15, "length": 13, "suggestion": "clinvar_tumor_stars"})
    );
    // With one of the others beside them, it is plain whose stars they are.
    for columns in [
        "clinvar_tumor,clinvar_stars,clinvar",
        "clinvar_tumor,clinvar_stars,clinvar_tumor_stars",
        "clinvar_stars",
    ] {
        let (text, _) = table(&file(), &["--columns", columns]);
        let head = columns.replace(',', "\t");
        assert_eq!(text.lines().next(), Some(head.as_str()));
    }
}

#[test]
fn wrong_columns_are_refused_before_the_file_is_opened() {
    for (columns, message) in [
        ("", "No columns. Name some, such as gene,protein,quality."),
        ("gene,", "Expected a column after ',', but the list ends."),
        ("gene,,pos", "Expected a column at character 6, found ','."),
        (
            "gene quality",
            "Expected a comma at character 6, found 'quality'.",
        ),
        (
            "pos, protien",
            "Unknown column 'protien' at character 6. Did you mean 'protein'?",
        ),
        (
            "dp",
            "Unknown column 'dp' at character 1. Did you mean 'depth'?",
        ),
        (
            "clinvar.record.variant_id",
            "Unknown column 'clinvar.record.variant_id' at character 1. Did you mean 'clinvar.records.variant_id'?",
        ),
        (
            "population",
            "Unknown column 'population' at character 1. Run hgvs filter-fields to see them all.",
        ),
        (
            "clinvar_tumor,clinvar_stars",
            "'clinvar_stars' at character 15 is for the inherited classification, and the table asks about clinvar_tumor. Did you mean 'clinvar_tumor_stars'? To use the inherited one, name clinvar too.",
        ),
        (
            "gene,Clinvar_Stars,quality,clinvar_tumor",
            "'Clinvar_Stars' at character 6 is for the inherited classification, and the table asks about clinvar_tumor. Did you mean 'clinvar_tumor_stars'? To use the inherited one, name clinvar too.",
        ),
        (
            "gene,pos,Gene",
            "Column 'Gene' at character 10 is there twice.",
        ),
        (
            "protein,protein.hgvs_p",
            "Column 'protein.hgvs_p' at character 9 is the same as 'protein'.",
        ),
    ] {
        let error = refusal(&["--tsv", "--columns", columns]);
        assert_eq!(error["code"], "invalid_columns", "{columns}");
        assert_eq!(error["message"], message, "{columns}");
    }
    let error = refusal(&["--tsv", "--columns", "id,dp"]);
    assert_eq!(
        error["details"],
        json!({"position": 4, "length": 2, "suggestion": "depth"})
    );
    for (args, message) in [
        (
            &["--tsv", "--columns", "gene", "--fields", "names"][..],
            "--columns already decides what is looked up. Leave out --fields, or leave out --columns to get every column of those fields.",
        ),
        (
            &["--json", "--columns", "gene"],
            "--columns is for a table. Add --tsv. JSON and VCF output choose their parts with --fields.",
        ),
        (
            &["--tsv", "--columns", "pos,gene", "--no-lookup"],
            "The table asks for gene, which has to be looked up. Leave out --no-lookup.",
        ),
        (
            &["--tsv", "--columns", "pos,status", "--no-lookup"],
            "The table asks for status, which has to be looked up. Leave out --no-lookup.",
        ),
        (
            &["--tsv", "--columns", "pos,matched"],
            "The column matched holds the filter's answer. Add --filter, or leave the column out.",
        ),
    ] {
        let error = refusal(args);
        assert_eq!(error["code"], "usage", "{args:?}");
        assert_eq!(error["message"], message, "{args:?}");
    }
    let (text, _) = table(&file(), &["--columns", "id,matched", "--filter", "gq > 50"]);
    assert_eq!(text, "id\tmatched\nbraf\tyes\n");
}

#[test]
fn filter_fields_lists_every_column() {
    let run = |args: &[&str]| {
        let out = command().args(args).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let rows: Vec<Value> = run(&["--json", "filter-fields"])
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let (only, fields): (Vec<_>, Vec<_>) = rows.iter().partition(|row| row["type"] == "column");
    assert_eq!((fields.len(), only.len()), (41, 32));
    assert!(only.iter().any(|row| row["name"] == "warnings"));
    let renamed: Vec<_> = fields
        .iter()
        .filter(|row| row["name"] != row["column"])
        .map(|row| format!("{}={}", row["name"], row["column"]).replace('"', ""))
        .collect();
    assert_eq!(
        renamed,
        [
            "two_hits=matched",
            "chromosome=chrom",
            "position=pos",
            "protein=protein.hgvs_p",
            "clinvar_id=clinvar.records.variant_id"
        ]
    );
    // Every table header is here. The file-wide question uses matched.
    let args = ["--filter", "gene != X", "--fields", "names,clinvar"];
    let empty = format!("{HEADER}{COLUMNS}\n");
    let (head, _) = table(&empty, &args);
    let known: BTreeSet<_> = rows
        .iter()
        .map(|row| row["column"].as_str().unwrap())
        .collect();
    let today: BTreeSet<_> = head.trim_end().split('\t').collect();
    assert_eq!(today.len(), 41);
    assert!(today.is_subset(&known));
    assert_eq!(known.len(), 72);
    let names: Vec<_> = rows
        .iter()
        .filter(|row| row["name"] != "two_hits")
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    // Four of them need a child with both parents.
    let empty = empty.replace("\tINFO\n", "\tINFO\tFORMAT\tS\tDAD\tMUM\n");
    let args = ["--child", "S", "--father", "DAD", "--mother", "MUM"];
    let columns = names.join(",");
    let asked = ["--filter", "pass", "--columns", &columns];
    let (head, _) = table(&empty, &[&asked[..], &args].concat());
    assert_eq!(head.trim_end().split('\t').collect::<Vec<_>>(), names);

    let text = run(&["filter-fields"]);
    let tsv = run(&["--tsv", "filter-fields"]);
    for row in &rows {
        let [name, meaning] = ["name", "meaning"].map(|key| row[key].as_str().unwrap());
        assert!(
            !meaning.is_empty() && text.contains(meaning) && tsv.contains(meaning),
            "{name}"
        );
    }
    assert!(text.contains("Only for --columns:"));
    let joined = rows
        .iter()
        .find(|row| row["name"] == "clinvar.records.classifications");
    assert!(
        joined.unwrap()["meaning"]
            .as_str()
            .unwrap()
            .contains("clinvar holds only")
    );
}

/// Four variants: one in two genes, one with a hidden transcript, one that has no name on its
/// transcript, and one in no gene.
const LINES: &str = "\
chr2\t1\ttwo\tG\tT\t60\tPASS\t.
chr7\t140753336\tbraf\tA\tT\t50\tPASS\t.
chr2\t2\tbroken\tG\tT\t40\tPASS\t.
chr1\t10001\tnothing\tT\tA\t30\tPASS\t.
";

#[test]
fn matched_answers_for_its_own_line() {
    let vcf = format!("{HEADER}{COLUMNS}\n{LINES}");
    let every = "NM_004333.6,NM_001374258.1,NM_77.1";
    let cases: [(&[&str], &str); 12] = [
        (&["gene = LEFT"], "two:LEFT:yes two:RIGHT:no"),
        (
            &["not gene = LEFT and position < 3"],
            "two:LEFT:no two:RIGHT:yes broken:BROKEN:yes",
        ),
        (
            &["gene = LEFT or quality = 60"],
            "two:LEFT:yes two:RIGHT:yes",
        ),
        (&["quality >= 60"], "two:LEFT:yes two:RIGHT:yes"),
        (&["clinvar_stars = 4"], "two:LEFT:yes two:RIGHT:yes"),
        // One transcript and one ClinVar record must meet every condition.
        (
            &["consequence = synonymous and clinvar = Benign"],
            "two:LEFT:no two:RIGHT:yes",
        ),
        // The answer to a line can be unknown, and a variant in no gene has one line.
        (
            &["consequence = missense or quality = 30", "--keep-unknown"],
            "two:LEFT:yes two:RIGHT:no braf:BRAF:yes broken:BROKEN:unknown nothing::yes",
        ),
        // A listed transcript that the variant doesn't reach is no transcript. The rest still counts.
        (
            &[
                "gene = TP53 or clinvar = Pathogenic",
                "--transcripts",
                "NM_000546.6",
            ],
            "two:ELSEWHERE:yes",
        ),
        (
            &[
                "not gene = TP53 and quality = 50",
                "--transcripts",
                "NM_000546.6",
            ],
            "braf:ELSEWHERE:yes",
        ),
        // The transcript that matched isn't among those shown.
        (&["transcript = NM_001374258"], "braf:BRAF:no"),
        (
            &["transcript = NM_001374258", "--transcripts", "all"],
            "braf:BRAF:no braf:BRAF:yes",
        ),
        (
            &[
                "transcript = NM_001374258 and consequence = intronic",
                "--transcripts",
                every,
            ],
            "braf:BRAF:no braf:BRAF:yes braf:ELSEWHERE:no",
        ),
    ];
    for (args, expected) in cases {
        let args = [&["--filter"], args].concat();
        let full = [&args[..], &["--fields", "names.gene"]].concat();
        let chosen = [&args[..], &["--columns", "id,gene,matched"]].concat();
        for args in [full, chosen] {
            let (text, _) = table(&vcf, &args);
            let mut lines = text
                .lines()
                .map(|line| line.split('\t').collect::<Vec<_>>());
            let head = lines.next().unwrap();
            let places = ["id", "gene", "matched"]
                .map(|name| head.iter().position(|cell| *cell == name).unwrap());
            let found: Vec<_> = lines
                .map(|cells| places.map(|place| cells[place]).join(":"))
                .collect();
            assert_eq!(found.join(" "), expected, "{args:?}");
        }
    }
    // The JSON and the VCF answer for the whole allele.
    let run = |form: &[&str]| {
        let shown = ["--filter", "gene = LEFT", "--fields", "names.gene"];
        let args = [&["vcf", "-"], &shown[..], form].concat();
        let (out, _) = pipe(lookups::service, &vcf, &args);
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run(&["--json"]).contains("\"matched\":[\"T\"]"));
    assert!(run(&["--out-format", "vcf"]).contains("HGVS_matched=1"));
}

#[test]
fn the_summary_counts_lines_that_do_not_match_and_are_not_marked() {
    let vcf = format!("{HEADER}{COLUMNS}\n{LINES}");
    let said = |line, columns| {
        let args = ["--tsv", "vcf", "-", "--filter", line, "--columns", columns];
        let (out, _) = pipe(lookups::service, &vcf, &args);
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        summary(&out)
    };
    let args = [
        "vcf",
        "-",
        "--out-format",
        "tsv",
        "--filter",
        "gene = LEFT",
        "--columns",
        "id",
    ];
    let (out, _) = pipe(lookups::service, &vcf, &args);
    assert_eq!(out.stdout, b"id\ntwo\n");
    let args = [&args[..7], &["gene,quality"]].concat();
    let (out, _) = pipe(lookups::service, &vcf, &args);
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(
        text.ends_with("\n1 line of the table doesn't match the filter. A variant keeps a line for each of its transcripts. Add matched to --columns to see which lines match the filter.\n"),
        "{text}"
    );
    let count = |line, columns| said(line, columns)["lines_not_matching"].clone();
    let one = said("gene = LEFT", "gene,quality");
    assert_eq!(one["lines_not_matching"], 1);
    assert_eq!(
        one["lines_note"],
        "A variant keeps a line for each of its transcripts. Add matched to --columns to see which lines match the filter."
    );
    let none = said("gene in (LEFT, RIGHT)", "gene,quality");
    assert_eq!(none["lines_note"], Value::Null);
    assert_eq!(count("gene in (LEFT, RIGHT)", "gene,quality"), 0);
    assert_eq!(count("gene = LEFT", "gene,matched"), Value::Null);
    assert_eq!(count("quality > 0", "gene,quality"), Value::Null);
    // One line for each allele, so none is for another gene.
    assert_eq!(count("gene = LEFT", "id,quality"), Value::Null);
}
