# hgvssh for R

**Look up a column of genetic variants from R, and get a `data.frame` back.**

> **The service is currently unavailable, and this package isn't published yet.** Please come back later. Everything below shows how it works once they are.

One variant has many names. A paper writes `BRAF V600E`, a lab report `NM_004333.6:c.1799T>A`, and with the numbers of a VCF file it is `chr7|140753336|A|T`. This package reads each of them and gives you the standard names, what ClinVar says and, if you ask for it, how common the variant is in gnomAD.

You need no account and download no reference data. Lookups send change names or variant coordinates to the configured service. File paths, samples and notes stay local. The answers are for research, not for commercial or clinical use.

## Install

Needs R 4.2 or later, on Linux, macOS or Windows x64. On Linux, R builds the package, which also needs [Rust](https://rustup.rs) 1.95 or later and about three minutes.

```r
install.packages("hgvssh", repos = "https://genomoncology.r-universe.dev")
```

## Open a file

Use `hgvs_open_vcf("case.vcf", lookup = FALSE)` to count, filter and note variants offline. Use `hgvs_stream_vcf` for one pass over a large file. For Excel, CSV, TSV and JSON Lines, inspect `hgvs_table_plan` on the result of `hgvs_open_table` before sending names with `hgvs_table_annotate`. See `?hgvs_open_vcf` for the file calls.

## Look up a variant

```r
library(hgvssh)

answer <- hgvs_flatten(hgvs_annotate("NM_004333.6:c.1799T>A"))
cat(paste(answer$gene, answer$hgvs_p), sep = "\n")

found <- hgvs_search("BRAF V600E")
cat(found$hgvs_c, sep = "\n")
```

```text
BRAF NP_004324.2:p.(Val600Glu)
NM_004333.6:c.1799T>A
NM_004333.6:c.1799_1800delinsAA
```

## Look up a column

Pass the whole column at once. That's much faster, and a wrong name in it doesn't stop the others. `hgvs_annotate` gives one row per input. `hgvs_search` can give several. `hgvs_flatten` keeps those rows, so join by `row`.

```r
library(hgvssh)

mine <- data.frame(sample = c("A", "B"), variant = c("NM_004333.6:c.1799T>A", "not a variant"))
answers <- hgvs_flatten(hgvs_annotate(mine$variant))
print(cbind(mine["sample"], answers[c("input", "gene", "hgvs_p", "error_code")]), row.names = FALSE)
```

```text
 sample                 input gene                    hgvs_p         error_code
      A NM_004333.6:c.1799T>A BRAF NP_004324.2:p.(Val600Glu)               <NA>
      B         not a variant <NA>                      <NA> unsupported_syntax
```

If the service can't answer, the call stops with an `hgvs_error`.

## What you can do

| You want to | Function |
|---|---|
| Get a variant's names and ClinVar | `hgvs_annotate` |
| Find a variant by gene and protein change | `hgvs_search` |
| See what ClinVar has for a gene | `hgvs_gene` |
| Get a gene’s list of variants | `hgvs_gene_variants` |
| Check that a name is right | `hgvs_validate` |
| Write a genome name in its standard form | `hgvs_normalize` |
| Check only how a name is written | `hgvs_parse` |
| See all transcripts that a change falls on | `hgvs_transcripts` |
| Go from the genome to a transcript | `hgvs_g_to_c` |
| Go from a transcript to the genome | `hgvs_c_to_g` |
| Predict the protein change | `hgvs_c_to_p` |
| See the service's data and limits | `hgvs_info` |

Each takes a `client`, which `hgvs_client()` makes, for settings of its own.

## Good to know

- **An address carries its build.** Pass `GRCh37-17-7577094-G-A` alone or in a list. A conflicting assembly is refused. Read the service path in `answer$address`. A search candidate on X and Y can also have `answer$address_on_y`. Missing paths are `NA`. Both columns stay with their rows when you sort or use `hgvs_flatten()`.
- **Positions without a build are read as GRCh38** unless you say `assembly = "GRCh37"`, also called hg19.
- **Several DNA changes can give one protein change.** A search returns those that we found, so don't just take the first.
- **No record in ClinVar doesn't mean harmless.** We found no record of this exact change on this genome build. The other build may have one.
- **gnomAD comes when you ask for it,** with `fields = c("names", "clinvar", "gnomad")`.

## More

- [A short guide](https://github.com/genomoncology/hgvs.sh/blob/main/docs/guides/r.md) with a data table, a whole gene and errors
- [All the details](https://github.com/genomoncology/hgvs.sh/blob/main/docs/r.md)
- [The command `hgvs`](https://github.com/genomoncology/hgvs.sh/blob/main/README.md#the-command), which also filters VCF files and brings tables up to date
- [Questions and bugs](https://github.com/genomoncology/hgvs.sh/issues)

Licensed under MIT or Apache 2.0, as you prefer.
