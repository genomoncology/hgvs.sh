//! What each condition means and what the command says about a wrong one.

use super::{HEADER, command, filter, rows, service, summary};
use hgvs_loopback::serve;
use hgvs_sh::{
    filter::{Answer, Filter, Kind, Value as Held},
    vcf::COLUMNS,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const ROWS: &str = "\
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS
chr17\t7668000\tfirst\tG\tA\t30\tPASS\t.\tGT:DP:GQ:AD\t0/1:20:30:12,8
17\t7688000\tlast\tC\tT\t29.9\tPASS\tDP=99;AF=0.9\tGT:DP:GQ:AD\t1|1:19:29:0,19
chr17\t7688001\tbeyond\tg\ta\t3.1e+02\tq10;SB\t.\tGT:DP:GQ:AF\t0|1:21:31:0.4
chrX\t500\thaploid\tG\tT\t.\tPASS\t.\tGT:DP:GQ:VAF\t1:40:99:1
chrM\t600\tmito\tT\tC\t40\t.\t.\tGT:DP\t0/0:40
chr1\t700\thalf\tT\tC\t40\tPASS\t.\tGT:DP:GQ\t./1:.:40
chr1\t800\tnocall\tT\tC\t40\tPASS\t.\tGT\t./.
chr1\t900\trs1;rs2\tT\tC,G\t40\tPASS\t.\tGT:AD:DP\t0/1:10,30,0:40
chr1\t950\t.\tT\t<DEL>\t40\tPASS\t.\tGT:DP\t0/1:40
chr1\t960\tnosample\tT\t*\tnan\tPASS\t.
";

/// The rows a filter keeps, then the ones it can't decide. Each row goes by its first ID.
fn decide(line: &str) -> (Vec<String>, Vec<String>) {
    let vcf = format!("{HEADER}{ROWS}");
    let (out, _) = filter(&vcf, &["--no-lookup", "--keep-unknown", "--filter", line]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{line}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (kept, unknown): (Vec<_>, Vec<_>) = rows(&out)
        .into_iter()
        .partition(|row| row["matched"] != json!([]));
    let names = |rows: Vec<Value>| {
        rows.iter()
            .map(|row| {
                row["id"]
                    .as_str()
                    .unwrap()
                    .split(';')
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(summary(&out)["rows_unknown"], unknown.len(), "{line}");
    (names(kept), names(unknown))
}

/// A line, the rows it keeps and the rows it can't decide.
const FIELD_CASES: &[(&str, &str, &str)] = &[
    (
        "pass",
        "first last haploid half nocall rs1 . nosample",
        "mito",
    ),
    ("not pass", "beyond", "mito"),
    ("filter = SB", "beyond", "mito"),
    ("filter in (q10, LowQual)", "beyond", "mito"),
    ("filter != pass", "beyond", "mito"),
    // Exactly at the limit, one short and one over. INFO/DP is not the sample's depth.
    (
        "depth >= 20 and depth <= 21",
        "first beyond",
        "half nocall nosample",
    ),
    ("depth < 20", "last", "half nocall nosample"),
    ("depth = 20", "first", "half nocall nosample"),
    ("depth != 40", "first last beyond", "half nocall nosample"),
    ("depth in 19..20", "first last", "half nocall nosample"),
    (
        "depth in (19, 21..30)",
        "last beyond",
        "half nocall nosample",
    ),
    (
        "gq > 30",
        "beyond haploid half",
        "mito nocall rs1 . nosample",
    ),
    (
        "quality >= 30",
        "first beyond mito half nocall rs1 .",
        "haploid nosample",
    ),
    ("quality > 3.0999e2", "beyond", "haploid nosample"),
    ("quality < 29.95", "last", "haploid nosample"),
    // Phasing makes no difference. One copy on a single chromosome is every copy.
    (
        "genotype = het",
        "first beyond rs1 .",
        "half nocall nosample",
    ),
    ("genotype = hom", "last haploid", "half nocall nosample"),
    // Each allele has its own genotype. `rs1` carries C and has no copy of G.
    ("genotype = ref", "mito rs1", "half nocall nosample"),
    ("genotype = missing", "half nocall nosample", ""),
    (
        "genotype in (hom, missing)",
        "last haploid half nocall nosample",
        "",
    ),
    (
        "not genotype = missing",
        "first last beyond haploid mito rs1 .",
        "",
    ),
    // The allele's share of the reads in AD, or else the sample's AF or VAF. Never INFO/AF.
    (
        "allele_fraction >= 0.4",
        "first last beyond haploid rs1",
        "mito half nocall . nosample",
    ),
    (
        "allele_fraction > 0.4",
        "last haploid rs1",
        "mito half nocall . nosample",
    ),
    ("chromosome = 17", "first last beyond", ""),
    (
        "chromosome = CHR17 and position in 7668000..7688000",
        "first last",
        "",
    ),
    ("chromosome in (x, MT)", "haploid mito", ""),
    ("position = 500", "haploid", ""),
    // A dot in ID says there is none, which is an answer. Elsewhere it means nothing was measured.
    ("id = RS2", "rs1", ""),
    (
        "not id = rs2 and position > 940",
        "first last beyond . nosample",
        "",
    ),
    ("id = missing", ".", ""),
    ("id = \"missing\"", "", ""),
    ("depth = missing", "half nocall nosample", ""),
    ("depth != missing and gq = missing", "mito rs1 .", ""),
    (
        "quality in (missing, 29..30)",
        "first last haploid nosample",
        "",
    ),
    ("filter = missing", "mito", ""),
    ("ref = G", "first beyond haploid", ""),
    ("alt in (T, a)", "first last beyond haploid", ""),
    ("alt = \"<DEL>\" or alt = *", ". nosample", ""),
];

#[test]
fn each_field_reads_its_own_column() {
    for (line, kept, unknown) in FIELD_CASES {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(decide(line), (words(kept), words(unknown)), "{line}");
    }
}

#[test]
fn a_genotype_belongs_to_one_allele() {
    // The genotype of A, then of C. Neither is known when a copy is uncalled.
    for (chrom, calls, genotypes) in [
        ("chr1", "0/2", Some(["ref", "het"])),
        ("chr1", "1/2", Some(["het", "het"])),
        ("chr1", "2/2", Some(["ref", "hom"])),
        ("chr1", "0/0", Some(["ref", "ref"])),
        ("chr1", "./2", None),
        ("chrX", "2", Some(["ref", "hom"])),
    ] {
        let vcf = format!(
            "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n\
             {chrom}\t100\t.\tG\tA,C\t50\tPASS\t.\tGT\t{calls}\n"
        );
        for word in ["het", "hom", "ref"] {
            for (line, wants_same) in [
                (format!("genotype = {word}"), true),
                (format!("genotype != {word}"), false),
                (format!("not genotype = {word}"), false),
            ] {
                let args = ["--no-lookup", "--keep-unknown", "--filter", &line];
                let (out, _) = filter(&vcf, &args);
                let matched: Vec<&str> = genotypes
                    .iter()
                    .flat_map(|genotypes| genotypes.iter().zip(["A", "C"]))
                    .filter(|(genotype, _)| (**genotype == word) == wants_same)
                    .map(|(_, allele)| allele)
                    .collect();
                let unknown = usize::from(genotypes.is_none());
                assert_eq!(summary(&out)["rows_unknown"], unknown, "{calls} {line}");
                let shown = rows(&out).first().map(|row| row["matched"].clone());
                let expected = (!matched.is_empty() || unknown > 0).then(|| json!(matched));
                assert_eq!(shown, expected, "{calls} {line}");
            }
        }
    }
}

#[test]
fn unknown_only_matters_when_it_could_change_the_answer() {
    // `half` has no depth. A failed condition settles `and`, and a met one settles `or`.
    for (line, answer) in [
        ("depth > 1 and position = 1", "no"),
        ("depth > 1 and position = 700", "unknown"),
        ("depth > 1 or position = 1", "unknown"),
        ("depth > 1 or position = 700", "yes"),
        ("not depth > 1", "unknown"),
        ("not (depth > 1 and position = 1)", "yes"),
    ] {
        let line = format!("chromosome = 1 and position = 700 and ({line})");
        let expected = match answer {
            "yes" => (vec!["half".to_owned()], vec![]),
            "unknown" => (vec![], vec!["half".to_owned()]),
            _ => (vec![], vec![]),
        };
        assert_eq!(decide(&line), expected, "{line}");
    }
}

#[test]
fn not_binds_before_and_which_binds_before_or() {
    for (line, same_as) in [
        (
            "position = 500 or position = 600 and pass",
            "position = 500 or (position = 600 and pass)",
        ),
        (
            "not position = 500 and pass",
            "(not position = 500) and pass",
        ),
        (
            "NOT Pass OR Chromosome IN (X)",
            "not pass or chromosome in (x)",
        ),
        ("not not(pass)and depth>=20", "pass and depth >= 20"),
        ("alt='A'\n\tor alt=\"T\"", "alt in (A, T)"),
    ] {
        let decided = decide(line);
        assert_eq!(decided, decide(same_as), "{line}");
        assert!(!decided.0.is_empty(), "{line} must keep something");
    }
}

#[test]
fn a_line_that_mixes_and_with_or_is_read_back_with_brackets() {
    let read_as = |line: &str| {
        let (out, _) = filter(
            &format!("{HEADER}{ROWS}"),
            &["--no-lookup", "--filter", line],
        );
        summary(&out)["filter_read_as"].clone()
    };
    assert_eq!(
        read_as("pass or gq > 1 and (depth > 1 or not pass and gq > 2)"),
        "pass or (gq > 1 and (depth > 1 or (not pass and gq > 2)))"
    );
    assert_eq!(read_as("(pass or gq > 1) and depth > 1"), Value::Null);
    assert_eq!(read_as("pass or (gq > 1 and depth > 1)"), Value::Null);
}

fn refuse(line: &str) -> (String, Value) {
    let (out, calls) = serve(service, |url| {
        command()
            .args(["--url", url, "--json", "vcf", "no-such-file.vcf"])
            .args(["--filter", line])
            .output()
    })
    .unwrap();
    assert!(out.stdout.is_empty() && calls.is_empty(), "{line}");
    assert_eq!(out.status.code(), Some(2), "{line}");
    let error = summary(&out)["error"].clone();
    assert_eq!(error["code"], "invalid_filter", "{line}");
    (
        error["message"].as_str().unwrap().to_owned(),
        error["details"].clone(),
    )
}

const WRONG_LINES: &[(&str, &str)] = &[
    (
        "clinvar has \"Pathogenic/Likely_pathogenic\"",
        "'Pathogenic/Likely_pathogenic' at character 13 is more than one term. Write each one in its own quotes: (\"Pathogenic\", \"Likely pathogenic\").",
    ),
    (
        "clinvar has (Benign, \"Pathogenic; other\")",
        "'Pathogenic; other' at character 22 is more than one term. Write each one in its own quotes: (\"Pathogenic\", \"other\").",
    ),
    (
        "clinvar has Pathogenc",
        "Unknown clinvar 'Pathogenc' at character 13. Did you mean 'Pathogenic'? If the term is new, update hgvs.",
    ),
    (
        "gene has TP53",
        "'gene' holds one value, so 'has' at character 6 doesn't fit. Use = or in.",
    ),
    (
        "depth has 3",
        "'depth' holds one value, so 'has' at character 7 doesn't fit. Use = or in.",
    ),
    (
        "clinvar Pathogenic",
        "Expected = != in or has at character 9, found 'Pathogenic'.",
    ),
    (
        "clinvar > Pathogenic",
        "'clinvar' holds text, so '>' at character 9 can't compare it. Use =, !=, in or has.",
    ),
    (
        "clinvar has",
        "Expected a value after 'has', but the filter ends.",
    ),
    (
        "",
        "The filter is empty. Write a condition such as depth >= 20.",
    ),
    (
        "DP >= 20",
        "Unknown field 'DP' at character 1. Did you mean 'depth'?",
    ),
    (
        "pass and vaf > 0.2",
        "Unknown field 'vaf' at character 10. Did you mean 'allele_fraction'?",
    ),
    (
        "zygosity = het",
        "Unknown field 'zygosity' at character 1. The fields are pass, filter, depth, gq, genotype, allele_fraction, caller_fraction, caller_somatic, alt_reads, new_in_child, both_copies, x_from_mother, two_hits, well_read, quality, chromosome, position, id, ref, alt, gene, consequence, transcript, protein, clinvar, clinvar_tumor, clinvar_tumor_use, clinvar_stars, clinvar_tumor_stars, clinvar_id, gnomad, rare, gnomad_max_af, gnomad_max_group, gnomad_max_an, gnomad_any_group_af, gnomad_any_group, gnomad_af, gnomad_hom, gnomad_hemi and gnomad_left_out_af.",
    ),
    (
        "genotype = hte",
        "Unknown genotype 'hte' at character 12. Did you mean 'het'?",
    ),
    (
        "genotype = carrier",
        "Unknown genotype 'carrier' at character 12. Use het, hom, ref, any or missing.",
    ),
    // Upper case and underscores aren't the fault here. The rest of the word is.
    (
        "gene = TP53 and clinvar in (Pathogenic, LIKLY_pathogenic)",
        "Unknown clinvar 'LIKLY_pathogenic' at character 41. Did you mean 'Likely pathogenic'? If the term is new, update hgvs.",
    ),
    (
        "clinvar = \"Pathogenic/Likely pathogneic\"",
        "Unknown clinvar 'Likely pathogneic' at character 11. Did you mean 'Likely pathogenic'? If the term is new, update hgvs.",
    ),
    (
        "clinvar != \"Conflicting interpretations of pathogenicity\"",
        "Unknown clinvar 'Conflicting interpretations of pathogenicity' at character 12. Use Pathogenic; Likely pathogenic; Pathogenic, low penetrance; Likely pathogenic, low penetrance; Established risk allele; Likely risk allele; Uncertain risk allele; Uncertain significance; VUS-high; VUS-mid; VUS-low; Likely benign; Benign; Conflicting classifications of pathogenicity; Affects; association; association not found; confers sensitivity; drug response; protective; risk factor; other; not provided; conflicting data from submitters; no classifications from unflagged records; No record; Only together with others; As the haplotype; Name listed for another change; Listed without a place; Listed without an exact place; Name listed on the other build; Name listed, not compared; Name listed; None found; No classification or missing. If the term is new, update hgvs.",
    ),
    (
        "clinvar_tumor = Pathogenic",
        "Unknown clinvar_tumor 'Pathogenic' at character 17. Use Oncogenic; Likely oncogenic; Uncertain significance; Likely benign; Benign; Conflicting classifications of oncogenicity; Tier I - Strong; Tier II - Potential; Tier III - Unknown; Tier IV - Benign/Likely benign; No record; Only together with others; As the haplotype; Name listed for another change; Listed without a place; Listed without an exact place; Name listed on the other build; Name listed, not compared; Name listed; None found; No classification or missing. If the term is new, update hgvs.",
    ),
    (
        "clinvar_tumor = \"\"",
        "Unknown clinvar_tumor '' at character 17. Use Oncogenic; Likely oncogenic; Uncertain significance; Likely benign; Benign; Conflicting classifications of oncogenicity; Tier I - Strong; Tier II - Potential; Tier III - Unknown; Tier IV - Benign/Likely benign; No record; Only together with others; As the haplotype; Name listed for another change; Listed without a place; Listed without an exact place; Name listed on the other build; Name listed, not compared; Name listed; None found; No classification or missing. If the term is new, update hgvs.",
    ),
    (
        "clinvar_tumor = \"Oncogenic/\"",
        "Unknown clinvar_tumor '' at character 17. Use Oncogenic; Likely oncogenic; Uncertain significance; Likely benign; Benign; Conflicting classifications of oncogenicity; Tier I - Strong; Tier II - Potential; Tier III - Unknown; Tier IV - Benign/Likely benign; No record; Only together with others; As the haplotype; Name listed for another change; Listed without a place; Listed without an exact place; Name listed on the other build; Name listed, not compared; Name listed; None found; No classification or missing. If the term is new, update hgvs.",
    ),
    (
        "clinvar in (\"Pathogenic, Likely_pathogenic\")",
        "'Pathogenic, Likely_pathogenic' at character 13 is more than one value for clinvar. Write each one in its own quotes: (\"Pathogenic\", \"Likely pathogenic\").",
    ),
    (
        "clinvar != \"Pathogenic/Likely pathogenic, low penetrance,Benign\"",
        "'Pathogenic/Likely pathogenic, low penetrance,Benign' at character 12 is more than one value for clinvar. Write each one in its own quotes: (\"Pathogenic/Likely pathogenic, low penetrance\", \"Benign\").",
    ),
    (
        "clinvar = \"Pathogenic, Likley pathogenic\"",
        "Unknown clinvar 'Likley pathogenic' at character 11. Did you mean 'Likely pathogenic'? If the term is new, update hgvs.",
    ),
    (
        "clinvar = \"Pathogenic, low penetrence\"",
        "Unknown clinvar 'Pathogenic, low penetrence' at character 11. Did you mean 'Pathogenic, low penetrance'? If the term is new, update hgvs.",
    ),
    (
        "clinvar = \"low penetrance\"",
        "Unknown clinvar 'low penetrance' at character 11. Use Pathogenic; Likely pathogenic; Pathogenic, low penetrance; Likely pathogenic, low penetrance; Established risk allele; Likely risk allele; Uncertain risk allele; Uncertain significance; VUS-high; VUS-mid; VUS-low; Likely benign; Benign; Conflicting classifications of pathogenicity; Affects; association; association not found; confers sensitivity; drug response; protective; risk factor; other; not provided; conflicting data from submitters; no classifications from unflagged records; No record; Only together with others; As the haplotype; Name listed for another change; Listed without a place; Listed without an exact place; Name listed on the other build; Name listed, not compared; Name listed; None found; No classification or missing. If the term is new, update hgvs.",
    ),
    (
        "clinvar_tumor = \"Tier IV - Benign\"",
        "Unknown clinvar_tumor 'Tier IV - Benign' at character 17. Use Oncogenic; Likely oncogenic; Uncertain significance; Likely benign; Benign; Conflicting classifications of oncogenicity; Tier I - Strong; Tier II - Potential; Tier III - Unknown; Tier IV - Benign/Likely benign; No record; Only together with others; As the haplotype; Name listed for another change; Listed without a place; Listed without an exact place; Name listed on the other build; Name listed, not compared; Name listed; None found; No classification or missing. If the term is new, update hgvs.",
    ),
    (
        "clinvar_tumor = \"Benign//Likely benign\"",
        "Unknown clinvar_tumor '' at character 17. Use Oncogenic; Likely oncogenic; Uncertain significance; Likely benign; Benign; Conflicting classifications of oncogenicity; Tier I - Strong; Tier II - Potential; Tier III - Unknown; Tier IV - Benign/Likely benign; No record; Only together with others; As the haplotype; Name listed for another change; Listed without a place; Listed without an exact place; Name listed on the other build; Name listed, not compared; Name listed; None found; No classification or missing. If the term is new, update hgvs.",
    ),
    (
        "depth >= missing",
        "Expected a number at character 10, found 'missing'.",
    ),
    (
        "depth in missing..5",
        "The range at character 10 needs a number at both ends.",
    ),
    (
        "depth >= high",
        "Expected a number at character 10, found 'high'.",
    ),
    (
        "depth >= 20x",
        "Expected a number at character 10, found '20x'.",
    ),
    (
        "depth >= nan",
        "Expected a number at character 10, found 'nan'.",
    ),
    (
        "depth >=",
        "Expected a number after '>=', but the filter ends.",
    ),
    (
        "depth 20",
        "Expected = != < <= > >= or in at character 7, found '20'.",
    ),
    (
        "depth",
        "Expected = != < <= > >= or in after 'depth', but the filter ends.",
    ),
    (
        "depth not in 1..5",
        "Expected = != < <= > >= or in at character 7, found 'not'. Write not before the field.",
    ),
    (
        "chromosome > 17",
        "'chromosome' holds text, so '>' at character 12 can't compare it. Use =, != or in.",
    ),
    (
        "chromosome in 1..5",
        "'chromosome' holds text, so '..' at character 16 can't compare it. Use =, != or in.",
    ),
    (
        "pass = true",
        "'pass' stands alone, so '=' at character 6 doesn't fit. Write pass or not pass.",
    ),
    (
        "new_in_child = \"missing\"",
        "'new_in_child' stands alone, so '=' at character 14 doesn't fit. Write new_in_child or not new_in_child.",
    ),
    (
        "pass > missing",
        "'pass' stands alone, so '>' at character 6 doesn't fit. Write pass or not pass.",
    ),
    (
        "depth == 20",
        "Unknown sign '==' at character 7. Did you mean '='?",
    ),
    (
        "clinvar_tumor = Oncogenic and clinvar_stars >= 2",
        "'clinvar_stars' at character 31 is for the inherited classification, and the filter asks about clinvar_tumor. Did you mean 'clinvar_tumor_stars'? To use the inherited one, name clinvar too.",
    ),
    (
        "clinvar_tumor != missing and clinvar_stars >= 2",
        "'clinvar_stars' at character 30 is for the inherited classification, and the filter asks about clinvar_tumor. Did you mean 'clinvar_tumor_stars'? To use the inherited one, name clinvar too.",
    ),
    (
        "not clinvar_tumor = missing and clinvar_stars >= 2",
        "'clinvar_stars' at character 33 is for the inherited classification, and the filter asks about clinvar_tumor. Did you mean 'clinvar_tumor_stars'? To use the inherited one, name clinvar too.",
    ),
    (
        "not (gene = TP53 or Clinvar_Stars in 1..2) and clinvar_tumor in (missing, Benign)",
        "'Clinvar_Stars' at character 21 is for the inherited classification, and the filter asks about clinvar_tumor. Did you mean 'clinvar_tumor_stars'? To use the inherited one, name clinvar too.",
    ),
    (
        "pass && gq > 1",
        "Unknown sign '&&' at character 6. Did you mean 'and'?",
    ),
    (
        "pass || gq > 1",
        "Unknown sign '||' at character 6. Did you mean 'or'?",
    ),
    (
        "!pass",
        "Unknown sign '!' at character 1. Did you mean 'not'?",
    ),
    (
        "alt = <DEL>",
        "Expected a value at character 7, found '<'. Put text that holds other signs in quotes.",
    ),
    (
        "pass gq > 1",
        "Expected and, or or the end at character 6, found 'gq'.",
    ),
    ("(pass", "The bracket at character 1 is never closed."),
    (
        "pass)",
        "Expected and, or or the end at character 5, found ')'.",
    ),
    (
        "pass and",
        "Expected a field after 'and', but the filter ends.",
    ),
    (
        "pass and or gq > 1",
        "Expected a field at character 10, found 'or'.",
    ),
    ("alt = \"A", "The quote at character 7 is never closed."),
    (
        "alt = “A”",
        "Unknown sign '“' at character 7. Use straight quotes.",
    ),
    (
        "depth in 20",
        "Expected .. after '20', but the filter ends. Write a range such as 10..20 or a list in brackets.",
    ),
    (
        "chromosome in 17",
        "Expected a list in brackets at character 15, found '17'.",
    ),
    (
        "depth in 30..20",
        "The range at character 10 runs backwards. Write 20..30.",
    ),
    (
        "depth in ()",
        "Expected a number at character 11, found ')'.",
    ),
    (
        "depth in (1, 2",
        "The bracket at character 10 is never closed.",
    ),
    (
        "position > 7,000",
        "Expected and, or or the end at character 13, found ','.",
    ),
];

#[test]
fn a_wrong_filter_names_the_word_and_the_fix() {
    for (line, message) in WRONG_LINES {
        assert_eq!(refuse(line).0, *message, "{line}");
    }
}

/// ClinVar's classifications: the field, the text, and the terms that `has` finds in it.
pub(super) fn classifications()
-> impl Iterator<Item = (&'static str, &'static str, Vec<&'static str>)> {
    let table = include_str!("../../../../conformance/filter/classifications.tsv");
    let rows = table.lines().filter(|line| !line.starts_with('#'));
    rows.map(|line| {
        let cells: Vec<_> = line.split('\t').collect();
        let [field, text, terms] = cells.as_slice() else {
            panic!("{line}");
        };
        (*field, *text, terms.split('|').collect())
    })
}

#[test]
fn has_finds_a_classification_by_each_of_its_terms() {
    let answer = |line: &str, value: Held<'_>| {
        let filter = Filter::parse(line, COLUMNS).unwrap_or_else(|fault| panic!("{line}: {fault}"));
        filter.answer(&|_| value.clone())
    };
    let opposite = |answer| match answer {
        Answer::Yes => Answer::No,
        Answer::No => Answer::Yes,
        Answer::Unknown => Answer::Unknown,
    };
    for field in ["clinvar", "clinvar_tumor"] {
        let column = COLUMNS.iter().find(|column| column.name == field).unwrap();
        let Kind::Terms(terms) = column.kind else {
            panic!("{field}");
        };
        for term in terms {
            let [has, is] = ["has", "="].map(|sign| format!("{field} {sign} \"{term}\""));
            let typed = format!(
                "{field} HAS ('{}', missing)",
                term.to_uppercase().replace(' ', "_")
            );
            for (_, text, held) in classifications().filter(|(of, ..)| *of == field) {
                let is_held = Answer::from(held.contains(term));
                let texts = || Held::Texts(vec![text]);
                assert_eq!(answer(&has, texts()), is_held, "{has}: {text}");
                assert_eq!(answer(&typed, texts()), is_held, "{typed}: {text}");
                assert_eq!(
                    answer(&format!("not ({has})"), texts()),
                    opposite(is_held),
                    "not {has}: {text}"
                );
                assert_eq!(answer(&is, texts()), (text == *term).into(), "{is}: {text}");
            }
            // A variant without a record, or without an answer, is what it is for `=`.
            for value in [Held::Texts(Vec::new()), Held::Missing, Held::Unknown] {
                for not in ["", "not "] {
                    let [has, is] = [&has, &is].map(|line| format!("{not}{line}"));
                    assert_eq!(answer(&has, value.clone()), answer(&is, value.clone()));
                }
            }
            assert_eq!(answer(&typed, Held::Texts(Vec::new())), Answer::Yes);
        }
    }
    let either = "clinvar has (\"Pathogenic\", \"Likely pathogenic\")";
    let found = classifications().filter(|(field, text, _)| {
        *field == "clinvar" && answer(either, Held::Text(text)) == Answer::Yes
    });
    // The two invented ones are among them.
    assert_eq!(found.count(), 37);
}

#[test]
fn every_classification_in_a_clinvar_release_can_be_asked_for() {
    for (field, text, _) in classifications() {
        let mut parts: Vec<_> = text.split(['/', ';']).map(str::trim).collect();
        parts.reverse();
        // As ClinVar's website writes it, with the underscores of its VCF, in another order, and
        // with a part said twice.
        for typed in [
            text.to_owned(),
            text.to_uppercase().replace(' ', "_"),
            parts.join(" ; "),
            format!("{text}/{}", parts[0]),
        ] {
            let condition = format!("{field} = \"{typed}\"");
            let filter = Filter::parse(&condition, COLUMNS).expect(&condition);
            let finds = |text| filter.answer(&|_| Held::Text(text));
            assert_eq!(finds(text), Answer::Yes, "{condition}");
            assert_eq!(finds("something else"), Answer::No, "{condition}");
            assert_eq!(
                finds(&format!("{text}; other thing")),
                Answer::No,
                "{condition}"
            );
        }
    }
}

#[test]
fn a_filter_line_has_limits() {
    let deep = |levels: usize| format!("{}pass{}", "(".repeat(levels), ")".repeat(levels));
    assert_eq!(decide(&deep(50)), decide("pass"));
    assert_eq!(
        refuse(&deep(51)).0,
        "The filter goes more than 50 brackets or nots deep at character 51."
    );
    assert_eq!(
        refuse(&"A".repeat(20_001)).0,
        "The filter is 20001 characters long. The limit is 20000."
    );
    let long = "not ".repeat(100_000 / 4);
    #[cfg(not(windows))]
    assert_eq!(
        refuse(&long).0,
        "The filter is 100000 characters long. The limit is 20000."
    );
    assert_eq!(
        Filter::parse(&long, COLUMNS).unwrap_err().message,
        "The filter is 100000 characters long. The limit is 20000."
    );
    let genes = |count: usize| format!("alt in ({}A)", "ACGTACGT, ".repeat(count));
    assert_eq!(decide(&genes(1_900)), decide("alt = A"));
}

#[test]
fn filter_fields_lists_every_field_with_an_example_that_works() {
    let run = |args: &[&str]| {
        let out = command().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let json = run(&["--json", "filter-fields"]);
    let fields: Vec<Value> = json
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|row: &Value| row["type"] != "column")
        .collect();
    assert_eq!(fields.len(), 41);
    assert_eq!(
        fields[4],
        json!({"name": "genotype", "type": "choice", "values": ["het", "hom", "ref", "any"],
            "meaning": fields[4]["meaning"], "example": "genotype in (het, hom)", "sorts": false, "column": "genotype",
            "people": ["child", "father", "mother", "tumor", "normal"]})
    );
    let of_people = fields.iter().filter(|field| !field["people"].is_null());
    let of_people: Vec<_> = of_people.map(|field| &field["name"]).collect();
    assert_eq!(
        json!(of_people),
        json!([
            "depth",
            "gq",
            "genotype",
            "allele_fraction",
            "caller_fraction",
            "alt_reads"
        ])
    );
    let text = run(&["filter-fields"]);
    assert!(text.contains(
        "\n                 One person's: child.gq, father.gq, mother.gq, tumor.gq, normal.gq.\n"
    ));
    assert!(
        text.contains("\n                 Words: het; hom; ref; any\n"),
        "{text}"
    );
    let clinvar = fields.iter().find(|f| f["name"] == "clinvar").unwrap();
    assert_eq!(clinvar["type"], "terms");
    let terms: Vec<_> = clinvar["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert!(terms.contains(&"Pathogenic, low penetrance"));
    assert!(
        text.contains(&format!("Words: {}\n", terms.join("; "))),
        "{text}"
    );
    let tsv = run(&["--tsv", "filter-fields"]);
    assert_eq!(
        tsv.lines().next(),
        Some("name\ttype\tvalues\tmeaning\texample\tsorts\tcolumn\twithout")
    );
    let mut names = BTreeSet::new();
    for field in &fields {
        let [name, meaning, example] =
            ["name", "meaning", "example"].map(|key| field[key].as_str().unwrap());
        assert!(names.insert(name), "{name} is listed twice");
        assert!(!meaning.is_empty() && text.contains(meaning) && tsv.contains(meaning));
        assert!(example.contains(name) && text.contains(example));
        if name == "two_hits" {
            assert_eq!(example, "pass and two_hits");
        } else if meaning.starts_with("Looked up.") {
            let empty = format!("{HEADER}{}", &ROWS[..=ROWS.find('\n').unwrap()]);
            let (out, _) = filter(&empty, &["--filter", example]);
            assert_eq!(out.status.code(), Some(0), "{example}");
        } else if super::family::WORDS.contains(&name) {
            assert!(!super::family::found_in_a_family(example).is_empty());
        } else {
            decide(example);
        }
    }
}

#[test]
fn genotype_any_matches_every_state_and_turns_off_carried_only() {
    // Matches het, hom, ref, half-called, nocall, and even a row without a sample column.
    let (kept, unknown) = decide("genotype = any");
    assert_eq!(
        kept,
        [
            "first", "last", "beyond", "haploid", "mito", "half", "nocall", "rs1", ".", "nosample"
        ]
    );
    assert!(unknown.is_empty(), "{unknown:?}");

    let (kept, unknown) = decide("genotype != any");
    assert!(kept.is_empty() && unknown.is_empty());

    let (kept, unknown) = decide("not genotype = any");
    assert!(kept.is_empty() && unknown.is_empty());

    let (kept, unknown) = decide("genotype in (het, any)");
    assert_eq!(kept.len(), 10);
    assert!(unknown.is_empty());

    // Role-qualified `any` works identically and turns off carried-only only when unqualified `genotype = any` is asked.
    let vcf = concat!(
        "##fileformat=VCFv4.2\n##reference=GRCh38\n",
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\n",
        "chr1\t100\tk_only\tG\tA\t99\tPASS\t.\tGT:DP\t0/1:30\t0/0:30\n",
        "chr1\t200\tf_only\tG\tA\t99\tPASS\t.\tGT:DP\t0/0:30\t0/1:30\n",
        "chr1\t300\tmiss_f\tG\tA\t99\tPASS\t.\tGT:DP\t0/1:30\t./.:.\n",
    );
    serve(service, |url| {
        let run = |line: &str| {
            let mut cmd = command();
            cmd.args([
                "vcf",
                "-",
                "--url",
                url,
                "--allow-insecure-http",
                "--quiet",
                "--child",
                "K",
                "--father",
                "F",
                "--sample",
                "F",
                "--fields",
                "clinvar",
                "--filter",
                line,
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
            let mut child = cmd.spawn().unwrap();
            use std::io::Write;
            child
                .stdin
                .take()
                .unwrap()
                .write_all(vcf.as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            assert_eq!(
                out.status.code(),
                Some(0),
                "{line}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            rows(&out)
                .into_iter()
                .map(|r| r["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            run("genotype = any and clinvar = missing"),
            ["k_only", "f_only", "miss_f"]
        );
        assert_eq!(
            run("child.genotype = any and clinvar = missing"),
            ["f_only"]
        );
        assert_eq!(
            run("genotype = any and child.genotype = any and clinvar = missing"),
            ["k_only", "f_only", "miss_f"]
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn genotype_any_needs_no_sample_in_dual_role_file() {
    // `genotype = any` needs no sample even on a multi-sample VCF with both family and tumor roles.
    let dual = concat!(
        "##fileformat=VCFv4.2\n##reference=GRCh38\n",
        "##PEDIGREE=<Child=K,Father=F,Mother=M>\n##tumor_sample=T\n##normal_sample=N\n",
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\tT\tN\n",
        "chr1\t100\ta\tG\tA\t99\tPASS\t.\tGT\t0/1\t0/0\t0/0\t0/1\t0/0\n",
        "chr1\t200\tb\tG\tA\t99\tPASS\t.\tGT\t0/0\t0/1\t0/0\t0/0\t0/1\n",
    );
    for line in [
        "genotype = any",
        "genotype = any and child.genotype in (het, hom)",
        "genotype = any and tumor.genotype in (het, hom)",
    ] {
        let (out, _) = filter(dual, &["--no-lookup", "--filter", line]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{line}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // `hgvs filter-fields` states that another person's `any` (such as `father.genotype = any`) does not lift carried-only.
    let ff = command().args(["filter-fields"]).output().unwrap();
    let ff_text = String::from_utf8(ff.stdout).unwrap();
    assert!(
        ff_text.contains("father.genotype = any"),
        "filter-fields must state father.genotype = any rule"
    );
}

fn consequence_test_reply(input: &str) -> Value {
    let tx = |id: &str, csq: Option<&str>| {
        let mut o = json!({
            "gene": "G1", "transcript": id, "canonical": true,
            "hgvs_c": format!("{id}:c.10G>A"), "catalog": "refseq", "strand": "+",
            "location": {"region": "exon", "number": 1, "total": 1}
        });
        if let Some(c) = csq {
            o["consequence"] = json!(c);
        }
        o
    };
    let err_tx = json!({
        "gene": "G2", "transcript": "NM_9.1", "canonical": false,
        "catalog": "refseq", "strand": "+",
        "error": {"code": "internal_error", "message": "failed"}
    });
    let ok = |names: Vec<Value>| json!({"input": input, "status": "ok", "hgvs_g": "NC_000001.11:g.1G>A", "names_available": names.len(), "names": names, "clinvar": {"status": "no_match"}});
    match input.split('|').nth(1).unwrap_or_default() {
        "100" => ok(vec![tx("NM_1.1", Some("missense"))]),
        "200" => ok(vec![]),
        "500" => ok(vec![tx("NM_5.1", Some("unknown"))]),
        "600" => ok(vec![tx("NM_6.1", Some("future_effect"))]),
        "700" => ok(vec![tx("NM_7.1", Some("missense")), err_tx]),
        "800" => ok(vec![tx("NM_8.1", None), err_tx]),
        _ => {
            json!({"input": input, "status": "error", "error": {"code": "reference_mismatch", "message": "mismatch"}})
        }
    }
}

#[test]
fn consequence_unknown_matches_refused_and_skipped_distinct_from_missing() {
    // `consequence = unknown` matches refused/skipped lookups and failed transcripts as a real match (alleles_unknown = 0),
    // while literal "unknown" and new service texts land in the complement Other filter.
    let fx_vcf = concat!(
        "##fileformat=VCFv4.2\n##reference=GRCh38\n",
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n",
        "chr1\t100\tknown\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
        "chr1\t200\tnone\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
        "chr1\t300\trefused\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
        "chr1\t400\tsym\tG\t<DEL>\t99\tPASS\t.\tGT\t0/1\n",
        "chr1\t500\tlit_unk\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
        "chr1\t600\tfuture\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
        "chr1\t700\tmis_err\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
        "chr1\t800\tnone_err\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
    );
    serve(
        |call| {
            let body: Value = serde_json::from_str(&call.body).unwrap();
            let results: Vec<Value> = body["variants"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| consequence_test_reply(v.as_str().unwrap()))
                .collect();
            (
                200,
                json!({"assembly": "GRCh38", "releases": {"names": "test", "clinvar": "test"}, "results": results}).to_string(),
                Vec::new(),
            )
        },
        |url| {
            let run = |line: &str| {
                let mut cmd = command();
                cmd.args([
                    "--json",
                    "vcf",
                    "-",
                    "--url",
                    url,
                    "--allow-insecure-http",
                    "--transcripts",
                    "all",
                    "--filter",
                    line,
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
                let mut child = cmd.spawn().unwrap();
                use std::io::Write;
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(fx_vcf.as_bytes())
                    .unwrap();
                let out = child.wait_with_output().unwrap();
                assert_eq!(
                    out.status.code(),
                    Some(0),
                    "{line}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let found: Vec<String> = rows(&out)
                    .into_iter()
                    .map(|r| r["id"].as_str().unwrap().to_owned())
                    .collect();
                (found, summary(&out))
            };
            let (unk, unk_sum) = run("consequence = unknown");
            assert_eq!(unk, ["refused", "sym", "mis_err", "none_err"]);
            assert_eq!(unk_sum["alleles_unknown"], 0, "unknown is a real match");
            assert_eq!(run("consequence = missing").0, ["none", "none_err"]);
            assert_eq!(run("consequence = missense").0, ["known", "mis_err"]);
            let (other, other_sum) = run(
                "consequence != missing and not consequence in (missense, frameshift, nonsense, splice_donor, splice_acceptor, synonymous, unknown)",
            );
            assert_eq!(other, ["lit_unk", "future"]);
            assert_eq!(other_sum["alleles_unknown"], 0, "other has no unknown");
            Ok(())
        },
    )
    .unwrap();
    let ff = command().args(["filter-fields"]).output().unwrap();
    let ff_text = String::from_utf8(ff.stdout).unwrap();
    assert!(
        ff_text.contains("alleles_unknown"),
        "filter-fields must explain consequence = unknown vs alleles_unknown"
    );
}
