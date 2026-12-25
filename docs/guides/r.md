# R

Look up a column of variants from R and get a `data.frame` back.

The variants that you look up are sent to `https://hgvs.sh`, which doesn't keep them. The answers are for research only, not for commercial or clinical use. Don't decide on anyone's care from them.

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` to the address of a service you can use before running these examples.

## Install

It needs R 4.2 or later, on Linux or macOS. If R has to build the package, as on Linux, it also needs [Rust](https://rustup.rs) 1.95 or later and about three minutes.

**Not released yet.**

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

ClinVar can classify a variant in three ways: `germline` is about inherited disease, `somatic` about the clinical impact on a tumor, and `oncogenicity` about causing cancer. A tumor tier is about a use: diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, so never show it alone. The numbers count submissions. In a cell, `&` separates the three.

If you have only a gene and a protein change, use `hgvs_search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

You can also write `NC_000007.14:g.140753336A>T` or `chr7|140753336|A|T`. Positions are GRCh38's. For GRCh37, also called hg19, add `assembly = "GRCh37"`, with exactly that value. It holds for the whole call. With the wrong one, a position is refused, names another variant, or seems to have no record.

## Add the answers to your own data frame

Send the whole column at once, which is much faster. If the column is a factor, wrap it in `as.character()`.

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
mine$pathogenic <- ifelse(is.na(mine$clinvar), NA, grepl("germline:(Likely p|P)athogenic", mine$clinvar))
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

- **Only `problem` tells you that a variant was refused.** A good row can lack a protein, so don't drop rows by that.
- **Read `tumor_use` beside a tumor tier in `clinvar`.** It says what the tier is about.
- **In `clinvar`, `""` means no record and `NA` means refused.** ClinVar has some changes only together with others, or as a haplotype. `clinvar_status` says so in place of `no_match`.
- **`pathogenic` is about inherited disease.** It is true for "Pathogenic", "Likely pathogenic" and both together, but not for "Conflicting classifications of pathogenicity". So don't search the text for "pathogenic".

## All variants of a gene

This counts a gene's variants, then takes all of them and prints those with a tumor tier:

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

`gene` also has the counts for each classification, the ones to read first, and what isn't listed and why. The order is the service's. If a page fails in between, `hgvs_gene_variants()` stops with an error that says how far it got, and gives you no table.

## What an answer means

- **No record in ClinVar doesn't mean harmless.** Our copy of ClinVar has no record of this exact change, or it has the change only in another record, which `clinvar_status` tells.
- **ClinVar lists some names for another change** than the one that the name means. `note` says so, with the address of the other record. Read it before the classification.
- **The name can differ from yours.** You get the standard name. If you name a transcript, you get that one, also in an older version such as `NM_004333.5`. For a position you get the gene's default transcript, or all of them if it has none.
- **Parentheses mark a prediction.** `p.(Val600Glu)` follows from the DNA. Nobody has to have seen the protein.

`?hgvs_flatten` explains every column.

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
