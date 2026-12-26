# R

Look up a column of variants from R and get a `data.frame` back.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

You need R 4.2 or later, on Linux or macOS. Where R has to build the package, as on Linux, it also needs [Rust](https://rustup.rs) 1.95 or later and about three minutes.

```r
install.packages("hgvssh", repos = "https://genomoncology.r-universe.dev")
```

## Your first answer

```r
library(hgvssh)

answer <- hgvs_flatten(hgvs_annotate("NM_004333.6:c.1799T>A"))
cat(answer$gene, answer$hgvs_p, "\n")
cat(answer$clinvar_classifications, "\n")
cat("The tumor tier is", gsub("&", "", answer$clinvar_statements), "\n")
cat(answer$releases, "\n")
```

```text
BRAF NP_004324.2:p.(Val600Glu)
germline:Conflicting classifications of pathogenicity&somatic:Tier I - Strong&oncogenicity:Oncogenic
The tumor tier is for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
clinvar=2026_May|names=2026-12-23
```

In a cell, `&` separates the classifications. `NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Positions are GRCh38's. For GRCh37 (hg19), add `assembly = "GRCh37"`.

If you have only a gene and a protein change, use `hgvs_search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

## Add the answers to your own data frame

Send the whole column at once, which is much faster. If it is a factor, wrap it in `as.character()`.

```r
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
  gene             clinvar pathogenic                               problem
1  HBB germline:Pathogenic       TRUE                                  <NA>
2 CFTR germline:Pathogenic       TRUE                                  <NA>
3 BRAF                          FALSE                                  <NA>
4 <NA>                <NA>         NA You wrote G. The reference here is T.
```

The rows stay in your order.

- **Only `problem` tells you that a variant was refused.** A good row can lack a protein.
- **In `clinvar`, `""` means no record and `NA` means refused.**
- **`pathogenic` is about inherited disease.** Don't search the text for that word instead, because "Conflicting classifications of pathogenicity" has it too.

## All variants of a gene

This prints the variants of a gene that have a tumor tier:

```r
gene <- hgvs_gene("H3-3A")
cat(gene$variants, "variants\n")
all <- hgvs_gene_variants("H3-3A")
tumor <- all[grepl("somatic:Tier", all$clinvar_classifications), ]
cat(paste(tumor$hgvs_c, tumor$clinvar_classifications, tumor$clinvar_statements, sep = " | "), sep = "\n")
```

```text
62 variants
NM_002107.7:c.83A>T | somatic:Tier I - Strong&oncogenicity:Likely oncogenic | for diagnosis (2)&
NM_002107.7:c.103G>A | germline:other&somatic:Tier I - Strong | &for diagnosis (1)
NM_002107.7:c.103G>T | somatic:Tier I - Strong | for diagnosis (1)
NM_002107.7:c.103_104delinsTT | somatic:Tier I - Strong | for diagnosis (1)
```

`gene` also has the counts, which variants to read first, and in `not_listed` how many aren't listed and why. If a page fails in between, `hgvs_gene_variants()` stops with an error and gives you no table.

## Before you rely on an answer

- **No record in ClinVar doesn't mean harmless.** `clinvar_status` says if ClinVar has the change only together with others. `note` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `clinvar_statements` says it, or `tumor_use` in the example above.
- **It's for research only,** not for commercial or clinical use. The service doesn't keep the variants that you send.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

A refused variant gives a row and never stops your script. If the service can't answer, the call stops. You can catch that:

```r
answer <- tryCatch(
  hgvs_annotate("NM_004333.6:c.1799G>A")$error_message,
  hgvs_error = function(error) paste("This says nothing about the variant.", conditionMessage(error))
)
cat(answer, "\n")
```

```text
You wrote G. The reference here is T.
```

**More:** `?hgvs_flatten` explains every column · [all the details](../r.md)
