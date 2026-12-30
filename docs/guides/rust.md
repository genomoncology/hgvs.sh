# Rust

Look up variants from Rust, one at a time or as a list.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

Rust 1.95+ · [Your first answer](#your-first-answer). Run this inside a project created with `cargo new`.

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
somatic_clinical_impact - Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
oncogenicity - Oncogenic
```

`NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Try `client.annotate("GRCh37-17-7577094-G-A")`. Chromosome accessions and addresses such as this one identify the build even in mixed lists (`NC_000007.13` for GRCh37, `NC_000007.14` for GRCh38). Conflicting builds are refused. Bare positions like `7-140753336-A-T` default to GRCh38. For GRCh37 (hg19), call `client.annotate(hgvs_sh::AnnotationRequest::new("chr7|140453136|A|T").assembly("GRCh37"))`.

For a protein change, try `client.search("BRAF V600E")`. You get the DNA changes that we found. For some protein changes, such as an insertion or a frameshift, you get only those in ClinVar. When one stands out, `result.answer` holds a `StandsOut` with its `address` and the reason in `because`. Read the reason before deciding. If none stands out or the service predates this field, `answer` is `None`.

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
NM_004333.6:c.1799G>A - You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

A refused variant is a `BatchItem::Error` in its place in the list. `result.clinvar` has what ClinVar says.

## List a gene’s variants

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
            if classification.kind == "somatic_clinical_impact" {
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

`variants.gene()` also has the counts, which variants to read first, and in `not_listed` how many aren't listed and why. If a page fails in between, the last item is an error, so without one the loop has seen everything the service can list.

## A VCF file

Save these lines as `sample.vcf`. The second row has two alternate alleles, so the file has three variants.

```text sample.vcf
##fileformat=VCFv4.2
##reference=GRCh38
#CHROM	POS	ID	REF	ALT	QUAL	FILTER	INFO
chr1	100	.	G	A	60	PASS	.
chr1	200	.	C	A,T	12	LowQual	.
```

```rust
use hgvs_sh::{Vcf, VcfStream};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut vcf = Vcf::open("sample.vcf")?;
    println!("{} variants, {} passed", vcf.count(None)?, vcf.count(Some("pass"))?);
    vcf.save("findings.xlsx")?;
    VcfStream::open("sample.vcf")?.filter("pass").save("passed.xlsx")?;
    Ok(())
}
```

```text
3 variants, 1 passed
```

Ask the same file again with `vcf.rows().filter("pass").collect()?`. Use a `Vcf` from one thread because questions share its file cursor and cache. `vcf.choices("chromosome")?` covers the whole file, even after a filter. Check `vcf.unreadable()` for skipped lines. After counting matches, check `vcf.progress().failed` for failed lookups. Choices and diagrams include a `failed` count. A positive count means some matches may be missing.

With lookups on, request `gnomad_any_group_af` for the highest frequency across all gnomAD groups with at least 2,000 alleles. For a positive frequency, `gnomad_any_group` names the group. This includes the three groups that `rare` leaves out.

For your trio and pedigree, use `let client = hgvs_sh::Client::from_env()?;` and `let vcf = Vcf::open("family.vcf.gz")?.ped("family.ped")?.with_client(&client);`. To find changes on opposite copies of one gene in the child, send coordinates with `vcf.rows().filter("two_hits").collect()?`. Each entry in `row.partners` gives the other change and its original data row, starting at one. Then `vcf.choices("two_hits")?.missing` counts undecided alleles separately from no.

To require both to pass, use `vcf.family_counts(Some("pass and two_hits"))?`. Read `count` and `unknown` on the last entry in `questions` in `DiagramData::Circles`. Each pair counts as two alleles. Only `whole` and `total` keep their filters with `two_hits`. Other conditions would retest both partners. A missing gene counts as undecided. Without the filter, the family counts and choices explain what `two_hits` needs.

For your tumor and normal pair, use `let vcf = Vcf::open("pair.vcf.gz")?.roles(hgvs_sh::Roles { tumor: Some("T1".into()), normal: Some("N1".into()), ..Default::default() });`. Count somatic calls with `vcf.count(Some("caller_somatic"))?`. `caller_somatic = missing` finds undecided calls.

The first workbook includes notes. The stream saves only passing alleles. For either reader, use `.tsv` for the same table as text or `.vcf`, `.vcf.gz` or `.vcf.bgz` for VCF. A name without an extension also writes VCF. Attach a client with `with_client` to include annotations. Excel holds up to 1,048,575 data rows. A failure leaves any previous file intact.

Save the stream’s return value as `summary`. Check `summary.refused()`, `summary.faults()` and `summary.row_counts()` for unanswered questions. If the header omits the INFO declaration for a note that belongs in the table, the stream stops with the first affected data row. Use `Vcf::save` to keep the note or add the declaration given in the error.

To stop during opening, pass a cloned `Cancel` to `open_with_cancel` or `read_with_cancel`. After stopping a question or save, attach a fresh token with `vcf.with_cancel(hgvs_sh::Cancel::new())` and repeat the call. The index and notes stay available. Reopen a stopped stream. For one pass through a large file, iterate over `VcfStream::open("sample.vcf")?`. It stops at the first broken row.

Both readers work offline until you attach a client with `.with_client(&hgvs_sh::Client::from_env()?)`. Lookups send variant coordinates and alleles with the genome build. IDs, sample names and notes stay on your computer. If a lookup fails, repeat the question on the same `Vcf` to retry immediately. Local questions still work offline.

## A table

Save this as `variants.csv`. The ID stays on your computer.

```text variants.csv
ID,Variant
001,NM_004333.6:c.1799T>A
```

```rust
use hgvs_sh::Table;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut table = Table::open("variants.csv")?;
    let plan = table.plan()?;
    let later = plan.to_send.later;
    let limit: usize = later.at_most;
    assert_eq!(limit, later.frequencies + later.other_build);
    for name in &plan.to_send.names {
        println!("{name}");
    }
    Ok(())
}
```

```text
NM_004333.6:c.1799T>A
```

The same calls work with TSV, JSON Lines and Excel. For JSON Lines use a .jsonl or .ndjson file with one object per line. Its keys form row 1, so the first object is row 2. A table stays in memory. The default features include the table reader.

To look up the names and write a copy, add `let client = hgvs_sh::Client::from_env()?;` and `table.annotate(&client)?.save("checked.csv")?;` before returning. Use a new file name with the same extension to keep an Excel workbook. In `to_send.later`, `at_most` is the upper limit on follow-up questions. It’s a `usize`, the sum of `frequencies` and `other_build`. The plan counts logical questions, so splitting or retrying a request can send the same text twice. See `not_sent` on each table for columns kept local.

Inspect `table.rows()?`, `table.reasons()?`, `table.differences()?` and `table.summary()?` locally. Use `table.correct(2, "NM_004333.6:c.1798_1799delinsAA")?;` to change how row 2 is read. Check the plan and annotate again with the same client. Only outstanding questions are sent. The saved file keeps the original cell beside the new answers. Use `table.restore(2)?;` to undo the correction.

When switching clients or using a configured build, preview with `table.plan_for(&client)?`. A new client, build or cancellation token clears previous answers. Replacing a stopped token keeps completed annotations so you can retry a save. If the names or follow-up questions would exceed the preview, the lookup stops with `plan_changed`. Check the new plan before retrying. A failed request leaves local questions available. Retry with `annotate` to continue with the unanswered names. After a stop, use `table.with_cancel(Cancel::new())` first. Reopen the file after `file_changed`. The table uses the bytes read at opening, so an in-place edit preserving size and modification time can go undetected.

## Ask for a new source

Use the name your service lists in `hgvs info`, even if the package predates it. Pass that name in `fields` to the annotation call. Read the source in `more` under the same name. [See the example](../rust.md).

## Before you rely on an answer

- **No record in ClinVar, `ClinVar::Empty { .. }`, doesn't mean harmless.** `clinvar.elsewhere()` says if ClinVar has the change only together with others. `clinvar.listed_by_name()` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `summary()` says it.
- **It's for research only,** not for commercial or clinical use. The default service, hgvs.sh, doesn't keep your variants. Other services have their own rules. Check the address in your program and the settings in `hgvs config show`.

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
You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

**More:** [all the details](../rust.md)
