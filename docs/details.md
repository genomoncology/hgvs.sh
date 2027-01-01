# The details

The [README](../README.md) says what hgvs.sh is and how to begin. This page explains the command in depth.

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` (or pass `--url`) to the address of a service you can use.

New here? One short page leads you to a first answer, for [the command](guides/command.md), [Python](guides/python.md), [R](guides/r.md), [Node.js](guides/node.md) or [Rust](guides/rust.md). [What an answer means](answers.md) is the same for all of them. This page has the details.

This development build provides `hgvs info`, `hgvs parse`, `hgvs validate`, `hgvs normalize`, `hgvs search`, `hgvs gene`, `hgvs transcripts`, `hgvs g-to-c`, `hgvs c-to-g`, `hgvs c-to-p`, `hgvs annotate`, `hgvs vcf`, `hgvs view`, `hgvs table` and a blocking Rust client for single and batch requests. Use `hgvs GRCh37-17-7577094-G-A` to look up a printed address. The same text works in a DNA column, with or without `chr`. Without a build, `17-7577094-G-A` defaults to GRCh38. A build you choose applies to the whole request and a conflicting address is refused. Otherwise rows can name different builds. Use `hgvs table variants.csv --address` to append `hgvs_address`. It holds the path from the service or stays empty when the service gives none.

No reference download is needed. Use a compatible endpoint and quote the variant.

```sh
cargo install --locked --path crates/hgvs-cli
hgvs --url "$HGVS_URL" --json annotate 'chr7|140753336|A|T' \
  --assembly GRCh38 --transcripts canonical --fields names,clinvar
```

To remove the installed binary later, run `cargo uninstall hgvs-cli`.

## Install from a release folder

No public release exists yet. When a release is published, archives will live under `https://github.com/genomoncology/hgvs.sh/releases/download/vVERSION/`.

To install `hgvs` on a machine with no Rust toolchain and no checkout, point `HGVS_INSTALL_URL` at a local release folder (or an HTTPS mirror). For a mirror with a plain `http://` address, add `--allow-insecure-http`, because others on the network could change what comes:

```sh
HGVS_INSTALL_URL=/path/to/release sh install.sh
```

To install completely offline from an archive and checksum file already on disk:

```sh
sh install.sh --archive /path/to/hgvs-0.1.0-linux-x86_64.tar.gz --checksums /path/to/SHA256SUMS
```

By default `install.sh` puts `hgvs` in `~/.local/bin` (override with `--dir DIR` or `HGVS_INSTALL_DIR`). It checks the SHA-256 digest and archive contents, refuses symlinks, verifies `hgvs --version` before replacing an existing binary in one rename, and never edits shell profiles. If the target folder is not on `PATH`, it prints the `export PATH=...` line to add.

To give a team the command and all packages from one folder, see [Hand out your own copy](own-copy.md).

To remove the command cleanly:

```sh
rm -f ~/.local/bin/hgvs
```

`install.sh` writes no receipt file and changes no profile, so removing the binary leaves nothing behind (optional user settings and saved shell history live under `~/.config/hgvs` and `~/.local/state/hgvs` only if you created them).

To build a release folder and verify it locally:

```sh
python3 release/build.py --platform linux-x86_64 --out dist/release --verify
```

Supported platforms are `linux-x86_64` and `linux-aarch64` (built in a `manylinux_2_28` container via Docker on a matching Linux or macOS host) and `darwin-arm64` and `darwin-x86_64` (built on macOS with `MACOSX_DEPLOYMENT_TARGET=11.0`). Build `windows-x86_64` on Windows x64 with MSVC. Follow the [PowerShell instructions](guides/command.md#windows-x64) for its zip archive.

Pass `--url` or set `HGVS_URL` to select the service. Otherwise the command uses the selected profile or config file and defaults to `https://hgvs.sh`. Check `url` in `hgvs config show` with the same options. Use HTTPS, or HTTP on this computer. To allow plain HTTP on a private network, add `--allow-insecure-http`, or set `HGVS_ALLOW_INSECURE_HTTP=true` or `allow_insecure_http = true` in the config file. Others on that network can then read the variants you send. This build is anonymous and refuses a nonempty `HGVS_API_KEY`. A failed single JSON lookup leaves stdout empty and writes one diagnostic to stderr.

## Learn the CLI offline

Read the [command reference](commands.md) or use the installed binary. Help, version, the manual and shell completions work without a connection. They ignore the service URL, API key and saved settings.

```sh
hgvs --help
hgvs help annotate
hgvs annotate 'NC_000001.11:g.942934G>T' -h
hgvs --version
hgvs man > hgvs.1
hgvs man parse > hgvs-parse.1
hgvs completions bash > hgvs.bash
```

In Bash, run `source ./hgvs.bash` to enable completion for this session. The other supported shell names are `zsh`, `fish` and `powershell`. Each command writes the script to stdout.

After changing a command or flag, regenerate the public reference from the repository root. The `command_reference` test compares it with the current help.

```sh
HGVS_UPDATE_REFERENCE=1 cargo test --locked -p hgvs-cli --bin hgvs command_reference
```

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success (single answer, completed batch, or offline command) |
| 1 | Variant refusal, negative check, refused batch row with --fail-on-item-error, or a file, list or table with three or more wrong reference bases that are a quarter of all |
| 2 | Usage error (invalid flag or argument, missing input file, or unknown --profile flag) |
| 3 | Access, policy, limit, or rate-limit refusal (HTTP 401, 403, 413, 429, or server limit) |
| 4 | Transport or server error (connection failure, timeout, HTTP 5xx, or a row that the service failed on or this client can't read) |
| 5 | Local configuration or I/O error (invalid config file or environment variable, or write failure) |
| 130 | Interrupted by Ctrl-C (SIGINT) |

## Inspect the selected service

```sh
hgvs info
hgvs --json info
```

Use `info` to check the active reference builds (default build first) and each build's sources, data releases, fields, transcript catalogs (`catalogs`) and ranking support, along with service-wide transports and request limits. Two builds such as GRCh38 and GRCh37 can advertise different sources and ranking support; see [service capability examples](../conformance/README.md#service-capabilities). A service can offer transcript lookups without automatic ranking. `info` then says what each field means, if the service sends that. Consult `limits.max_batch_size` before choosing `--batch-size`. When a service reports `limits.max_transcripts`, that is the longest `--transcripts` list it takes in one request.

Each command asks the configured service for `GET /info` without sending a variant. A URL with a path prefix keeps that prefix. Single lookups and short batches skip discovery, and inspecting the service leaves the client's settings unchanged.

## Find a variant by its protein change

```sh
hgvs search 'BRAF V600E'
hgvs search 'KCND3:c.1798G>A (p.Gly600Arg)'
hgvs --tsv search -f names-from-a-paper.txt
```

Several DNA changes can give one protein change. The first command lists those that we found, with the place on the genome and ClinVar's status beside each. When one stands out, `answer` marks it and says why. You decide whether it fits. A table still lists the possible changes without using `answer`, because nobody checks every row. An `X`, as in `KRAS G12X`, can mean a stop or any change, so both are listed with a note. A name in an older count is pointed out, not corrected.

The second command takes a variant as a paper writes it. Its first line says how the name was read: on which transcript and build, whether that is only the gene's default, and which parts of the text weren't compared. If the service sends its own sentences about that in `read_as.said`, the command prints those instead. A text whose DNA and protein change disagree is refused.

`hgvs search rs334` shows two changes in HBB. Each row gives the change and its own ClinVar classification. Check which change your source means before using either classification. ClinVar doesn't list some numbers, such as `rs2210`. Then the changes come from dbSNP, and each row says whether ClinVar has a record of that change. In JSON, `number` identifies the shared number (today's, if dbSNP merged the one you sent), `variants` holds the changes and `combinations` lists any records of combinations under the same number.

With `-f` or a pipe, each nonblank line goes to the service. Give one variant per line and nothing else, no patient names or numbers. The table has a row for each candidate, with the name as you typed it in every row, and a refusal in its place. An answer that is newer than this client is shown as it came. `hgvs annotate` stays strict and takes exact names only.

**A script shouldn't just take the first change.** The name may not mean what you think, and three fields say so. If `fits_canonical` is false, the name doesn't fit on the gene's default transcript, and the changes are on another one. If `older_count` is there, the number may come from an older count, and it gives the name in today's count with ClinVar's records of it. `BRAF V640E` and `SOD1 V119L` are such names. If `also_listed` is there, ClinVar lists the same name for another variant too, and a paper may mean that one: `F7 R304Q` is a pathogenic change in many papers and another one by today's numbers. For a DNA change such as `BRCA2 c.6174delT`, it's in `read_as.also_listed`. If a DNA change comes with its protein change, `read_as.protein_agrees` says whether both fit. `read_as.protein_agrees_on` names a transcript on which they do, if they don't on the gene's default one. Others can fit too. The text has a note for each, and JSON and the table have the fields.

**A number that isn't today's.** `SOD1 D90A` is D91A today. When the service knows exactly one change for such a name, the answer has a single entry in `readings` that `means` `another_count`, and no `changes` of its own. `variant` is today's name, `left_out` how many amino acids the older count leaves out, and `clinvar_lists` the name as ClinVar lists it. If `clinvar_lists` is missing, ClinVar doesn't list the typed name. Unless today's number was typed beside it, only our count ties it to the change, and it can be a slip. Ask to check the number in the source. Show today's name with the changes, because they aren't those of the name that was typed.

Inside `hgvs shell`, `search BRAF V600E` needs no quotes: the whole line is one name. With quotes, a line can hold several names.

## List a gene's variants

```sh
hgvs gene H3-3A
hgvs --tsv gene H3-3A --all > h3-3a.tsv
```

The first command shows one screen: how many variants ClinVar has, how they are classified for inherited disease and for tumors, which to read first, and what isn't listed and why. A gene without a record is an answer too, with zero variants and its transcripts.

The second gives everything the service can list, also as text or with `--json`. It asks for the pages itself, as many at once as `--parallel` says. The order is the service's, along the gene's default transcript from its first exon to its last, or by position if it has none. Variants without a name on the gene come last. `hgvs` never sorts it.

**Check stderr even on success.** With `--json` or `--tsv`, `not_listed` counts records left out by reason. If a page fails, or the service gets new data in the middle, `hgvs` stops, says how many of the variants it wrote, and exits with 4, or with 3 if the service refused the page, such as for a rate limit. New data has the code `list_changed`. Take such a file as a part, and ask again. If some records are left out, stderr says how many, even with `--quiet`. An empty list in plain text points you to `hgvs gene` without `--all` for the reason when there are records but none can be listed.

Without `--all` there is no table: twenty rows would pass for the whole gene. If ClinVar or the service calls the gene by another name than you typed, you see both. A gene that nobody knows exits with 1, and a service without gene lists with 4. A field that is newer than this version is shown as it came, in the column `more`.

## Check a table of variants

```sh
hgvs table variants.csv -o checked.csv
hgvs table supplement.xlsx -o checked.xlsx
hgvs table supplement.tsv --on PKHD1 -o checked.tsv
hgvs table variants.csv --dry-run
hgvs table variants.jsonl --dry-run
```

You get the same table back, with thirteen new columns behind yours: today's names, ClinVar, gnomAD, and for each row whether it was read and why not. It works on Excel, CSV, TSV and JSON Lines files. For JSON Lines use a .jsonl or .ndjson file with one object per line. The keys form the headings in row 1 and the first object is row 2. Each answer adds fields to the original object.

- **Nothing of yours changes.** Every row stays in its place with every byte it had, also the title above the headings. If the service can't be reached, no table is written, so a table is never half done. If it fails on a single change, that row or cell says "couldn't be looked up", and the command ends with exit code 4. Ask again then.
- **An Excel file comes back as the same file,** with its other sheets, colors, column widths, frozen rows, formulas, filters and comments. Only cells are added, to the right of the table, and names are written as text, so Excel makes no date of a gene. A gene that is a date already gets a reason and no answer. The sheet with the most DNA changes is taken unless `--sheet` names another. Of two sheets with places on two genome builds, such as `hg19` and `hg38`, it is the one of the build that you ask for. A raised footnote mark behind a name can't be told from a letter of it, so such a row is to check. An old `.xls`, `.xlsb` or a file with a password has to be saved as `.xlsx` first.
- **Only names that we recognize leave your computer:** what the reader takes for a known gene, a transcript, a place or a change, and an rs number that stands alone or with a single change. The command says how many of those go out. dbSNP writes `rs334`, with small letters and no zero in front. `RS1043` can be a study's code for a person, so it goes only from a column with a heading such as `rsID`, `SNP` or `dbSNP`, or from one that you choose with `--dna-column`, and only up to the first blank row or other text in that column. If it is an rs number, write it in small letters. A number such as `RS001` or `rs001` is never sent, and it keeps all rs numbers of its column on your computer, even if you choose it. If that leaves no gene, the row says why nothing was sent. If a cell holds a text that nobody read, such as a name behind the change, the row is to check and shows it. Under a heading for changes, the reader sends joined names such as `KRASG12D` and `BRAF-V600E` as written. Labels such as `Plate7B` fit too. Keep them in a separate sample column. A few first names, such as Ada and Max, are gene names too when written in capitals. `ADA c.34G>A` would be sent, so look at `--dry-run`, which shows every name and sends nothing. A name glued to an insertion, as in `c.35_36insGATTACA` or `p.G12_G13insSMITH`, reads like its bases or amino acids and would be sent too.
- **Star names stay on your computer unless you choose their column.** If each row describes one star name such as `CYP2C9*3`, use `--dna-column Allele` or choose **DNA change** for that column on the page. A pair such as `*1/*3` stays on your computer even then.
- **A sign that nobody sees is never dropped in silence if it can be a minus.** Many a PDF gives a soft hyphen for a minus, and then `c.529-8C>T` looks like `c.5298C>T`, which is another variant. Such a name isn't sent, and the note shows both ways to read it. Inside a word, where it only breaks a line, the sign goes without a word.
- **In the column of the genes, any name counts that means one gene.** The command holds the official names of 32,000 genes and 66,000 other names, from HGNC and NCBI Gene. `HER2`, `PARK2`, `p53`, `c-KIT` and `HER2 (ERBB2)` are read. Today's name is sent, and the note says "HER2 is ERBB2 today." An earlier official name of a gene that got a number, such as `ACTA` for *ACTA1* or `GBA` for *GBA1*, is sent as you typed it, because the service asks when ClinVar lists the change in a relative such as *ACTA2*. A name of several genes isn't sent: `MLL2` can mean *KMT2B* or *KMT2D*, and the note names them, up to six. Nor is a name that other genes have with a number behind it: `HBA` is listed for *SCN2A*, but most people mean *HBA1* or *HBA2*. Many of these names, such as `P1` and `S12`, are also labels for people and samples, so they stay on your computer. A few earlier official names of several genes, such as `TAZ`, are still sent. If the service finds a gene by one of them, the row is to check. On the mitochondrion the answer names no gene, so yours isn't compared. The note says so, and beside a name that isn't official, such as `LHON`, the row is to check. Every protein begins with Met1, so `p.Met1?` beside another name such as `HER2` doesn't confirm the gene, and the row is to check. Some other names are common words or labels, such as `S1` for *PSMD1*, so keep samples and diseases out of that column. A name of letters alone needs its capitals there, because Eric and Ken are people too. Everywhere else, also with `--on`, only official names count and a few earlier ones that are still in use.
- **The columns are found by their headings and checked against their cells.** The command says on stderr which it took. Choose a column by heading, number or letter. The command looks for the headings above the first change in the column you choose with `--dna-column` or `--protein-column`. For example, with headings `Gene,Change`, use `--protein-column Change`, `--protein-column 2` or `--protein-column B` to read `EGFR,T790M`. Without that choice a short name like `C677T` under `Change` could also mean DNA. A table about one gene often names it in the title only. Then add `--on` with the gene, or better the transcript. Use it only for a table about one gene: it counts for each row that names none, and a gene in the row goes before it.
- **A printed address carries its build.** A column can mix `GRCh37-7-140453136-A-T` and `GRCh38-7-140753336-A-T`. Add `--address` to keep the service path in `hgvs_address`. A saved assembly sets the request. Use `--assembly` when you know which build the table uses.
- **An address without a build can look like a sample number.** The command prefers a DNA change in another form or a gene and protein change. It reads a bare row such as `7-140753336-A-T` only under a variant heading such as `Variant ID`, `DNA` or `gnomAD ID`. A heading that also names a sample or patient is ambiguous. Use `--dry-run` to see what would be sent and `--dna-column` to choose a column yourself.
- **A table with only chromosome, position, Ref and Alt is read too:** where no column holds DNA changes, protein changes or rs numbers, the command looks up `7-140753336-A-T` from `CHROM`, `POS`, `REF` and `ALT` holding `7`, `140753336`, `A` and `T`, and compares any gene and genome build beside it. A `-` in Ref or Alt, as ANNOVAR and MAF files write it, means no bases: with `Start` and `End` at `32340301` on chromosome 13, `T` and `-` are looked up as `chr13:g.32340301delT`. Such a row needs one End column that fits, and a deletion or insertion that is too long for the service isn't read. In a MAF file `Tumor_Seq_Allele2` is Alt, and a row isn't read if it is on the `-` strand or if `Tumor_Seq_Allele1` holds another change. The cells under `NCBI_Build`, `Genome_Build`, `Build`, `Assembly`, `Genome_Assembly` or `Reference_Genome` name the genome build. A row whose cell names none that we know, such as `mm10`, isn't read.
- **Start counts from 1. End includes the last base of Ref.** For a lookup by place, the reader checks any column where at least half the numbers give that last base or one more. If any qualifying column has an End or Stop heading, only those columns count. Among the remaining columns, an exact match takes precedence over offsets alone. In a mixed column, only the rows one base ahead get `not_read`. Insertions can end at either position. Two bases ahead counts as a shift, but insertions alone cannot establish how a table counts.
- **If all matching numbers are one ahead, check whether the table counts from 0.** Every lookup by place stays on your computer, even where End is missing. For BED coordinates, add 1 to Start and leave End unchanged. The reader never shifts a row for you. If no column qualifies, it still flags End or Stop before Start, except possible minutes (1 to 59 beside a Start of at least a million).
- **Other columns with changes or places are compared, not looked up.** The command names each of them on stderr, and those that it doesn't compare, such as a second column of genes. A row is to check only if its parts can't be the same change: a place on another chromosome, a place that doesn't touch the answer's, another base, or a deletion beside an exchange. A range that holds the answer is fine. A long repeat can move an insertion or a deletion far, so the same one up to 500 bases away says nothing.
- **A patient's second finding is no contradiction.** If most changes in a column aren't the ones that were looked up, in at least 3 rows, one line on stderr names the column, and no row is to check for it. A cell with a DNA change and its protein change, such as `c.1624G>T (p.Gly542*)` for the second allele, is about its own change. Its protein change is compared only if that DNA change is the one that was looked up.
- **A place is compared on the genome build that it names,** in its cell or its heading. For that, the same change is looked up on the other build too, and the place itself never leaves your computer. If nothing names the build, a place that fits neither is to check. If most places of a column fit only the other build, one line on stderr says so and names the option. A column such as `Position` can count anything, so it is compared only if its other rows hold places on the chromosome beside them.
- **A column headed `Gene` goes before one headed `Gene panel` or `Locus`.** The first column of genes whose heading says nothing else is read, such as `Gene`, `Gene symbol`, `Gene name` or `Hugo_Symbol`. If a second column has such a heading and its cell is exactly one official or former symbol of another gene, the row is to check. Panels, loci, diseases, lists, full names and synonyms aren't compared.
- **An empty gene means the one above it,** if the table names each gene only once, and the transcript above goes with it. A row never gets a transcript from above if it names another gene. If nothing says which gene the row is about, or a column that seems to hold genes wasn't read, the row is to check. So is a row that takes its gene from above or from `--on` if it, the gene cell above or a row above without a change has the official name of another gene. HER2 or N-RAS is noticed only in the column of the genes.
- **A place on a chromosome needs its genome build.** `chr7:g.140753336del` exists on both builds, and means another variant on each. If the heading of its column names the other build, such as `hg19` or `POShg19`, the command stops and names the option `--assembly`. Of two columns, hg19 and hg38, it takes the one of the build that you ask for, and it never reads the other as this one. Without a word about the build, such a row is `ok` only if bases in the table fit this build and not the other one, and to check otherwise. With `--assembly` you say it yourself.
- **Tables that stand below each other are read one by one,** each by its own headings.
- **A row with several variants stays one row.** Each new cell then holds one answer for each of them, with `; ` between them.
- **A web page can do the same.** The [package for tables](../crates/hgvs-table-web/README.md) is this code for a browser. The file stays there, and the finished one is the same, byte for byte. Only where a note says what to choose, the page speaks of a choice and the command of its option.

**Read `hgvs_status` first:**

| `hgvs_status` | Meaning |
|---|---|
| `ok` | There is an answer. The gene, the transcript, the protein changes, other DNA changes and places in the genome that the row holds were compared with it, as far as we can read them, and nothing among them contradicts it. A cell that we can't read is named in `hgvs_note`, and a column that wasn't compared once on stderr. What the service itself says about how it read the name (`read_as.said`) stands in the note too. An rs number in the cell of the change, in its protein change or in a separate rsID column is compared too, if the row has one change and one number. If ClinVar lists it for another change, the row is `check` and the note begins with that. With several changes, such as `V600E/K/R`, or several numbers nobody can tell what belongs together. Then no number is sent, and the row is `check` and says so. A number is a whole word: `rs33.4` or `ref_rs334` is none. No other text was compared, such as a sample's genotype |
| `check` | There is an answer, and a person should look at it. `hgvs_note` says why. Mostly the table names no transcript, so the gene's default one was taken, and no protein change confirms it, the same name fits another place on another transcript of the gene, the genome build isn't clear, or a part of the cell wasn't read. A protein change alone is always to check. For a list such as `ESR1 Y537C/N/S`, the note names each change and says which, if any, has no codon. No one change is chosen. If its number isn't today's, or a paper with an older count may mean another change, the note begins with that. For a number that isn't today's, `hgvs_read_as` has today's name. Where ClinVar doesn't list the typed name, it can be a slip, and only then the note contains "ClinVar doesn't list that name" |
| `not_read` | There is no answer. `hgvs_note` gives the reason |
| `no_variant` | The row has texts and no change |
| empty | The row is empty, or a title above the first headings |

**A note doesn't make a row `check`.** A row is to check if something contradicts it or if it can mean another variant. What is only good to know stands in the note of an `ok` row too: a tumor warning, a class for tumors behind the inherited one in `clinvar_class`, a frequency that gnomAD itself doubts, a splice site nearby, other bases in the genome than on the transcript, or a record that ClinVar files as a haplotype. An rs number alone goes to the service with the other names. Unless you choose your own change columns, a separate rsID goes with the change or stands alone where the change cells are empty. If ClinVar has no entry for that number, the change keeps its answer. If several columns hold rs numbers, the first with numbers wins. A number alone gets the answer as `check` because it can stand for other changes. With chromosome, position, Ref and Alt the reader asks for that change and checks the number against it. Without a full place it compares Ref and Alt with the genomic answer. Effect allele and other allele may match in either order on that strand. The reader excludes columns headed as samples or people even if you choose them. If several changes share the number, look in `hgvs_note` for their names. If the service finds none, the note gives its reason.

**The same change on another transcript is often another variant.** So a row that names a transcript the service doesn't have gets no answer, unless its protein change agrees with the gene's default transcript. Even then it's to check, because a gene that repeats itself can have both names twice. An old transcript version may be there on GRCh37, and the command says when to try `--assembly GRCh37`. For a row that names no transcript, the service looks for another place where the same name fits. It counts only places that ClinVar lists, so there is no warning about any other.

`clinvar_differs` compares the table's own classification with ClinVar's: `yes`, `no`, or empty where one of them is missing. `not compared` means that one can't be read, such as "see text", or that one word stands for several changes. Pathogenic and likely pathogenic count as the same, and so do benign and likely benign. It says nothing about when they came to differ. `gnomad_frequency` is a number, or a word: `not seen` if gnomAD checked this spot well in many people and saw the variant in none, `not covered` if gnomAD can't say, `not available` if the service has no gnomAD for this genome build, and `couldn't be looked up`. `clinvar_class` says `not in ClinVar` only if the service has ClinVar's list of names. Without it the cell says `not found in ClinVar`, and the note says that there may be a record. `hgvs_data` holds the genome build, the data releases and the day.

When the service reports that the genome and transcript have different bases, the table asks for the gnomAD frequency by the full name on that transcript, including its version. This applies whether you or the service chose the transcript. Two changes on that transcript can share a genomic place. If the ClinVar record there may describe another change, `hgvs_note` gives the service's explanation. When gnomAD says `not covered`, its reason appears there too.

## Parse a description

```sh
hgvs parse 'NP_004324.2:p.(V600E)'
hgvs --json parse 'NC_000001.11:g.942934A>T' 'NC_000001.11:g.0G>T' 'NP_004324.2:p.(V600E)'
```

The first command prints `NP_004324.2:p.(Val600Glu)`. Parsing checks the written syntax only. A valid expression can still name the wrong reference base. The service receives only the original expression or list of expressions. Saved retry and timeout settings apply to both commands. Field selections apply only to annotation.

In JSON mode `input` holds the original, with any space around it, and `hgvs` holds the canonical spelling. Parsing uses neither an assembly nor a data release. Protein sites are part of the edit. A refusal can include a parser code and a byte span in `error.details`. The span includes the start offset and excludes the end offset. It counts from the start of `input`, so it includes any space in front. In plain text and in a table, a tab or a line break inside a name is printed as a space.

## Validate a description

```sh
hgvs --json validate 'NC_000001.11:g.942934G>T'
hgvs --json validate 'NC_000001.11:g.942934A>T' --check-ref
hgvs --json validate 'NC_000001.11:g.942934A>T' --no-check-ref
```

By default the service checks syntax and compares the stated reference with GRCh38. Use `--assembly GRCh37` with an endpoint that provides it. The first example matches. The second completes with a [reference mismatch](../conformance/validate/mismatch.json). The third checks syntax alone.

| Single result | Exit | JSON output |
|---|---|---|
| Passed the requested checks | 0 | Result on stdout |
| Invalid syntax or mismatched reference | 1 | Result with `valid: false` on stdout |
| Requested assembly unavailable | 1 | Diagnostic on stderr, empty stdout |

A mismatch reports the stated bases in `expected_ref` and the indexed bases in `observed_ref`. If the stated bases fit the other genome build at the same number, `matching_assembly` names it and `matching_name` is the name to send there. They can fit by chance. The screen says so behind the result, and `--tsv` in `issues`. A null `reference_ok` means the comparison was skipped or syntax failed. A missing `reference_ok` makes the response invalid.

For multiple inputs, completed negatives stay in order as successful rows. Even with `--fail-on-item-error`, only refused rows count as item errors. Use `-q` or `--quiet` for a pass/fail check with empty stdout. A quiet batch exits 1 for any negative or refusal. Refusals still produce diagnostics on stderr. If a later request fails, its exit code takes precedence.

## Normalize genomic HGVS

```sh
hgvs normalize 'NC_000001.11:g.12722688_12722689delTT'
hgvs --json normalize 'NC_000001.11:g.12722688_12722689delTT' --shift 5prime
```

On GRCh38 this deletion can start at any position from 12722683 through 12722695. The default `3prime` places it seven bases to the right and prints `NC_000001.11:g.12722695_12722696del`. With `5prime` it moves five bases to the left and `hgvs_g` is `NC_000001.11:g.12722683_12722684del`. Submitting either result again in its own direction gives `moved_by` zero.

For matching within an assembly, use the rightmost `allele_key`. Both placements above share `{"chrom":"1","pos":12722695,"ref":"TT","alt":""}`. The start is one-based for replaced bases. Insertions use the position of the left flanking base and an empty `ref`. Normalize padded VCF alleles before comparing keys. This command takes genomic HGVS or a VCF row such as `chr7|140753336|A|T`.

## List transcript versions

```sh
hgvs --json transcripts 'NC_000001.11:g.2000000C>T'
hgvs transcripts 'NC_000001.11:g.2577208A>T' --assembly GRCh38
```

The [overlap example](../conformance/transcripts/overlap.json) lists both CFAP74 versions in service order. Read `names` just as you would in an annotation record. Here the service returns every name field except `protein`, `consequence` and `so_terms`. Only `NM_001304360.2` is the default (`canonical: true`). Its `label` is `mane_select`. The second input shows a noncoding transcript on the opposite strand.

The service supplies the first applicable `label` in this order. Readers keep unfamiliar labels unchanged. Use `canonical` to tell whether a row is the default for its gene.

| Label | Meaning |
|---|---|
| `mane_select` | MANE Select |
| `mane_plus_clinical` | MANE Plus Clinical |
| `refseq_select` | NCBI’s RefSeq Select when MANE names no such transcript |
| `listed` | On a list supplied by a private service operator |

A completed search without an overlap returns `names: []`. A failed placement keeps its own `error` in place of `hgvs_c`. Where available, `location` gives the region, number and total. Each row identifies its `catalog`. The optional `mane_ensembl` identifies a partner transcript. The current catalog is RefSeq.

## Map coordinates

```sh
hgvs --json g-to-c 'NC_000007.14:g.140753336A>T'
hgvs g-to-c 'NC_000007.14:g.140753336A>T' --transcript NM_001374258.1
hgvs --json c-to-g 'NM_004333.6:c.1799T>A'
hgvs c-to-g 'NM_002186.2:c.27A>T' --in-par Y
```

The [forward example](../conformance/map/to-transcript.json) asks the service to choose a transcript and map the input in one request. Use `--transcript` to request an exact accession and version. In this example choosing `NM_001374258.1` changes the coding coordinate to `c.1919T>A`. The reply puts one transcript row beside `input` and `hgvs_g`. Read `hgvs_c` for both coding (`c.`) and [noncoding](../conformance/map/to-transcript-noncoding.json) (`n.`) names.

The [reverse example](../conformance/map/to-genome.json) returns `hgvs_g` and the allele key on the requested assembly. Throughout the API, `hgvs_g` holds genomic `g.` names and [mitochondrial](../conformance/normalize/mitochondrial.json) `m.` names (`allele_key.chrom` is `MT`). If a transcript maps to both sex chromosomes, use `--in-par X` or `--in-par Y` to disambiguate. Without an explicit choice the service can use a chromosome named in the input or return a refusal. The client never defaults to X.

Both commands use GRCh38 and request normalization by default. With `--no-normalize`, a service that cannot provide exact placement returns a refusal. In text mode each success prints its mapped HGVS description.

## Project a coding description to protein

```sh
hgvs --json c-to-p 'NM_004333.6:c.1799T>A'
hgvs c-to-p 'NM_004333.6:c.1799T>A' --one-letter --no-predicted
```

The [first result](../conformance/map/protein.json) includes `NP_004324.2:p.(Val600Glu)` on GRCh38. Use `--one-letter` for shorter amino acid names and `--no-predicted` to omit the parentheses. The two flags work independently. Together they give `NP_004324.2:p.V600E`.

Read `protein.prediction` to distinguish three successful outcomes. The name is in `protein.hgvs_p` and `location` gives the exon or intron when known. A `known` prediction includes a protein description, even for a synonymous change. An `unknown` prediction says that nobody can tell the effect from the sequence, and it still has a name with the versioned accession. A change at the first or second base of a splice site usually gives [`p.?`](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/). A donor that changes from GT to GC can still work. For `NM_004333.6:c.1860+2T>C` the consequence is `splice_donor` but the prediction is `absent`. A changed start codon gives `p.(Met1?)`, because [HGVS](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/) says that its effect is unknown and doesn't allow a name such as `p.(Met1Val)`. An `absent` prediction omits `hgvs_p` and prints the input followed by `no protein prediction` in text mode. An insertion or duplication exactly between an exon and its intron, such as `c.1860_1860+1insA` or `c.1860dup`, gives `p.?` too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site. For others inside an exon, close to its edge, the service names a protein. A name that you type on a transcript keeps its protein where the genome has another base there: on GRCh37, `hgvs annotate` gives `NM_000051.4:c.5947dup` the protein `p.(Ser1983LysfsTer6)`. An older service refuses that name. [How names are decided](decisions/how-are-names-decided-when-tools-disagree.md) says what happens when tools disagree. A single refusal leaves stdout empty and reports the error on stderr.

In `annotate` replies, each transcript row's `protein` carries a four-way `prediction` (`known`, `unknown`, `absent`, or `refused`) while the requested field path is `names.protein` or `names.protein.hgvs_p`. An `absent` protein omits `hgvs_p` and prints `no protein prediction` in text mode; a `refused` protein carries `error`, omits `hgvs_p`, and prints `protein refused: CODE: MESSAGE`, while keeping the transcript name and any other requested parts such as ClinVar in the reply.

A transcript row can also carry `consequence` and `so_terms`, with the same meaning as in a `c-to-p` reply. Ask for `names`, `names.consequence` or `names.so_terms`. JSON, tables and the packages show both for any of these that covers them. An annotated VCF shows them only when you name them, as in `--fields names.consequence,names.so_terms`, and text lines never do. A row has neither when the service doesn't send them. An empty `so_terms` list means the consequence has no matching Sequence Ontology term. In a table that is an empty cell beside a filled `consequence`. In an annotated VCF, `|` separates transcripts and `&` separates the terms of one transcript.

## Saved selections

Save this as `lab.toml`. The top-level `profile` sets the default. You can also put base `fields` above the profile tables. Field paths work individually or together, and a parent path such as `names` or `clinvar` selects everything under it, except the [conditions and submissions](#conditions-and-submissions) of a ClinVar record.

```toml
profile = "identifier"

[profiles.identifier]
fields = ["clinvar.records.variant_id"]

[profiles.protein]
fields = ["names.protein.hgvs_p"]

[profiles.germline]
fields = ["clinvar.records.classifications"]
```

```sh
hgvs --config lab.toml --profile protein annotate 'NM_004333.6:c.1799T>A'
hgvs --config lab.toml --profile protein annotate 'NM_004333.6:c.1799T>A' --fields clinvar
```

Only the resolved field list reaches the service. Command-line `--fields` overrides `HGVS_FIELDS`, then the active profile, then base settings. With no settings the default is `["names", "clinvar"]` with `--transcripts canonical`. One variant is then asked for without a list, so that its summary comes too.

Choose the file via `--config`, `HGVS_CONFIG` or `$XDG_CONFIG_HOME/hgvs/config.toml`, in that order. Discovery falls back to `~/.config/hgvs/config.toml` or `%APPDATA%\hgvs\config.toml` on Windows. Choose a profile via `--profile`, `HGVS_PROFILE` or the file default. An invalid flag value (such as an unknown `--profile`, `--transcripts` or `--fields` flag) fails before lookup with exit 2. An unreadable requested file or an invalid value in a configuration file or environment variable (such as `HGVS_PROFILE`) fails before lookup with exit 5.

For Rust, `ClientOptions::resolve` uses only the supplied file and arguments, and `ClientOptions::resolve_with_env` applies the same environment and discovery rules as the CLI except `HGVS_FORMAT`, which belongs to the command alone. See the [page about the Rust package](rust.md) for settings, options, batches, errors and cancellation.

## Rust SDK

```rust no_run
use hgvs_sh::{Client, Prediction};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;
    let projection = client.c_to_p("NM_004333.6:c.1799T>A")?;
    assert_eq!(projection.result.protein.prediction, Prediction::Known);
    assert_eq!(
        projection.result.protein.hgvs_p.as_deref(),
        Some("NP_004324.2:p.(Val600Glu)")
    );
    Ok(())
}
```

See the [page about the Rust package](rust.md) for installation from a checkout and examples of every operation, option builder, batch stream, error accessor, settings file and cancellation flag.

## One-call annotation and ClinVar records

```sh
hgvs --json --config lab.toml --profile germline annotate 'NC_000001.11:g.942934G>T'
hgvs --json annotate 'chr7|140753336|A|T' --transcripts all --fields names,clinvar
```

By default `annotate` asks for `transcripts: "canonical"`, and for `fields: ["names", "clinvar"]` if there are several variants. For one it leaves `fields` out, and the service adds what the variant is [at a glance](#at-a-glance). Ask for `names.mane_ensembl` or its parent `names` to include the versioned Ensembl accession when the transcript has a MANE partner. Read `clinvar.records` in ascending VariationID order. Each record carries `variant_id` and, when selected, `classifications` entries with `kind`, `text` (or `null` when missing), and optional `review_status`.

**A tumor tier is about one use:** diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, or for a poorer outlook. So the text says it beside the tier, as in `for resistance to a drug (1)`, with the number of submissions, and then every other tier that a submission gives. Uses and tiers are never added up. The table has the same text in `clinvar.records.classifications.statements`, and JSON has ClinVar's own words in `statements`. If the service doesn't say, the tier stands alone. That doesn't mean that it isn't about a drug.

### At a glance

One variant starts with a line for each kind of evidence, as on its web page: the name, what the line is about, the finding, warnings, the rest, the source, and the command that opens it. Every line keeps these columns, so an empty one stays empty. `nothing_found` and `not_held` have a column for each text. An address that leads to another gene or to the other genome build is in `--json`, in `other_genes` and `other_build`.

Name `summary` in `--fields` to get these lines for a list, or alone. With `--transcripts all` they come only when you name it. `--json` has them in `summary`, `nothing_found` and `not_held`. The words in `about` are open: a new source brings a new one. A table has no place for them, so `--tsv` and `--out-format vcf` leave them out and refuse `summary`. An older service doesn't send them, and then the answer starts as before with ClinVar's month.

`hgvs_g` and `address` can be asked for alone too, for the variant's place on the genome and the path of its page.

### Conditions and submissions

Two lists say what stands behind a classification. Name each one you want, because `clinvar` leaves them out: one variant can have hundreds of submissions.

```sh
hgvs --json annotate 'NC_000005.10:g.1295113G>T' \
  --fields clinvar.records.conditions,clinvar.records.submissions
```

- **`conditions`:** the conditions that ClinVar lists for the variant. Each has its RCV `accession`, its `names`, and the `kinds` of classification it has there, such as `germline` or `somatic_clinical_impact`.
- **`submissions`:** what each submitter told ClinVar: the `submitter` (`null` when ClinVar gives none), their own `classifications`, the `origins` of the alleles they saw, and their `conditions`.

An empty list means that ClinVar gives none. A submission's `conditions` are `null` when the service can't tell them from what the submitter saw in its patients. Text output and `--json` show both lists, and the packages return them as typed values. A table or an annotated VCF has no place for them, so `--tsv` and `--out-format vcf` refuse these two fields.

### How common a variant is

`gnomad` says what [gnomAD](https://gnomad.broadinstitute.org/) counted in the exomes it read. It comes only when you name it.

```sh
hgvs --json annotate 'NC_000007.14:g.117559592_117559594del' --fields gnomad
hgvs --tsv annotate 'NC_000007.14:g.117559592_117559594del' --fields gnomad.status,gnomad.frequency,gnomad.homozygotes
```

`status` always comes, and says which of four answers this is:

| `status` | Meaning |
|---|---|
| `seen` | Somebody has the variant. |
| `zero` | gnomAD lists it, but no reading of it passed the checks. |
| `not_seen` | gnomAD checked this spot well in many people and saw it in none. |
| `not_covered` | gnomAD can't say, and `reason` says why. That doesn't make the variant rare. A variant that gnomAD lists can have this answer too, if nobody has it among very few people read. |

- **Counts:** `allele_count` of `allele_number` alleles have the variant, and `frequency` is that share. `homozygotes` are people with it on both copies. `hemizygotes` are people with a single X or Y who have it there. That count is missing on every other chromosome and in the ends that X and Y share, and `homozygotes` leaves those people out. An older service may not know `hemizygotes`. It then refuses `gnomad.hemizygotes`, but `gnomad` as a whole comes without the count and without a word.
- **`groups`** has the same counts for each group of people, and `highest` is the one with the highest frequency among those that gnomAD compares. gnomAD leaves out Finnish, Ashkenazi Jewish and remaining people, so the variant can be more common in one of those. The highest group may also be one in which few people were read. It is `null` when gnomAD names none.
- **`warnings`** are gnomAD's own doubts about the reading, such as `AC0`.

A table or an annotated VCF takes the single values, such as `gnomad.frequency`. It has no place for `gnomad.groups` and `gnomad.highest`, so `--tsv` and `--out-format vcf` refuse those two and `gnomad` as a whole. Read `gnomad.status` with `gnomad.frequency`. When supplied, the frequency is the measured share for `seen` and `0` for `zero`. For `not_seen` and `not_covered` it is always empty. A table with these fields always has that column, and an annotated VCF always has it as `HGVS_gnomad_status`. If gnomAD doubts a reading, the doubt comes along: in `warnings` of a table and `HGVS_warnings` of a VCF. A service without gnomAD for a genome build refuses the question. `hgvs info` lists what it has.

### Empty and missing values

| JSON | Meaning |
|---|---|
| `"classifications": []` | The record has no classification entries. |
| `"classifications": [{"kind":"germline","text":null}]` | The record has an entry with no description. |
| `"clinvar": {"status":"no_match"}` | No record classifies this change. |

### A position without its genome build

The same number is another place on GRCh37 than on GRCh38. `17|7577538|C|T` from an older paper is *TP53* R248Q on GRCh37. On GRCh38, which is what you get unless you say otherwise, it lies in another gene. If the bases fit both builds, `annotate` and `search` give the answer and say so first:

```text
17|7577538|C|T	note: Read on GRCh38. On GRCh37 the same number is TP53 c.743G>A.
```

- **Name the build and the note goes away:** write it behind the variant, as in `17|7577538|C|T|GRCh38`, or give `--assembly`. A build from a settings file or from `HGVS_ASSEMBLY` says nothing about this position, so the note stays.
- **In a paper's own spelling,** such as `17:7577538 C>T`, only `search` reads a position, with the same note. `annotate` refuses it and shows what to send.
- **JSON** has the other place in `same_number_on_other_build`, and `--tsv` has the sentence in the column `note`.
- **A VCF or a table** isn't noted row by row. Its header or its other rows say which build it is on, and [the command checks that](#a-file-on-the-other-genome-build).

When a DNA name has a protein beside it, `search`, `annotate` and `transcripts` print the service's explanation beside the input. In plain text, `normalize`, `validate`, `c-to-g`, `g-to-c` and `c-to-p` keep one line per answer on stdout. The explanation goes to stderr with the input number and name. For example, `NM_000518.5:c.118C>T (p.Gln40X)` gets “X was read as a stop.” JSON keeps the sentences in `read_as.said` and any unchecked names in `read_as.not_compared`. With `--tsv` they stand in the column `note`. The tables of the five commands for one name have that column since this version, as their last one, behind `error_message`. A script that finds its columns by their headers needs no change.

A second note is about a name. On a few genes one of the genomes has other bases than the transcript, as GRCh37 has in *RECQL4*. Then a paper can have another name for the same change, or the transcript gets no name at all. Text says so once for each variant, a table in `note` or `error_message`, JSON in `names[].note` or `names[].error` with the code `other_bases`, and `hgvs table` in `hgvs_note`. `g-to-c` gives it with its one name, because that name can lead to another place when you type it. `hgvs vcf` has it in `warnings`, and in a VCF in `HGVS_warnings`.

A number that belongs to another change is said first. `BRAF V600E rs121913529` has the number of *KRAS* changes, so the answer about *BRAF* begins with “ClinVar lists rs121913529 for …, not for this change.” If a protein name counts in an older way, as in `HBB c.20A>T p.E6V`, the note says how it counts and what it is called today. It repeats the old name only where the service says which one that is. In the text of `search` all notes stand above the line that says how the name was read. Several notes about one answer always come in the same order: what contradicts the question, what makes the answer doubtful, how the text was read, what was left out, and what else is known. A search with an rs number that several changes share has a note for each of them. A note on one transcript stands in the row of that transcript only.

### A change without a record of its own

ClinVar has some changes only together with others, or as a named haplotype. It then classifies the combination or the haplotype, and that says nothing certain about the change alone. So `status` stays `no_match`, and beside it stands `only_together`, with the other changes and the numbers of the records, or `as_haplotype`, with the haplotype's name and number. No output calls such a change just unknown:

| Output | *ALS2* c.3529G>T |
|---|---|
| Text | `ClinVar has this change only together with NM_020919.4:c.1821_1825dup, and no classification of its own. ClinVar record 208553 for this change, record 42138 for both together.` |
| Table | `Only together with others` in `clinvar.status`, or in the columns for ClinVar's classification if you chose the columns. The stars and IDs stay empty |
| VCF | `HGVS_clinvar_status=Only%20together%20with%20others`, which only such rows have |
| `hgvs table` | `Only together with others` in `clinvar_class`, and the whole sentence in `hgvs_note` |

For a haplotype the short words are as in `As the haplotype CYP2C19*10`. An older service doesn't send these fields, and then `no_match` can still mean such a change.

Sometimes ClinVar files a record as a haplotype although it holds this one change alone, as record 624577 for *RAG1* c.987del. Its classification counts for the change. Text says so beside the record, and `--tsv` in `note`. `hgvs table` and `hgvs vcf` say it beside the row or the allele.

In a VCF, [a filter knows these words too](#why-a-variant-has-no-classification).

### Warnings beside a result

For `NM_006218.4:c.3140A>G` (*PIK3CA* H1047R), the inherited classification is “Pathogenic”. With it the service can say “28 of 44 submissions: somatic, not inherited”. Read the two together. The count belongs to one ClinVar record. It says how many submissions filed under inherited disease reported findings from tumors alone.

`annotate` and `search` print the message beside the record and in the TSV `note`. In `gene` it goes with the inherited classification. In `hgvs table` it goes in `hgvs_note` and leaves the classification and its comparison alone. When the table gives just a protein change, each warning names the possible DNA change it belongs to. No classification is chosen.

For a name on a transcript, the command keeps the gene symbol and gives today's symbol if the service supplies one. A splice distance applies only to that transcript or DNA candidate. For example, on GRCh37 `NM_000157.4:c.1226A>G` has GBA (GBA1 today) and is two bases from a splice site. In plain text `g-to-c` puts these notes on stderr with the input number and name, and `--tsv` in the last column.

Ask for `names.gene_today`, `names.from_splice_site`, `clinvar.records.somatic_only` or `clinvar.listed_by_name` individually with `--fields`. In a VCF, explicitly selected INFO fields keep the classification separate from the warning. Behind a tumor tier `HGVS_clinvar_records_classifications` says what it is about, such as `for resistance to a drug (1)`, because the same tier can stand for a response. The TSV from `gene --all` keeps the original class in `clinvar.classifications` and the service's warning fields in `more`. In JSON the tumor warning holds `count`, `total` and `message`. A missing field gives no information, including when the service predates these fields.

In a VCF table, `--columns gene,consequence,clinvar,warnings` gives you the original values and the service's sentences separately. For example, you can still match `Pathogenic` exactly. Each line for the same allele carries the same warnings, each sentence once. A warning about a ClinVar record names it, and one that is true of only some of the transcripts shown names those. JSON Lines has `warnings` on each successfully looked-up ALT. A successful lookup with no warnings gives an empty string. A VCF from `--out-format vcf` has the same text as `HGVS_warnings`, only on rows where there is something to say, with `.` for an allele that has none. If you annotate such a file again and values from before stay in it, their warnings stay too. You can select `warnings` as a column only. Filter by the original values.

When your selected columns include ClinVar, gnomAD, gene or consequence and leave out warnings, stderr reports how many lines of your output have warnings in the replies and gives one example. This uses only the lookups already made.

### A name that ClinVar lists for another change

For some names, ClinVar's own record is about another change than the one that the name means. *COL18A1* `NM_001379500.1:c.2832A>C` is one. The name still gives its own change, and nobody can tell which of the two a paper means. So text says it above the classification:

`ClinVar lists NM_001379500.1:c.2832A>C for another change: NC_000021.9:g.45504529A>C. ClinVar record 340260 for that name: https://www.ncbi.nlm.nih.gov/clinvar/variation/340260/`

| Output | Where it stands |
|---|---|
| Table | The sentence in `note`. If the change has no record of its own, `clinvar.status` says `Name listed for another change` |
| JSON | `clinvar.listed_by_name`, beside `records` or `status`. Each entry has the record's `variant_id`, the `name`, and the `change` that ClinVar gives it |
| `hgvs table` | The sentence in `hgvs_note`. The row is `check`, and `clinvar_differs` is empty, if the row's own name is the one that ClinVar lists |

An entry with a `place` doesn't say that it's another change. It says why nobody can tell: ClinVar gives the record no place on the genome (`none`), no exact one (`not_exact`), one on the other build alone (`other_build`), one that the service can't compare (`not_compared`), or none that changes anything (`no_change`), as for a name ending in `=`. An older service doesn't send the field.

What ClinVar says is true of one month. Text has it above the names and records, as in `ClinVar May 2026`. A table has it in `releases`, and an annotated VCF in the header line `##HGVS_clinvar_release=2026_May`. If the service changes to another release during a run, the command names both months on stderr, also with `--quiet`.

The Rust SDK exposes `ClinVar::Records` with one `ClinVarRecord` per hit and `record.canonical()` for the unique canonical transcript row (or `None` when there is none or more than one gene has one). A refusal is a separate error. Plain text prints one line per name and one per ClinVar record, escaping control characters in descriptions. `--tsv` prints one row per name.

## Filter a VCF

```sh
hgvs vcf --filter 'pass and depth >= 20 and gq >= 30' sample.vcf.gz
hgvs vcf --filter 'gene = TP53 and consequence in (missense, nonsense)' sample.vcf.gz
hgvs vcf --filter 'genotype = hom and chromosome in (17, X)' --no-lookup --tsv sample.vcf.gz
hgvs vcf --filter 'gq >= 20 and rare' sample.vcf.gz
hgvs filter-fields
```

The first command looks up only the rows that pass the filter, and the service never hears about the others. The second also filters by what the lookup says: `gene`, `consequence`, `transcript`, `protein`, `clinvar`, `clinvar_tumor`, `clinvar_tumor_use`, `clinvar_stars`, `clinvar_tumor_stars`, `clinvar_id` and the fields for [how common a variant is](#rare-variants). The third contacts nobody. The fourth leaves out what is common. The last lists every field with its meaning and an example.

**Why is a variant missing?** Try `hgvs vcf sample.vcf.gz --filter 'pass and depth >= 20' --why 'chr7:140,753,336 A>T'`. You can also give a row number (starting at 1 after the header), a place like `7:140753336` or a gene like `BRAF`. Without a filter this checks whether the variant is in the file. A query with bases also finds the change when the file includes extra unchanged bases on either side. The answer gives the file’s position and bases. If there's no match, the answer names other variants within ten bases, including those at the same place.

A place gives every allele there in file order. A gene search looks up the variants in the file and shows the first ten matches and how many more there are. Only places, bases and the genome build go to the service. For a row or place, `--no-lookup` leaves conditions that need the service waiting. For a hidden allele, the answer gives each unmet condition and the value it tested. When the sample doesn't carry the allele, the text leaves out conditions that would need a look-up. JSON keeps them. A missing value is marked. A choice with `or` fails only if none of its alternatives succeeds.

With `--json` the answer has `asked`, `variants` and `near`. Both lists identify each allele by `row`, `chromosome`, `position`, `reference` and `alternate`. Each match has an `answer` (`listed`, `hidden` or `waiting`) and `conditions`, each with `text`, `value` and `why` (`fails`, `missing`, `lookup_failed` or `waits`). For a gene with more than ten matches or any unknown genes, standard error gives `more` (the number of extra matches) and `incomplete` (whether some genes are unknown). An empty `variants` means no known match. All four answers normally exit 0. If some lookups fail, `--why` and `--counts` print the available results, report how many lookups failed on standard error and exit 4. Counts can then be too low.

- **Compare** with `= != < <= > >=`, a range such as `position in 7668000..7688000` or a list such as `alt in (A, T)`. Upper and lower case are the same. Put text with spaces or other signs in double quotes, as in `alt = "<DEL>"`.
- **Join** conditions with `and`, `or`, `not` and brackets. `not` binds first, then `and`, then `or`. If a line mixes `and` with `or`, the summary shows how it was read.
- **One allele at a time.** A row stays when at least one alternate allele meets every condition. `matched` in the JSON lists those alleles, `HGVS_matched` marks them in a VCF, and a table has lines only for them. JSON and VCF keep the whole row, with its other alleles, and answer for the whole allele. In a table `matched` answers for its own line, `yes`, `no` or `unknown`: with `gene = BRCA2` a variant that also lies in another gene keeps that gene's line, marked `no`. A line without a transcript, or for a listed one that the variant doesn't reach, doesn't meet a condition on the gene or the transcript, and the other conditions count as usual. `genotype` belongs to one allele too: `ref` means that the sample has no copy of it. The filter can skip a lookup when the file alone rules an allele out. A condition on a gene, ClinVar or a frequency may need the lookup to rule it out. `--why BRAF` looks up genes across the file even with a quality filter.
- **What the summary counts.** `alleles_matched` are those that meet the filter, and `alleles_unknown` those that couldn't be judged, with `alleles_unknown_reasons`. `alleles_skipped_by_filter` are those that the file alone settled for the filter, on the rows it left out and on those it kept. `alleles_not_looked_up` are those that nobody could look up, such as `<DEL>`, and all that the filter kept when nothing is looked up. `alleles_not_carried` are those that the sample doesn't have. In a row all three have the status `not_looked_up`, and `reason` says which it is, so compare reasons and not statuses.
- **Only what the person carries.** Depth, quality and `pass` belong to a whole row, so they can't say which allele a person has. A filter that asks about anything looked up considers only the alleles that the sample carries, and the summary counts the others. Asking for `genotype = ref`, `genotype = missing` or `genotype = any` turns that off; another person's `any`, such as `father.genotype = any`, doesn't. In a file without genotypes every allele counts.
- **One transcript, one ClinVar record.** `gene = TP53 and consequence = missense` must hold on the same transcript. A filter looks at the transcripts that `--transcripts` asks for, which is the canonical one of each gene unless you say otherwise, and all of them for a gene that has none. A filter that names a `transcript` looks at every one, and the output still shows those that you asked for. ClinVar conditions must hold for the same record.
- **Find a ClinVar classification by its terms.** ClinVar joins several terms with `/` and `;`. `clinvar has "Pathogenic"` finds each text with that term, alone or with others, such as "Pathogenic/Likely pathogenic" and "Pathogenic; drug response". `clinvar has ("Pathogenic", "Likely pathogenic")` finds either. "Pathogenic, low penetrance" counts as Pathogenic too, and "Likely pathogenic, low penetrance" as Likely pathogenic. "Conflicting classifications of pathogenicity", "Established risk allele" and "Likely risk allele" are terms of their own, so asking for Pathogenic never finds them. A combination that ClinVar hasn't used yet is found by its terms. A variant with one pathogenic and one benign record is kept by `clinvar has "Pathogenic"` and by `not (clinvar has "Pathogenic")` as well, and `=` does the same: a filter asks about each record by itself, and one that fits is enough.
- **With `=` and `in`, ClinVar classifications match whole.** `clinvar = "Pathogenic"` finds neither "Conflicting classifications of pathogenicity" nor "Pathogenic/Likely pathogenic". The summary says how many rows were left out with a related one: one that combines the one you asked for with another, or one close to it. For `Pathogenic` those are `Likely pathogenic` and the conflicting one, and the benign side works the same way. For `Uncertain significance` it is the conflicting one. It names each with its count, from pathogenic to benign, so that you can add it to the filter, and says for how many `has` is enough. The order of the parts doesn't matter, and `Likely_pathogenic`, as ClinVar's VCF writes it, works too. Put each classification of a list in its own quotes. A term that ClinVar doesn't use is refused, and `hgvs filter-fields` lists those it does.
- **A tumor tier is about one use:** diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, so ask for the use too: `clinvar_tumor_use = "response to a drug"`. With `--fields clinvar.records.classifications.text` the use comes along in every format. The three kinds `diagnosis`, `outlook` and `therapy` find every use of their kind, also one with a word that is new in ClinVar. The field covers the tier in `clinvar_tumor` and no lower one, and finds any of a tier's uses. Without a tier it is missing. If the service doesn't say, it is unknown, and such a row isn't kept.
- **To leave out resistance, look at each record.** `not clinvar_tumor_use = resistance` keeps a variant if another of its ClinVar records has no such use.
- **ClinVar stars go with one classification.** `clinvar_stars` are those of `clinvar`, the inherited one, and `clinvar_tumor_stars` those of `clinvar_tumor`. A filter or `--columns` that names `clinvar_tumor` and `clinvar_stars` is refused, because it most likely means the other stars. Name `clinvar` or `clinvar_tumor_stars` as well if it doesn't. A plain `clinvar_tumor = missing` beside `clinvar_stars` is fine, because such a variant has no tumor stars. `clinvar_tumor != missing` isn't. When a record has both a somatic clinical impact and an oncogenicity classification, the filter and the sort use the higher number of stars. So `clinvar_tumor = "Oncogenic" and clinvar_tumor_stars >= 2` may hold because of the clinical impact one. A table with `--columns` shows both.
- **Gene symbols.** On a transcript that the service labels `GBA` with the current symbol `GBA1`, both `gene = GBA` and `gene = GBA1` find the change. The gene column still shows `GBA`. The same two names work with `--why`.
- **A name that no lookup found.** If nothing looked up lies in a gene or on a transcript that the filter names, the summary names it, as `genes_not_found` and `transcripts_not_found` in the JSON one. It may be misspelled, or have no variant among those looked up. If any lookup was refused or failed, the summary says that the name may be there. The client has no list of genes, so it can't tell which.
- **Consequences.** A filter matches the main effect and every Sequence Ontology term the service reports on that transcript. A missense change near a splice site can match both `consequence = missense` and `consequence = splice_region`. The effect column and counts still use the main effect. Use `stop_retained_variant` for a stop that stays a stop when the service reports `SO:0001567`. Likewise, `protein_altering_variant` matches the explicit term `SO:0001818`. `missense_variant` and `SO:0001583` are `missense`, and `stop_gained` is `nonsense`. A name that covers several words, such as `splice_site_variant`, is refused with those words. `consequence = unknown` finds variants whose lookup was refused, failed or skipped (distinct from `consequence = missing` where the service returned none); a variant can match `consequence = missense` and `consequence = unknown` at once when one transcript has an answer and another failed, and this `unknown` is a real match, unlike a variant the filter couldn't judge (`alleles_unknown`).
- **A missing value is neither yes nor no.** An allele that couldn't be judged is no match. A table leaves it out, also beside a match in the same row, and a row without any match is left out whole. The summary says how many there are and why, also with `--quiet`. `--keep-unknown` keeps them all, and `matched` tells them apart. Without it the count can be an upper limit, because an allele that can no longer match isn't looked up, although the lookup might have ruled it out. The summary says so then. To look for the gaps, ask for `depth = missing`. A dot in the ID column is an answer: the variant has no ID. So is a variant that ClinVar doesn't list, which `not clinvar = "Benign"` keeps and `clinvar = missing` finds. One that ClinVar has [only in another record](#a-change-without-a-record-of-its-own) counts the same way, because it has no classification of its own. The summary counts the rows that a filter leaves out for that, also with `--quiet`, and in JSON as `clinvar_elsewhere`. A lookup that is refused or fails is unknown.
- **A row that can't be read stops the run,** and the message names it, so a script never goes on with half a file. The [package for web pages](../crates/hgvs-vcf-web/README.md) counts such rows, lists them and opens the rest, because a person sees that they are there.
- **Several samples.** When the filter reads a depth or a genotype and the file has more than one sample, name one with `--sample`, or say [who is who](#families-and-tumors). A filter that only looks things up runs without one, and the summary says that a match may belong to any of them.

### Why a variant has no classification

`clinvar = missing` finds every variant that ClinVar has no classification of its own for. These words split that into its reasons. Put each in quotes. `clinvar_tumor` has the same ones for its own classification.

| Word | What it finds |
|---|---|
| `No record` | ClinVar has no record of the change |
| `Only together with others`, `As the haplotype` | [ClinVar classifies the combination or the haplotype](#a-change-without-a-record-of-its-own), and not the change. A table adds the haplotype's name, and the filter's word has none |
| `Name listed for another change`, `Name listed on the other build`, `Name listed, not compared`, `Name listed`, `Listed without a place`, `Listed without an exact place` | [ClinVar lists a name of the change in another record](#a-name-that-clinvar-lists-for-another-change) |
| `None found` | No record was found, and the service can't tell whether ClinVar has the change in another one. Its `info` then has no `clinvar_combinations: true` |
| `No classification` | ClinVar has a record of the change, without a classification of this kind. For `clinvar` it can be one with a tumor classification only |

- **They work as a classification does,** with `=`, `!=`, `in`, `has` and `not`, also beside one, as in `clinvar in ("Pathogenic", "No record")`.
- **"None found" is never "No record".** With such a service, whether a variant has no record, or one under another name, is unknown. So a filter that asks for that doesn't keep the variant, and the summary counts it among those that couldn't be judged.
- **They look at all records of a variant together,** as a cell of a table does. `missing` looks at each record by itself, so it also finds a variant with two records if one of them has no classification.
- **A lookup that was refused or failed has none of them.** It stays unknown.

### Families and tumors

```sh
hgvs vcf --ped family.ped --filter 'genotype = het and father.genotype = ref and father.gq >= 20' family.vcf.gz
hgvs vcf --child KID --father DAD --columns id,genotype,father.genotype,father.alt_reads --tsv family.vcf.gz
hgvs vcf --tumor T1 --normal N1 --filter 'alt_reads >= 10 and normal.alt_reads = 0 and normal.depth >= 20' pair.vcf.gz
```

Put `child`, `father`, `mother`, `tumor` or `normal` and a dot in front of `depth`, `gq`, `genotype`, `allele_fraction`, `caller_fraction` or `alt_reads` for that person's value. Without a name in front it is the child's or the tumor's, or that of `--sample` if you give one. In a file with a child and a tumor, the counts beside the tumor's circles read the tumor's even if `--sample` names the child.

- **You say who is who,** with `--child`, `--father` and `--mother`, with `--tumor` and `--normal`, or with a [PED file](https://www.cog-genomics.org/plink/1.9/formats#fam). One parent is enough. If you don't, the file's header may: `##PEDIGREE` names a child's parents, and Mutect2 writes `##tumor_sample` and `##normal_sample`. The summary names each person whose values were read, and who said so. With `--quiet` it still names those whom only the header gives.
- **Nothing is guessed.** The order of the samples decides nothing, and neither does a name such as TUMOR. If nobody says who the father is, a filter that names him stops, and the message lists the options to add and the file's samples. The header doesn't choose either if it gives some sample of the file no role. Merged files keep the header lines of the first one, and renamed samples keep their old names there.
- **Options, PED file and header must agree.** If two of them name different fathers, or a father is female in the PED file, the command stops and shows both sides. A line of a PED file needs all six columns. Without the family's, everybody would get the place of another. So if it's missing, put one in front, and only if the last is missing, add a 0 at the end. A name in the header that the file doesn't have contradicts nothing.
- **The same reads give the same share, whoever counted them.** `allele_fraction` is the reads that show the variant, out of all that show the reference or a variant of the same row. `alt_reads` is their number. Both read the counts of Mutect2, DRAGEN, VarDict, Strelka2 and VarScan2, each from its own fields. For Strelka2 that is the first number of each pair, [as its guide says](https://github.com/Illumina/strelka/blob/v2.9.x/docs/userGuide/README.md). It writes no genotype, so `genotype` is missing there.
- **The caller's own share is `caller_fraction`,** from `AF`, `VAF` or `FREQ`. It can differ. Mutect2's is an estimate: 0.258 for 15 of 60 reads, and 0.016 for none of 60. VarDict divides by all reads at the place, also those that show neither the reference nor the variant. If a file has no count of reads, `allele_fraction` is the caller's share, and the summary says for how many alleles the filter's answer hangs on it. In long insertions and deletions some reads show neither side clearly and count for none, so a caller can find and pass one without any counted read. Its `allele_fraction` is then 0.
- **The caller's decision is `caller_somatic`.** Use `caller_somatic` for a change the program passed as somatic, `not caller_somatic` for a filtered or non-somatic call and `caller_somatic = missing` when the file cannot say. A table shows true, false or a blank. The summary names the fields or says why the header cannot settle it. Giving sample names yourself cannot establish how the caller ran.
- **A filter by share never loses such a variant without a word.** The summary says how many of them the filter left out, how many it may have left out because a lookup wasn't made, in whose sample, and how to list them with `--left-out-by-share`. In JSON this is `share_not_counted`, with `alleles` (definite), `maybe` (provisional) and `samples`. A sample is named if opening its share beside some set of the other doubtful shares changes the answer. With `--left-out-by-share` the provisional ones are looked up and the list is exact. `share_from_the_caller` counts the alleles without a count of reads where the filter's answer depends (`alleles`) or may depend (`maybe`) on the caller's share, with the same `samples` rule.
- **A file without `DP`,** such as one of the older MuTect2 from GATK 3, gets its `depth` from the reads for the reference and the variants. An explicit `DP=.` stays missing. A file with no read information keeps its genotypes.
- **A missing reading stays unknown.** hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros. Even one positive entry beside a dot keeps the call, though the list cannot give a total or a share. `father.genotype = ref` doesn't hold where the father has no genotype, and `not father.genotype = het` doesn't either. `--keep-unknown` shows them.
- **A header that names people changes nothing** for a question that reads no sample's values, or that comes with `--sample` and no name in front of a field.

#### What the caller passed as somatic

`caller_somatic` needs one recognized caller and a pair of samples. All five require `PASS` in FILTER. A dot leaves the decision missing. A tumor alone, a merged header with different callers or a missing declaration also gives missing, even on a filtered row.

| Caller | Evidence in the header | What else a passing change needs |
|---|---|---|
| Mutect2 | `tumor_sample` and `normal_sample` identify the two columns, or GATK 3 declares both roles in `SAMPLE` records | If present, `AS_FilterStatus` must say `SITE` for this alternate. Without it, a row with several alternates is unclear. |
| DRAGEN | `DRAGENVersion` with `ID=dragen`, somatic quality `SQ` in FORMAT and two samples | Nothing else |
| Strelka2 | Somatic output declares `SOMATIC` in INFO | The `SOMATIC` flag |
| VarDict | Paired output declares `STATUS` in INFO | `StrongSomatic` or `LikelySomatic` |
| VarScan2 | Paired output declares `SS` in INFO | `SS=2`. The caller marks `SS=5` as unknown. |

If `##filtering_status` warns that Mutect2 calls are unfiltered, `caller_somatic` is missing for the whole file. `VariantFiltration` can write `PASS` while leaving that warning in place. Run `FilterMutectCalls` on the Mutect2 output. Without a status line, the rules in the table still apply. GATK 3's MuTect2 filters its own calls.

Selecting, trimming or merging filtered calls can drop `##source=Mutect2`. The reader also recognizes Mutect2 from `##source=FilterMutectCalls` or the full `##filtering_status` sentence that FilterMutectCalls writes. An unfamiliar source, `HaplotypeCaller` or `DRAGEN_SV` leaves the decision missing.

If `MergeVcfs` takes a filtered file first and an unfiltered file second, the merged header can hide the second file's warning and a later `PASS` can count as somatic.

A missing decision field on a passing row gives missing. To ask about the reads themselves, use a condition such as `normal.alt_reads = 0`. For ClinVar's classification, use `clinvar_tumor`.

#### What a child has from its parents

```sh
hgvs vcf --ped family.ped --filter 'new_in_child and well_read' family.vcf.gz
hgvs vcf --ped family.ped --filter 'both_copies and well_read and gnomad_max_af < 0.01' family.vcf.gz
hgvs vcf --ped family.ped --filter 'x_from_mother and well_read' family.vcf.gz
hgvs vcf --ped family.ped --filter 'pass and two_hits' --json family.vcf.gz
```

| Word | Yes when |
|---|---|
| `new_in_child` | The child has it, on one copy or two, and no parent who could pass it on does |
| `both_copies` | The child has two copies, and each parent has one |
| `x_from_mother` | A boy has it on X, his mother has one copy and his father none |
| `two_hits` | The child has two different changes in one gene on opposite copies |
| `well_read` | The readings of the three are good |

- **`two_hits` needs gene names from the service.** Only the changes and their coordinates leave the computer. Both alleles must be on the same chromosome, share at least one gene and pass the rest of the filter. Every overlapping gene in the selected transcripts counts, even when another gene comes first. A gene the service lists without a default transcript also counts. Use `two_hits` alone or with `and`. Two different changes in one row, such as `1/2`, are on two copies, so they make a pair whatever the parents have. `*`, `<*>` and `<NON_REF>` are no changes of their own. In different rows, one change from each parent can make a pair, and two from the same parent cannot. Neither can a change that a parent has on both copies, or that the child has on both (`1/1`). When the origin is unclear, the child's phased genotypes can show opposite copies within the same phase set (`PS`). Phased genotypes without `PS` leave it unknown.
- **Find the other change.** In JSON, each matching alternate allele has a `partners` list. Each partner gives the original data `row`, starting at one, and its `change` as chromosome, position, REF and ALT separated by vertical bars. If either change overlaps several genes, `gene` names one they share. Each partner appears once even if they share several genes. Two alternate alleles on one row can be partners.
- **Count alleles.** With `--counts --filter 'pass and two_hits'`, one pair contributes two to `two_hits.count`. A missing gene leaves the allele undecided. Read `two_hits.unknown` for the number undecided and use `--keep-unknown` with the original filter to see them alongside matches. With `two_hits`, only `whole` and `total` keep their filters because another condition would retest both partners.
- **`well_read` is worth adding.** Most variants that look new in a child are new only because a parent was read badly. Nothing is left out unless you ask, but the summary says how many rows aren't well read. Most of its limits are those of [slivar](https://github.com/brentp/slivar/blob/master/js/slivar-functions.js), and some are ours:

  | What it asks for | From |
  |---|---|
  | A quality of 20 and a depth of 6 from all three, whatever else the filter asks. Only the mother isn't asked on Y, because she has none | slivar |
  | On a single X a quality of 10, from a boy and from a father | slivar |
  | The same on Y | Ours. In somebody who has the variant, a low quality there mostly doubts between one copy and two, and both say the same |
  | On a single X or Y a depth of 3 for a man called without the variant | Ours, see below. slivar asks for 6 |
  | 20 to 80% of the reads where a person has one of two copies | slivar |
  | More than 75% on a boy's X, or more than 30% if his mother doesn't have it. A new variant can be in a part of his cells only | slivar |
  | The same on Y, and more than 75% on a father's X | Ours |
  | At most one read of the variant in all those called without it together | slivar, for the parents. It also refuses a parent with 2% of such reads, so one in 30. We don't, because one read can't tell an error from a variant |
  | Nothing about the share where somebody has two copies | Ours. slivar asks for more than 98%, so it refuses 29 of 30. The quality says already whether the two copies are sure |

  **Why 3 reads:** where a man is called without a variant on his only X, the depth in a joint file of GATK isn't that of the place. [GATK writes the smallest depth of a whole block](https://github.com/broadinstitute/gatk/blob/master/src/main/java/org/broadinstitute/hellbender/tools/walkers/GenotypeGVCFsEngine.java) ("move MIN_DP to DP"), and by default [a block goes on as long as the quality stays at 99](https://github.com/broadinstitute/gatk/blob/master/src/main/java/org/broadinstitute/hellbender/tools/walkers/haplotypecaller/HaplotypeCallerArgumentCollection.java). In the 1000 Genomes files 3 reads on a single X nearly always have that quality, and 2 hardly ever. In three of their families a limit of 6 would hide 922 of 4,365 variants that a boy has from his mother, and one of 3 hides a single one. Daughters show that 3 is enough, because each has her father's only X. If he is called without a variant and she has two copies of it, one of the two calls is wrong. Among all 292 daughters in those files that is so at 0.11% of the places where he has 3 to 5 reads, at 0.08% where he has 6 or more, and at 14% below 3.
- **All three people are needed,** and the child's sex for X and Y. The PED file gives it, or `--sex`.
- **X, Y and MT follow their own rules.** A boy has his X from his mother and his Y from his father, and everybody has MT from the mother. The ends that X and Y share count as an ordinary chromosome, with a copy from each parent, whether the file has them on X or on Y: the reference took [those of Y from X](https://hgdownload.soe.ucsc.edu/gbdb/hg38/html/description.html), base for base. They lie elsewhere on GRCh37 and GRCh38, so add `--assembly` if the file's header names none. If it names another build, such as T2T, the command doesn't know its ends, so on X and Y only what holds either way has an answer.
- **What can't be known is unknown.** That is so if a genotype that decides is missing or half called. `--keep-unknown` shows them too, and `new_in_child = missing` shows them alone.
- **Two new copies are new as well.** Neither parent has any, so a no would be false. On autosomes, `new_in_child and genotype = het` asks for one copy only, as GATK and slivar do; it leaves out a boy's single copy on X or Y and a homoplasmic call on MT, which read as `hom`.
- **The words assume healthy parents.** If the PED file marks one as affected, the summary gives you the filter for a variant from that parent.
- **The summary counts the places where the child's genotype can't come from these parents.** A few are reading errors, and every family has some. Many mean that a sample was swapped or a parent is another one. The summary says so if they are more than one in 20 and at least five. Otherwise, under 25 places, it says that nobody can tell, because a stranger can pass for a parent there. In a file with one gene or a small stretch that is so with more places too, because neighbors are inherited together. The rule is that of [`bcftools +mendelian2`](https://github.com/samtools/bcftools/blob/develop/plugins/mendelian2.c), except in these cases. On `chrM` of GRCh38 it applies the rule for two parents, and here only the mother counts. A mixed genotype on MT isn't an error by itself here. The ends of Y count for both parents here, and there for the father alone. Here the same checks on DP and AD apply as for a genotype filter, and a boy's X or Y isn't checked if the parent he has it from has no genotype. A genotype with one copy where two are expected, such as `1`, counts as two of the same here.

### Rare variants

These fields come from gnomAD's exomes. All are numbers to filter and sort by, except `rare`, `gnomad`, `gnomad_max_group` and `gnomad_any_group`.

| Field | Meaning |
|---|---|
| `rare` | Short for `gnomad_max_af < 0.01 or gnomad_max_an < 2000`, and unknown where neither is true and either is missing or unknown. Leaves out Finnish, Ashkenazi Jewish and remaining people; `gnomad_left_out_af` has theirs |
| `gnomad` | `seen`, `zero`, `not_seen` or `not_covered`, as [above](#how-common-a-variant-is) |
| `gnomad_any_group_af` | Highest frequency from 0 to 1 across all nine groups, including those left out of `rare`. Only groups with at least 2,000 alleles count. Missing if none that large gives a frequency, even for `zero`. Always 0 for `not_seen` |
| `gnomad_any_group` | Group giving that frequency. A tie favors a group that `rare` counts, then the one with more alleles. Missing when the number is zero or missing |
| `gnomad_max_af` | The highest frequency among the groups with at least 2,000 alleles, or among the smaller ones if no group that large has a frequency. Then it is missing, not 0, if nobody in the smaller ones has the variant |
| `gnomad_max_group`, `gnomad_max_an` | That group, and the alleles read in it. Missing if none of the groups has the variant |
| `gnomad_af`, `gnomad_hom` | The frequency in everybody, and the people with two copies |
| `gnomad_hemi` | The people with a single X or Y who have the variant there |
| `gnomad_left_out_af` | The highest frequency among Finnish, Ashkenazi Jewish and remaining people, whom gnomAD leaves out of its highest |

- **`gnomad_max_af` can differ from gnomAD's site,** which may name a group of a few people. 2,000 alleles is [ClinGen's](https://pmc.ncbi.nlm.nih.gov/articles/PMC6188666/) limit. With `or gnomad_max_an < 2000` (or `rare`), a filter also keeps a variant whose compared groups are all smaller when one of them reports a positive frequency, because nobody can say that it is common.
- **A variant that gnomAD saw in nobody counts as 0** if it read enough people. So `gnomad_max_af < 0.01` (and `rare`) keeps `not_seen`, and keeps `zero` when a compared group has at least 2,000 alleles with a reported frequency (otherwise `gnomad_max_af` is missing).
- **Where gnomAD can't say, there is no number.** That is so for `not_covered`. `gnomad_max_af` is also missing for a variant that gnomAD saw only in groups that it doesn't compare, when it read hardly anyone in the others. A condition on a missing number can't be decided, so the filter leaves the variant out.
- **The summary counts what is left out for that reason,** says why, and has the filter that shows it, such as `gq >= 20 and gnomad_max_af = missing`. The note counts mitochondrial alleles and their rows separately. In the JSON one this is `gnomad_cannot_say`. If no short filter finds only those, it says that its filter finds others too, and `filter_finds_others` is true. `--keep-unknown` shows them too.
- **The summary says how many of the alleles looked up had each answer,** as `alleles_in_gnomad` in the JSON one. It has a line of its own for those that gnomAD never saw.
- **`gnomad_hemi` is missing for most variants,** because only X and Y have such people. `gnomad_hemi < 5 or gnomad_hemi = missing` keeps the others. A service that doesn't know this count refuses the question.
- **JSON rows show `gnomad`** when the filter or the sort names it, unless you choose the parts yourself with `--fields`.
- **A service without gnomAD for the file's build stops the command,** with the reason. An empty result never means that.

With `-o FILE` the output goes to a file, as block gzip if the name ends in `.gz` or `.bgz`, so that `tabix` and `bcftools` can read it. The file appears once it is whole. A run that stops early leaves none, and says so.

A wrong filter stops the command before it opens the file, and the message points at the word.

### A file on the other genome build

The same position is another place on GRCh37 than on GRCh38, and a base fits there by chance in about one of four cases. So a file on the wrong build gives answers that look right, and a filter that finds nothing. The command counts the variants that don't fit the build you ask for but fit the other one, and says so on stderr, also with `--quiet`:

```text
15 of 20 variants don't fit GRCh38 but fit GRCh37. If this file is on GRCh37, the other answers may be about other places. Add --assembly GRCh37.
```

- **The exit code is 1** when at least three variants don't fit the build you ask for and they are a quarter or more of those looked up, whatever the reason. The rows are written all the same, but don't take them for a result. **With fewer you get the sentence and exit code 0,** because a right file can have an odd row. So read stderr when you look up only a handful.
- **The build is never changed for you.** The sentence names the option that helps: `--assembly`, or `--force-assembly` when the header names the wrong build.
- **`--force-assembly GRCh37`** reads the positions as GRCh37, whatever the header says. Use it only if you know that the header is wrong. `--assembly` stops at a header that contradicts it. A VCF that you save after `--force-assembly` keeps its header and gets a line, `##HGVS_read_as`, that says how it was read. The command goes by that line when it opens the file again.
- **Bases can be wrong for another reason.** If more than one in ten of them don't fit the other build either, the command says that instead: "15 of 20 variants don't fit GRCh38, and 11 of them don't fit GRCh37 either. Check whether the bases are from the gene's other strand, or REF and ALT are swapped." If most of them do fit the other build, it names both possibilities.
- **As JSON,** the summary has `other_assembly`: the build that fits, the counts, `likely` if at least five don't fit and the whole file seems to be on that build, the sentence as `note` and the option as `add`. For wrong bases it has `wrong_bases` in its place. A row with several alleles counts once, and as wrong if one of them is.
- **A list** of variants says the same, and exits 1 in the same cases. A single refused variant says "It fits GRCh37." in its message. When the service names a matching build, `hgvs validate --check-ref` says which one fits, perhaps by chance, and shows the matching name if supplied.
- **A service that holds one build** can't tell, so nothing is said about the other. The command still says how many variants don't have the reference's bases, with the same exit code.

## Look at a VCF or a table in the terminal

```sh
hgvs view
hgvs view family.vcf.gz
hgvs view --lookup family.vcf.gz
hgvs view --ped family.ped family.vcf.gz
hgvs view supplement.xlsx
```

`hgvs view` lists the folders, VCF files and tables where you are, or in the folder you name. Under the list it says who is in the marked file, by its header, and on which genome build. Enter opens a file, and Enter on a row shows everything that the file says about that variant: each person's genotype and reads, and the line itself. Esc leads back, `/` narrows a folder to the names with some letters or finds a row, place or gene in a file, `?` lists the keys that work on the screen where you are, and `q` quits.

**Find a variant.** Press `/` and type a row number, a place such as `7:140753336` or `chr7:140,753,336 A>T`, or a gene such as `BRAF`. A gene search uses only the look-ups already here. Enter goes to the variant or tells you why it isn't listed. If there are several answers, choose one with ↑ or ↓. If a filter hides it, Enter takes out the unmet conditions and goes to the variant. Esc restores the old filter and marked row. If a look-up is still due, Enter checks again. If the file lacks the variant, the viewer names others within ten bases.

In a file, `f` starts a filter in the words of `hgvs vcf --filter`. What can come next stands below, with the values that the file has and how many variants have each, so you can type it, choose it, or both. The table follows while you write. A mistake is underlined and explained, and the last filter that worked stays. `f` again lists each condition to take out, and `x` clears them all or brings them back. The left and right arrows move from column to column, and `o` sorts by the underlined one: up, down, then as in the file. `c` shows, hides and moves columns. `y` shows the `hgvs vcf` command that finds the same rows, and can copy it to your terminal’s clipboard, including paths and sample choices, even over SSH.

The first rows are there at once, however large the file is, and the title counts on while the rest is read. The values are those that `hgvs vcf` writes, in the words of the website's viewer. If the header doesn't say who is a child, a parent or a tumor, the table has the first person and each opened row has them all.

**A family, or a tumor and its normal.** `w` says who is who: child, father, mother and whether the child is a girl or a boy, or tumor and normal. What the header or a PED file beside the VCF says is filled in already, and nothing is guessed from names. If the PED file changes later, the table keeps to what it said when you chose it, a line tells you, and `w` reads it again. At the start, `--ped`, `--child` and the other options of `hgvs vcf` say the same. Then three circles, or two, stand over the table with the number of variants in each part. In a file with several samples and known roles, Enter on a variant shows “Who has it” first.

- **Choose a part** with its number, `1` to `9`, and the table shows only that. The same number again, or Esc, shows everybody again and leads back to the row where you were. What nobody can settle and what none of them carries can be chosen too. The numbers work while the parts or the questions are on the screen, and Tab leads there.
- **Questions and charts.** Tab leads to the lists beside the circles, and the arrows go through them. A family's questions are what is new in the child, what comes from both parents, what a boy has on his X from his mother, and two hits in one gene. Under each stands how many answers were read badly and how many are unclear. The charts have the share of reads and the effect of what the child or the tumor carries, and each bar filters like a part.
- **Beside a filter,** the parts count what the filter leaves. Two hits and effects need look-ups. Within `two_hits` nothing else can be chosen, because both hits have to stay in the table.
- **Counts** come while the file is read, with "so far" beside them. `v` hides the circles and shows them again. In a window under 80 by 24, `v` shows the parts as a list.

`l` looks variants up. It first says what is sent and to which address, and asks. Until you press `y` nothing is sent, and `--lookup` says yes at the start. The service then gets the chromosome, position, bases and genome build of variants, and never names, genotypes or notes. A yes holds for every file until you quit. The address, the key and the other settings are those of `hgvs vcf`. If a file doesn't name its build, `l` asks for it.

- **Columns.** Gene, Change, ClinVar and Highest frequency fill in for the rows on the screen and some above and below, and first for those on the screen. The frequency is `gnomad_any_group_af`, the highest of any group with at least 2,000 alleles. A star marks a highest frequency among Finnish, Ashkenazi Jewish or ungrouped people, whom `rare` leaves out. A line under the table says so, and in a small window it gives way to a message. "Looking up…" is on its way, "No answer" means that the service failed, "Refused" that it doesn't take the variant, and "Can’t be looked up" that it isn't one that can be sent, such as `<DEL>`.
- **An opened row** has ClinVar's record, gnomAD's numbers for each group, the names and the other transcripts above what the file says. It explains “Not seen” (gnomAD checked this spot well in many people and saw it in none) and “Zero copies” (gnomAD lists the change, but no reading of it passed the checks).
- **Filters and sorting** by those values, with `rare` and `two_hits`, need answers for more than the screen. More than 200 variants start only after Enter, which stands with their number and the likely time. Esc stops them, and the answers so far stay.
- **Without an answer** the file stays readable. One line says why, and `l` asks again. Nothing is asked again by itself.

**Notes.** `n` writes a note on the marked or opened variant, in one line. Enter keeps it, Esc leaves what was there, and an empty line takes the note out. A dot stands before a row with a note, and the note itself under the table while the row is marked. A file that somebody saved with notes shows them too, and so does the website. `N` lists only the rows with a note. Notes stay with their variant whatever you filter, sort or look up.

**Save a file.** Your notes are only in this window until you save, and the file that you opened is never changed. `s` asks four things and has an answer ready for each: which rows (those of the filter, all of them, only those with a note, or the notes alone as CSV), as what (VCF, packed VCF, TSV, CSV or Excel), with or without the look-ups, and the name. Enter works once it stands there what the file will have: how many variants, how many of them with a note, how many are still to be looked up, and what can't go along. A row of a VCF keeps all its alternates, so those that aren't in your table are named too. The name is new, and a file that is there already goes only after a `y` that names it and its folder. A VCF, TSV or Excel file is byte for byte the one that `hgvs vcf` writes for the same filter and order, as long as it has no notes. A long save shows how far it is, and Esc stops it. Then nothing of the file stays, and the notes are still in the window.

- **What counts as saved** is what stands in the file that you saved last. A note that is only in an earlier file counts as unsaved, because that file may be gone or replaced by now. A note that you took out counts until a file has its row without it.
- **Before you leave** a file with notes that aren't saved, with `q`, Esc or Ctrl+C, the viewer asks once whether to save them, to go without them or to stay.
- **If the file changes on the disk,** Enter opens it again, and a note goes to its variant if exactly one row fits: by chromosome, position and bases, then by the ID, then by the whole row. If none fits, or nobody can tell which, the note stays without a row. It is counted, and can be saved with the notes alone.
- **Save before you end the session.** If the viewer can still respond when stopped from outside, it prints unsaved notes, including the one in progress, for you to copy. It skips this if stderr isn't a terminal or the quit question is open. Closing the window can lose them.

**A table** of variants, as CSV, TSV, Excel (`.xlsx`, `.xlsm`) or JSON Lines, opens from the same list or by its name, and works as [`hgvs table`](#check-a-table-of-variants) does. If a file has several sheets, or a sheet has several tables, a list shows how many changes each has.

- **Before anything is sent** a screen says which column is taken for what, with some of its cells, how many rows there are and on which genome build they are read. What nobody said is marked as guessed. The left and right arrows change the marked line, and `x` guesses again. If no row names a gene, type one for all of them. If nothing can be read, it says what is missing.
- **`l` or Enter looks it up.** The prompt shows the address, counts of genes, transcripts, places and changes, and the first name. Use `hgvs table FILE --dry-run` for the full list. New lookups after a change of columns or build need another yes. `--lookup` gives permission from the start, including later choices. Esc stops, the answers so far stay, and `l` goes on with the rest. A row that wasn't looked up says so, on the screen and in a file that you save then.
- **The result** counts what is OK, to check and not read. Under that stand the reasons, each with its rows, then the rows where your table and ClinVar say something else, with both words. Enter opens the rows and then one of them: what your file says, why to look at it, and what was found. If one genome build settles many rows, Enter on that line chooses it and looks up again.
- **Correct a row** with `n`, in one line. Enter there is your yes to look up that text, if you said yes to the service before. Only that row is looked up again, your own cells stay, and the saved file says all that you wrote. `x` leads back to what the file says. Corrections are only in this window until you save, so save before leaving. The same limits on recovering notes apply to corrections.
- **`s` saves** all rows in the same kind of file under a new name, with our columns behind yours: byte for byte the file of `hgvs table`, as long as you corrected nothing. It holds the corrections of the sheet that you're on. If others would be in no file, the viewer names them, before it replaces a file and before you leave. The table is read once when you open it. If the file changes after that, nothing is lost, and the viewer says so before it saves.

It needs a terminal of any size, with 80 columns or more for most of the table. `NO_COLOR` turns the colors off. In a pipe, use `hgvs vcf FILE --no-lookup --tsv`. The exit code is 0 after `q` and 130 after Ctrl+C.

## Sort the results

```sh
hgvs vcf --sort 'gq desc' --tsv sample.vcf.gz
hgvs vcf --filter 'pass and gq >= 30' --sort 'gene, gq desc' --tsv sample.vcf.gz
```

`--sort` writes the same results in another order, with or without `--filter`. A full table also gains the fields of the file that it is sorted by. `hgvs filter-fields` says which fields sort: the numbers, `chromosome` (1 to 22, X, Y, MT, then the others by name) and `gene` (by letter). A classification or a consequence has no order that people agree on, so neither does.

- **Several fields** have commas between them, each with `asc` (the default) or `desc` after it. The later ones settle ties, and then the file's order does.
- **A missing value comes last** in both directions.
- **A table sorts its own lines.** A variant in two genes has a line for each, and each line goes to its own gene.
- **A JSON row can hold several alleles.** It goes where the first of those that the filter kept belongs, just as that allele's line does in the table.
- **Nothing is written until the whole file is read,** and the results wait in memory. A whole genome of 4 million rows takes about 1.2 GB as JSON with `--no-lookup`, and several times more with a lookup. If the command stops while it reads, it writes nothing at all.
- **VCF output keeps the file's order,** because the tools that index a VCF need it, so `--sort` with it is refused.

## Choose the columns of a table

```sh
hgvs vcf --filter 'gene in (BRAF, KRAS, TP53)' --sort 'gene, quality desc' --columns gene,hgvs_c,protein,clinvar,quality,depth,genotype --tsv sample.vcf.gz
hgvs vcf --columns chromosome,position,ref,alt,genotype,gq --tsv sample.vcf.gz
```

The first writes three genes as a table with seven columns. The second needs no lookup, so it contacts nobody.

- **Names:** `--columns` takes the fields of a filter and the headers of a full table. `hgvs filter-fields` lists them all. Four have two names: `chromosome` and `chrom`, `position` and `pos`, `protein` and `protein.hgvs_p`, `clinvar_id` and `clinvar.records.variant_id`. The header is the name as you type it.
- **Values** from the file are as they are written there, and a missing one is empty. A missing `id` stays a `.`, as in the file. `genotype` is `het`, `hom` or `ref`, as in a filter.
- **ClinVar:** `clinvar` holds the inherited classification and `clinvar_tumor` the others. `clinvar.records.classifications` joins them all, each with its kind. `clinvar_tumor_stars` has the stars of each classification in `clinvar_tumor`, in the same order: `Tier I - Strong&Oncogenic` and `2&1`. `clinvar_tumor_use` says what the tier is about, such as `diagnosis, a better outlook`. A tier without a use says `no use given`. An older service may not know the use, and then the cell says so. An empty cell means no tier. A `|` stands between two records.
- **Lines:** with a column that belongs to a transcript, such as `gene`, there is a line for each transcript, also for those that don't match a filter on `gene`, `transcript`, `consequence` or `protein`. Add `matched` to tell them apart. Without it the summary counts them, as `lines_not_matching`. With no column that belongs to a transcript there is a line for each allele.
- **A cell without an answer says so:** `couldn't be looked up` if the service failed, `refused` if it refused the variant or its name on that transcript, `not looked up` if nobody could, such as for `<DEL>`, and `no default transcript`. A gnomAD number says `not covered`, or `too few read` where it read hardly anyone in the groups that it compares. Add `status` and `error_message` to see why. Then the other cells stay empty, as in a full table, and `gnomad` does the same for its numbers.
- **A text from the file can't run in a spreadsheet.** One that starts with `=`, `+`, `-`, `@` or a quote gets a `'` in front, unless it is a number. VCF output keeps it as it is.
- **Lookups:** only what the columns, the filter and the sort need is asked for. `--fields` is for JSON, VCF and full tables, so it is refused beside `--columns`, and a saved default for it is ignored.

Without `--columns` a table has every column, and after them each field of the file that the filter or the sort names, such as `depth`. If a web page saved your own notes in the VCF, the table includes `hgvs_my_note`. The full table with lookups ends in `warnings`. It's the INFO field `HGVS_my_note`, which VCF output keeps as it is. If another program dropped that field from the header, the table lacks the column. Then the command says how many notes there are, and `--columns` with `hgvs_my_note` shows them.

## Retry limits

Each lookup or batch chunk gets 30,000 milliseconds in total, including waits and up to two additional attempts. The client retries rate limits, HTTP 502, 503 and 504 responses and connection resets before a response. It respects `Retry-After` when present and otherwise backs off with jitter. A wait that cannot fit returns the failure immediately. A partially received success or a completed batch is never replayed. When the service had no room or time for some variants of a batch, only those are sent again, in smaller requests.

Use `--max-retries 0` to disable retries, and see such variants refused with `limit_exceeded`, or `--timeout 2000` for a two-second budget. Flags override `HGVS_MAX_RETRIES` and `HGVS_TIMEOUT_MS`, then file defaults (`max_retries` and `timeout_ms`). Annotation also checks the active profile before file defaults. All batch operations use the same profile settings. Rust callers can build a client with `ResolvedSettings::build_client` or pass a `RetryPolicy` to `Client::with_retry_policy`.

## Batches

The service sends shared fields once beside `results` in a [batch](../conformance/transcripts/mixed-batch.json) and beside the answer in a single lookup. Every lookup except `parse` has `assembly`. Mapping, transcript and annotation replies identify the data in `releases` (for example `{"names":"2026-12-23"}`). When available, `canonical_set` accompanies transcript names. Each batch row carries `input`, `status` and either the answer fields directly or an `error`.

**With `-f` or a pipe, each nonblank line goes to the service. Leave out patient names, numbers and comments.** Pass several variants as arguments, read one variant per line from standard input (`-`, `-f -` or piped) or pass repeatable `-f FILE` flags (or a shell glob such as `-f *.txt`) to receive one outcome per input in order, including duplicates. Arguments precede files, blank lines are skipped, spaces at either end are dropped, and input from `-` or a file always runs as a batch even with one line. Requests start at 25 inputs. A job of 100 or more asks the service once for its limit and fills each request up to it. Set `--batch-size` to choose the size yourself.

By default a batch call keeps up to four requests in flight, or two when the service takes 500 or more inputs in one, including for `hgvs vcf`. Use `--parallel 1` to fetch one chunk at a time or choose any value from 1 to 64. The flag overrides `HGVS_PARALLEL`, then `parallel` in the selected profile and the config file. Run `hgvs config show` to see the value and its source. Output stays in input order. A 429 or 503 with `Retry-After` pauses new requests for that call.

```sh
hgvs --url "$HGVS_URL" --json annotate 'chr7|140753336|A|T' 'invalid' \
  --fields clinvar.records.variant_id --fail-on-item-error
```

In text mode, refused items stay off stdout and each writes `input N 'INPUT': CODE: MESSAGE` to stderr using its one-based position across all chunks (long inputs are cut after 80 characters and control characters are replaced). In JSON mode, every item refusal stays in its position on stdout and a completed mixed batch writes a count such as `{"failed":1}` to stderr. A completed batch exits 0 by default, or 1 with `--fail-on-item-error` if any item was refused. A batch with a row that fails for another reason than its variant (`internal_error`, `service_unavailable`, `timeout` or `invalid_response`) still prints every row, counts that one apart from refusals (`"faults"` in JSON), and exits 4. If a later chunk fails, already emitted rows stay on stdout, text stderr ends with `stopped before input N: M refused earlier`, JSON stderr adds `"first_unfinished"` and `"failed"` to the error object, and the command exits with the request failure's code. A request or reply that proves too large is sent again in smaller parts, unless you set `--batch-size` yourself. Then the error tells you to lower it. Rows that the service refused for its limit on size or time still go again in smaller requests. A slow input doesn't wait for a full request: each goes out once its first row has waited 0.25 seconds. Closing the output pipe early stops sending quietly and exits 0; any other stdout write failure reports one line to stderr and exits 5. Rust callers use `Client::parse_batch`, `Client::validate_batch`, `Client::normalize_batch`, `Client::transcripts_batch`, `Client::g_to_c_batch`, `Client::c_to_g_batch`, `Client::c_to_p_batch` or `Client::annotate_batch` to iterate outcomes and `Client::with_batch_size` to configure the chunk size.

Under a tight `ulimit -v` on Linux, a long job needs `--batch-size 25` or `MALLOC_ARENA_MAX=1`.

## Newer services

A service may add fields before you update the client. Run `hgvs info` to see which ones it accepts. If it lists `newsource`, try `hgvs annotate 'NM_004333.6:c.1799T>A' --fields newsource`. Text shows the source with its release, findings and warnings. TSV adds a `more` column with the new fields as JSON. VCF output puts them and the releases in `HGVS_more` as percent-encoded JSON.

A new source may have nothing to say about a change. Its release must still be there. If the source is absent, the client writes “The service sent nothing from this source.” under its name in `more` and in the answer. Other sources keep their results.

An unfamiliar path in `--fields`, `HGVS_FIELDS` or your settings prompts one check of `/info` before the lookup. The client shares a good reply with long lists. It asks again if a field is missing. A successful `info()` replaces the list. If the request fails, you get the error and the next call tries again. A service without a list leaves the client with the fields it knows. A spelling mistake sends no variant.

With `--json` you get a field that the client doesn't know in its place and as the service sent it. A field beside a list of answers stands in `envelope`, an object of its own in each row of the output. If an answer has a new field with the name of one that the whole list shares, such as `assembly`, it stands in `row`. `hgvs vcf --json` has the new fields of a refused allele in `more`. An extra field changes no filter or order.

A value the client doesn't know in a fixed list, such as a new `status` or `strand`, is an error with the code `invalid_response`. In a batch only that row fails, and the other rows keep their answers. New `label`, `consequence` and `kind` texts are printed as sent. A reply with a required field missing or of the wrong type still fails as a whole, and so does an answer that also carries an `error`.

Requests and `config.toml` stay strict. A misspelled setting or field name is refused.

Moving Python code from Biocommons `hgvs`? Read the [Biocommons migration guide](migrate-from-biocommons.md).

The same operations are available from [Python](python.md), [Node](node.md) and [R](r.md). See also the [offline examples](../conformance/README.md) and the [generated schemas](../schemas/). No client has shipped.

Dual-licensed under [MIT](../LICENSE-MIT) or [Apache-2.0](../LICENSE-APACHE). See [THIRD-PARTY.md](../THIRD-PARTY.md) for third-party sources and licenses, [SECURITY.md](../SECURITY.md) to report a security problem, and [CONTRIBUTING.md](../CONTRIBUTING.md) to build, test and contribute.
