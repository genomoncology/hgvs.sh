# hgvs-sh for Rust

**Look up genetic variants by any of their names, from Rust.**

> **The service is currently unavailable, and this package isn't published yet.** Please come back later. Everything below shows how it works once they are.

One variant has many names. A paper writes `BRAF V600E`, a lab report `NM_004333.6:c.1799T>A`, and with the numbers of a VCF file it is `chr7|140753336|A|T`. This package reads each of them and gives you the standard names, what ClinVar says and, if you ask for it, how common the variant is in gnomAD.

You need no account and download no reference data. Lookups send variant names or coordinates to the configured service. You can open and inspect a table locally before choosing to send anything. The answers are for research, not for commercial or clinical use.

## Install

Needs Rust 1.95 or later.

```sh
cargo add hgvs-sh
```

## Check a table

With the default features, `Table::open` reads CSV, TSV, JSON Lines and Excel. Use `table.plan()?.to_send.names` to see the pending names before `table.annotate(&client)?`. The [Rust guide](https://github.com/genomoncology/hgvs.sh/blob/main/docs/guides/rust.md#a-table) shows how to check a row and save a copy.

## Look up a variant

```rust no_run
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

```text
BRAF NP_004324.2:p.(Val600Glu)
NM_004333.6:c.1799T>A
NM_004333.6:c.1799_1800delinsAA
```

The client blocks until the answer is there. Give it a thread of its own in an async program.

## Look up a list

Pass the whole list at once. That's much faster, and a wrong name in it doesn't stop the others.

```rust no_run
use hgvs_sh::{BatchItem, ClientOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ClientOptions::default().resolve_with_env()?.build_client()?;
    for item in client.annotate_batch(["NM_004333.6:c.1799T>A", "not a variant"]) {
        match item? {
            BatchItem::Ok { result } => {
                let genes: Vec<_> = result.names.iter().flatten().map(|name| name.gene.as_str()).collect();
                println!("{} - {genes:?}", result.input);
            }
            BatchItem::Error { input, error, .. } => println!("{input} - {}", error.message),
        }
    }
    Ok(())
}
```

```text
NM_004333.6:c.1799T>A - ["BRAF"]
not a variant - This isn't a name that we read. Send one such as `NM_004333.6:c.1799T>A`.
```

A single wrong name, or a service that can't answer, returns a `Failure`.

## What you can do

| You want to | Method of `Client` |
|---|---|
| Get a variant's names and ClinVar | `annotate` |
| Find a variant by gene and protein change | `search` |
| See what ClinVar has for a gene | `gene` |
| Get a gene’s list of variants | `gene_variants` |
| Check that a name is right | `validate` |
| Write a genome name in its standard form | `normalize` |
| Check only how a name is written | `parse` |
| See all transcripts that a change falls on | `transcripts` |
| Go from the genome to a transcript | `g_to_c` |
| Go from a transcript to the genome | `c_to_g` |
| Predict the protein change | `c_to_p` |
| See the service's data and limits | `info` |

For a list, most have a second method, such as `annotate_batch`.

## Good to know

- **An address carries its build.** Pass `GRCh37-17-7577094-G-A` alone or in a list. A conflicting assembly is refused. Look for the service’s paths in `address` and `address_on_y`. A search candidate can have both when it lies on X and Y. Older services may omit them.
- **Positions without a build are read as GRCh38** unless you say `AnnotationRequest::new(…).assembly("GRCh37")`, also called hg19.
- **Several DNA changes can give one protein change.** A search returns those that we found, so don't just take the first.
- **No record in ClinVar doesn't mean harmless.** We found no record of this exact change on this genome build. The other build may have one.
- **gnomAD comes when you ask for it,** with `.fields(["names", "clinvar", "gnomad"])` on the request.

## More

- [A short guide](https://github.com/genomoncology/hgvs.sh/blob/main/docs/guides/rust.md) with a data table, a whole gene and errors
- [All the details](https://github.com/genomoncology/hgvs.sh/blob/main/docs/rust.md)
- [The command `hgvs`](https://github.com/genomoncology/hgvs.sh/blob/main/README.md#the-command), which also filters VCF files and brings tables up to date
- [Questions and bugs](https://github.com/genomoncology/hgvs.sh/issues)

Licensed under MIT or Apache 2.0, as you prefer.
