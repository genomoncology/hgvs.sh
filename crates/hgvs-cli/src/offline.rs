//! Examples, shell setup and manual rendering from the CLI's Clap definition.

use super::{grammar, input::format_input_excerpt, report};
use hgvs_sh::ErrorEnvelope;
use std::{
    fmt::Write as _,
    io::{self, Write},
    process::ExitCode,
};

pub(super) const HELP: &str = "{usage-heading} {usage}\n\n{about}{after-help}\n\n{all-args}\n\nReference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md\nHelp and issues: https://github.com/genomoncology/hgvs.sh/issues";

pub(super) const EXIT_CODES: &[(u8, &str)] = &[
    (
        0,
        "Success (single answer, completed batch, or offline command)",
    ),
    (
        1,
        "Variant refusal, negative check, refused batch row with --fail-on-item-error, or a file, list or table with three or more wrong reference bases that are a quarter of all",
    ),
    (
        2,
        "Usage error (invalid flag or argument, missing input file, or unknown --profile flag)",
    ),
    (
        3,
        "Access, policy, limit, or rate-limit refusal (HTTP 401, 403, 413, 429, or server limit)",
    ),
    (
        4,
        "Transport or server error (connection failure, timeout, HTTP 5xx, or a row that the service failed on or this client can't read)",
    ),
    (
        5,
        "Local configuration or I/O error (invalid config file or environment variable, or write failure)",
    ),
    (130, "Interrupted by Ctrl-C (SIGINT)"),
];

pub(super) const ROOT: &str = "Examples
  hgvs help annotate
  hgvs --json info
  printf '%s\\n' 'NP_004324.2:p.(V600E)' | hgvs parse

Use --url or HGVS_URL to select a service. Only anonymous requests are supported.
Pass variants as arguments, via -f FILE (or a glob such as -f *.txt), or on stdin (implicit when piped or via '-' or '-f -').
Help, version, man (hgvs man [COMMAND]) and completions work offline.";

pub(super) fn root_after_help() -> String {
    let mut out = String::from(ROOT);
    out.push_str("\n\nExit codes");
    for &(code, desc) in EXIT_CODES {
        let _ = write!(out, "\n  {code:<4} {desc}");
    }
    out
}
pub(super) const INFO: &str =
    "Read the limit from your service, and what each path in --fields means.

Examples
  hgvs info
    Example limit: max_batch_size          500
  hgvs --json info
    Example transport list: \"transports\":[\"json\"]";
pub(super) const GENE: &str = "Examples
  hgvs gene H3-3A
    One screen: how many variants, how they are classified for inherited disease and for tumors, which to read first, and what isn't listed.
  hgvs gene H3-3A --all
    Everything the service can list, one variant per line. Also with --tsv or --json, and with --parallel for more requests at once.

The order is the service's: along the gene's default transcript, from its first exon to its last, or by position if it has none. Variants without a name on the gene come last. hgvs never sorts it.

Even on success, check stderr for records left out. With --json or --tsv, not_listed gives counts by reason. If a page fails or the service gets new data in the middle, hgvs stops, says how many variants it wrote, and doesn't exit 0. Take the lines of such a list as a part.

Exit 1 means that we have nothing under this name, or that several genes share it. The message says which. Exit 4 also stands for a service that has no gene lists.";
pub(super) const PARSE: &str = "Examples
  hgvs parse 'NP_004324.2:p.(V600E)'
    NP_004324.2:p.(Val600Glu)
  hgvs parse 'NM_004333.6:c.1799T>A'
    NM_004333.6:c.1799T>A";
pub(super) const VALIDATE: &str = "Examples
  hgvs validate 'NC_000001.11:g.942934G>T'
    NC_000001.11:g.942934G>T    valid
  hgvs validate 'NC_000001.11:g.942934A>T'
    NC_000001.11:g.942934A>T    invalid (reference mismatch)    the bases fit GRCh37, perhaps by chance: NC_000001.10:g.942934A>T";
pub(super) const NORMALIZE: &str = "Examples
  hgvs normalize 'NC_000001.11:g.12722688_12722689delTT'
    NC_000001.11:g.12722695_12722696del
  hgvs normalize 'NC_000001.11:g.12722688_12722689delTT' --shift 5prime
    NC_000001.11:g.12722683_12722684del";
pub(super) const C_TO_P: &str = "Examples
  hgvs c-to-p 'NM_004333.6:c.1799T>A'
    NP_004324.2:p.(Val600Glu)
  hgvs c-to-p 'NM_004333.6:c.1799T>A' --one-letter --no-predicted
    NP_004324.2:p.V600E

An insertion or duplication exactly between an exon and its intron, such as c.1860_1860+1insA or c.1860dup, gives p.? too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site. For others inside an exon, close to its edge, the service names a protein.";
pub(super) const G_TO_C: &str = "Examples
  hgvs g-to-c 'NC_000007.14:g.140753336A>T' --transcript NM_004333.6
    NM_004333.6:c.1799T>A
  hgvs g-to-c 'NC_000007.14:g.140753336A>T' --transcript NM_001374258.1
    NM_001374258.1:c.1919T>A";
pub(super) const C_TO_G: &str = "Examples
  hgvs c-to-g 'NM_004333.6:c.1799T>A'
    NC_000007.14:g.140753336A>T
  hgvs c-to-g 'NM_002186.2:c.27A>T' --in-par Y
    NC_000024.10:g.57184306A>T";
pub(super) const TRANSCRIPTS: &str = "Examples
  hgvs transcripts 'NC_000001.11:g.2000000C>T'
    Example hit: CFAP74    NM_001304360.2:c.-20+3701G>A    intron 1/38    [canonical, mane_select]    ENST00000682832.2
  hgvs --json transcripts 'NC_000001.11:g.2000000C>T'
    Example label: \"label\":\"mane_select\"";
pub(super) const SEARCH: &str = "Examples
  hgvs search 'BRAF V600E'
    ClinVar May 2026
    BRAF V600E    BRAF    NM_004333.6:c.1799T>A    NP_004324.2:p.(Val600Glu)    NC_000007.14:g.140753336A>T    ClinVar 13961    [germline: ...]    15 of 21 submissions: somatic, not inherited    45 submissions    answer: the only change of a single base, and ClinVar has a record of it
    BRAF V600E    BRAF    NM_004333.6:c.1799_1800delinsAA    NP_004324.2:p.(Val600Glu)    NC_000007.14:g.140753335_140753336delinsTT    ClinVar no match
  hgvs search 'KCND3:c.1798G>A (p.Gly600Arg)'
    KCND3:c.1798G>A (p.Gly600Arg)    read as NM_001378969.1:c.1798G>A on GRCh38    the gene's default transcript, and the paper may mean another    the protein name agrees
  hgvs --tsv search -f names-from-a-paper.txt
    Reads your file of names, one per line. Writes one row per candidate.

Several DNA changes can give one protein change. A search lists those that we found. For some protein changes, such as an insertion or a frameshift, it lists only those in ClinVar. When one stands out, the service marks it with “answer” and says why. Read the reason before deciding. An X, as in KRAS G12X, can mean a stop or any change, and both are listed.
A paper's spelling of one variant gives that variant, and says which transcript and assembly it was read on, and which parts of the text weren't compared.
Annotate stays strict and takes exact names only.
ClinVar no match means that we found no record of this exact change on this genome build, in the month on the first line. The other build may have one. If ClinVar has it only together with others or as a haplotype, the line says so, with the numbers of the records.";
pub(super) const ANNOTATE: &str = "Three steps: what the variant is at a glance, everything behind one line, one field alone.

Examples
  hgvs annotate 'NM_004333.6:c.1799T>A'
    NM_004333.6:c.1799T>A    frequency    2 of 730,309 people in gnomAD have it    ...    hgvs annotate 'NM_004333.6:c.1799T>A' --fields gnomad
    NM_004333.6:c.1799T>A    inherited    Conflicting classifications of pathogenicity    ...    hgvs annotate 'NM_004333.6:c.1799T>A' --fields clinvar,clinvar.records.conditions,clinvar.records.submissions
    NM_004333.6:c.1799T>A    tumor    Tier I - Strong, and Oncogenic    ...    hgvs annotate 'NM_004333.6:c.1799T>A' --fields clinvar,clinvar.records.conditions,clinvar.records.submissions
    NM_004333.6:c.1799T>A    gene    BRAF: 1,557 variants in ClinVar    ...    hgvs gene 'BRAF'
    NM_004333.6:c.1799T>A    names    10 of 13 other transcripts number it differently    ...    hgvs annotate 'NM_004333.6:c.1799T>A' --transcripts all --fields names
    NM_004333.6:c.1799T>A    not_held    A direct list of rs numbers from dbSNP    Drug statements from the Clinical Pharmacogenetics Implementation Consortium    ...
    ClinVar May 2026
    NM_004333.6:c.1799T>A    BRAF    NM_004333.6:c.1799T>A    NP_004324.2:p.(Val600Glu)    exon 15/18    [canonical, mane_select]    ENST00000646891.2
    NM_004333.6:c.1799T>A    ClinVar 13961    [germline: \"Conflicting classifications of pathogenicity\" (\"criteria provided, conflicting classifications\"), somatic_clinical_impact: \"Tier I - Strong\", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) (\"criteria provided, multiple submitters\"), oncogenicity: \"Oncogenic\" (\"criteria provided, single submitter\")]    15 of 21 submissions: somatic, not inherited
  hgvs annotate 'NM_004333.6:c.1799T>A' --fields gnomad
    Shows everything behind the first line.
  hgvs annotate 'NM_004333.6:c.1799T>A' --fields gnomad.frequency
    Shows one field alone. hgvs info says what each field means.
  hgvs annotate 'chr7|140753336|A|T' --transcripts all --fields names
    Returns every overlapping transcript with protein predictions and exon/intron locations.

Accepts genomic HGVS, VCF rows (chr7|140753336|A|T), or transcript HGVS in one call.
One variant starts with what its page says at a glance. Each line has the name, what the line is about, the finding, warnings, the rest, the source, and the command that opens it. nothing_found names what was searched without finding anything, and not_held what the service doesn't have. A list has these lines with --fields summary.
ClinVar no match means that we found no record of this exact change on this genome build, in the month that stands above it. The other build may have one. If ClinVar has it only together with others or as a haplotype, the line says so, with the numbers of the records.
Each protein entry says whether the prediction is known, unknown, absent or refused. Text shows 'no protein prediction' when absent and 'protein refused: CODE: MESSAGE' when refused.
In text mode, batch refusals go to stderr as \"input N 'INPUT': CODE: MESSAGE\".
Batch JSON keeps item refusals in order on stdout. A request error goes to stderr. A service fault on any row exits 4.";
pub(super) const MAN: &str = "Examples
  hgvs man > hgvs.1
  hgvs man parse > hgvs-parse.1
  hgvs man | man -l -";
pub(super) const COMPLETIONS: &str = "Examples
  hgvs completions bash > hgvs.bash
  hgvs completions zsh > _hgvs";
pub(super) const VCF: &str = "Use your own VCF, trio and matching pedigree, or tumor and normal pair. Replace the paths and sample names.

Examples
  hgvs vcf sample.vcf.gz
    {\"row\":1,\"chrom\":\"chr7\",\"pos\":140753336,\"id\":\".\",\"ref\":\"A\",\"alts\":[{\"alt\":\"T\",\"status\":\"ok\",\"result\":{...},\"warnings\":\"ClinVar 13961: 15 of 21 submissions: somatic, not inherited\"}]}
  hgvs vcf sample.vcf --out-format vcf -o annotated.vcf
    Writes the original header and rows with HGVS_status and requested INFO keys.
  hgvs vcf sample.vcf.gz --out-format vcf -o annotated.vcf.gz
    Writes the same as block gzip, which tabix and bcftools read, because the name ends in .gz.
  hgvs vcf --filter 'pass and depth >= 20 and gq >= 30' sample.vcf.gz
    Looks up only the rows that pass, and lists the alleles that did in \"matched\".
  hgvs vcf --filter 'pass and depth >= 20' --why 'chr7:140,753,336 A>T' sample.vcf.gz
    Shows what hides this variant, or what lies nearby. A gene search looks up the file. Add --no-lookup for a local question by row or place.
  hgvs vcf --filter 'gq >= 30 and clinvar has (\"Pathogenic\", \"Likely pathogenic\")' sample.vcf.gz
    Looks up the alleles that the sample carries on rows with a gq of at least 30, and returns those that ClinVar calls either, or both.
  hgvs vcf --filter 'genotype = hom and not chromosome in (X, Y)' --no-lookup --tsv sample.vcf.gz
    Contacts no service.
  hgvs vcf sample.vcf.gz --columns gene,position,id,depth,clinvar,releases -o findings.xlsx
    Writes an Excel table. Gene names and IDs stay text. Numbers that Excel would round stay text too.
  hgvs vcf --sort 'gene, quality desc' --tsv sample.vcf.gz
    Writes the table by gene, with the best quality first in each.
  hgvs vcf --filter 'gene in (BRAF, KRAS, TP53)' --sort 'gene, quality desc' --columns gene,hgvs_c,protein,clinvar,quality,depth,genotype --tsv sample.vcf.gz
    Writes a table with these columns only.
  hgvs vcf --ped family.ped --filter 'genotype = het and father.genotype = ref and father.gq >= 20' --no-lookup family.vcf.gz
    Reads the father's own genotype and quality. The first genotype is the child's.
  hgvs vcf --ped family.ped --filter 'new_in_child and well_read' --no-lookup family.vcf.gz
    Finds what the child has and neither parent does, where all three were read well.
  hgvs vcf --ped family.ped --filter 'pass and two_hits' --json family.vcf.gz
    Lists each matching allele's partners by original row number and change.
  hgvs vcf --tumor T1 --normal N1 --filter 'alt_reads >= 10 and normal.alt_reads = 0 and normal.depth >= 20' --no-lookup pair.vcf.gz
    Compares the tumor's reads with the normal's.
  hgvs vcf --filter 'caller_somatic' --no-lookup pair.vcf.gz
    Lists changes the caller passed as somatic in a tumor and normal pair. Use 'caller_somatic = missing' where the caller, pair or decision is unclear.

A filter joins conditions with and, or, not and brackets. Not binds first, then and, then or. Compare with = != < <= > >=, a range such as position in 100..200, or a list such as chromosome in (17, X). Upper and lower case are the same. Put text with spaces or other signs in double quotes. Run hgvs filter-fields for the fields.
Every condition must hold for the same alternate allele. The filter checks file values such as quality first. If they rule an allele out, the filter skips its lookup. Gene, ClinVar and frequency conditions need lookups. With --why GENE the command looks up genes across the file before filtering. A value missing from the file, or a lookup that fails, makes a condition unknown. Such an allele is no match. The summary counts them and says why, and --keep-unknown returns them. Without that option the filter can skip a lookup if no answer could make the allele match. The summary says when the count is an upper limit. For single-row fields, = missing finds the gaps.
A filter that asks about a gene, consequence, transcript, protein or ClinVar considers only the alleles that the sample carries, and the summary counts the others. Asking for genotype = ref, genotype = missing or genotype = any turns that off; another person's any, such as father.genotype = any, doesn't.
Such a filter looks at the transcripts that --transcripts asks for, and at all of them for a gene that has no canonical one. A filter that names a transcript looks at every transcript. The output shows what --transcripts asks for either way.
hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.
In a family's or a tumor's file, put child, father, mother, tumor or normal and a dot in front of depth, gq, genotype, allele_fraction, caller_fraction or alt_reads for that person's value. Without a name in front it is the child's or the tumor's, or that of --sample. Say who is who with --child, --father and --mother, with --tumor and --normal, or with --ped. Otherwise the file's header may say so: ##PEDIGREE, or the ##tumor_sample and ##normal_sample of Mutect2. Nothing is guessed from the order of the samples or from their names. Options, PED file and header must agree, and the summary says whose values were read and who said so.
new_in_child, both_copies, x_from_mother, two_hits and well_read ask about a child and both parents at once. They follow the child's sex on X and Y, so give it with --sex or --ped. Except for two_hits, adding = missing finds the rows where nobody can say. If one of them is in the question, the summary counts the places where the child's genotype can't come from these parents, says how many rows aren't well read, and what well_read means.
two_hits finds two different changes in one gene on opposite copies in the child. It sends coordinates to the service for gene names. Use it alone or with and. Both changes must pass the other conditions. With --counts, two_hits.count counts matching alleles and two_hits.unknown counts those that could not be decided, including missing genes. With two_hits, only whole and total keep their filters because another condition would retest both partners.
If no lookup finds a gene or transcript that the filter names, the summary says so. It may be misspelled, or have no variant among those looked up.
A gene matches the transcript's symbol and the current symbol when the service supplies it. A consequence matches the main effect and every Sequence Ontology term on that transcript. For example, splice_region, splice_region_variant and SO:0001630 find a splice-region change even when the main effect is missense. Effect counts use the main effect. consequence = unknown finds refused, failed or skipped lookups (distinct from missing); a variant can match consequence = missense and consequence = unknown at once when one transcript has an answer and another failed, and this unknown is a real match, unlike a variant the filter couldn't judge (alleles_unknown).
With = and in, write a ClinVar classification in full. With has, name one of its terms or a list of them: clinvar has Pathogenic also finds \"Pathogenic/Likely pathogenic\", \"Pathogenic; drug response\" and \"Pathogenic, low penetrance\". It never finds a conflicting classification or a risk allele alone. A word that ClinVar doesn't use is refused, and hgvs filter-fields lists its terms.
clinvar = missing finds every variant without a classification of its own. clinvar = \"No record\", \"Only together with others\", \"As the haplotype\" and the other words that hgvs filter-fields lists for no value find those of one kind. If the service can't tell whether ClinVar has a variant in another record, the word is \"None found\", and whether it has \"No record\" is unknown.
gnomad_any_group_af gives the highest frequency across all nine groups with at least 2,000 alleles each. gnomad_any_group names the group for a positive frequency. A tie favors a group that rare counts.
rare is short for gnomad_max_af < 0.01 or gnomad_max_an < 2000, and unknown where neither is true and either is missing or unknown. Those two don't look at Finnish, Ashkenazi Jewish and remaining people; gnomad_left_out_af has theirs.
With --tsv or Excel output there is one line for each allele that matches, or one per transcript if it has several. --keep-unknown adds those that couldn't be judged. The matched column answers for its own line: yes, unknown, or no for a transcript that doesn't meet the filter itself. JSON and VCF output keep the whole row and answer for the whole allele.
--sort takes fields with commas between them, each with asc (the default) or desc after it. The later ones settle ties, and then the file's order does. A missing value comes last either way. A table sorts its own lines. A JSON row with several alleles goes where the first of those that the filter kept belongs. VCF output keeps the file's order. The results wait in memory, and nothing is written until the whole file is read. A whole genome of 4 million rows takes about 1.2 GB as JSON with --no-lookup, and several times more with a lookup.
--columns names the columns of a table, with commas between them. It takes the fields of a filter and the headers of a full table, and the header is the name as you type it. Only what the columns, the filter and the sort need is looked up, and nothing at all if the file has it. Without --columns a table includes the file fields that the filter or sort names. After a lookup the last column is warnings. With --columns, include warnings to see the service's sentences beside the values.
An Excel sheet holds 1,048,575 data rows plus the heading. For more rows use --tsv. Save to a file with -o to keep the previous file until the whole workbook is ready.
In VCF output HGVS_status is ok or not_looked_up for an allele, and a failed one reads HGVS_status=error:CODE.
In VCF output the header line ##HGVS_clinvar_release names ClinVar's month, and HGVS_clinvar_status says where ClinVar has an allele that has no record of its own, such as Only%20together%20with%20others. Other alleles don't have it.
In VCF output a filter adds HGVS_matched: 1 for an allele that meets it, 0 for one that doesn't, '.' for unknown.
Plain text, gzip and block gzip are detected from the first bytes. Pass '-' to read stdin.
Mitochondrial rows are looked up only on NC_012920.1, which has 16,569 bases. If the header gives no length, GRCh37 looks up MT and skips M and chrM, because hg19 files use those names for an older sequence.
In VCF output, '|' separates entries for one allele and '&' separates values within one entry (literal '|' is %7C, '&' is %26).
The default selection asks for names and clinvar on canonical transcripts. Use -q to hide the stderr summary. What the result lacks is said all the same, such as how many rows nobody could judge.";
pub(super) const TABLE: &str = "Replace the example paths with your own table or supplement.

Examples
  hgvs table variants.csv -o checked.csv
    Writes the same table with thirteen columns behind it, from hgvs_status to hgvs_data.
  hgvs table supplement.xlsx -o checked.xlsx
    Gives the same Excel file back, with the new columns beside the table of its fullest sheet.
  hgvs table supplement.tsv --on PKHD1 -o checked.tsv
    Reads a table about one gene, which names the gene in its title only.
  hgvs table variants.csv --dry-run
    Shows the columns and the names, and sends nothing.
  hgvs table variants.jsonl --dry-run
    Reads JSON Lines (.jsonl or .ndjson), one object per line. The keys form row 1.

Reads Excel (.xlsx and .xlsm), CSV and TSV, and tells them apart by content. Every row and every cell stays as it was. In an Excel file so do the other sheets, colors, widths, formulas, filters and comments: only cells are added, to the right of the table. Without -o, or into a .csv or .tsv file, an Excel table is written as text.
An Excel file can have several sheets. The one with the most DNA changes is taken unless --sheet names another, and hidden rows are looked up too. A sheet name counts as a title, so of two sheets with places, hg19 and hg38, the one with the build that is asked for is taken. If a name stands in a cell with raised or lowered text, such as a footnote mark, its row is to check. A table that has no room for the new columns is refused before anything is sent. A merged gene counts for each of its rows. Links to other files are never followed.
Columns are found by their headings and checked against their cells. The message on stderr says which were taken, and the --...-column options overrule it. Columns about samples or people are excluded even if you choose them. An rs number or a star name alone gives check. With chromosome, position, Ref and Alt the reader asks for that change and checks the number against it.
The table reader sends only what it reads as a known gene, a transcript, a place, a change, a star name such as CYP2C9*3, or an rs number that stands alone or with a single change. It says how many names go out. Check the names with --dry-run before sending them. A gene that isn't in our list of official names gets not_read. ADA, MAX and a few other first names are genes too, so before a change they would be sent, and so would a name glued to an insertion, as in insSMITH, because it reads like amino acids. See --dry-run.
RS1043 with capital letters can be a study's code for a person. It goes only from a column with a heading such as rsID, SNP or dbSNP, or from one that you choose with --dna-column, and only up to the first blank row or other text in that column. Written in small letters it goes from any column that is read for changes. dbSNP has no number with a zero in front, such as RS001. One such cell keeps all rs numbers of its column on your computer, even if you choose it.
Star names such as CYP2C9*3 stay on your computer unless you choose their column with --dna-column. A pair such as *1/*3 stays on your computer even then.
A sign that nobody sees, such as a soft hyphen, can be a minus that a PDF lost: c.529-8C>T then looks like c.5298C>T. Such a name isn't sent, and hgvs_note shows both ways to read it. Where the sign only breaks a line inside a word, it is dropped.
hgvs_status is ok, check, not_read or no_variant, and empty for an empty row or a title. With check there is an answer, and hgvs_note says what to look at. Mostly the table names no transcript, so the gene's default one was taken, and no protein change confirms it, the same name fits another place on another transcript, the genome build isn't clear, or a part of the cell wasn't read. With not_read the note gives the reason. A row that names a transcript we can't look up gets an answer to check if its protein change agrees, and none otherwise.
A place such as chr7:g.140753336del means another variant on each genome build. A heading with the other build, such as hg19 or POShg19, stops the command until you add --assembly. Of two such columns, the one with the build that is asked for is read. If nothing names the build, such a place is ok only if bases in the table fit this build and not the other one.
Other columns with changes or places are only compared with the answer, on the genome build that they name. A row is to check if they can't be the same change. If most changes in a column are others, they count as other findings, and no row is to check for them. A protein change that stands with its own DNA change in a cell is compared only if that DNA change is the one that was looked up. The message on stderr names the columns that weren't compared, and one whose places mostly fit the other build.
A cell with several changes stays one row. Each new cell then holds one answer for each change, with '; ' between them.
clinvar_differs compares the table's own classification with ClinVar's. Pathogenic and likely pathogenic count as the same, and so do benign and likely benign. It is empty where one of the two is missing, and says not compared where one can't be read.
Exits 1 if at least three variants and a quarter of those compared have the wrong bases, or with --fail-on-item-error if any row wasn't read. The table is written either way. If the service can't be reached, no table is written. If it fails on a single change, its row or cell says that it couldn't be looked up, and the exit code is 4.";
pub(super) const FILTER_FIELDS: &str = "Examples
  hgvs filter-fields
  hgvs --json filter-fields

The fields work with --filter and --columns, and most numbers, the chromosome and the gene with --sort. The names at the end work with --columns only.
Works without a file or a connection.";
pub(super) const VIEW: &str = "Use your own folder, VCF and pedigree in these examples.

Examples
  hgvs view
    Shows the folders, VCF files and tables that are here.
  hgvs view runs/2026-12
  hgvs view family.vcf.gz
  hgvs view --lookup family.vcf.gz
    Looks up variants from the start.
  hgvs view --ped family.ped family.vcf.gz
    Shows who in the family carries what.
  hgvs view supplement.xlsx
    Shows which column is which, then what came of each row.

It never changes the file that you open. Nothing leaves this computer until you say yes, with l and then y or with --lookup. Then the service gets the chromosome, position, bases and genome build of variants, and never names, genotypes or notes. A yes holds until you quit. For a table it gets genes, transcripts, places, changes, star names and rs numbers. Unless you used --lookup, it asks again for new lookups after you change columns or builds.
Keys: arrows, PgUp, PgDn, Home and End move, Enter opens, Esc leads back, / narrows a folder or finds a row, place or looked-up gene, ? shows all keys, q quits.
If a filter hides a variant, / shows why. Enter removes the unmet conditions and Esc restores the filter.
In a file: f filters, o sorts by the underlined column, c chooses columns, x clears the filter, l looks variants up, n writes a note, N lists only the rows with one, s saves the rows and the notes in a new file, and y shows the hgvs vcf command that finds the same rows. Your terminal may copy it, including the path and sample choices, to the clipboard even over SSH.
In a table (CSV, TSV, Excel or JSON Lines): the left and right arrows change which column is which and the genome build, x guesses again, and l looks up the names. Unless you used --lookup, the prompt shows the first name and counts by kind. See the full list with hgvs table FILE --dry-run. Then n writes what a row should say and looks up only that row, x takes that back, c leads back to the columns, and s saves the table as hgvs table does.
With a family, or a tumor and its normal: w says who is who, 1 to 9 choose a part of the circles, Tab leads to the questions and charts, v hides the circles, and Esc shows everybody again.
Set NO_COLOR for a screen without colors. In a pipe, use hgvs vcf instead.";
pub(super) const SHELL: &str = "Examples
  hgvs shell
    hgvs [GRCh38] > chr7|140753336|A|T
  hgvs --url https://internal.example shell --assembly GRCh37
    hgvs [GRCh37 @ internal.example] > c-to-p NM_004333.6:c.1799T>A

Type a variant to run the active verb (annotate by default), a lookup command such as c-to-p, or :help for session commands.
With no selection override, annotate asks for names and clinvar on canonical transcripts.
Variants can be sensitive. History stays in memory unless you pass --save-history. New history files are private (mode 0600 on Unix).";
pub(super) const CONFIG: &str = "Examples
  hgvs config show
  hgvs --json config show
  hgvs config path
  hgvs config init

Precedence: flag > shell session > environment > profile > file > default.";
pub(super) const CONFIG_SHOW: &str = "Examples
  hgvs config show
  hgvs --json config show --assembly GRCh37";
pub(super) const CONFIG_PATH: &str = "Examples
  hgvs config path
  HGVS_CONFIG=\"$HOME/lab.toml\" hgvs config path";
pub(super) const CONFIG_INIT: &str = "Examples
  hgvs config init
  hgvs --config ./hgvs.toml config init";

fn write_generated_bytes(mut bytes: Vec<u8>) -> io::Result<ExitCode> {
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    let mut out = crate::terminal::out(hgvs_sh::OutputFormat::Text);
    out.write_all(&bytes)?;
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

fn render_exit_status_section(out: &mut Vec<u8>) -> io::Result<()> {
    writeln!(out, ".SH EXIT STATUS")?;
    for &(code, desc) in EXIT_CODES {
        writeln!(out, ".TP")?;
        writeln!(out, ".B {code}")?;
        writeln!(out, "{desc}")?;
    }
    Ok(())
}

pub(super) fn generate_completions(shell: clap_complete::Shell) -> io::Result<ExitCode> {
    // The generator can panic on a failed write. Keep the pipe boundary fallible.
    let mut bytes = Vec::new();
    clap_complete::generate(shell, &mut grammar(), "hgvs", &mut bytes);
    write_generated_bytes(bytes)
}

pub(super) fn generate_man(command: &[String], structured: bool) -> io::Result<ExitCode> {
    let mut bytes = Vec::new();
    if command.is_empty() {
        let cmd = grammar().after_help(ROOT);
        let man = clap_mangen::Man::new(cmd);
        man.render_title(&mut bytes)?;
        man.render_name_section(&mut bytes)?;
        man.render_synopsis_section(&mut bytes)?;
        man.render_description_section(&mut bytes)?;
        man.render_options_section(&mut bytes)?;
        man.render_subcommands_section(&mut bytes)?;
        man.render_extra_section(&mut bytes)?;
        render_exit_status_section(&mut bytes)?;
        man.render_version_section(&mut bytes)?;
        return write_generated_bytes(bytes);
    }
    let mut root = grammar();
    root.build();
    let mut current = &root;
    for part in command {
        let Some(sub) = current
            .get_subcommands()
            .find(|sub| sub.get_name() != "help" && sub.get_name() == part)
        else {
            let available: Vec<&str> = current
                .get_subcommands()
                .filter(|sub| sub.get_name() != "help")
                .map(clap::Command::get_name)
                .collect();
            let shown = format_input_excerpt(part);
            let message = if available.is_empty() {
                format!(
                    "Unknown manual page '{shown}'. '{}' has no subcommands.",
                    current.get_name()
                )
            } else {
                format!(
                    "Unknown manual page '{shown}'. Available subcommands: {}.",
                    available.join(", ")
                )
            };
            return Ok(report(
                structured,
                2,
                &ErrorEnvelope::new("usage", &message),
            ));
        };
        current = sub;
    }
    clap_mangen::Man::new(current.clone()).render(&mut bytes)?;
    write_generated_bytes(bytes)
}

#[cfg(test)]
fn collect_command_paths(cmd: &clap::Command, prefix: &[String], out: &mut Vec<Vec<String>>) {
    out.push(prefix.to_vec());
    for sub in cmd.get_subcommands().filter(|sub| sub.get_name() != "help") {
        let mut next = prefix.to_vec();
        next.push(sub.get_name().to_owned());
        collect_command_paths(sub, &next, out);
    }
}

#[test]
fn command_reference() -> io::Result<()> {
    let mut cmd = grammar();
    cmd.build();
    let mut paths = Vec::new();
    collect_command_paths(&cmd, &["hgvs".to_owned()], &mut paths);
    let mut document = String::from(
        "# hgvs command reference\n\nGenerated from the installed command grammar. See [the details](details.md) for setup and regeneration.\n",
    );
    for path in paths {
        document.push_str(&format!("\n## {}\n\n```text\n", path.join(" ")));
        let mut args = path;
        args.push("--help".to_owned());
        let help = grammar().try_get_matches_from(args).unwrap_err();
        assert_eq!(
            help.kind(),
            clap::error::ErrorKind::DisplayHelp,
            "expected DisplayHelp error kind"
        );
        document.push_str(&help.to_string());
        document.push_str("```\n");
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/commands.md");
    if std::env::var("HGVS_UPDATE_REFERENCE").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, document)
    } else {
        assert!(
            std::fs::read_to_string(path)? == document,
            "Run HGVS_UPDATE_REFERENCE=1 cargo test --locked -p hgvs-cli --bin hgvs command_reference"
        );
        Ok(())
    }
}

#[test]
fn exit_codes_in_the_details_match() -> io::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/details.md");
    let details = std::fs::read_to_string(path)?;
    let mut expected = String::from("| Code | Meaning |\n|---|---|\n");
    for &(code, desc) in EXIT_CODES {
        let _ = writeln!(expected, "| {code} | {desc} |");
    }
    assert!(
        details.contains(&expected),
        "docs/details.md exit codes table is out of sync with offline::EXIT_CODES.\nExpected:\n{expected}"
    );
    Ok(())
}
