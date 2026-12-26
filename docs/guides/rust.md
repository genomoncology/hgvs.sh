# Rust

Look up variants from Rust, one at a time or as a list.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

You need Rust 1.95 or later. Run this in the folder of a Cargo project, which `cargo new` makes:

```sh
cargo add hgvs-sh
```

Put each example below into `src/main.rs`. The first build takes a minute or two.

## Your first answer

```rust
use hgvs_sh::{ClientOptions, ClinVar};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ClientOptions::default().resolve_with_env()?.build_client()?;
    let answer = client.annotate("NM_004333.6:c.1799T>A")?.result;
    for name in answer.names.iter().flatten() {
        let protein = name.protein.as_ref().and_then(|protein| protein.hgvs_p.as_deref());
        println!("{} {}", name.gene, protein.unwrap_or("no protein"));
    }
    if let Some(ClinVar::Records { records, .. }) = &answer.clinvar {
        for class in records.iter().flat_map(|record| record.classifications.iter().flatten()) {
            println!("{} - {}", class.kind, class.summary());
        }
    }
    Ok(())
}
```

```text
BRAF NP_004324.2:p.(Val600Glu)
germline - Conflicting classifications of pathogenicity
somatic - Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
oncogenicity - Oncogenic
```

`NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Positions are GRCh38's. For GRCh37 (hg19), call `client.annotate(hgvs_sh::AnnotationRequest::new("chr7|140453136|A|T").assembly("GRCh37"))`.

If you have only a gene and a protein change, use `client.search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

## A list of variants

Send the whole list at once, which is much faster. It can be any iterator.

```rust
use hgvs_sh::{BatchItem, ClientOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ClientOptions::default().resolve_with_env()?.build_client()?;
    let variants = ["NM_004333.6:c.1799T>A", "chr11|5227002|T|A", "NM_004333.6:c.1799G>A"];
    for item in client.annotate_batch(variants) {
        match item? {
            BatchItem::Ok { result } => {
                let genes: Vec<_> = result.names.iter().flatten().map(|name| name.gene.as_str()).collect();
                let genes = if genes.is_empty() { "no gene here".to_owned() } else { genes.join(", ") };
                println!("{} - {genes}", result.input);
            }
            BatchItem::Error { input, error, .. } => println!("{input} - {}", error.message),
        }
    }
    Ok(())
}
```

```text
NM_004333.6:c.1799T>A - BRAF
chr11|5227002|T|A - HBB
NM_004333.6:c.1799G>A - You wrote G. The reference here is T.
```

A refused variant is a `BatchItem::Error` in its place in the list. `result.clinvar` has what ClinVar says.

## All variants of a gene

This prints the variants of a gene that have a tumor tier:

```rust
use hgvs_sh::ClientOptions;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ClientOptions::default().resolve_with_env()?.build_client()?;
    let variants = client.gene_variants("H3-3A")?;
    println!("{} variants", variants.gene().variants);
    for variant in variants {
        let variant = variant?;
        let name = variant.name.as_ref().and_then(|name| name.hgvs_c.as_ref());
        for classification in &variant.clinvar.classifications {
            if classification.kind == "somatic" {
                println!("{} - {}", name.unwrap_or(&variant.hgvs_g), classification.summary());
            }
        }
    }
    Ok(())
}
```

```text
62 variants
NM_002107.7:c.83A>T - Tier I - Strong, for diagnosis (2)
NM_002107.7:c.103G>A - Tier I - Strong, for diagnosis (1)
NM_002107.7:c.103G>T - Tier I - Strong, for diagnosis (1)
NM_002107.7:c.103_104delinsTT - Tier I - Strong, for diagnosis (1)
```

`variants.gene()` also has the counts, which variants to read first, and in `not_listed` how many aren't listed and why. If a page fails in between, the last item is an error, so without one the loop has seen every variant.

## Before you rely on an answer

- **No record in ClinVar, `ClinVar::Empty { .. }`, doesn't mean harmless.** `clinvar.elsewhere()` says if ClinVar has the change only together with others. `clinvar.listed_by_name()` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `summary()` says it.
- **It's for research only,** not for commercial or clinical use. The service doesn't keep the variants that you send.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

A refused variant returns an error, and so does a service that can't answer. In a list, only the service does. So a list of one tells the two apart:

```rust
use hgvs_sh::{BatchItem, ClientOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ClientOptions::default().resolve_with_env()?.build_client()?;
    for item in client.annotate_batch(["NM_004333.6:c.1799G>A"]) {
        match item {
            Ok(BatchItem::Ok { result }) => println!("{}", result.input),
            Ok(BatchItem::Error { error, .. }) => println!("{}", error.message),
            Err(error) => println!("This says nothing about the variant. {}", error.message()),
        }
    }
    Ok(())
}
```

```text
You wrote G. The reference here is T.
```

**More:** [all the details](../rust.md)
