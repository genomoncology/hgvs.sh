# hgvs-sh (Rust)

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` or pass the address of a service you can use.

Blocking Rust client for the `hgvs.sh` HTTP API. No reference downloads, no subprocesses, and no hidden requests.

## Install

`hgvs-sh` is not published to crates.io yet. Add it as a path dependency from a checkout of this repository (requires Rust 1.95+):

```toml
[dependencies]
hgvs-sh = { path = "path/to/hgvs.sh/crates/hgvs-sdk" }
```

`Client::new` takes a plain `http://` address only on this computer. `ClientOptions::allow_insecure_http` allows it elsewhere, where others on the network can read what you send.

Create a `Client` and pass a variant string directly:

```rust no_run
use hgvs_sh::Client;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;
    let parsed = client.parse("NP_004324.2:p.(V600E)")?;
    assert_eq!(parsed.result.hgvs, "NP_004324.2:p.(Val600Glu)");
    assert_eq!(parsed.result.syntax, "hgvs.p");
    Ok(())
}
```

## Single lookups

Every operation takes a variant string directly using the same defaults as `hgvs` (`GRCh38`, `Shift::ThreePrime`, reference checking and normalization enabled, three-letter predicted protein names, and `names` + `clinvar` on canonical transcripts for annotation):

```rust no_run
use hgvs_sh::{Client, Prediction, ReferenceCheck};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let service = client.info()?;
    assert_eq!(service.assemblies[0].name, "GRCh38");
    assert!(service.limits.max_batch_size.get() > 0);

    let parsed = client.parse("NP_004324.2:p.(V600E)")?;
    assert_eq!(parsed.result.hgvs, "NP_004324.2:p.(Val600Glu)");

    let check = client.validate("NC_000001.11:g.942934A>T")?;
    assert!(!check.result.valid);
    assert_eq!(check.result.reference_ok, ReferenceCheck::Checked(false));

    let norm = client.normalize("NC_000001.11:g.12722688_12722689delTT")?;
    assert_eq!(norm.result.allele_key.pos, 12722695);

    let txs = client.transcripts("NC_000001.11:g.2000000C>T")?;
    let names = txs.result.names.as_deref().unwrap_or_default();
    assert!(names.iter().any(|name| name.gene == "CFAP74"));
    assert_eq!(
        txs.canonical().map(|name| name.transcript.as_str()),
        Some("NM_001304360.2")
    );

    let mapped_c = client.g_to_c("NC_000007.14:g.140753336A>T")?;
    assert_eq!(mapped_c.result.hgvs_c, "NM_004333.6:c.1799T>A");
    assert_eq!(mapped_c.result.label.as_deref(), Some("mane_select"));

    let mapped_g = client.c_to_g("NM_004333.6:c.1799T>A")?;
    assert_eq!(mapped_g.result.hgvs_g, "NC_000007.14:g.140753336A>T");

    let protein = client.c_to_p("NM_004333.6:c.1799T>A")?;
    assert_eq!(protein.result.protein.prediction, Prediction::Known);
    assert_eq!(
        protein.result.protein.hgvs_p.as_deref(),
        Some("NP_004324.2:p.(Val600Glu)")
    );

    let ann = client.annotate("chr7|140753336|A|T")?;
    let canon = ann.canonical().ok_or("missing canonical transcript")?;
    assert_eq!(canon.hgvs_c.as_deref(), Some("NM_004333.6:c.1799T>A"));
    assert_eq!(
        canon.protein.as_ref().and_then(|p| p.hgvs_p.as_deref()),
        Some("NP_004324.2:p.(Val600Glu)")
    );

    Ok(())
}
```

The transcript row uses `hgvs_c` for coding `c.` and noncoding `n.` names. The genomic field `hgvs_g` holds `g.` names and mitochondrial `m.` names. Ask for `names.mane_ensembl` or `names` to get the paired MANE accession when available. In an annotation, `consequence` and `so_terms` are `None` when the service does not send them. `Some` with an empty list means no term matches. A ClinVar record's `conditions` and `submissions` are `None` unless you name `clinvar.records.conditions` or `clinvar.records.submissions`, which `clinvar` doesn't cover. Name `gnomad` to get how common a variant is. Check its `status` before you read a number: `NotCovered` has none, and doesn't mean that the variant is rare. `highest` is `Some(None)` when gnomAD names no group.

A tumor tier has `kind` set to `somatic_clinical_impact`. A submission can have `somatic` in `origins` even when its classification is `germline`.

**A tumor tier is about one use:** diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, or for a poorer outlook, so never show it alone. `ClinVarClassification::summary` gives `Tier I - Strong, for resistance to a drug (1)`, with the number of submissions, and `about` gives the part after the tier. ClinVar's own words are in `statements`. If `about` is `None` for a tier, the service doesn't say what it is about.

The first applicable `label` wins in this order — `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical), `refseq_select` (RefSeq Select outside MANE), then `listed` (the operator’s list). The reader preserves unfamiliar labels. Use `canonical` to identify the default.

| What happened | What the reply says |
|---|---|
| Chosen from MANE | `canonical_set` is `mane`, `canonical` is true, and `label` says which MANE list |
| Chosen from an operator's own list | `canonical_set` is `private` and `canonical` is true. `label` still says what the transcript is, so a listed transcript that is also MANE Select says `mane_select`, and any other says `listed` |
| The gene has no default | The gene is in `genes_without_canonical` |
| This service chooses no defaults | `canonical_set` is missing |
| Nothing overlaps | `names` is empty and `names_available` is 0 |

No transcript is ever chosen because it came first.

## What a variant is at a glance

```rust no_run
use hgvs_sh::{Client, Opened};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let answer = client.annotate("NM_004333.6:c.1799T>A")?.result;
    for line in answer.summary.iter().flatten() {
        println!("{} - {}", line.about, line.finding);
        if line.about == "frequency" && line.open.is_some() {
            match client.open_line(&answer, line)? {
                Opened::Variant(variant) => println!("{:?}", variant.gnomad),
                Opened::Gene(gene) => println!("{}", gene.gene),
            }
        }
    }
    Ok(())
}
```

`summary` has a line for each kind of evidence, as on the variant's web page. `open_line` asks for everything behind a line, in one call. A line without `open` has nothing more. `rest` is the rest of the line, and `source` says who found it. `nothing_found` has the sources that were searched without a finding, and `not_held` what the service doesn't have.

One variant has its summary unless you choose `fields` or all transcripts, in the request or in the settings. For a list, name `summary` in `fields`. An older service sends none, so `summary` can be `None`. `about` is a text and not an enum, because a new source brings a new word. `ServiceInfo::fields` says what each path means.

## Options

Pass a request builder to the same method to change one or more options by name while keeping every other default. Enum options (`Shift`, `ParChromosome`) are checked at compile time:

```rust no_run
use hgvs_sh::{
    AnnotationRequest, CToGRequest, CToPRequest, Client, ClinVar, GToCRequest, NormalizeRequest,
    ParChromosome, ReferenceCheck, Shift, Transcripts, ValidationRequest,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let short = client.c_to_p(
        CToPRequest::new("NM_004333.6:c.1799T>A")
            .three_letter(false)
            .predicted(false),
    )?;
    assert_eq!(short.result.protein.hgvs_p.as_deref(), Some("NP_004324.2:p.V600E"));

    let syntax_only = client.validate(
        ValidationRequest::new("NC_000001.11:g.942934A>T").check_ref(false),
    )?;
    assert_eq!(syntax_only.result.reference_ok, ReferenceCheck::Unchecked);

    let left = client.normalize(
        NormalizeRequest::new("NC_000001.11:g.12722688_12722689delTT")
            .shift(Shift::FivePrime),
    )?;
    assert_eq!(left.result.moved_by, -5);

    let explicit_tx = client.g_to_c(
        GToCRequest::new("NC_000007.14:g.140753336A>T").transcript("NM_004333.6"),
    )?;
    assert_eq!(explicit_tx.result.transcript, "NM_004333.6");

    // This transcript maps to both X and Y, so the call must name one.
    let par_y = client.c_to_g(
        CToGRequest::new("NM_002186.2:c.27A>T").in_par(ParChromosome::Y),
    )?;
    assert_eq!(par_y.result.hgvs_g, "NC_000024.10:g.57184306A>T");

    let ann = client.annotate(
        AnnotationRequest::new("chr7|140753336|A|T")
            .transcripts(Transcripts::All)
            .fields(["names", "clinvar"]),
    )?;
    assert!(matches!(
        ann.result.clinvar,
        Some(ClinVar::Records { ref records, .. }) if records[0].variant_id.get() == 13961
    ));

    Ok(())
}
```

`c-to-p` reports a three-way `Prediction`: `Prediction::Known`, `Prediction::Unknown`, or `Prediction::Absent`. When `Prediction::Absent`, `protein.hgvs_p` is `None`. A refusal is an error, never a prediction. A change at the first or second base of a splice site usually gives [`p.?`](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/). A donor that changes from GT to GC can still work. For `NM_004333.6:c.1860+2T>C` the consequence is `splice_donor` but the prediction is `absent`. A changed start codon gives `p.(Met1?)`, because [HGVS](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/) says that its effect is unknown and doesn't allow a name such as `p.(Met1Val)`. Both have the prediction `unknown`, so read `prediction` and don't search the name for a question mark. An insertion or duplication exactly between an exon and its intron, such as `c.1860_1860+1insA` or `c.1860dup`, gives `p.?` too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site. For others inside an exon, close to its edge, the service names a protein. A name that you type on a transcript keeps its protein where the genome has another base there: on GRCh37, `annotate` gives `NM_000051.4:c.5947dup` the protein `p.(Ser1983LysfsTer6)`. An older service refuses that name.

## Find a variant by its protein change

`Client::search` takes a gene and a protein change, or the name that a paper gives a variant:

```rust no_run
use hgvs_sh::{Client, SearchKind};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let found = client.search("BRAF V600E")?.result;
    assert_eq!(found.kind(), SearchKind::Changes);
    for change in found.changes.iter().flatten() {
        println!("{} {:?}", change.hgvs_c, change.clinvar);
    }

    let paper = client.search("KCND3:c.1798G>A (p.Gly600Arg)")?.result;
    assert_eq!(paper.kind(), SearchKind::Variant);
    if let Some(read) = &paper.read_as {
        println!("read as {} on {}", read.name, read.assembly);
    }
    Ok(())
}
```

For a shared number such as `rs334`, read each `NumberedVariant` with its own ClinVar record. The first change has no priority. For a number such as `rs2210` the changes come from dbSNP, because ClinVar doesn't list it. They have no `variant_id`, and `clinvar` says whether ClinVar has a record of the change. The optional `combinations` lists ClinVar IDs for combinations under the same number.

Several DNA changes can give one protein change. A search lists those that we found. When one stands out, `result.answer` holds a `StandsOut` with its `address` and the reason in `because`. Read the reason before deciding. If none stands out or the service predates this field, `answer` is `None`. `kind` says which answer you have: `Changes`, `Readings` for an `X` that can mean a stop or any change, `Number` for multiple changes under one `number` in `variants`, `Variant` for one variant with `read_as` beside it, or `Unknown` for an answer that is newer than this client, with its fields in `more`. `search_batch` keeps the order of a list, with each refusal in its place. `input` is the name as you typed it. `annotate` takes exact names only.

A record at the same genomic place may describe another change on the transcript you named. On a ClinVar miss, look for `clinvar.at_place()`. Its `message` explains, `address` opens the genomic place and `hgvs_c` names the change there when known. Older services omit this field.

Read `ClinVarRecord.somatic_only` with a germline classification. Its `count` of `total` submissions came from tumors alone. Display its `message` with that record. The same optional field and `listed_by_name` are on `GeneRecord`. Use `SearchResult.clinvar.as_deref()` to borrow the optional boxed result. A transcript has optional `gene_today` and `from_splice_site` (bases). In a protein search, look on the result for the symbol and on each DNA change for its distance.

For a protein beside an exact DNA name, annotation, transcript, validation, normalization and mapping results can also have `read_as`. Its `said` holds the service's sentences and `not_compared` lists what the service couldn't check.

**Don't just take the first change.** The name may not mean what you think, and three fields say so. If `fits_canonical` is false, the name doesn't fit on the gene's default transcript, and the changes are on another one. If `older_count` is there, the number may come from an older count, and it gives the name in today's count with ClinVar's records of it. `BRAF V640E` and `SOD1 V119L` are such names. If `also_listed` is there, ClinVar lists the same name for another variant too, and a paper may mean that one: `F7 R304Q` is a pathogenic change in many papers and another one by today's numbers. For a DNA change such as `BRCA2 c.6174delT`, it's in `read_as.also_listed`. Each of the `readings` has its own three fields.

**A number that isn't today's.** `SOD1 D90A` is D91A today. When the service knows exactly one change for such a name, the answer has a single entry in `readings` that `means` `another_count`, and no `changes` of its own. `variant` is today's name, `left_out` how many amino acids the older count leaves out, and `clinvar_lists` the name as ClinVar lists it. Show today's name with the changes, because they aren't those of the name that was typed.

## List a gene's variants

`Client::gene` returns what ClinVar holds for a gene, and `Client::gene_variants` goes through everything the service can list. Check `not_listed` in the gene summary for counts of records left out by reason.

```rust no_run
use hgvs_sh::Client;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let gene = client.gene("H3-3A")?.result;
    println!("{} variants, {} pages", gene.variants, gene.pages);

    for variant in client.gene_variants("H3-3A")? {
        let variant = variant?;
        println!("{} {}", variant.hgvs_g, variant.clinvar.variant_id);
    }
    Ok(())
}
```

The iterator asks for the pages itself, `parallel` at a time, and keeps the service's order: along the gene's default transcript, or by position if it has none. Variants without a name on the gene come last. **It ends whole, or with an error.** If a page fails, or the service gets new data in the middle, the last item is a `Failure` whose message says how many of the variants came. New data has the code `list_changed`, so ask again. A gene without a record in ClinVar has zero variants and no error. An unknown gene is `gene_not_found`. `gene` is the service's own symbol and `input` yours. Every part keeps the fields that this version doesn't know in `more`.

## Batches

Requests start at 25 inputs. An iterator that reaches 100 asks the service once for its limit and fills each request up to it. Set `ClientOptions.batch_size` or call `Client::with_batch_size` to choose the size yourself. With an iterator, the client checks the 0.25 second wait after each item arrives. If the iterator pauses, a partly filled request can wait until the next item or the end of input.

Each iterator keeps at most four chunks outstanding by default, or two when the service takes 500 or more inputs in one, including completed replies waiting for their turn. Set `ClientOptions.parallel` or call `Client::with_parallel` with a nonzero value up to 64. With 1, the iterator fetches a chunk when its first row is needed. Dropping an iterator closes its sockets without waiting for DNS or connection setup. Single lookups and serial iteration run on the calling thread.

Pass any iterable yielding strings (arrays, slices, vectors, or lazy iterators) directly, or wrap it in the matching batch request builder to change options. Each result has the name as you typed it in `input`, with any space around it, so you can join it to your own table. Inputs are read chunk by chunk on demand instead of collecting the entire iterator first, preserving input order and per-item `BatchItem::Error` refusals:

```rust no_run
use hgvs_sh::{BatchItem, BatchRequest, CToPBatchRequest, Client};
use std::num::NonZeroUsize;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let batch_size = NonZeroUsize::new(2).ok_or("batch size must be positive")?;
    let client = Client::new(&url)?.with_batch_size(batch_size);

    let parsed: Vec<_> = client
        .parse_batch(["NC_000001.11:g.942934A>T", "not-hgvs"])
        .collect::<Result<Vec<_>, _>>()?;
    assert!(matches!(parsed[0], BatchItem::Ok { .. }));
    assert!(matches!(parsed[1], BatchItem::Error { .. }));

    let proteins: Vec<_> = client
        .c_to_p_batch(
            CToPBatchRequest::new(["NM_004333.6:c.1799T>A"]).three_letter(false),
        )
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(proteins.len(), 1);

    let streamed: Vec<_> = client
        .annotate_batch(
            BatchRequest::new(std::iter::repeat_n("chr7|140753336|A|T", 3))
                .fields(["names", "clinvar"]),
        )
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(streamed.len(), 3);
    assert!(streamed.iter().all(|item| matches!(item, BatchItem::Ok { .. })));

    Ok(())
}
```

## Errors

Failed requests return `Err(Failure)` with direct accessors for `code()`, `status()`, `message()`, `request_id()`, and `details()`:

```rust no_run
use hgvs_sh::Client;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let err = client.parse("not-hgvs").unwrap_err();
    assert_eq!(err.code(), "invalid_input");
    assert_eq!(err.status(), Some(422));
    assert!(!err.message().is_empty());
    assert!(err.request_id().is_some());
    assert!(err.details().is_some());

    Ok(())
}
```

## Settings

`Client::new` reads **nothing** from the environment or configuration files; it always uses the documented defaults (`GRCh38`, `["names", "clinvar"]` on canonical transcripts, batch size `25` until a long batch learns the service's limit, `2` retries, and a 30-second timeout).

Use `ClientOptions::resolve_with_env` to apply the same precedence as `hgvs` (explicit options, `HGVS_*` environment variables other than `HGVS_FORMAT`, profile, TOML config file, defaults), or `ClientOptions::resolve` to ignore the environment and XDG discovery. `HGVS_FORMAT` is a command setting, so `resolve_with_env` ignores it; use `ClientOptions::resolve_with_format` when you want it too. A `Client` built from `ResolvedSettings::build_client` supplies its resolved assembly and fields whenever a call leaves them out:

```rust no_run
use hgvs_sh::{AnnotationRequest, ClientOptions, ClinVar};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let settings = ClientOptions {
        url: Some(url),
        fields: Some(vec!["clinvar".into()]),
        ..Default::default()
    }
    .resolve()?;

    let client = settings.build_client()?;

    let inherited = client.annotate("chr7|140753336|A|T")?;
    assert!(inherited.result.names.is_none());
    assert!(matches!(
        inherited.result.clinvar,
        Some(ClinVar::Records { ref records, .. }) if records[0].variant_id.get() == 13961
    ));

    let overridden = client.annotate(
        AnnotationRequest::new("chr7|140753336|A|T").fields(["names"]),
    )?;
    assert!(overridden.result.clinvar.is_none());
    assert!(overridden.canonical().is_some());

    Ok(())
}
```

## Newer services

**Ask for a new source by name.** Look up its spelling in the service's `fields` with `hgvs info`. Suppose it lists `newsource`. Save the result of `client.annotate(hgvs_sh::AnnotationRequest::new("NM_004333.6:c.1799T>A").fields(["newsource"]))?.result` as `answer`. Read `answer.more.get("newsource")` for the whole source with its original keys. The first unfamiliar path makes the client check the list before sending a variant. The same check applies when you use saved fields.

A field that this version doesn't know stands in `more`, a map on the part of the answer that has it, and is written out again in its place. What stands beside a list of answers is in `envelope`, an object of its own in each answer. `unknown()` of an answer collects the new fields of all its parts. A batch row with an unfamiliar value in a fixed list, such as a new `status`, comes back as `BatchItem::Error` with the code `invalid_response`, and the other rows keep their answers. In a single lookup it is a `Failure`.

## Cancellation

Attach an `Arc<AtomicBool>` to a cloned client with `Client::with_cancel`. The flag is checked before each request, retry, or batch chunk, and cancelling one clone never affects calls on the original client or other clones:

```rust no_run
use hgvs_sh::Client;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let flag = Arc::new(AtomicBool::new(true));
    let cancellable = client.clone().with_cancel(Arc::clone(&flag));
    let err = cancellable.parse("NP_004324.2:p.(V600E)").unwrap_err();
    assert_eq!(err.code(), "cancelled");

    flag.store(false, Ordering::Release);
    let ok = client.parse("NP_004324.2:p.(V600E)")?;
    assert_eq!(ok.result.hgvs, "NP_004324.2:p.(Val600Glu)");

    Ok(())
}
```

## Reusing a client

`Client` is `Clone`, `Send`, and `Sync`. Reuse one `Client` (or clones of it) across lookups and threads to share its HTTP connection pool, and call `Client::close` when shutting down pooled connections:

```rust no_run
use hgvs_sh::Client;
use std::thread;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL").unwrap_or_else(|_| "https://hgvs.sh".into());
    let client = Client::new(&url)?;

    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = [
            "NM_004333.6:c.1799T>A",
            "NM_004333.6:c.1799T>A",
        ]
        .into_iter()
        .map(|variant| {
            let worker = client.clone();
            scope.spawn(move || worker.c_to_p(variant))
        })
        .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("worker panicked"))
            .collect::<Result<Vec<_>, _>>()
    })?;

    assert_eq!(results.len(), 2);
    assert_eq!(
        results[0].result.protein.hgvs_p.as_deref(),
        Some("NP_004324.2:p.(Val600Glu)")
    );
    client.close();
    Ok(())
}
```

Dual-licensed under MIT or Apache-2.0.
