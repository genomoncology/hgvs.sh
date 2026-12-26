# The `hgvs` command

Look up a variant, a list, a gene or a VCF file from your terminal.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

On Linux or macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/genomoncology/hgvs.sh/main/install.sh | sh
```

This puts one file, `hgvs`, into `~/.local/bin`. If your terminal doesn't find it, use the line that the installer printed. To remove the command, delete that file.

## Your first answer

```sh
hgvs annotate 'NM_004333.6:c.1799T>A' --fields names
```

```text
NM_004333.6:c.1799T>A	BRAF	NM_004333.6:c.1799T>A	NP_004324.2:p.(Val600Glu)	exon 15/18	[canonical, mane_select]	ENST00000646891.2
```

You get the name you typed, the gene, the standard name, the protein, the exon, why that transcript is the default, and its partner at Ensembl. Leave out `--fields names`, and ClinVar's classifications come too.

Keep the quotes, because `>` means something else to your terminal. `NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Positions are GRCh38's. For GRCh37 (hg19), add `--assembly GRCh37`.

## Only a gene and a protein change

```sh
hgvs search 'BRAF V600E'
```

```text
ClinVar May 2026
BRAF V600E	BRAF	NM_004333.6:c.1799T>A	NP_004324.2:p.(Val600Glu)	NC_000007.14:g.140753336A>T	ClinVar 13961	[germline: "Conflicting classifications of pathogenicity" ("criteria provided, conflicting classifications"), somatic: "Tier I - Strong", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) ("criteria provided, multiple submitters"), oncogenicity: "Oncogenic" ("criteria provided, single submitter")]	45 submissions
BRAF V600E	BRAF	NM_004333.6:c.1799_1800delinsAA	NP_004324.2:p.(Val600Glu)	NC_000007.14:g.140753335_140753336delinsTT	ClinVar no match
```

Several DNA changes can give one protein change. You get them all, and `hgvs` never chooses.

## A list of variants

Put one variant on each line of a file, and ask for a table:

```sh
printf '%s\n' 'NM_004333.6:c.1799T>A' 'chr11|5227002|T|A' 'NM_004333.6:c.1799G>A' > variants.txt
hgvs --tsv annotate -f variants.txt > answers.tsv
```

`answers.tsv` opens in any spreadsheet. A refused variant keeps its line, with the reason in the last columns.

## All variants of a gene

```sh
hgvs gene H3-3A
hgvs --tsv gene H3-3A --all > h3-3a.tsv
```

The first command gives the counts, which variants to read first, and what isn't listed and why. The second saves them all. If it doesn't exit with 0, the file is empty or only a part, and the message says why.

## A VCF file

Save this as `sample.vcf`, or use your own file:

```text sample.vcf
##fileformat=VCFv4.2
##reference=GRCh38
#CHROM	POS	ID	REF	ALT	QUAL	FILTER	INFO
chr7	140753336	.	A	T	60	PASS	.
chr11	5227002	.	T	A	60	PASS	.
chr17	7673776	.	G	A	60	PASS	.
chr17	7674220	.	C	T	12	PASS	.
```

Keep the variants of good quality that ClinVar calls pathogenic or likely pathogenic for inherited disease:

```sh
hgvs vcf sample.vcf --filter 'quality >= 30 and clinvar has ("Pathogenic", "Likely pathogenic")' --columns gene,hgvs_c,protein,clinvar --tsv
```

```text
gene	hgvs_c	protein	clinvar
HBB	NM_000518.5:c.20A>T	NP_000509.1:p.(Glu7Val)	Pathogenic
TP53	NM_000546.6:c.844C>T	NP_000537.3:p.(Arg282Trp)	Pathogenic/Likely pathogenic
```

- **Write `has`, not `in`.** Only `has` finds the joined "Pathogenic/Likely pathogenic". BRAF is left out because the laboratories disagree about it.
- **Other fields:** `rare` keeps what is rare in gnomAD, and `clinvar_tumor` is for tumors. `hgvs filter-fields` lists them all, with the exact rules.
- **Look at `alleles_unknown`** in the line below the table. That many variants couldn't be judged and are left out. `--keep-unknown` shows them.
- **The file has to name its genome build,** as `##reference=GRCh38` does here. If it doesn't, add `--assembly`.

To write the names and ClinVar's record numbers into a copy of the file:

```sh
hgvs vcf sample.vcf --out-format vcf -o annotated.vcf
```

Only the variants to look up leave your computer, never the file's header, IDs or samples. With `--no-lookup`, nothing does.

## Before you rely on an answer

- **`ClinVar no match` doesn't mean harmless.** Our copy of ClinVar has no record of this exact change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't.
- **It's for research only,** not for commercial or clinical use.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

```sh
hgvs annotate 'NM_004333.6:c.1799G>A'
```

```text
reference_mismatch: You wrote G. The reference here is T.
```

Exit code 4 means that the service couldn't be reached, or failed on one of the variants. That says nothing about them, so try again.

**More:** [every command and option](../commands.md) · [the details](../details.md)
