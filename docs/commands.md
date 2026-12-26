# hgvs command reference

Generated from the installed command grammar. See [the details](details.md) for setup and regeneration.

## hgvs

```text
Usage: hgvs [OPTIONS] <COMMAND>

Look up variant descriptions, annotations or transcript placements

Examples
  hgvs help annotate
  hgvs --json info
  printf '%s\n' 'NP_004324.2:p.(V600E)' | hgvs parse

Use --url or HGVS_URL to select a service. Only anonymous requests are supported.
Pass variants as arguments, via -f FILE (or a glob such as -f *.txt), or on stdin (implicit when piped or via '-' or '-f -').
Help, version, man (hgvs man [COMMAND]) and completions work offline.

Exit codes
  0    Success (single answer, completed batch, or offline command)
  1    Variant refusal, negative check, refused batch row with --fail-on-item-error, or a file, list or table with three or more wrong reference bases that are a quarter of all
  2    Usage error (invalid flag or argument, missing input file, or unknown --profile flag)
  3    Access, policy, limit, or rate-limit refusal (HTTP 401, 403, 413, 429, or server limit)
  4    Transport or server error (connection failure, timeout, HTTP 5xx, or a row that the service failed on or this client can't read)
  5    Local configuration or I/O error (invalid config file or environment variable, or write failure)
  130  Interrupted by Ctrl-C (SIGINT)

Commands:
  completions    Write shell completions to stdout without contacting a service
  man            Write the manual in man page format to stdout (top level or one subcommand)
  info           Show the selected service's assemblies, sources, releases and request limits
  parse          Parse descriptions and show their canonical spelling without checking reference bases
  validate       Check syntax and, by default, the reference bases
  normalize      Normalize the genomic description in one direction and retain its canonical allele key
  c-to-p         Project a coding description to a protein, preserving uncertainty
  g-to-c         Map genomic HGVS to coding or noncoding transcript coordinates
  c-to-g         Map coding or noncoding transcript HGVS to genomic coordinates
  transcripts    Show overlapping transcript versions in service order and any canonical names
  search         Find a variant by its gene and protein change, or by the name a paper gives it
  annotate       Look up one or more variants with transcript names, protein predictions and annotations
  gene           Show what ClinVar holds for a gene, or list every variant of it
  vcf            Annotate a local VCF file without uploading headers, IDs or sample columns
  table          Give a table of variants back, with today's names, ClinVar and gnomAD in new columns
  filter-fields  List the fields that hgvs vcf --filter understands, each with its meaning and an example
  shell          Explore variants interactively from a line-edited prompt
  config         Inspect effective settings, print the config path, or write a template
  help           Print this message or the help of the given subcommand(s)

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help
  -V, --version                    Print version

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs completions

```text
Usage: hgvs completions [OPTIONS] <SHELL>

Write shell completions to stdout without contacting a service

Examples
  hgvs completions bash > hgvs.bash
  hgvs completions zsh > _hgvs

Arguments:
  <SHELL>  Shell that will load the generated script [possible values: bash, zsh, fish, powershell]

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs man

```text
Usage: hgvs man [OPTIONS] [COMMAND]...

Write the manual in man page format to stdout (top level or one subcommand)

Examples
  hgvs man > hgvs.1
  hgvs man parse > hgvs-parse.1
  hgvs man | man -l -

Arguments:
  [COMMAND]...  Subcommand to print a manual page for (for example: parse, annotate, config show)

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs info

```text
Usage: hgvs info [OPTIONS]

Show the selected service's assemblies, sources, releases and request limits

Examples
  hgvs info
    Example limit: max_batch_size          25
  hgvs --json info
    Example transport list: "transports":["json"]

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs parse

```text
Usage: hgvs parse [OPTIONS] [VARIANTS]...

Parse descriptions and show their canonical spelling without checking reference bases

Examples
  hgvs parse 'NP_004324.2:p.(V600E)'
    NP_004324.2:p.(Val600Glu)
  hgvs parse 'NM_004333.6:c.1799T>A'
    NM_004333.6:c.1799T>A

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs validate

```text
Usage: hgvs validate [OPTIONS] [VARIANTS]...

Check syntax and, by default, the reference bases

Examples
  hgvs validate 'NC_000001.11:g.942934G>T'
    NC_000001.11:g.942934G>T    valid
  hgvs validate 'NC_000001.11:g.942934A>T'
    NC_000001.11:g.942934A>T    invalid (reference mismatch)    the bases fit GRCh37, perhaps by chance: NC_000001.10:g.942934A>T

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --check-ref                  Compare the stated sequence with the reference (default)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --no-check-ref               Check the syntax alone
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs normalize

```text
Usage: hgvs normalize [OPTIONS] [VARIANTS]...

Normalize the genomic description in one direction and retain its canonical allele key

Examples
  hgvs normalize 'NC_000001.11:g.12722688_12722689delTT'
    NC_000001.11:g.12722695_12722696del
  hgvs normalize 'NC_000001.11:g.12722688_12722689delTT' --shift 5prime
    NC_000001.11:g.12722683_12722684del

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --shift <SHIFT>              Request the rightmost (3prime) or leftmost (5prime) placement [default: 3prime] [possible values: 3prime, 5prime]
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs c-to-p

```text
Usage: hgvs c-to-p [OPTIONS] [VARIANTS]...

Project a coding description to a protein, preserving uncertainty

Examples
  hgvs c-to-p 'NM_004333.6:c.1799T>A'
    NP_004324.2:p.(Val600Glu)
  hgvs c-to-p 'NM_004333.6:c.1799T>A' --one-letter --no-predicted
    NP_004324.2:p.V600E

An insertion or duplication exactly between an exon and its intron, such as c.1860_1860+1insA or c.1860dup, gives p.? too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site. For others inside an exon, close to its edge, the service names a protein.

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --one-letter                 Request one-letter amino acid names
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --no-predicted               Omit parentheses around known predictions
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs g-to-c

```text
Usage: hgvs g-to-c [OPTIONS] [VARIANTS]...

Map genomic HGVS to coding or noncoding transcript coordinates

Examples
  hgvs g-to-c 'NC_000007.14:g.140753336A>T' --transcript NM_004333.6
    NM_004333.6:c.1799T>A
  hgvs g-to-c 'NC_000007.14:g.140753336A>T' --transcript NM_001374258.1
    NM_001374258.1:c.1919T>A

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --no-normalize               Request exact placement without normalization
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --transcript <TRANSCRIPT>    Exact transcript accession including its version. Omit for service selection
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs c-to-g

```text
Usage: hgvs c-to-g [OPTIONS] [VARIANTS]...

Map coding or noncoding transcript HGVS to genomic coordinates

Examples
  hgvs c-to-g 'NM_004333.6:c.1799T>A'
    NC_000007.14:g.140753336A>T
  hgvs c-to-g 'NM_002186.2:c.27A>T' --in-par Y
    NC_000024.10:g.57184306A>T

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --no-normalize               Request exact placement without normalization
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --in-par <IN_PAR>            Choose X or Y for a pseudoautosomal placement [possible values: X, Y]
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs transcripts

```text
Usage: hgvs transcripts [OPTIONS] [VARIANTS]...

Show overlapping transcript versions in service order and any canonical names

Examples
  hgvs transcripts 'NC_000001.11:g.2000000C>T'
    Example hit: CFAP74    NM_001304360.2:c.-20+3701G>A    intron 1/38    [canonical, mane_select]    ENST00000682832.2
  hgvs --json transcripts 'NC_000001.11:g.2000000C>T'
    Example label: "label":"mane_select"

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs search

```text
Usage: hgvs search [OPTIONS] [VARIANTS]...

Find a variant by its gene and protein change, or by the name a paper gives it

Examples
  hgvs search 'BRAF V600E'
    ClinVar May 2026
    BRAF V600E    BRAF    NM_004333.6:c.1799T>A    NP_004324.2:p.(Val600Glu)    NC_000007.14:g.140753336A>T    ClinVar 13961    [germline: ...]    45 submissions
    BRAF V600E    BRAF    NM_004333.6:c.1799_1800delinsAA    NP_004324.2:p.(Val600Glu)    NC_000007.14:g.140753335_140753336delinsTT    ClinVar no match
  hgvs search 'KCND3:c.1798G>A (p.Gly600Arg)'
    KCND3:c.1798G>A (p.Gly600Arg)    read as NM_001378969.1:c.1798G>A on GRCh38    the gene's default transcript, and the paper may mean another    the protein name agrees
  hgvs --tsv search -f names-from-a-paper.txt
    Writes a row for each candidate, with the name as you typed it in every row.

Several DNA changes can give one protein change. A search lists those that we found and never chooses one. An X, as in KRAS G12X, can mean a stop or any change, and both are listed.
A paper's spelling of one variant gives that variant, and says which transcript and assembly it was read on, and which parts of the text weren't compared.
Annotate stays strict and takes exact names only.
ClinVar no match means that ClinVar has nothing on this exact change in the month on the first line. If ClinVar has it only together with others or as a haplotype, the line says so, with the numbers of the records.

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs annotate

```text
Usage: hgvs annotate [OPTIONS] [VARIANTS]...

Look up one or more variants with transcript names, protein predictions and annotations

Examples
  hgvs annotate 'chr7|140753336|A|T'
    ClinVar May 2026
    chr7|140753336|A|T    BRAF    NM_004333.6:c.1799T>A    NP_004324.2:p.(Val600Glu)    exon 15/18    [canonical, mane_select]    ENST00000646891.2
    chr7|140753336|A|T    ClinVar 13961    [germline: "Conflicting classifications of pathogenicity" ("criteria provided, conflicting classifications"), somatic: "Tier I - Strong", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) ("criteria provided, multiple submitters"), oncogenicity: "Oncogenic" ("criteria provided, single submitter")]
  hgvs annotate 'chr7|140753336|A|T' --transcripts all --fields names
    Returns every overlapping transcript with protein predictions and exon/intron locations.

Accepts genomic HGVS, VCF rows (chr7|140753336|A|T), or transcript HGVS in one call.
ClinVar no match means that ClinVar has nothing on this exact change in the month on the first line. If ClinVar has it only together with others or as a haplotype, the line says so, with the numbers of the records.
Each protein entry says whether the prediction is known, unknown, absent or refused. Text shows 'no protein prediction' when absent and 'protein refused: CODE: MESSAGE' when refused.
In text mode, batch refusals go to stderr as "input N 'INPUT': CODE: MESSAGE".
Batch JSON keeps item refusals in order on stdout. A request error goes to stderr. A service fault on any row exits 4.

Arguments:
  [VARIANTS]...  Variants to look up, or '-' for standard input. Quote metacharacters such as '>'

Options:
  -f, --file <FILE>                Read one variant per line from FILE, or '-' for standard input. Repeat or pass a shell glob to read files in order
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fail-on-item-error         Exit 1 after emitting every item if any input was refused
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --transcripts <TRANSCRIPTS>  Which transcripts to return: canonical (default), all, or a comma-separated accession list [default: canonical]
      --fields <FIELDS>            Reply field paths, such as names,clinvar or names.protein.hgvs_p (HGVS_FIELDS)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs gene

```text
Usage: hgvs gene [OPTIONS] <GENE>

Show what ClinVar holds for a gene, or list every variant of it

Examples
  hgvs gene H3-3A
    One screen: how many variants, how they are classified for inherited disease and for tumors, which to read first, and what isn't listed.
  hgvs gene H3-3A --all
    Every variant, one line each. Also with --tsv or --json, and with --parallel for more requests at once.

The order is the service's: along the gene's default transcript, from its first exon to its last. hgvs never sorts it.

A list is whole, or it says so. If a page fails or the service gets new data in the middle, hgvs stops, says how many variants it wrote, and doesn't exit 0. Take the lines of such a list as a part.

Exit 1 means that no gene has this name. Exit 4 also stands for a service that has no gene lists.

Arguments:
  <GENE>  Symbol of the gene, such as BRCA1. Upper and lower case are the same

Options:
      --all                        List every variant, one line each. Without it: how many there are, and which to read first
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs vcf

```text
Usage: hgvs vcf [OPTIONS] <FILE>

Annotate a local VCF file without uploading headers, IDs or sample columns

Examples
  hgvs vcf sample.vcf.gz
    {"row":1,"chrom":"chr7","pos":140753336,"id":".","ref":"A","alts":[{"alt":"T","status":"ok","result":{...}}]}
  hgvs vcf sample.vcf --out-format vcf -o annotated.vcf
    Writes the original header and rows with HGVS_status and requested INFO keys.
  hgvs vcf sample.vcf.gz --out-format vcf -o annotated.vcf.gz
    Writes the same as block gzip, which tabix and bcftools read, because the name ends in .gz.
  hgvs vcf --filter 'pass and depth >= 20 and gq >= 30' sample.vcf.gz
    Looks up only the rows that pass, and lists the alleles that did in "matched".
  hgvs vcf --filter 'gq >= 30 and clinvar has ("Pathogenic", "Likely pathogenic")' sample.vcf.gz
    Looks up the alleles that the sample carries on rows with a gq of at least 30, and returns those that ClinVar calls either, or both.
  hgvs vcf --filter 'genotype = hom and not chromosome in (X, Y)' --no-lookup --tsv sample.vcf.gz
    Contacts no service.
  hgvs vcf --sort 'gene, quality desc' --tsv sample.vcf.gz
    Writes the table by gene, with the best quality first in each.
  hgvs vcf --filter 'gene in (BRAF, KRAS, TP53)' --sort 'gene, quality desc' --columns gene,hgvs_c,protein,clinvar,quality,depth,genotype --tsv sample.vcf.gz
    Writes a table with these columns only.
  hgvs vcf --ped family.ped --filter 'genotype = het and father.genotype = ref and father.gq >= 20' --no-lookup family.vcf.gz
    Reads the father's own genotype and quality. The first genotype is the child's.
  hgvs vcf --ped family.ped --filter 'new_in_child and well_read' --no-lookup family.vcf.gz
    Finds what the child has and neither parent does, where all three were read well.
  hgvs vcf --tumor T1 --normal N1 --filter 'alt_reads >= 10 and normal.alt_reads = 0 and normal.depth >= 20' --no-lookup pair.vcf.gz
    Compares the tumor's reads with the normal's.

A filter joins conditions with and, or, not and brackets. Not binds first, then and, then or. Compare with = != < <= > >=, a range such as position in 100..200, or a list such as chromosome in (17, X). Upper and lower case are the same. Put text with spaces or other signs in double quotes. Run hgvs filter-fields for the fields.
Every condition must hold for the same alternate allele. An allele the filter rules out is never looked up. A value missing from the file, or a lookup that fails, makes a condition unknown. Such an allele is no match. The summary counts them and says why, and --keep-unknown returns them. Without that option an allele that no lookup could turn into a match isn't looked up, so their count can be an upper limit, and the summary says so. Any field = missing finds the gaps.
A filter that asks about a gene, consequence, transcript, protein or ClinVar considers only the alleles that the sample carries, and the summary counts the others. Asking for genotype = ref, genotype = missing or genotype = any turns that off; another person's any, such as father.genotype = any, doesn't.
Such a filter looks at the transcripts that --transcripts asks for, and at all of them for a gene that has no canonical one. A filter that names a transcript looks at every transcript. The output shows what --transcripts asks for either way.
hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.
In a family's or a tumor's file, put child, father, mother, tumor or normal and a dot in front of depth, gq, genotype, allele_fraction, caller_fraction or alt_reads for that person's value. Without a name in front it is the child's or the tumor's, or that of --sample. Say who is who with --child, --father and --mother, with --tumor and --normal, or with --ped. Otherwise the file's header may say so: ##PEDIGREE, or the ##tumor_sample and ##normal_sample of Mutect2. Nothing is guessed from the order of the samples or from their names. Options, PED file and header must agree, and the summary says whose values were read and who said so.
new_in_child, both_copies, x_from_mother and well_read ask about a child and both parents at once. They follow the child's sex on X and Y, so give it with --sex or --ped. Any of them = missing finds the rows where nobody can say. If one of them is in the question, the summary counts the places where the child's genotype can't come from these parents, says how many rows aren't well read, and what well_read means.
If no lookup finds a gene or transcript that the filter names, the summary says so. It may be misspelled, or have no variant among those looked up.
A consequence also goes by its Sequence Ontology name, such as missense_variant or stop_gained. consequence = unknown finds refused, failed or skipped lookups (distinct from missing); a variant can match consequence = missense and consequence = unknown at once when one transcript has an answer and another failed, and this unknown is a real match, unlike a variant the filter couldn't judge (alleles_unknown).
With = and in, write a ClinVar classification in full. With has, name one of its terms or a list of them: clinvar has Pathogenic also finds "Pathogenic/Likely pathogenic", "Pathogenic; drug response" and "Pathogenic, low penetrance". It never finds a conflicting classification or a risk allele alone. A word that ClinVar doesn't use is refused, and hgvs filter-fields lists its terms.
rare is short for gnomad_max_af < 0.01 or gnomad_max_an < 2000, and unknown where neither is true and either is missing or unknown. Those two don't look at Finnish, Ashkenazi Jewish and remaining people; gnomad_left_out_af has theirs.
With --tsv there is one line for each allele that matches, or one per transcript if it has several. --keep-unknown adds those that couldn't be judged. The matched column answers for its own line: yes, unknown, or no for a transcript that doesn't meet the filter itself. JSON and VCF output keep the whole row and answer for the whole allele.
--sort takes fields with commas between them, each with asc (the default) or desc after it. The later ones settle ties, and then the file's order does. A missing value comes last either way. A table sorts its own lines. A JSON row with several alleles goes where the first of those that the filter kept belongs. VCF output keeps the file's order. The results wait in memory, and nothing is written until the whole file is read. A whole genome of 4 million rows takes about 1.2 GB as JSON with --no-lookup, and several times more with a lookup.
--columns names the columns of a table, with commas between them. It takes the fields of a filter and the headers of a full table, and the header is the name as you type it. Only what the columns, the filter and the sort need is looked up, and nothing at all if the file has it. Without --columns a table has every column, and then each field of the file that the filter or the sort names.
In VCF output HGVS_status is ok or not_looked_up for an allele, and a failed one reads HGVS_status=error:CODE.
In VCF output the header line ##HGVS_clinvar_release names ClinVar's month, and HGVS_clinvar_status says where ClinVar has an allele that has no record of its own, such as Only%20together%20with%20others. Other alleles don't have it.
In VCF output a filter adds HGVS_matched: 1 for an allele that meets it, 0 for one that doesn't, '.' for unknown.
Plain text, gzip and block gzip are detected from the first bytes. Pass '-' to read stdin.
Mitochondrial rows are looked up only on NC_012920.1, which has 16,569 bases. If the header gives no length, GRCh37 looks up MT and skips M and chrM, because hg19 files use those names for an older sequence.
In VCF output, '|' separates entries for one allele and '&' separates values within one entry (literal '|' is %7C, '&' is %26).
The default selection asks for names and clinvar on canonical transcripts. Use -q to hide the stderr summary. What the result lacks is said all the same, such as how many rows nobody could judge.

Arguments:
  <FILE>  VCF file to annotate, or '-' for standard input. Plain text, gzip and block gzip are detected by content

Options:
      --filter <FILTER>            Keep only the rows with an allele that meets this filter, such as 'pass and depth >= 20'. See hgvs filter-fields
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --left-out-by-share          Keep instead the passed rows that --filter leaves out because the file counts no read for their share
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --sort <FIELDS>              Write the results in this order, such as 'gene, gq desc'. Nothing is written until the whole file is read. See hgvs filter-fields
      --columns <COLUMNS>          Columns of the table, in this order, such as gene,protein,quality. They decide what is looked up. For --tsv or --out-format tsv. See hgvs filter-fields
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --sample <NAME>              Sample whose depth, genotype and other values the filter, the sort and the columns read. Needed when the file has several
      --child <NAME>               The child's sample in a family's file. A field without a name in front, such as depth, is then the child's
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --father <NAME>              The father's sample. A filter and a table then take his values, such as father.genotype
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --mother <NAME>              The mother's sample, for values such as mother.gq
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --sex <SEX>                  The child's sex [possible values: male, female]
      --ped <FILE>                 A PED file that says who the child and the parents are, and the child's sex. It can stand in for --child, --father, --mother and --sex
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
      --tumor <NAME>               The tumor's sample in a file with its normal. A field without a name in front, such as depth, is then the tumor's
      --normal <NAME>              The sample of the healthy tissue, for values such as normal.allele_fraction
      --keep-unknown               Also return what the filter can't judge, for example because a value is missing
      --no-lookup                  Contact no service. Filter the file or change its format without annotating it
      --out-format <OUT_FORMAT>    Output format: one JSON object per row (ndjson, the default), VCF (vcf) or a table (tsv, the same as --tsv) [possible values: ndjson, vcf, tsv]
  -o, --output <FILE>              Write output atomically to FILE instead of stdout, as block gzip if the name ends in .gz or .bgz. Refuses to overwrite the input file
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38). Give it here when the file's header names none, or the file is refused [possible values: GRCh37, GRCh38]
      --force-assembly <ASSEMBLY>  Read positions as this build, whatever the header says. For a file whose header is wrong [possible values: GRCh37, GRCh38]
      --transcripts <TRANSCRIPTS>  Which transcripts to return: canonical (default), all, or a comma-separated accession list [default: canonical]
      --fields <FIELDS>            Reply field paths, such as names,clinvar or clinvar.records.variant_id (HGVS_FIELDS)
      --batch-size <BATCH_SIZE>    Maximum alleles in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --fail-on-item-error         Exit 1 after emitting every row if any allele was refused
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs table

```text
Usage: hgvs table [OPTIONS] <FILE>

Give a table of variants back, with today's names, ClinVar and gnomAD in new columns

Examples
  hgvs table variants.csv -o checked.csv
    Writes the same table with thirteen columns behind it, from hgvs_status to hgvs_data.
  hgvs table supplement.xlsx -o checked.xlsx
    Gives the same Excel file back, with the new columns beside the table of its fullest sheet.
  hgvs table supplement.tsv --on PKHD1 -o checked.tsv
    Reads a table about one gene, which names the gene in its title only.
  hgvs table variants.csv --dry-run
    Shows the columns and the names, and sends nothing.

Reads Excel (.xlsx and .xlsm), CSV and TSV, and tells them apart by content. Every row and every cell stays as it was. In an Excel file so do the other sheets, colors, widths, formulas, filters and comments: only cells are added, to the right of the table. Without -o, or into a .csv or .tsv file, an Excel table is written as text.
An Excel file can have several sheets. The one with the most DNA changes is taken unless --sheet names another, and hidden rows are looked up too. A sheet name counts as a title, so of two sheets with places, hg19 and hg38, the one with the build that is asked for is taken. If a name stands in a cell with raised or lowered text, such as a footnote mark, its row is to check. A table that has no room for the new columns is refused before anything is sent. A merged gene counts for each of its rows. Links to other files are never followed.
Columns are found by their headings and checked against their cells. The message on stderr says which were taken, and the --...-column options overrule it.
Only a gene name that we know, a transcript, a DNA change and a protein change are sent, each read sign by sign and written anew. Everything else stays on this computer, also a name or a number in the same cell. A gene that isn't in our list of official names gets not_read. ADA, MAX and a few other first names are genes too, so before a change they would be sent, and so would a name glued to an insertion, as in insSMITH, because it reads like amino acids. See --dry-run.
A sign that nobody sees, such as a soft hyphen, can be a minus that a PDF lost: c.529-8C>T then looks like c.5298C>T. Such a name isn't sent, and hgvs_note shows both ways to read it. Where the sign only breaks a line inside a word, it is dropped.
hgvs_status is ok, check, not_read or no_variant, and empty for an empty row or a title. With check there is an answer, and hgvs_note says what to look at. Mostly the table names no transcript, so the gene's default one was taken, and no protein change confirms it, the same name fits another place on another transcript, the genome build isn't clear, or a part of the cell wasn't read. With not_read the note gives the reason. A row that names a transcript we can't look up gets an answer to check if its protein change agrees, and none otherwise.
A place such as chr7:g.140753336del means another variant on each genome build. A heading with the other build, such as hg19 or POShg19, stops the command until you add --assembly. Of two such columns, the one with the build that is asked for is read. If nothing names the build, such a place is ok only if bases in the table fit this build and not the other one.
Other columns with changes or places are only compared with the answer, on the genome build that they name. A row is to check if they can't be the same change. If most changes in a column are others, they count as other findings, and no row is to check for them. A protein change that stands with its own DNA change in a cell is compared only if that DNA change is the one that was looked up. The message on stderr names the columns that weren't compared, and one whose places mostly fit the other build.
A cell with several changes stays one row. Each new cell then holds one answer for each change, with '; ' between them.
clinvar_differs compares the table's own classification with ClinVar's. Pathogenic and likely pathogenic count as the same, and so do benign and likely benign. It is empty where one of the two is missing, and says not compared where one can't be read.
Exits 1 if at least three variants and a quarter of those compared have the wrong bases, or with --fail-on-item-error if any row wasn't read. The table is written either way. If the service can't be reached, no table is written. If it fails on a single change, its row or cell says that it couldn't be looked up, and the exit code is 4.

Arguments:
  <FILE>  Excel, CSV or TSV file with a variant in each row, or '-' for standard input, such as a pasted table

Options:
      --on <NAME>                   Gene or transcript such as BRAF or NM_004333.6, for the rows that name none. Use it only for a table about one gene
      --url <URL>                   Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http         Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --sheet <SHEET>               Sheet of an Excel file, by its name or its number. Otherwise it is the one with the most DNA changes
      --config <CONFIG>             Read settings from this TOML file (HGVS_CONFIG)
      --gene-column <COLUMN>        Column with the gene, by its heading, its number or its letter
      --profile <PROFILE>           Select a saved configuration profile (HGVS_PROFILE)
      --transcript-column <COLUMN>  Column with the transcript
      --dna-column <COLUMN>         Column with the DNA change
      --parallel <PARALLEL>         Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>   Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --protein-column <COLUMN>     Column with the protein change
      --class-column <COLUMN>       Column with the table's own classification, to compare with ClinVar
      --timeout <MS>                Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>             Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --header-row <ROW>            Row with the headings, counted from 1
      --dry-run                     Show the columns and the names that would be sent, and send nothing
      --json                        Write ordered JSON results to stdout, including batch item errors (short form of --format json)
  -o, --output <FILE>               Write the table to FILE instead of stdout. An Excel file comes back as one if FILE ends in .xlsx or .xlsm, and as text otherwise. The file appears when it is whole
      --tsv                         Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
      --assembly <ASSEMBLY>         Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
  -q, --quiet                       Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
      --fail-on-item-error          Exit 1 after writing the table if any row couldn't be read
  -h, --help                        Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs filter-fields

```text
Usage: hgvs filter-fields [OPTIONS]

List the fields that hgvs vcf --filter understands, each with its meaning and an example

Examples
  hgvs filter-fields
  hgvs --json filter-fields

The fields work with --filter and --columns, and most numbers, the chromosome and the gene with --sort. The names at the end work with --columns only.
Works without a file or a connection.

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs shell

```text
Usage: hgvs shell [OPTIONS]

Explore variants interactively from a line-edited prompt

Examples
  hgvs shell
    hgvs [GRCh38] > chr7|140753336|A|T
  hgvs --url https://internal.example shell --assembly GRCh37
    hgvs [GRCh37 @ internal.example] > c-to-p NM_004333.6:c.1799T>A

Type a variant to run the active verb (annotate by default), a lookup command such as c-to-p, or :help for session commands.
With no selection override, annotate asks for names and clinvar on canonical transcripts.
Variants can be sensitive: history stays in memory only unless --save-history is passed (mode 0600 in $XDG_STATE_HOME/hgvs/history).

Options:
      --assembly <ASSEMBLY>        Initial reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Initial maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fields <FIELDS>            Initial reply field paths, such as names,clinvar (HGVS_FIELDS)
      --force-interactive          Read lines from any input without line editing (for scripts or tests)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --save-history               Save command history to $XDG_STATE_HOME/hgvs/history (mode 0600). Off by default because variants can be sensitive
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs config

```text
Usage: hgvs config [OPTIONS] <COMMAND>

Inspect effective settings, print the config path, or write a template

Examples
  hgvs config show
  hgvs --json config show
  hgvs config path
  hgvs config init

Precedence: flag > shell session > environment > profile > file > default.

Commands:
  show  Print each effective setting with its value and origin without contacting a service
  path  Print the configuration file path that would be read, even when it does not exist yet
  init  Write a commented template with every setting (mode 0600 in a 0700 folder). Refuses to overwrite
  help  Print this message or the help of the given subcommand(s)

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs config show

```text
Usage: hgvs config show [OPTIONS]

Print each effective setting with its value and origin without contacting a service

Examples
  hgvs config show
  hgvs --json config show --assembly GRCh37

Options:
      --assembly <ASSEMBLY>        Reference assembly (HGVS_ASSEMBLY, default GRCh38) [possible values: GRCh37, GRCh38]
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --batch-size <BATCH_SIZE>    Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job)
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --fields <FIELDS>            Reply field paths, such as names,clinvar (HGVS_FIELDS)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs config path

```text
Usage: hgvs config path [OPTIONS]

Print the configuration file path that would be read, even when it does not exist yet

Examples
  hgvs config path
  HGVS_CONFIG="$HOME/lab.toml" hgvs config path

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```

## hgvs config init

```text
Usage: hgvs config init [OPTIONS]

Write a commented template with every setting (mode 0600 in a 0700 folder). Refuses to overwrite

Examples
  hgvs config init
  hgvs --config ./hgvs.toml config init

Options:
      --url <URL>                  Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only
      --allow-insecure-http        Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent
      --config <CONFIG>            Read settings from this TOML file (HGVS_CONFIG)
      --profile <PROFILE>          Select a saved configuration profile (HGVS_PROFILE)
      --parallel <PARALLEL>        Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4)
      --max-retries <MAX_RETRIES>  Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2)
      --timeout <MS>               Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000)
      --format <FORMAT>            Output format: text, json or tsv (HGVS_FORMAT, default text) [possible values: text, json, tsv]
      --json                       Write ordered JSON results to stdout, including batch item errors (short form of --format json)
      --tsv                        Write tab-separated columns with a fixed header to stdout (short form of --format tsv)
  -q, --quiet                      Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr
  -h, --help                       Print help

Reference: https://github.com/genomoncology/hgvs.sh/blob/main/docs/commands.md
Help and issues: https://github.com/genomoncology/hgvs.sh/issues
```
