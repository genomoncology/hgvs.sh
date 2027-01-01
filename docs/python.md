# hgvs-sh (Python)

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` or pass `url` to name a service you can use.

Typed Python client for the `hgvs.sh` HTTP API, built with PyO3 over the shared Rust SDK. No reference downloads, no subprocesses, and no requests at import.

For files, see [the Python guide](guides/python.md). Use `open_vcf` for repeated questions and notes, `stream_vcf` for one pass and `open_table` to preview and annotate CSV, TSV, JSON Lines and Excel files. Set `lookup=False` for local work. Only `to_polars` and `to_pandas` need the respective data frame library.

Each opener takes `client=hgvs.Client(...)`. Otherwise the reader keeps the module configuration or computer settings in effect at open. After a process has opened a file, start new processes with `spawn` or `forkserver`. Open a separate handle on each thread.

After counting VCF matches, check `vcf.progress().failed` for failed lookups. Choices and diagrams report this number in `failed` when positive. Counts can then be too low.

`open_vcf` takes `transcripts` as for `annotate`. Use `vcf.rows(filter=..., columns=..., order=...)` for a list of `VcfRecord` dictionaries. The keys match `VCF_COLUMNS`. A column with gaps also has a key ending in `_state`. For example, a dot in ID gives `None` with state `missing`. A refused protein gives `None` with state `refused` even without the prediction column.

With the `two_hits` filter, each indexed result adds `partners`, the list of original data row numbers (`row`, starting at one) and changes (`change`) on the opposite copy. If either change overlaps several genes, `gene` names one they share. Each partner appears once. A stream carries the same list on each alternate allele. In the diagrams, only `whole` and `total` keep their filters with `two_hits` because another condition would retest both partners.

Use `vcf.rows(columns=["gene", "consequence", "clinvar", "warnings"])` to read the service's warnings alongside the original values. The same columns work in pandas and Polars. A successful lookup with no warnings gives `""`. A refused allele gives a null and `warnings_state` of `refused`. In `stream_vcf`, each successful ALT has a `warnings` string.

`open_table` takes `sheet`, `header_row`, `assembly`, `on` and the column selectors in the guide. Use `correct(row, text)` or `restore(row)` before previewing the plan. Both return the revised row. After annotating, `reasons()` gives counts and examples and `differences()` lists disagreements with ClinVar.

Moving existing code from Biocommons `hgvs`? Follow the [Biocommons migration guide](migrate-from-biocommons.md).

## Install

`hgvs-sh` is not published to PyPI yet. Build and install a wheel from a checkout of this repository (requires Rust 1.95+ and `maturin`):

```sh
maturin build --release --manifest-path sdk/python/Cargo.toml --locked
pip install target/wheels/hgvs_sh-*.whl
```

A plain `http://` address works only on this computer, unless you pass `allow_insecure_http=True`. Others on the network can then read what you send.

Import the package as `hgvs_sh` (commonly aliased to `hgvs`):

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"), assembly="GRCh38")
parsed = hgvs.parse("NC_000001.11:g.942934A>T")
assert parsed.hgvs == "NC_000001.11:g.942934A>T"
assert parsed.syntax == "hgvs.g"
```

## Single lookups

Every operation works at module level and on an isolated `Client`:

```python
import os
import hgvs_sh as hgvs

url = os.environ.get("HGVS_URL", "https://hgvs.sh")
with hgvs.Client(url=url, assembly="GRCh38") as client:
    service = client.info()
    assert service.assemblies[0].name == "GRCh38"
    assert service.limits.max_batch_size > 0

    parsed = client.parse("NP_004324.2:p.(V600E)")
    assert parsed.hgvs == "NP_004324.2:p.(Val600Glu)"

    check = client.validate("NC_000001.11:g.942934A>T", check_ref=True)
    assert check.valid is False
    assert check.reference_ok is False

    norm = client.normalize("NC_000001.11:g.12722688_12722689delTT", shift="3prime")
    assert norm.allele_key.pos == 12722695

    txs = client.transcripts("NC_000001.11:g.2000000C>T")
    assert txs.names is not None
    assert any(row.gene == "CFAP74" for row in txs.names)

    mapped_c = client.g_to_c(
        "NC_000007.14:g.140753336A>T", transcript="NM_004333.6"
    )
    assert mapped_c.hgvs_c == "NM_004333.6:c.1799T>A"

    mapped_g = client.c_to_g("NM_004333.6:c.1799T>A")
    assert mapped_g.hgvs_g == "NC_000007.14:g.140753336A>T"

    projection = client.c_to_p("NM_004333.6:c.1799T>A")
    assert projection.protein.prediction == "known"
    assert projection.protein.hgvs_p == "NP_004324.2:p.(Val600Glu)"

    ann = client.annotate(
        "chr7|140753336|A|T",
        transcripts="canonical",
        fields=["names", "clinvar"],
    )
    assert ann.canonical is not None
    assert ann.canonical.mane_ensembl == "ENST00000646891.2"
    assert ann.canonical.protein is not None
    assert ann.canonical.protein.hgvs_p == "NP_004324.2:p.(Val600Glu)"
    assert ann.clinvar is not None
    assert ann.clinvar.records is not None
    assert ann.clinvar.records[0].variant_id == 13961
```

`transcripts` and `annotate` return the same `AnnotationResult`. The former lists all names without `protein`, `consequence` and `so_terms`. In `annotate`, request `names.mane_ensembl` or `names` for a transcript’s MANE partner when available. `consequence` and `so_terms` are `None` when the service does not send them. An empty `so_terms` list means no term matches. A ClinVar record's `conditions` and `submissions` are `None` unless you name `clinvar.records.conditions` or `clinvar.records.submissions`, which `clinvar` doesn't cover. Name `gnomad` to get how common a variant is. Check its `status` before you read a number: `not_covered` has none, and doesn't mean that the variant is rare. The `hgvs_c` field holds coding `c.` and noncoding `n.` names. The `hgvs_g` field holds nuclear `g.` and mitochondrial `m.` names.

**A position without its genome build can fit both builds.** `17|7577538|C|T` lies in another gene on GRCh38 than on GRCh37, where it is *TP53* R248Q. `same_number_on_other_build` then has the other place and a sentence, `message`, so show it. Give `assembly="GRCh38"`, in the call or on the client, and it stays away. A build from `HGVS_ASSEMBLY` or a settings file keeps it. `names[].note` has a sentence too, where the genome has other bases than the transcript, so that a paper can have another name for the change.

**`no_match` doesn't always mean that ClinVar lacks the change.** It has some only together with others, or as a haplotype. `clinvar.elsewhere()` says so in a few words, such as `Only together with others`, so show it in place of "no record". `only_together` and `as_haplotype` have the numbers of the records and the other changes. ClinVar's classification there isn't about the change alone.

A record at the same genomic place may describe another change on the transcript you named. On a ClinVar miss, look for `clinvar.at_place`. Its `message` explains, `address` opens the genomic place and `hgvs_c` names the change there when known. Older services omit this field.

**ClinVar lists some names for another change** than the one that the name means. *COL18A1* `NM_001379500.1:c.2832A>C` is one. `clinvar.listed_by_name` has those records, each with its `variant_id`, the `name` and the `change`. It can stand beside `records`, so show it before the classification: whoever typed that name may mean the other change. An entry with a `place` says why nobody can tell whether it's another change.

A tumor tier has `kind` set to `somatic_clinical_impact`. A submission can have `somatic` in `origins` even when its classification is `germline`.

**A tumor tier is about one use:** diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, or for a poorer outlook, so never show it alone. `classification.summary()` gives `Tier I - Strong, for resistance to a drug (1)`, with the number of submissions. ClinVar's own words are in `classification.statements`. If the summary is the tier alone, the service doesn't say what it is about.

A row’s `canonical` flag marks the default. Its `label` gives the first applicable designation in this order — `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical), `refseq_select` (NCBI RefSeq Select outside MANE), `listed` (operator list). Readers preserve other labels.

## What a variant is at a glance

```python
import os
import hgvs_sh as hgvs

with hgvs.Client(url=os.environ.get("HGVS_URL", "https://hgvs.sh")) as client:
    answer = client.annotate("NM_004333.6:c.1799T>A")
    for line in answer.summary or []:
        print(line.about, "-", line.finding, *(line.warnings or []))
        if line.about == "frequency" and line.open:
            print(client.open_line(answer, line))
```

`summary` has a line for each kind of evidence, as on the variant's web page. `open_line` asks for everything behind a line, in one call: it returns a `Gene` for the line about a gene, and otherwise the variant with the parts that the line is about. A line without `open` has nothing more. `rest` is the rest of the line, and `source` says who found it. `nothing_found` has the sources that were searched without a finding, and `not_held` what the service doesn't have.

One variant has its summary unless you choose `fields` or all transcripts. For a list, name `summary` in `fields`. An older service sends none, so `summary` can be `None`. `about` is open: a new source brings a new word. `info().fields` says what each path in `fields` means.

## Find a variant by its protein change

`search` takes a gene and a protein change, or the name that a paper gives a variant:

```python
import os
import hgvs_sh as hgvs

url = os.environ.get("HGVS_URL", "https://hgvs.sh")
with hgvs.Client(url=url, assembly="GRCh38") as client:
    found = client.search("BRAF V600E")
    assert found.kind == "changes" and found.changes is not None
    assert [change.hgvs_c for change in found.changes] == [
        "NM_004333.6:c.1799T>A",
        "NM_004333.6:c.1799_1800delinsAA",
    ]

    paper = client.search("KCND3:c.1798G>A (p.Gly600Arg)")
    assert paper.kind == "variant" and paper.read_as is not None
    assert paper.read_as.name == "NM_001378969.1:c.1798G>A"
    assert paper.read_as.chose_default_transcript
    assert paper.hgvs_g == "NC_000001.11:g.111776247C>T"
```

For a shared number such as `rs334`, read each `NumberedVariant` with its own ClinVar record. The first change has no priority. For a number such as `rs2210` the changes come from dbSNP, because ClinVar doesn't list it. They have no `variant_id`, and `clinvar` says whether ClinVar has a record of the change. The optional `combinations` lists ClinVar IDs for combinations under the same number.

Several DNA changes can give one protein change. `search` lists those that we found, each with ClinVar's status. For some protein changes, such as an insertion or a frameshift, it lists only those in ClinVar. If one stands out, the service gives its `answer.address` and says why in `answer.because`. Read the reason before deciding. If none stands out or the service predates this field, `answer` is `None`. `kind` says which answer you have: `"changes"`, `"readings"` for an `X` that can mean a stop or any change, `"number"` for several changes in `variants` under one `number`, `"variant"` for one variant with `read_as` beside it, or `"unknown"` for an answer that is newer than this package. Its fields are then in `more`. `read_as` says which transcript and build the name was read on, and `not_compared` lists the parts of it that nobody checked. `input` is the name as you typed it. `annotate` takes exact names only.

**Don't just take the first change.** The name may not mean what you think, and three fields say so. If `fits_canonical` is false, the name doesn't fit on the gene's default transcript, and the changes are on another one. If `older_count` is there, the number may come from an older count, and it gives the name in today's count with ClinVar's records of it. `BRAF V640E` and `SOD1 V119L` are such names. If `also_listed` is there, ClinVar lists the same name for another variant too, and a paper may mean that one: `F7 R304Q` is a pathogenic change in many papers and another one by today's numbers. For a DNA change such as `BRCA2 c.6174delT`, it's in `read_as.also_listed`. Each of the `readings` has its own three fields.

**A number that isn't today's.** `SOD1 D90A` is D91A today. When the service knows exactly one change for such a name, the answer has a single entry in `readings` that `means` `another_count`, and no `changes` of its own. `variant` is today's name, `left_out` how many amino acids the older count leaves out, and `clinvar_lists` the name as ClinVar lists it. If `clinvar_lists` is missing, ClinVar doesn't list the typed name. Unless today's number was typed beside it, only our count ties it to the change, and it can be a slip. Ask to check the number in the source. Show today's name with the changes, because they aren't those of the name that was typed.

## List a gene's variants

`gene` returns what ClinVar holds for a gene, and `gene_variants` goes through everything the service can list. Check `not_listed` in the gene summary for counts of records left out by reason.

```python
import os
import hgvs_sh as hgvs

url = os.environ.get("HGVS_URL", "https://hgvs.sh")
with hgvs.Client(url=url, assembly="GRCh38") as client:
    gene = client.gene("H3-3A")
    assert gene.gene == "H3-3A"
    seen = [variant.hgvs_g for variant in client.gene_variants("H3-3A")]
    assert len(seen) == gene.variants
```

The iterator asks for the pages itself, `parallel` at a time, and keeps the service's order: along the gene's default transcript, or by position if it has none. Variants without a name on the gene come last. **It ends whole, or with an error.** If a page fails, or the service gets new data in the middle, it raises an error that says how many of the variants came. New data has the code `list_changed`, so ask again. A gene without a record in ClinVar has zero variants and no error. An unknown gene raises `NotFoundError`. Every part keeps the fields that this version doesn't know in `more`.

## Batches and streaming

Requests start at 25 variants. A batch of 100 or more asks the service once for its limit and fills each request up to it. Use `hgvs.Client(batch_size=25)` to choose the size yourself. With an iterator, the client checks the 0.25 second wait after each item arrives. If the iterator pauses, a partly filled request can wait until the next item or the end of input.

Batch calls keep up to four requests in flight by default, or two when the service takes 500 or more variants in one. Use `hgvs.Client(parallel=2)` to set the limit per call from 1 to 64. Set it to 1 to fetch one chunk at a time. Results stay in input order.

Pass any list or other iterable of strings to keep input order and preserve per-item errors as `ItemError` values instead of losing the good rows. Tell them apart with `isinstance(item, hgvs.ItemError)`, which every type checker follows. Each result has the name as you typed it in `input`, with any space around it, so you can join it to your own table. Use `annotate_iter` to read inputs lazily chunk by chunk:

```python
import os
import hgvs_sh as hgvs

url = os.environ.get("HGVS_URL", "https://hgvs.sh")
with hgvs.Client(url=url, batch_size=2) as client:
    outcomes = client.parse(["NC_000001.11:g.942934A>T", "not-hgvs"])
    assert outcomes[0].ok is True
    assert outcomes[1].ok is False
    assert isinstance(outcomes[1], hgvs.ItemError)
    assert outcomes[1].input == "not-hgvs"
    assert outcomes[1].error.code == "invalid_input"

    streamed = list(
        client.annotate_iter(
            ("chr7|140753336|A|T" for _ in range(3)),
            transcripts="canonical",
            fields=["names", "clinvar"],
        )
    )
    assert len(streamed) == 3
    assert all(item.ok for item in streamed)
```

## Protein predictions

For `c_to_p`, `protein.prediction` is `"known"`, `"unknown"`, or `"absent"`. When absent, `protein.hgvs_p` is `None`. A refusal is an error. A change at the first or second base of a splice site usually gives [`p.?`](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/). A donor that changes from GT to GC can still work. For `NM_004333.6:c.1860+2T>C` the consequence is `splice_donor` but the prediction is `absent`. A changed start codon gives `p.(Met1?)`, because [HGVS](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/) says that its effect is unknown and doesn't allow a name such as `p.(Met1Val)`. Both have the prediction `unknown`, so read `prediction` and don't search the name for a question mark.

A name that you type on a transcript keeps its protein where the genome has another base there: on GRCh37, `annotate` gives `NM_000051.4:c.5947dup` the protein `p.(Ser1983LysfsTer6)`. An older service refuses that name.

In `annotate`, a refused protein has `prediction == "refused"` and an `error` on that protein. This happens where the genome has more or fewer bases than the transcript.

An insertion or duplication exactly between an exon and its intron, such as `c.1860_1860+1insA` or `c.1860dup`, gives `p.?` too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site. For others inside an exon, close to its edge, the service names a protein. The client reports the service answer directly without rewriting it.

## Newer services

**Ask for a new source by name.** Look up its spelling in the service's `fields` with `hgvs info`. Suppose it lists `newsource`. Save the result of `hgvs.annotate("NM_004333.6:c.1799T>A", fields=["newsource"])` as `answer`. Read `answer.more["newsource"]` for the whole source with its original keys. The first unfamiliar path makes the client check the list before sending a variant. The same check applies when you use saved fields.

A field that this version doesn't know stands in `more`, a dictionary with the service's names, on the part of the answer that has it. `to_dict()` puts it in its place. What stands beside a list of answers is in `envelope`, an object of its own in each answer. An exception has the new fields of the whole reply in `more`. A batch row with an unfamiliar value in a fixed list, such as a new `prediction`, comes back as an `ItemError` with the code `invalid_response`, and the other rows keep their answers. In a single lookup it raises `TransportError`.

## Threading and multiprocessing

Network calls release the GIL so other Python threads keep running, and a single `Client` may be shared across threads. `Ctrl-C` interrupts a call on Python's main thread within a second (including while connecting or completing a TLS handshake) without cancelling calls running on other threads.

On Linux, forked child processes automatically open a fresh connection pool instead of reusing the parent's sockets. On macOS, use `multiprocessing`'s default `spawn` start method: Python itself documents `fork` as unsafe on macOS.

## Errors

Failed requests raise subclasses of `hgvs.HgvsError` (`InvalidInputError`, `ReferenceMismatchError`, `NotFoundError`, `LimitError`, `AuthError`, `RateLimitError`, `ConfigError`, `TransportError`). Every exception carries `code`, `message`, `details`, `request_id`, and `status`. When a later chunk of a batch fails, the exception also carries `completed` and `first_unfinished` (counted from 1):

```python
import os
import hgvs_sh as hgvs

url = os.environ.get("HGVS_URL", "https://hgvs.sh")
with hgvs.Client(url=url) as client:
    try:
        client.parse("not-hgvs")
    except hgvs.InvalidInputError as exc:
        assert exc.code == "invalid_input"
        assert exc.status == 422
```
