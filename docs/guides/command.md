# The `hgvs` command

Look up a variant, a list, a gene or a VCF file from your terminal.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

Linux or macOS · [Your first answer](#your-first-answer)

```sh
curl -fsSL https://raw.githubusercontent.com/genomoncology/hgvs.sh/main/install.sh | sh
```

This puts one file, `hgvs`, into `~/.local/bin`. If your terminal doesn't find it, use the line that the installer printed. To remove the command, delete that file.

### Windows x64

When a release is available, put its Windows zip, SHA256SUMS and [install.ps1](../../install.ps1) in one folder. Open PowerShell 7 there. These commands check the archive, install the program in a bin folder here and add that folder to this session's search path.

    pwsh -NoProfile -File .\install.ps1 -Archive .\hgvs-0.1.0-windows-x86_64.zip -Checksums .\SHA256SUMS -Directory .\bin
    $env:Path = "$PWD\bin;$env:Path"
    hgvs --version

To uninstall, delete hgvs.exe from that folder. Read and save local files or use a network share such as `\\server\folder\case.vcf`. Choose a different output file even when a mapped drive and a share give the input two names. Close the destination in Excel before saving over it. If the save fails, keep your session open and retry with a different file name.

Shell history stays in memory unless you choose `--save-history`. Windows saves it under `%LOCALAPPDATA%\hgvs\history` unless you set an absolute `XDG_STATE_HOME`. The command makes new history files private. Check the permissions of existing files, especially outside your profile.

## Your first answer

```sh
hgvs annotate 'NM_004333.6:c.1799T>A' --fields names
```

```text
NM_004333.6:c.1799T>A	BRAF	NM_004333.6:c.1799T>A	NP_004324.2:p.(Val600Glu)	exon 15/18	[canonical, mane_select]	ENST00000646891.2
```

You get the name you typed, the gene, the standard name, the protein, the exon, why that transcript is the default, and its partner at Ensembl. Leave out `--fields names`, and ClinVar's classifications come too.

Keep the quotes around names with `>`. Try the same change as `NC_000007.14:g.140753336A>T` or by position.

```sh
hgvs annotate 'chr7|140753336|A|T'
```

Try `hgvs GRCh37-17-7577094-G-A`. Chromosome accessions and addresses such as this one identify the build even in mixed lists (`NC_000007.13` for GRCh37, `NC_000007.14` for GRCh38). Conflicting builds are refused. Bare positions like `7-140753336-A-T` default to GRCh38. For GRCh37 (hg19), add `--assembly GRCh37`.

## Ask for a new source

Run `hgvs info` to find the field names your service accepts. Use the name of a source after `--fields` to see its release and findings. Use `--json` for the service's keys or `--tsv` for a `more` column with the new fields as JSON.

## Preview a JSON Lines table

Save this as `variants.jsonl`. Use one object per line in .jsonl or .ndjson. Keys form row 1. Data starts on row 2.

```text variants.jsonl
{"ID":"001","Variant":"KRAS c.34G>A"}
```

```sh
hgvs table variants.jsonl --dry-run
```

```text
row	name	note
2	KRAS c.34G>A	
```

The preview sends nothing. Run `hgvs table variants.jsonl -o checked.jsonl` to look up the names and add the answers to each object.

## Only a gene and a protein change

```sh
hgvs search 'BRAF V600E'
```

```text
ClinVar May 2026
BRAF V600E	BRAF	NM_004333.6:c.1799T>A	NP_004324.2:p.(Val600Glu)	NC_000007.14:g.140753336A>T	ClinVar 13961	[germline: "Conflicting classifications of pathogenicity" ("criteria provided, conflicting classifications"), somatic_clinical_impact: "Tier I - Strong", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) ("criteria provided, multiple submitters"), oncogenicity: "Oncogenic" ("criteria provided, single submitter")]	15 of 21 submissions: somatic, not inherited	45 submissions	answer: the only change of a single base, and ClinVar has a record of it
BRAF V600E	BRAF	NM_004333.6:c.1799_1800delinsAA	NP_004324.2:p.(Val600Glu)	NC_000007.14:g.140753335_140753336delinsTT	ClinVar no match
```

A search lists the DNA changes that we found. For some protein changes, such as an insertion or a frameshift, it lists only those in ClinVar. If one stands out, read the reason beside “answer” before deciding.

## A list of variants

Check the service address with `hgvs config show`. With `-f` or a pipe, each nonblank line goes to the service. Give one variant per line and nothing else. Leave out patient names and numbers.

```sh
printf '%s\n' 'NM_004333.6:c.1799T>A' 'chr11|5227002|T|A' 'NM_004333.6:c.1799G>A' > variants.txt
hgvs --tsv annotate -f variants.txt > answers.tsv
```

`answers.tsv` opens in any spreadsheet. A refused variant keeps its line, with the reason in the last columns.

## List a gene’s variants

```sh
hgvs gene H3-3A
hgvs --tsv gene H3-3A --all > h3-3a.tsv
```

The first command gives the counts, which variants to read first, and what isn't listed and why. The second saves everything the service can list. Even with exit 0, check `not_listed` on stderr for counts of records left out. If it doesn't exit with 0, the file is empty or only a part, and the message says why.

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
- **How common is it?** Add `gnomad_any_group_af,gnomad_any_group` to the columns for the highest frequency across all gnomAD groups with at least 2,000 alleles and the group that has it. This includes the three groups that `rare` leaves out.
- **Other fields:** `rare` keeps what is rare in gnomAD, and `clinvar_tumor` is for tumors. `hgvs filter-fields` lists them all, with the exact rules.
- **In a tumor and normal pair**, `--filter 'caller_somatic'` keeps changes the lab's caller passed as somatic. Use `--filter 'caller_somatic = missing'` to find where the file cannot say.
- **Look at `alleles_unknown`** in the line below the table. That many variants couldn't be judged and are left out. `--keep-unknown` shows them.
- **The file has to name its genome build,** as `##reference=GRCh38` does here. If it doesn't, add `--assembly`.

To look through the file, open it in the terminal with `hgvs view sample.vcf`. `f` filters it, `l` looks its variants up, `w` says who is who in a family or a tumor and shows who carries what, `n` writes a note on a variant, `s` saves the rows and your notes in a new file, `y` gives the command for what you see, and `?` shows the keys. Lookups wait for your yes unless you use `--lookup`. Your terminal may copy the command, including paths and sample choices, to the clipboard even over SSH.

Count alternate alleles within a filter. Where a filter can list those alleles, it appears beside the count. Family and tumor files also give counts for the circle diagrams. Add `--json` for a script. With lookups off, the command names the charts it skipped. Counting needs an index. If you pipe the file in, the command also holds the input in memory.

```sh
hgvs vcf sample.vcf --counts --filter 'quality >= 30' --no-lookup
```

With your own trio and pedigree, find changes on opposite copies of one gene in the child. This sends coordinates for gene names. Try `hgvs vcf --ped family.ped --filter 'pass and two_hits' --json family.vcf.gz`. Both must pass. `partners` gives the other change and its data row, counting from one.

Add `--counts` to see `two_hits.count` and `two_hits.unknown`. Each pair counts as two alleles. Only `whole` and `total` keep their filters with `two_hits`. Other conditions would retest both partners. An allele with no gene is undecided and counts under `unknown`. Without the filter the family counts explain what `two_hits` needs.

To write the names and ClinVar's record numbers into a copy of the file:

```sh
hgvs vcf sample.vcf --out-format vcf -o annotated.vcf
```

Only the variants to look up leave your computer, never the file's header, IDs or samples. With `--no-lookup`, nothing does.

## Before you rely on an answer

- **`ClinVar no match` doesn't mean harmless.** We found no record of this exact change on this genome build. The other build may have one.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't.
- **It's for research only,** not for commercial or clinical use.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

```sh
hgvs annotate 'NM_004333.6:c.1799G>A'
```

```text
reference_mismatch: You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

Exit code 4 means that the service couldn't be reached, or failed on one of the variants. That says nothing about them, so try again.

**More:** [every command and option](../commands.md) · [the details](../details.md)
