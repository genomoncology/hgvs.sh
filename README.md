# hgvs.sh

**Look up a genetic variant by any of its names, from your terminal or your own program.**

> **The service is currently unavailable, and the packages aren't published yet.** Please come back later. Everything below shows how it works once they are.

One variant has many names. A paper writes `BRAF V600E`, a lab report `NM_004333.6:c.1799T>A`, and you can give a VCF position as `chr7|140753336|A|T`. hgvs.sh reads them all, and tells you:

- **its standard names** on the genome, the transcript and the protein, on GRCh38 and GRCh37
- **what ClinVar says** about it, for inherited disease and for tumors
- **how common it is** in gnomAD, on GRCh38

**Use the public service and its data only for non-commercial research.** Never send patient data or use the answers to decide on care. The [software licenses](#help) cover the client alone.

**Start here:** [the command](#the-command) · [Python](#python) · [Node.js](#nodejs) · [R](#r) · [Rust](#rust)

## Before you send anything

Check `url` in `hgvs config show` and any address you set in your program. The default, `https://hgvs.sh`, doesn't keep your variants. Other services have their own rules.

- **List** · `hgvs annotate -f FILE` and pipes send each nonblank line. Check for one variant per line and nothing else, no patient names or numbers.
- **VCF** · Only positions, bases and the genome build go for lookup. Inspect them offline with `hgvs vcf FILE --no-lookup --tsv --columns chrom,pos,ref,alt`.
- **Table** · Only genes, transcripts, places, changes, star names and rs numbers go for lookup. Check the names with `hgvs table FILE --dry-run`.

## The command

Install `hgvs` on Linux or macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/genomoncology/hgvs.sh/main/install.sh | sh
```

**Look up a variant.** Keep the quotes, because `>` means something else to your terminal.

```sh
hgvs annotate 'NM_004333.6:c.1799T>A'
```

```text
NM_004333.6:c.1799T>A	frequency	2 of 730,309 people in gnomAD have it		Seen in 1 South Asian and 1 European (non-Finnish) person. Nobody has two copies.	gnomAD 4.1 exomes, April 19, 2024	hgvs annotate 'NM_004333.6:c.1799T>A' --fields gnomad
NM_004333.6:c.1799T>A	inherited	Conflicting classifications of pathogenicity	15 of 21 submissions: somatic, not inherited	15 Pathogenic, 3 Likely pathogenic, 2 Uncertain significance, 1 Not provided.	ClinVar, May 2026	hgvs annotate 'NM_004333.6:c.1799T>A' --fields clinvar,clinvar.records.conditions,clinvar.records.submissions
NM_004333.6:c.1799T>A	tumor	Tier I - Strong, and Oncogenic		Tier I for diagnosis (14), a poorer outlook (1), response to a drug (2). Also Tier II - Potential, for diagnosis (5).	ClinVar, May 2026	hgvs annotate 'NM_004333.6:c.1799T>A' --fields clinvar,clinvar.records.conditions,clinvar.records.submissions
NM_004333.6:c.1799T>A	gene	BRAF: 1,557 variants in ClinVar		129 pathogenic or likely pathogenic, 69 conflicting, 652 of uncertain significance, 668 likely benign or benign.	ClinVar, May 2026	hgvs gene 'BRAF'
NM_004333.6:c.1799T>A	names	10 of 13 other transcripts number it differently	V600E alone doesn't say which DNA change: c.1799_1800delinsAA gives it too	rs113488022. On GRCh38 and GRCh37.	UTA 2021 + NCBI November 2026 + MANE 1.5, December 28, 2026	hgvs annotate 'NM_004333.6:c.1799T>A' --transcripts all --fields names
NM_004333.6:c.1799T>A	not_held	A direct list of rs numbers from dbSNP	Drug statements from the Clinical Pharmacogenetics Implementation Consortium	Lab measurements	Papers	Transcripts on mitochondrial DNA. Ours are UTA 2021 + NCBI November 2026 + MANE 1.5's of December 28, 2026.
ClinVar May 2026
NM_004333.6:c.1799T>A	BRAF	NM_004333.6:c.1799T>A	NP_004324.2:p.(Val600Glu)	exon 15/18	[canonical, mane_select]	ENST00000646891.2
NM_004333.6:c.1799T>A	ClinVar 13961	[germline: "Conflicting classifications of pathogenicity" ("criteria provided, conflicting classifications"), somatic_clinical_impact: "Tier I - Strong", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) ("criteria provided, multiple submitters"), oncogenicity: "Oncogenic" ("criteria provided, single submitter")]	15 of 21 submissions: somatic, not inherited
```

The first lines say at a glance what the variant is. Tabs separate what a line is about, the finding, warnings, the rest, the source, and the command that opens the line. `nothing_found` names what was searched without finding anything, and `not_held` what the service doesn't have. The names and ClinVar's records follow.

**Then go deeper in two steps,** by hand, in a script or as an agent. Open one line with the command at its end, or ask for one field alone. `hgvs info` says what each field means.

```sh
hgvs annotate 'NM_004333.6:c.1799T>A' --fields gnomad
hgvs annotate 'NM_004333.6:c.1799T>A' --fields gnomad.frequency
```

**Find it by the name in a paper.** Several DNA changes can give the same protein change. You get those that we found.

```sh
hgvs search 'BRAF V600E'
```

**See counts and highlights for a gene.** Add `--all` for everything the service can list. Even on success, check stderr for omissions (`not_listed` with `--json` or `--tsv`).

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

Add `--json` or `--tsv` to use an answer in a script, and `--assembly GRCh37` if your positions are on the older genome, also called hg19. Bare positions in a list default to GRCh38. For VCF lookups, give the build if the header doesn't. `hgvs --help` lists everything else.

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

Needs R 4.2 or later. On Linux, R builds the package, which also needs [Rust](https://rustup.rs) 1.95 or later and about three minutes. `hgvs_flatten` makes a plain table and keeps each search candidate on its own row.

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
| Get a gene’s list of variants | `hgvs gene GENE --all` | `gene_variants` | `gene_variants` | `geneVariants` | `hgvs_gene_variants` |
| Check that a name is right | `hgvs validate` | `validate` | `validate` | `validate` | `hgvs_validate` |
| Write a genome name in its standard form | `hgvs normalize` | `normalize` | `normalize` | `normalize` | `hgvs_normalize` |
| Go from the genome to a transcript | `hgvs g-to-c` | `g_to_c` | `g_to_c` | `gToC` | `hgvs_g_to_c` |
| Go from a transcript to the genome | `hgvs c-to-g` | `c_to_g` | `c_to_g` | `cToG` | `hgvs_c_to_g` |
| Predict the protein change | `hgvs c-to-p` | `c_to_p` | `c_to_p` | `cToP` | `hgvs_c_to_p` |
| Filter or annotate a VCF file | `hgvs vcf` | `open_vcf`, `stream_vcf` | `Vcf::open`, `VcfStream::open` | `openVcf`, `streamVcf` | `hgvs_open_vcf`, `hgvs_stream_vcf` |
| Bring a table up to date | `hgvs table` | `open_table` | `Table::open` | `openTable` | `hgvs_open_table` |

You can pass one variant or a whole list. A list is much faster than one variant at a time, and one wrong name in it doesn't stop the others. In Rust, a list has its own functions, such as `annotate_batch`.

## Good to know

- **No record in ClinVar doesn't mean harmless.** We found no record of this exact change on this genome build. The other build may have one.
- **A protein change in parentheses is a prediction,** as in `p.(Val600Glu)`. It follows from the DNA, and nobody has to have seen the protein.
- **Read a search result before you take the first line.** Older papers can count differently, and the answer says so.

[What an answer means](docs/answers.md) has more, in two minutes.

## Help

Ask a question or report a bug in the [issues](https://github.com/genomoncology/hgvs.sh/issues). For a security problem, see [SECURITY.md](SECURITY.md). To build it yourself or change something, see [CONTRIBUTING.md](CONTRIBUTING.md).

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you prefer.
