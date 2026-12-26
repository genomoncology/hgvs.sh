# The `hgvs` command

Look up a variant, a list or a whole VCF file from your terminal.

The variants that you look up are sent to `https://hgvs.sh`, which doesn't keep them. The answers are for research only, not for commercial or clinical use. Don't decide on anyone's care from them.

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` to the address of a service you can use before running these examples.

## Install

It works on Linux and macOS.

**Not released yet.**

```sh
curl -fsSL https://raw.githubusercontent.com/genomoncology/hgvs.sh/main/install.sh | sh
```

This puts one file, `hgvs`, into `~/.local/bin`. If your terminal doesn't find the command afterwards, the installer has printed the line that fixes it. To remove the command, delete that file.

## Your first answer

```sh
hgvs annotate 'NM_004333.6:c.1799T>A' --fields names
```

```text
NM_004333.6:c.1799T>A	BRAF	NM_004333.6:c.1799T>A	NP_004324.2:p.(Val600Glu)	exon 15/18	[canonical, mane_select]	ENST00000646891.2
```

These are the name you typed, the gene, the standard name, the protein, the exon, why that transcript is the default, and its partner at Ensembl. Without `--fields names` you also get what ClinVar says. ClinVar can classify a variant in three ways: `germline` is about inherited disease, `somatic` about the clinical impact on a tumor, and `oncogenicity` about causing cancer.

Keep the quotes. Without them, your terminal takes `>` for the name of a file. You can also write `NC_000007.14:g.140753336A>T` or `chr7|140753336|A|T`.

Positions are GRCh38's. For GRCh37, also called hg19, add `--assembly GRCh37`, with exactly that value. It holds for the whole list. With the wrong one, a position is refused, names another variant, or seems to have no record.

## Only a gene and a protein change

Search for it, or for a name as a paper writes it:

```sh
hgvs search 'BRAF V600E'
```

```text
ClinVar May 2026
BRAF V600E	BRAF	NM_004333.6:c.1799T>A	NP_004324.2:p.(Val600Glu)	NC_000007.14:g.140753336A>T	ClinVar 13961	[germline: "Conflicting classifications of pathogenicity" ("criteria provided, conflicting classifications"), somatic: "Tier I - Strong", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) ("criteria provided, multiple submitters"), oncogenicity: "Oncogenic" ("criteria provided, single submitter")]	45 submissions
BRAF V600E	BRAF	NM_004333.6:c.1799_1800delinsAA	NP_004324.2:p.(Val600Glu)	NC_000007.14:g.140753335_140753336delinsTT	ClinVar no match
```

Several DNA changes can give one protein change. You get them all, and `hgvs` never chooses. A tumor tier such as "Tier I - Strong" is about a use: diagnosis, outlook or a drug. The numbers count submissions.

## A list of variants

Put one variant on each line of a file, then ask for a table:

```sh
printf '%s\n' 'NM_004333.6:c.1799T>A' 'chr11|5227002|T|A' 'NM_004333.6:c.1799G>A' > variants.txt
hgvs --tsv annotate -f variants.txt > answers.tsv
```

`answers.tsv` opens in any spreadsheet. A refused variant keeps its line, with the reason in the last columns, and the others are still answered.

## All variants of a gene

```sh
hgvs gene H3-3A
hgvs --tsv gene H3-3A --all > h3-3a.tsv
```

The first command counts the gene's variants in ClinVar, for inherited disease and for tumors apart, and shows which to read first and what isn't listed. The second saves them all, in the service's order. If a page fails in between, the command stops, says how many it wrote and exits with 4, or with 3 for a rate limit. The file is then only a part.

## A VCF file

Save this small file as `sample.vcf`, or use your own:

```text sample.vcf
##fileformat=VCFv4.2
##reference=GRCh38
#CHROM	POS	ID	REF	ALT	QUAL	FILTER	INFO
chr7	140753336	.	A	T	60	PASS	.
chr11	5227002	.	T	A	60	PASS	.
chr17	7673776	.	G	A	60	PASS	.
chr17	7674220	.	C	T	12	PASS	.
```

This keeps the variants with a quality of at least 30 that ClinVar calls pathogenic or likely pathogenic for inherited disease:

```sh
hgvs vcf sample.vcf --filter 'quality >= 30 and clinvar has ("Pathogenic", "Likely pathogenic")' --columns gene,hgvs_c,protein,clinvar --tsv
```

```text
gene	hgvs_c	protein	clinvar
HBB	NM_000518.5:c.20A>T	NP_000509.1:p.(Glu7Val)	Pathogenic
TP53	NM_000546.6:c.844C>T	NP_000537.3:p.(Arg282Trp)	Pathogenic/Likely pathogenic
```

BRAF's row is left out because laboratories disagree. ClinVar calls that "Conflicting classifications of pathogenicity", which this filter doesn't find. The last row is left out for its quality. Write `has`, not `in`: only `has` finds the joined "Pathogenic/Likely pathogenic". For tumors, use `clinvar_tumor`, and `clinvar_tumor_use` for what the tier is about, such as `resistance`. Add `rare` (`gnomad_max_af < 0.01 or gnomad_max_an < 2000`) to keep variants under 1% in gnomAD's large compared groups; Finnish, Ashkenazi Jewish and remaining people aren't compared (`gnomad_left_out_af` has theirs), and `hgvs filter-fields` gives the exact rules.

The line below the table counts the rows. `alleles_matched` says how many variants match, and `alleles_unknown` how many couldn't be judged, for example because a value was missing. The table leaves those out, and `--keep-unknown` shows them. The file's header has to name the genome build, as `##reference=GRCh38` does here, or you add `--assembly`. If the positions seem to be from the other build, the command says so.

To save the file with the names and ClinVar's record numbers in it:

```sh
hgvs vcf sample.vcf --out-format vcf -o annotated.vcf
```

Only the variants to look up leave your computer. The file's header, its IDs and its samples never do. With `--no-lookup` nothing does, and you can still filter by what is in the file. `hgvs filter-fields` lists everything that you can filter by. [The reference](../commands.md#hgvs-vcf) has every option.

## What an answer means

- **`ClinVar no match` doesn't mean harmless.** Our copy of ClinVar has no record of this exact change. The first line names its month.
- **ClinVar has some changes only together with others,** or as a haplotype such as CYP2C19*10. Then the line says so, with the numbers of the records. The classification there isn't about your change alone.
- **ClinVar lists some names for another change** than the one that the name means. A line above the classification says so, with the number and the address of the record.
- **The name can differ from yours.** You get the standard name. If you name a transcript, you get that one, also in an older version such as `NM_004333.5`. For a position you get the gene's default transcript, or all of them if it has none.
- **Parentheses mark a prediction.** `p.(Val600Glu)` follows from the DNA. Nobody has to have seen the protein.

## Errors

A refused variant says what is wrong with it:

```sh
hgvs annotate 'NM_004333.6:c.1799G>A'
```

```text
reference_mismatch: You wrote G. The reference here is T.
```

In a script, exit code 4 means that the service couldn't be reached, or failed on one of the variants. That says nothing about them, so try again. [The reference](../commands.md#hgvs) lists the other codes.
