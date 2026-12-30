# hgvssh (R)

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` or pass `url` to name a service you can use.

Vectorized R client for the `hgvs.sh` HTTP API, built over the shared Rust SDK through a registered C interface. Pass a column of variants and get back a `data.frame` with one row per input (or one per candidate from `hgvs_search()`), preserving order and isolating per-row errors. No reference downloads, no subprocesses, and no requests when loading the package.

## Install

`hgvssh` is not published to CRAN or R-universe yet. Build a self-contained source tarball from a checkout of this repository (requires R 4.2+ and Rust 1.95+) and install it offline with `R CMD INSTALL`:

```sh
python3 sdk/r/scripts/build_tarball.py --out dist
R CMD INSTALL dist/hgvssh_0.1.0.tar.gz
```

The source tarball bundles the Rust SDK and its dependencies for offline installation. On Windows x64, use the matching [Rtools](https://cran.r-project.org/bin/windows/Rtools/), add the Rust target with `rustup target add x86_64-pc-windows-gnu` and use `python` for the build step. In PowerShell use `R.exe CMD INSTALL` because `R` can be an alias.

## Quick start

A plain `http://` address works only on this computer, unless you pass `allow_insecure_http = TRUE`. Others on the network can then read what you send.

```r
library(hgvssh)

url <- Sys.getenv("HGVS_URL", "https://hgvs.sh")
hgvs_configure(url = url, assembly = "GRCh38")

parsed <- hgvs_parse("NC_000001.11:g.942934A>T")
stopifnot(nrow(parsed) == 1L)
stopifnot(parsed$hgvs == "NC_000001.11:g.942934A>T")
stopifnot(parsed$syntax == "hgvs.g")
```

Requests start at 25 variants. A batch of 100 or more asks the service once for its limit and fills each request up to it. Use `hgvs_client(batch_size = 25L)` to choose the size yourself.

Batch calls keep up to four requests in flight by default, or two when the service takes 500 or more variants in one. Use `hgvs_client(parallel = 2L)` to set the limit per call from 1 to 64. Set it to 1 to fetch one chunk at a time. Results stay in input order.

## Files

See the [R guide](guides/r.md) for a VCF you can try offline. The three openers resolve `client` once using the same settings as name lookups. A later `hgvs_configure()` affects new handles. Only variant coordinates and change names leave your computer. With `lookup = FALSE` nothing is sent. With the default `TRUE`, a stream looks up as it reads, an indexed VCF looks up for remote fields and saves, and a table sends names only on annotation.

- `hgvs_open_vcf` reads plain or compressed VCFs. Set `ped`, `sample`, family or tumor roles, `transcripts` and `assembly` at open. Use `hgvs_vcf_count`, `hgvs_vcf_choices` and `hgvs_vcf_rows` for repeated questions. Rows accept `filter`, `columns` and `order`. See `?hgvs_vcf_columns` for field types. An integer outside R's integer range raises an error. A gap is a typed `NA` with the reason in a companion column such as `gene_state`.
- `hgvs_family_counts`, `hgvs_tumor_normal_counts`, `hgvs_share_bars` and `hgvs_effect_bars` return lists of counts and the filters behind them. Use `within` for a subset.
- After counting VCF matches, check `hgvs_vcf_progress(vcf)$failed` for failed lookups. Choices and diagrams report this number in `failed` when positive. Counts can then be too low.
- With the `two_hits` filter, each indexed result adds `partners`, the list of original data row numbers (`row`, starting at one) and changes (`change`) on the opposite copy. If either change overlaps several genes, `gene` names one they share. Each partner appears once. A stream carries the same list on each alternate allele. In the diagrams, only `whole` and `total` keep their filters with `two_hits` because another condition would retest both partners.
- `hgvs_vcf_set_note` takes a one-based data row, alternate allele and note. Check `hgvs_vcf_notes` and `hgvs_vcf_note_counts` before closing. `hgvs_vcf_save` writes a new file. Only a successful save clears the unsaved count.
- `hgvs_stream_vcf` accepts a path or `"-"` for standard input. Save before reading or use `hgvs_next_batch` until it returns `NULL`. Batches hold up to 65,536 records, including list columns for alternate alleles and filter matches. A stream delivers completed records before signalling the first unfinished row.
- `hgvs_open_table` accepts a sheet, build, default gene or transcript, header row and column headings. Inspect `hgvs_table_plan` locally, use `hgvs_table_correct` or `hgvs_table_restore` on the one-based file row, then call `hgvs_table_annotate`. Read `hgvs_table_rows`, `hgvs_table_summary`, `hgvs_table_reasons` and `hgvs_table_differences` before `hgvs_table_save`. Lists preserve the reader's field names, including `toSend` in a plan.

A value outside R's integer range in an integer column, or a whole number that would round in a double, raises an `hgvs_limit_error` naming the number. For example, a stream stops before a position above 2147483647 and reports its row in `first_unfinished`.

Close files with `close()`. Inside a function, register `on.exit(close(vcf), add = TRUE)` after opening. Assignment shares a single handle. Copies and restored workspaces cannot restore a reader. Use fresh R processes for parallel file work. After an interrupt, reopen a stream or retry on the same indexed VCF or table. Inspect `hgvs_vcf_progress` for held requests and `hgvs_vcf_unreadable` for skipped records.

## All operations

Every operation works with the session defaults or an explicit isolated `hgvs_client()`:

```r
library(hgvssh)

url <- Sys.getenv("HGVS_URL", "https://hgvs.sh")
client <- hgvs_client(url = url, assembly = "GRCh38")

service <- hgvs_info(client = client)
stopifnot(service$assemblies$name[1L] == "GRCh38")
stopifnot(service$limits$max_batch_size > 0)
stopifnot("refseq" %in% service$assemblies$catalogs[[1L]])

parsed <- hgvs_parse("NP_004324.2:p.(V600E)", client = client)
stopifnot(parsed$hgvs == "NP_004324.2:p.(Val600Glu)")

check <- hgvs_validate("NC_000001.11:g.942934A>T", check_ref = TRUE, client = client)
stopifnot(isFALSE(check$valid))
stopifnot(isFALSE(check$reference_ok))

norm <- hgvs_normalize("NC_000001.11:g.12722688_12722689delTT", shift = "3prime", client = client)
stopifnot(norm$allele_key[[1L]]$pos == 12722695)
stopifnot(norm$hgvs_g == "NC_000001.11:g.12722695_12722696del")

txs <- hgvs_transcripts("NC_000001.11:g.2000000C>T", client = client)
stopifnot("CFAP74" %in% txs$names[[1L]]$gene)
stopifnot(hgvs_canonical(txs)$label == "mane_select")

mapped_c <- hgvs_g_to_c(
  "NC_000007.14:g.140753336A>T",
  transcript = "NM_004333.6",
  client = client
)
stopifnot(mapped_c$hgvs_c == "NM_004333.6:c.1799T>A")

mapped_g <- hgvs_c_to_g("NM_004333.6:c.1799T>A", client = client)
stopifnot(mapped_g$hgvs_g == "NC_000007.14:g.140753336A>T")

protein <- hgvs_c_to_p("NM_004333.6:c.1799T>A", client = client)
stopifnot(protein$protein_prediction == "known")
stopifnot(protein$hgvs_p == "NP_004324.2:p.(Val600Glu)")

ann <- hgvs_annotate(
  "chr7|140753336|A|T",
  transcripts = "canonical",
  fields = c("names", "clinvar"),
  client = client
)
canon <- hgvs_canonical(ann)
stopifnot(canon$protein_prediction == "known")
stopifnot(canon$hgvs_p == "NP_004324.2:p.(Val600Glu)")
stopifnot(ann$clinvar[[1L]]$variant_id[1L] == 13961)
close(client)
```

## What a variant is at a glance

```r
library(hgvssh)

client <- hgvs_client(url = Sys.getenv("HGVS_URL", "https://hgvs.sh"))
answer <- hgvs_annotate("NM_004333.6:c.1799T>A", client = client)
lines <- answer$summary[[1L]]
print(lines[c("about", "finding")])
if ("frequency" %in% lines$about) {
  print(hgvs_open_line(answer, which(lines$about == "frequency"), client = client)$gnomad_status)
}
close(client)
```

`summary` holds a table for each variant, with a row for each kind of evidence, as on the variant's web page. `hgvs_open_line()` takes the answer and the number of a row, and asks for everything behind it in one call: it returns a list as `hgvs_gene()` does for the row about a gene, and otherwise a table as `hgvs_annotate()` does. A row without `open` has nothing more. `rest` is the rest of the line, and `source` says who found it. `nothing_found` has the sources that were searched without a finding, and `not_held` what the service doesn't have. `hgvs_flatten()` puts each into one text.

One variant has its summary unless you choose `fields` or all transcripts. For several, name `summary` in `fields`. The three columns always have a slot for each input, with `NULL` for a refusal or a list the service did not send. `about` is open: a new source brings a new word. `hgvs_info()$fields` says what each path in `fields` means.

## Find a variant by its protein change

`hgvs_search()` takes a gene and a protein change, or the name that a paper gives a variant:

```r
library(hgvssh)

url <- Sys.getenv("HGVS_URL", "https://hgvs.sh")
client <- hgvs_client(url = url, assembly = "GRCh38")

found <- hgvs_search("BRAF V600E", client = client)
stopifnot(found$hgvs_c == c("NM_004333.6:c.1799T>A", "NM_004333.6:c.1799_1800delinsAA"))
stopifnot(found$input == "BRAF V600E")

paper <- hgvs_search("KCND3:c.1798G>A (p.Gly600Arg)", client = client)
stopifnot(paper$read_as_name == "NM_001378969.1:c.1798G>A")
stopifnot(paper$read_as_chose_default_transcript)
stopifnot(paper$hgvs_g == "NC_000001.11:g.111776247C>T")

# Put the answers beside your own table.
mine <- data.frame(patient = c("P1", "P2", "P3"), variant = c("BRAF V600E", "CFTR F508del", "BRAF V600E"))
found <- hgvs_search(mine$variant, client = client)
joined <- cbind(mine[found$row, ], found)
stopifnot(joined$variant == joined$input)
close(client)
```

Several DNA changes can give one protein change. `hgvs_search()` lists those that we found, each with ClinVar's status. For some protein changes, such as an insertion or a frameshift, it lists only those in ClinVar. Each candidate for the same input shares one `answer` list entry with `address` and `because`. Read the reason in `found$answer[[1]]$because` before deciding. If none stands out or the service predates this field, each entry is `NULL`. So it has a row for each candidate and can have more rows than `variants`. `row` says which of your `variants` a row answers, and `input` is the name as you typed it. To put the answers beside your own table, use `row` as above. `cbind()` alone would put them beside the wrong people. `kind` says which answer you have: `"changes"`, `"readings"` for an `X` that can mean a stop or any change (`means` says which), `"number"` for one row per change under a shared number, `"variant"` for one variant, or `"unknown"` for an answer that is newer than this package. Its fields are then in `more`, as JSON. The `read_as_` columns say which transcript and build a name was read on, and `read_as_not_compared` lists the parts of it that nobody checked. `hgvs_annotate()` takes exact names only.

**Don't just take the first row of a name.** The name may not mean what you think, and three columns say so. If `fits_canonical` is false, the name doesn't fit on the gene's default transcript, and the changes are on another one. If `older_count` is filled, the number may come from an older count, and it gives the name in today's count. `BRAF V640E` and `SOD1 V119L` are such names. If `also_listed_variant` is filled, ClinVar lists the same name for another variant too, and a paper may mean that one: `F7 R304Q` is a pathogenic change in many papers and another one by today's numbers. The columns that start with `also_listed_` say what ClinVar has for it.

**A number that isn't today's.** `SOD1 D90A` is D91A today. When the service knows exactly one change for such a name, `means` is `another_count`, `read_as_name` holds today's name, `read_as_old_name` the name as ClinVar lists it, and `note` says how the typed one counts. If `read_as_old_name` is empty, ClinVar doesn't list the typed name. Unless today's number was typed beside it, only our count ties it to the change, and it can be a slip. Ask to check the number in the source. Show today's name with the changes, because they aren't those of the name that was typed.

## List a gene's variants

`hgvs_gene()` returns what ClinVar holds for a gene, and `hgvs_gene_variants()` a `data.frame` of everything the service can list. Check `not_listed` in the gene summary for counts of records left out by reason.

```r
library(hgvssh)

url <- Sys.getenv("HGVS_URL", "https://hgvs.sh")
client <- hgvs_client(url = url, assembly = "GRCh38")

gene <- hgvs_gene("H3-3A", client = client)
all <- hgvs_gene_variants("H3-3A", client = client)
stopifnot(nrow(all) == gene$variants)
close(client)
```

The rows are in the service's order: along the gene's default transcript, or by position if it has none. Variants without a name on the gene come last. **The table is whole, or there is an error.** If a page fails, or the service gets new data in the middle, the error says how many of the variants came, and has them in `completed`. New data has the code `list_changed`, so ask again. A gene without a record in ClinVar has zero rows and no error. An unknown gene is an `hgvs_not_found_error`. Fields that this version doesn't know are kept as JSON in `more`.

## Columns, per-row errors, and `NA`

A character vector gives a `data.frame` in input order. You get one row per input except that `hgvs_search()` can give several candidates. Join by `row`, as in `cbind(mine[found$row, ], found)`. Fixed columns and types let you combine calls with `rbind()`.

```r
library(hgvssh)

url <- Sys.getenv("HGVS_URL", "https://hgvs.sh")
client <- hgvs_client(url = url)

variants <- c("NC_000001.11:g.942934A>T", NA_character_, "not-hgvs")
out <- hgvs_parse(variants, client = client)
stopifnot(nrow(out) == 3L)
stopifnot(is.na(out$error_code[1L]))
stopifnot(out$error_code[2L] == "invalid_input")
stopifnot(out$error_code[3L] == "invalid_input")

empty <- hgvs_parse(character(0), client = client)
stopifnot(nrow(empty) == 0L)
combined <- rbind(empty, out)
stopifnot(nrow(combined) == 3L)
close(client)
```

**To put the answers beside your own table, use `row`.** It is the position in `variants`, within one call. `input` is the name as you typed it, with any space around it. `merge()` by name repeats a name that is there twice, and `row` doesn't:

```r
library(hgvssh)

url <- Sys.getenv("HGVS_URL", "https://hgvs.sh")
client <- hgvs_client(url = url)

mine <- data.frame(
  patient = c("P1", "P2", "P3"),
  variant = c(" NC_000001.11:g.942934A>T", NA, "NC_000001.11:g.942934A>T")
)
found <- hgvs_parse(mine$variant, client = client)
joined <- cbind(mine[found$row, ], found)
stopifnot(joined$patient == mine$patient)
stopifnot(identical(joined$variant, joined$input))
close(client)
```

`hgvs_flatten()` keeps `row`, also with a row for each transcript.

A refused variant keeps its row. Its `error_code` and `error_message` say why, `error_details` holds the facts, such as the expected and observed base, and `error_docs_url` links to an explanation.

## Save, join and filter results

Some columns of a result are lists, and `write.csv()` can't save a list. `hgvs_flatten()` keeps the rows of the result, including each search candidate. Join by `row` as above. With `rows = "transcript"` an annotation gets a row per transcript. The table works with `write.csv()`, `merge()` and dplyr:

```r
library(hgvssh)

url <- Sys.getenv("HGVS_URL", "https://hgvs.sh")
client <- hgvs_client(url = url)

result <- hgvs_annotate("chr7|140753336|A|T", client = client)
path <- tempfile(fileext = ".csv")
write.csv(hgvs_flatten(result), path, row.names = FALSE)
saved <- read.csv(path, colClasses = "character")
stopifnot(saved$hgvs_p == "NP_004324.2:p.(Val600Glu)")

txs <- hgvs_transcripts("NC_000001.11:g.2000000C>T", client = client)
by_transcript <- hgvs_flatten(txs, rows = "transcript")
stopifnot(nrow(by_transcript) == 2L)
close(client)
```

Read a saved table with `colClasses = "character"`. Plain `read.csv()` turns a column of only `T` alleles into `TRUE`. `?hgvs_flatten` lists the columns. When several values share a cell, `|` separates them.

## Transcript and protein columns

`hgvs_transcripts()` gives the same `names` table as `hgvs_annotate()`, without protein predictions or consequences. Use `hgvs_canonical()` to pick the single default row when there is one. `hgvs_g_to_c()` gives one placement directly. The `hgvs_c` column holds coding `c.` and noncoding `n.` names. The `hgvs_g` column holds genomic `g.` and mitochondrial `m.` names. Read the names release with `mapped_c$releases[[1L]][["names"]]`.

`canonical` identifies the default transcript. The first applicable `label` comes from this ordered list of values, starting with `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical), `refseq_select` (NCBI RefSeq Select outside MANE), `listed` (a private service operator's list). R keeps unfamiliar labels as sent. Ask for `names` or `names.mane_ensembl` to see the paired Ensembl accession when one exists. Missing text is `NA_character_`.

`hgvs_c_to_p()` reports `"known"`, `"unknown"` or `"absent"` in `protein_prediction`. An absent prediction leaves `hgvs_p` as `NA_character_`. A change at the first or second base of a splice site usually gives [`p.?`](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/). A donor that changes from GT to GC can still work. For `NM_004333.6:c.1860+2T>C` the consequence is `splice_donor` but the prediction is `absent`. A changed start codon gives `p.(Met1?)`, because [HGVS](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/) says that its effect is unknown and doesn't allow a name such as `p.(Met1Val)`. Both have the prediction `unknown`, so read `protein_prediction` and don't search the name for a question mark. An insertion or duplication exactly between an exon and its intron, such as `c.1860_1860+1insA` or `c.1860dup`, gives `p.?` too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site. For others inside an exon, close to its edge, the service names a protein. A name that you type on a transcript keeps its protein where the genome has another base there: on GRCh37, `hgvs_annotate()` gives `NM_000051.4:c.5947dup` the protein `p.(Ser1983LysfsTer6)`. An older service refuses that name. A refusal sets the row's `error_code`. An annotation can keep the transcript name alongside a `"refused"` protein prediction and its `protein_error_code`, where the genome has more or fewer bases than the transcript. In a `names` table, `consequence` is `NA_character_` and the `so_terms` entry is `NULL` when the service does not send them. An entry of `character(0)` means no term matches. `hgvs_info()` gives `NA` for `limits$max_transcripts` when the service does not report it. Read exon or intron positions in `location_region`, `location_number` and `location_total`.

A `clinvar` table has the list columns `conditions` and `submissions` only when you name `clinvar.records.conditions` or `clinvar.records.submissions`, which `clinvar` doesn't cover. Each entry is a table with one row per condition or submission. A submission's `conditions` are `NULL` when the service can't tell them.

**The service path follows its row.** Read `answer$address` for a variant. A search candidate on both X and Y also has `answer$address_on_y`. Missing paths are `NA`. Subsetting and `hgvs_flatten()` keep the paths with the variant.

**A position without its genome build can fit both builds.** `17|7577538|C|T` lies in another gene on GRCh38 than on GRCh37, where it is *TP53* R248Q. `same_number_message` then says so, and the other `same_number_` columns have that place, so look at them. Give `assembly`, in the call or in `hgvs_client()`, and they are `NA`. A build from `HGVS_ASSEMBLY` or a settings file keeps them. A `names` table has `note_code` and `note_message` where the genome has other bases than the transcript, so that a paper can have another name for the change. `note` has that sentence too.

**`no_match` doesn't always mean that ClinVar lacks the change.** It has some only together with others, or as a haplotype. `clinvar_status` then says `Only together with others` or `As the haplotype CYP2C19*10`. The table in `clinvar` has no row, and its attribute `only_together` or `as_haplotype` has the numbers of the records and the other changes. ClinVar's classification there isn't about the change alone.

A record at the same genomic place may describe another change on the transcript you named. On a ClinVar miss, look for `attr(result$clinvar[[1]], "at_place")`. Its `message` explains, `address` opens the genomic place and `hgvs_c` names the change there when known. Older services omit this field.

**`note` is where to look first.** It begins with what contradicts your question. For `BRAF V600E rs121913529` it says that ClinVar lists that number for other changes. When several changes share an rs number, each row of `hgvs_search()` has the note about its own classification, such as “1 of 1 submissions: somatic, not inherited”. `hgvs_validate()`, `hgvs_normalize()`, `hgvs_g_to_c()`, `hgvs_c_to_g()` and `hgvs_c_to_p()` have the column too, as their last one. `hgvs_flatten(rows = "transcript")` puts a note on one transcript into the row of that transcript.

**ClinVar lists some names for another change** than the one that the name means. *COL18A1* `NM_001379500.1:c.2832A>C` is one. `note` then says so, with the number and the address of the other record, also in a table from `hgvs_flatten()`. Read it before the classification: whoever typed that name may mean the other change. The table in `clinvar` has the attribute `listed_by_name`, with a row for each such record: `variant_id`, `name`, `change`, `place` and `bases`. A row with a `place` says why nobody can tell whether it's another change.

A tumor tier has `kind` set to `somatic_clinical_impact`. A submission can have `somatic` in `origins` even when its classification is `germline`.

**A tumor tier is about one use:** diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, or for a poorer outlook, so never show it alone. In a table of `classifications`, `about` says it, as in `for resistance to a drug (1)`, with the number of submissions, and `statements` has ClinVar's own words. `hgvs_flatten()` and `hgvs_search()` have the same text in `clinvar_statements`. `NA` beside a tier means that the service doesn't say.

Name `gnomad` in `fields` to add how common each variant is: `gnomad_status`, the counts such as `gnomad_frequency`, and the tables `gnomad_highest` and `gnomad_groups`. Check `gnomad_status` before you read a number: `not_covered` has none, and doesn't mean that the variant is rare. A count of 0 is not `NA`.

## Newer services

In an annotation, `result$names[[1]]` gives `gene_today` and `from_splice_site` (bases) for each transcript. When the service warns about findings from tumors, `result$clinvar[[1]]$somatic_only[[1]]` gives the first record's `count`, `total` and `message`. Read the message with the germline classification. It also appears in `note`, including after flattening.

For a protein beside an exact DNA name, `hgvs_annotate()` shows the service's sentences in `note`. Annotation, transcript, validation, normalization and mapping results keep the full reading in the JSON in `attr(result, "more")`. Look for `read_as.said` and `read_as.not_compared`, the names the service couldn't check.

**Ask for a new source by name.** Look up its spelling in the service's `fields` with `hgvs info`. Suppose it lists `newsource`. Save the result of `hgvs_annotate("NM_004333.6:c.1799T>A", fields = "newsource")` as `answer`. Read `attr(answer, "more")` for the JSON text, one entry per input. The first unfamiliar path makes the client check the list before sending a variant. The same check applies when you use saved fields.

A field that this version doesn't know adds no column. `attr(result, "more")` has it as JSON text, one for each input and `NA` where there is none. `hgvs_search()` has several rows for one input, so its texts follow the inputs, not the rows. When the service sends `read_as.said`, `hgvs_search()` keeps that list there too beside the glued `note`. A result without such a field has no such attribute. What stands beside a list of answers is in `envelope`, an object of its own in each answer. An error has the text in `more`. When one of several variants gets an unfamiliar value in a fixed list, such as a new `strand`, its row has the `error_code` `invalid_response` and the other rows keep their answers. For one variant it is an `hgvs_transport_error`.

## Interrupts, `parallel::mclapply`, and serialization

- Slow calls can be interrupted with `Ctrl-C` and return to the prompt within a second without jumping across Rust frames. The session and client remain usable afterward.
- Forked child processes created by `parallel::mclapply()` automatically open their own connection pools instead of sharing the parent's sockets.
- A client saved with `saveRDS()` and loaded with `readRDS()` cannot restore native sockets and raises a clear `hgvs_config_error` rather than crashing.

## Errors

Failed requests signal typed R conditions inheriting from `hgvs_error` and `error` (such as `hgvs_transport_error`, `hgvs_auth_error`, `hgvs_rate_limit_error`, `hgvs_limit_error`, and `hgvs_config_error`). Each condition carries `code`, `message`, `details`, `request_id`, and `status`. When a later batch chunk fails, the condition also carries `completed` (a `data.frame` of earlier rows) and 1-based `first_unfinished`.
