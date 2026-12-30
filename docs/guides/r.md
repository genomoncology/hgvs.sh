# R

Filter a VCF, check a table or look up a column of variants from R.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

R 4.2+ on Linux, macOS or Windows x64 · [Look up a variant](#look-up-a-variant). Source builds (including Linux) need [Rust](https://rustup.rs) 1.95+.

```r
install.packages("hgvssh", repos = "https://genomoncology.r-universe.dev")
```

## Count and filter a VCF

This example runs offline. Two records contain three alternate alleles. Only the first record passed the filter.

```r
library(hgvssh)
writeLines(c(
  "##fileformat=VCFv4.2",
  "##reference=GRCh38",
  "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO",
  "7\t140753336\t.\tA\tT\t.\tPASS\t.",
  "1\t100\t.\tA\tC,G\t0\tLowQual\t."
), "example.vcf")
vcf <- hgvs_open_vcf("example.vcf", lookup = FALSE)
cat(hgvs_vcf_count(vcf), "alternate alleles\n")
hits <- hgvs_vcf_rows(vcf, filter = "pass",
                      columns = c("chromosome", "position", "alt", "quality"))
print(hits, row.names = FALSE)
close(vcf)
```

```text
3 alternate alleles
 chromosome  position alt quality quality_state
          7 140753336   T      NA       missing
```

The first quality is missing. The second is zero. Where a column has gaps, check the column ending in `_state` to distinguish a missing value, an unknown answer and a refusal. See `?hgvs_vcf_columns` for the types and meanings.

For your tumor and normal pair, use `vcf <- hgvs_open_vcf("pair.vcf.gz", tumor="T1", normal="N1")`. Count somatic calls with `hgvs_vcf_count(vcf, filter = "caller_somatic")`. `caller_somatic = missing` finds undecided calls.

For a large file, read up to 65,536 records at a time. Each entry in `alts` holds every alternate allele for one record.

```r
library(hgvssh)
s <- hgvs_stream_vcf("example.vcf", lookup = FALSE)
while (!is.null(batch <- hgvs_next_batch(s))) {
  cat(batch$pos[batch$pos > 1000000], sep = "\n")
}
close(s)
```

```text
140753336
```

**What leaves your computer.** With the default `lookup = TRUE`, asking for fields such as `gene` or `rare`, reading a stream or saving a VCF sends variant coordinates to your service. Headers, sample names, genotypes, notes and paths stay local. Use `lookup = FALSE` to prevent requests. A question that needs the service then raises an `hgvs_error`.

With lookups on, request `gnomad_any_group_af` for the highest frequency across all gnomAD groups with at least 2,000 alleles. For a positive frequency, `gnomad_any_group` names the group. This includes the three groups that `rare` leaves out.

For your trio and pedigree, use `vcf <- hgvs_open_vcf("family.vcf.gz", ped="family.ped")`. To find changes on opposite copies of one gene in the child, send coordinates with `hgvs_vcf_rows(vcf, filter = "two_hits")`. Each entry in the `partners` list column gives the other change and its original data row, starting at one. Then `hgvs_vcf_choices(vcf, "two_hits")$missing` counts undecided alleles separately from no.

To require both to pass, use `hgvs_family_counts(vcf, within = "pass and two_hits")`. Read `count` and `unknown` on the last entry in `questions`. Each pair counts as two alleles. Only `whole` and `total` keep their filters with `two_hits`. Other conditions would retest both partners. A missing gene counts as undecided. Without the filter, the family counts and choices explain what `two_hits` needs.

To check a CSV, TSV, JSON Lines or Excel file, inspect the names first. This plan stays local.

```r
library(hgvssh)
writeLines(c("Gene,cDNA", "KRAS,c.34G>A"), "variants.csv")
tbl <- hgvs_open_table("variants.csv")
cat(unlist(hgvs_table_plan(tbl)$toSend$names), sep = "\n")
close(tbl)
```

```text
KRAS c.34G>A
```

Before closing, use `hgvs_table_annotate(tbl)` to send the names, then `hgvs_table_save(tbl, "checked.csv")` to put answers beside your original cells. Use `hgvs_table_reasons(tbl)` to see why rows need checking.

## Look up a variant

```r
library(hgvssh)
answer <- hgvs_flatten(hgvs_annotate("NM_004333.6:c.1799T>A"))
cat(paste(answer$gene, answer$hgvs_p), sep = "\n")
cat(answer$clinvar_classifications, sep = "\n")
cat(paste("The tumor tier is", gsub("&", "", answer$clinvar_statements)), sep = "\n")
cat(answer$releases, sep = "\n")
```

```text
BRAF NP_004324.2:p.(Val600Glu)
germline:Conflicting classifications of pathogenicity&somatic_clinical_impact:Tier I - Strong&oncogenicity:Oncogenic
The tumor tier is for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
clinvar=2026_May|names=UTA 2021 + NCBI November 2026 + MANE 1.5, release 2026-12-28
```

In a cell, `&` separates the classifications. `NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Try `hgvs_annotate("GRCh37-17-7577094-G-A")`. Chromosome accessions and addresses such as this one identify the build even in mixed lists (`NC_000007.13` for GRCh37, `NC_000007.14` for GRCh38). Conflicting builds are refused. Bare positions like `7-140753336-A-T` default to GRCh38. For GRCh37 (hg19), add `assembly = "GRCh37"`.

A protein change can give several rows. Join by `row` to keep each candidate beside the right input, even after flattening.

```r
library(hgvssh)
mine <- data.frame(variant = "BRAF V600E")
search <- hgvs_search(mine$variant)
found <- hgvs_flatten(search)
joined <- cbind(mine[found$row, , drop = FALSE], found)
cat(paste(joined$variant, joined$hgvs_c), sep = "\n")
```

```text
BRAF V600E NM_004333.6:c.1799T>A
BRAF V600E NM_004333.6:c.1799_1800delinsAA
```

Candidates share an `answer` with `address` and `because`. Read `search$answer[[1]]$because` before deciding. If none stands out or the service lacks this field, you get `NULL`.

## Add the answers to your own data frame

Send the whole column at once. Results stay in order. Convert factors with `as.character()`.

```r
library(hgvssh)
mine <- data.frame(
  sample = c("A", "B", "C", "D"),
  variant = c("chr11|5227002|T|A", "NM_000492.4:c.3718-2477C>T", "NM_004333.6:c.1801A>T", "NM_004333.6:c.1799G>A")
)
flat <- hgvs_flatten(hgvs_annotate(mine$variant))
mine$gene <- flat$gene
mine$protein <- flat$hgvs_p
mine$clinvar <- flat$clinvar_classifications
mine$tumor_use <- flat$clinvar_statements
mine$clinvar_status <- flat$clinvar_status
mine$note <- flat$note
mine$pathogenic <- ifelse(is.na(mine$clinvar), NA, grepl("germline:([^&]*; )?(Likely p|P)athogenic", mine$clinvar))
mine$problem <- flat$error_message
mine$problem[is.na(flat$gene) & is.na(flat$error_message)] <- "No gene here. Is it the right build?"
write.csv(mine, "answers.csv", row.names = FALSE)
print(mine[, c("gene", "clinvar", "pathogenic", "problem")])
```

```text
  gene             clinvar pathogenic
1  HBB germline:Pathogenic       TRUE
2 CFTR germline:Pathogenic       TRUE
3 BRAF                          FALSE
4 <NA>                <NA>         NA
                                                                                                               problem
1                                                                                                                 <NA>
2                                                                                                                 <NA>
3                                                                                                                 <NA>
4 You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

- **Only `problem` tells you that a variant was refused.** A good row can lack a protein.
- **In `clinvar`, `NA` means refused and `""` means no classification.** Check `flat$clinvar_variant_id` for a record. Check `clinvar_status` for a haplotype. Its classification applies only to the combination.
- **`pathogenic` is about inherited disease.** Don't search the text for that word instead, because "Conflicting classifications of pathogenicity" has it too.

## List a gene’s variants

This prints the variants of a gene that have a tumor tier:

```r
library(hgvssh)
gene <- hgvs_gene("H3-3A")
cat(gene$variants, "variants\n")
all <- hgvs_gene_variants("H3-3A")
tumor <- all[grepl("somatic_clinical_impact:Tier", all$clinvar_classifications), ]
cat(paste(tumor$hgvs_c, tumor$clinvar_classifications, tumor$clinvar_statements, sep = " | "), sep = "\n")
```

```text
62 variants
NM_002107.7:c.83A>T | somatic_clinical_impact:Tier I - Strong&oncogenicity:Likely oncogenic | for diagnosis (2)&
NM_002107.7:c.103G>A | germline:other&somatic_clinical_impact:Tier I - Strong | &for diagnosis (1)
NM_002107.7:c.103G>T | somatic_clinical_impact:Tier I - Strong | for diagnosis (1)
NM_002107.7:c.103_104delinsTT | somatic_clinical_impact:Tier I - Strong | for diagnosis (1)
```

`gene` also has the counts, which variants to read first, and in `not_listed` how many aren't listed and why. If a page fails in between, `hgvs_gene_variants()` stops with an error and gives you no table.

## Ask for a new source

Use the name your service lists in `hgvs info`, even if the package predates it. Pass that name in `fields` to the annotation call. Read the source in `more` with `attr(answer, "more")` as JSON text. [See the example](../r.md).

## Before you rely on an answer

- **No record in ClinVar doesn't mean harmless.** `note` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `clinvar_statements` says it, or `tumor_use` in the example above.
- **It's for research only,** not for commercial or clinical use. The default service, hgvs.sh, doesn't keep your variants. Other services have their own rules. Check the address in your program and the settings in `hgvs config show`.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

A refused variant gives a row and never stops your script. If the service can't answer, the call stops. You can catch that:

```r
library(hgvssh)
answer <- tryCatch(
  hgvs_annotate("NM_004333.6:c.1799G>A")$error_message,
  hgvs_error = function(error) paste("This says nothing about the variant.", conditionMessage(error))
)
cat(answer, sep = "\n")
```

```text
You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

**More:** `?hgvs_flatten` explains every column · [all the details](../r.md)
