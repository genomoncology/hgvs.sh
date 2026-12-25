# Rust

Look up variants from Rust, one at a time or as a list.

The variants that you look up are sent to `https://hgvs.sh`, which doesn't keep them. The answers are for research only, not for commercial or clinical use. Don't decide on anyone's care from them.

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` to the address of a service you can use before running these examples.

## Install

It needs Rust 1.95 or later. Run this in the folder of a Cargo project, which `cargo new` makes.

**Not released yet.**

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

ClinVar can classify a variant in three ways: `germline` is about inherited disease, `somatic` about the clinical impact on a tumor, and `oncogenicity` about causing cancer. A tumor tier is about a use: diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, so never show it alone. The numbers count submissions.

If you have only a gene and a protein change, use `client.search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

You can also write `NC_000007.14:g.140753336A>T` or `chr7|140753336|A|T`. Positions are GRCh38's. For GRCh37, also called hg19, call `client.annotate(AnnotationRequest::new("chr7|140453136|A|T").assembly("GRCh37"))`, with exactly that value. It holds for the whole call. With the wrong one, a position is refused, names another variant, or seems to have no record.

## A list of variants

Send the whole list at once, which is much faster.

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

A refused variant is a `BatchItem::Error` in its place in the list, so the others are still answered. Here, `result.clinvar` has what ClinVar says. The list can be any iterator.

## All variants of a gene

This counts a gene's variants, then goes through all of them and prints those with a tumor tier:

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

`variants.gene()` also has the counts for each classification, the ones to read first, and what isn't listed and why. The order is the service's. If a page fails in between, the last item is an error that says how far it got. Without one, the loop has seen every variant.

## What an answer means

- **No record in ClinVar doesn't mean harmless.** With `ClinVar::Empty { .. }`, our copy of ClinVar has no record of this exact change. `answer.releases` has the month of the copy.
- **ClinVar has some changes only together with others,** or as a haplotype such as CYP2C19*10. `clinvar.elsewhere()` says so in a few words, and `clinvar.elsewhere_in_full(None)` with the numbers of the records.
- **ClinVar lists some names for another change** than the one that the name means. `clinvar.listed_by_name()` has those records. Look at it before the classification.
- **The name can differ from yours.** You get the standard name. If you name a transcript, you get that one, also in an older version such as `NM_004333.5`. For a position you get the gene's default transcript, or all of them if it has none.
- **Parentheses mark a prediction.** `p.(Val600Glu)` follows from the DNA. Nobody has to have seen the protein.

## Errors

A single variant that is refused returns an error, and so does a service that can't answer. In a list, only the service does. So a list of one tells the two apart:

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
