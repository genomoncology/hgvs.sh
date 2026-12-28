# hgvs.sh

**Look up a genetic variant by any of its names, from your terminal or your own program.**

> **The service is currently unavailable, and the packages aren't published yet.** Please come back later. Everything below shows how it works once they are.

One variant has many names. A paper writes `BRAF V600E`, a lab report `NM_004333.6:c.1799T>A`, a VCF file `chr7 140753336 A T`. hgvs.sh reads them all, and tells you:

- **its standard names** on the genome, the transcript and the protein, on GRCh38 and GRCh37
- **what ClinVar says** about it, for inherited disease and for tumors
- **how common it is** in gnomAD, on GRCh38

You need no account and download no reference data. Files stay on your computer, and only the variants to look up are sent. The answers are for research, not for commercial or clinical use.

**Start here:** [the command](#the-command) · [Python](#python) · [Node.js](#nodejs) · [R](#r) · [Rust](#rust)

## The command

Install `hgvs` on Linux or macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/genomoncology/hgvs.sh/main/install.sh | sh
```

**Look up a variant.** Keep the quotes, because `>` means something else to your terminal.

```sh
hgvs annotate 'NM_004333.6:c.1799T>A'
```

**See how common it is.** gnomAD's counts come when you ask for them.

```sh
hgvs annotate 'NM_004333.6:c.1799T>A' --fields gnomad
```

**Find it by the name in a paper.** Several DNA changes can give the same protein change. You get them all.

```sh
hgvs search 'BRAF V600E'
```

**See everything that ClinVar has for a gene.**

```sh
hgvs gene H3-3A
```

**Filter a VCF file** by what's in it and by what is known about each variant:

```sh
hgvs vcf sample.vcf --filter 'quality >= 30 and clinvar has ("Pathogenic", "Likely pathogenic")' --columns gene,hgvs_c,protein,clinvar --tsv
```

```text
gene	hgvs_c	protein	clinvar
HBB	NM_000518.5:c.20A>T	NP_000509.1:p.(Glu7Val)	Pathogenic
TP53	NM_000546.6:c.844C>T	NP_000537.3:p.(Arg282Trp)	Pathogenic/Likely pathogenic
```

**Bring a table up to date.** Your Excel, CSV or TSV file comes back unchanged, with today's names, ClinVar and gnomAD in new columns beside yours.

<!-- The check follows this page and needs the file.
```text supplement.csv
gene,change
BRAF,c.1799T>A
HBB,c.20A>T
```
-->

```sh
hgvs table supplement.csv -o checked.csv
```

Add `--json` or `--tsv` to use an answer in a script, and `--assembly GRCh37` if your positions are on the older genome, also called hg19. Without it, they are read as GRCh38. `hgvs --help` lists everything else.

**More:** [a short guide](docs/guides/command.md) · [every option](docs/commands.md) · [the details](docs/details.md)

## Python, Node.js, R and Rust

The packages do the same lookups from your own program. Each example below asks for a variant by its exact name, then searches for it as a paper writes it, and prints this:

```text output
BRAF NP_004324.2:p.(Val600Glu)
NM_004333.6:c.1799T>A
NM_004333.6:c.1799_1800delinsAA
```

### Python

Needs Python 3.10 or later.

```sh
pip install hgvs-sh
```

```python
import hgvs_sh as hgvs

answer = hgvs.annotate("NM_004333.6:c.1799T>A")
print(answer.names[0].gene, answer.names[0].protein.hgvs_p)

for change in hgvs.search("BRAF V600E").changes:
    print(change.hgvs_c)
```

**More:** [a short guide](docs/guides/python.md) · [all the details](docs/python.md) · [moving from Biocommons `hgvs`](docs/migrate-from-biocommons.md)

### Node.js

Needs Node.js 22 or later. TypeScript types are included.

```sh
npm install hgvs-sh
```

```js
import * as hgvs from "hgvs-sh";

const answer = await hgvs.annotate("NM_004333.6:c.1799T>A");
console.log(answer.names[0].gene, answer.names[0].protein.hgvsP);

const found = await hgvs.search("BRAF V600E");
for (const change of found.changes) console.log(change.hgvsC);
```

**More:** [a short guide](docs/guides/node.md) · [all the details](docs/node.md)

### R

Needs R 4.2 or later. On Linux, R builds the package, which also needs [Rust](https://rustup.rs) 1.95 or later and about three minutes. `hgvs_flatten` turns the answers into a plain table with one row for each.

```r
install.packages("hgvssh", repos = "https://genomoncology.r-universe.dev")
```

```r
library(hgvssh)

answer <- hgvs_flatten(hgvs_annotate("NM_004333.6:c.1799T>A"))
cat(paste(answer$gene, answer$hgvs_p), sep = "\n")

found <- hgvs_search("BRAF V600E")
cat(found$hgvs_c, sep = "\n")
```

**More:** [a short guide](docs/guides/r.md) · [all the details](docs/r.md)

### Rust

Needs Rust 1.95 or later.

```sh
cargo add hgvs-sh
```

```rust
use hgvs_sh::ClientOptions;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ClientOptions::default().resolve_with_env()?.build_client()?;

    let answer = client.annotate("NM_004333.6:c.1799T>A")?.result;
    for name in answer.names.iter().flatten() {
        let protein = name.protein.as_ref().and_then(|protein| protein.hgvs_p.as_deref());
        println!("{} {}", name.gene, protein.unwrap_or("no protein"));
    }

    let found = client.search("BRAF V600E")?.result;
    for change in found.changes.iter().flatten() {
        println!("{}", change.hgvs_c);
    }
    Ok(())
}
```

**More:** [a short guide](docs/guides/rust.md) · [all the details](docs/rust.md)

## What you can do

| You want to | Command | Python | Rust | Node.js | R |
|---|---|---|---|---|---|
| Get a variant's names, ClinVar and gnomAD | `hgvs annotate` | `annotate` | `annotate` | `annotate` | `hgvs_annotate` |
| Find a variant by gene and protein change | `hgvs search` | `search` | `search` | `search` | `hgvs_search` |
| See what ClinVar has for a gene | `hgvs gene` | `gene` | `gene` | `gene` | `hgvs_gene` |
| Go through all variants of a gene | `hgvs gene GENE --all` | `gene_variants` | `gene_variants` | `geneVariants` | `hgvs_gene_variants` |
| Check that a name is right | `hgvs validate` | `validate` | `validate` | `validate` | `hgvs_validate` |
| Write a genome name in its standard form | `hgvs normalize` | `normalize` | `normalize` | `normalize` | `hgvs_normalize` |
| Go from the genome to a transcript | `hgvs g-to-c` | `g_to_c` | `g_to_c` | `gToC` | `hgvs_g_to_c` |
| Go from a transcript to the genome | `hgvs c-to-g` | `c_to_g` | `c_to_g` | `cToG` | `hgvs_c_to_g` |
| Predict the protein change | `hgvs c-to-p` | `c_to_p` | `c_to_p` | `cToP` | `hgvs_c_to_p` |
| Filter or annotate a VCF file | `hgvs vcf` | `open_vcf`, `stream_vcf` | `Vcf::open`, `VcfStream::open` | `openVcf`, `streamVcf` | `hgvs_open_vcf`, `hgvs_stream_vcf` |
| Bring a table up to date | `hgvs table` | `open_table` | `Table::open` | `openTable` | `hgvs_open_table` |

You can pass one variant or a whole list. A list is much faster than one variant at a time, and one wrong name in it doesn't stop the others. In Rust, a list has its own functions, such as `annotate_batch`.

## Good to know

- **No record in ClinVar doesn't mean harmless.** It only means that ClinVar has none for this exact change.
- **A protein change in parentheses is a prediction,** as in `p.(Val600Glu)`. It follows from the DNA, and nobody has to have seen the protein.
- **Read a search result before you take the first line.** Older papers can count differently, and the answer says so.

[What an answer means](docs/answers.md) has more, in two minutes.

## Help

Ask a question or report a bug in the [issues](https://github.com/genomoncology/hgvs.sh/issues). For a security problem, see [SECURITY.md](SECURITY.md). To build it yourself or change something, see [CONTRIBUTING.md](CONTRIBUTING.md).

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you prefer.
