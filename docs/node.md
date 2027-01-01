# hgvs-sh (Node.js / TypeScript)

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` or pass `url` to name a service you can use.

Typed Node.js ES module client for the `hgvs.sh` HTTP API, built with Node-API over the shared Rust SDK. Calls run on a small bounded native thread pool independent of Node's libuv pool so the event loop, file reads, and name lookups never block. No reference downloads, no subprocesses, and no requests at import.

Requires Node.js 22 or later.

## Install

`hgvs-sh` is not published to npm yet. Build and install a tarball from a checkout of this repository (requires Rust 1.95+ and Node.js 22+):

```sh
cargo build --release --locked --manifest-path sdk/typescript/Cargo.toml
mkdir -p sdk/typescript/native
cp target/release/libhgvs_sh_node.dylib "sdk/typescript/native/$(node -p 'process.platform + "-" + process.arch').node" # Linux: libhgvs_sh_node.so
npm --prefix sdk/typescript ci
npm --prefix sdk/typescript run build
(cd sdk/typescript && npm pack)
npm install ./sdk/typescript/hgvs-sh-0.1.0.tgz
```

In Git Bash on Windows x64, use `hgvs_sh_node.dll` in place of `libhgvs_sh_node.dylib`.

A plain `http://` address works only on this computer, unless you pass `allowInsecureHttp: true`. Others on the network can then read what you send.

Import the package as an ES module:

```js
import assert from "node:assert/strict";
import * as hgvs from "hgvs-sh";

hgvs.configure({ url: process.env.HGVS_URL ?? "https://hgvs.sh", assembly: "GRCh38" });
const parsed = await hgvs.parse("NC_000001.11:g.942934A>T");
assert.equal(parsed.hgvs, "NC_000001.11:g.942934A>T");
assert.equal(parsed.syntax, "hgvs.g");
```

## Single lookups

Every operation works at module level and on an isolated client returned by `createClient(...)`:

```js
import assert from "node:assert/strict";
import * as hgvs from "hgvs-sh";

const url = process.env.HGVS_URL ?? "https://hgvs.sh";
const client = hgvs.createClient({ url, assembly: "GRCh38" });
try {
  const service = await client.info();
  assert.equal(service.assemblies[0]?.name, "GRCh38");
  assert.ok(service.limits.maxBatchSize > 0);

  const parsed = await client.parse("NP_004324.2:p.(V600E)");
  assert.equal(parsed.hgvs, "NP_004324.2:p.(Val600Glu)");

  const check = await client.validate("NC_000001.11:g.942934A>T", { checkRef: true });
  assert.equal(check.valid, false);
  assert.equal(check.referenceOk, false);

  const norm = await client.normalize("NC_000001.11:g.12722688_12722689delTT", {
    shift: "3prime",
  });
  assert.equal(norm.alleleKey.pos, 12722695);

  const txs = await client.transcripts("NC_000001.11:g.2000000C>T");
  assert.ok(txs.names?.some((row) => row.gene === "CFAP74"));

  const mappedC = await client.gToC("NC_000007.14:g.140753336A>T", {
    transcript: "NM_004333.6",
  });
  assert.equal(mappedC.hgvsC, "NM_004333.6:c.1799T>A");

  const mappedG = await client.cToG("NM_004333.6:c.1799T>A");
  assert.equal(mappedG.hgvsG, "NC_000007.14:g.140753336A>T");

  const { protein } = await client.cToP("NM_004333.6:c.1799T>A");
  assert.equal(protein.prediction, "known");
  assert.equal(protein.hgvsP, "NP_004324.2:p.(Val600Glu)");

  const ann = await client.annotate("chr7|140753336|A|T", {
    transcripts: "canonical",
    fields: ["names", "clinvar"],
  });
  assert.equal(ann.canonical?.protein?.hgvsP, "NP_004324.2:p.(Val600Glu)");
  assert.equal(ann.clinvar?.records?.[0]?.variantId, 13961);
} finally {
  client.close();
}
```

`transcripts` returns the same record as `annotate` with all transcript fields except `protein`, `consequence` and `soTerms`. Its `canonical` helper returns the only default row, or `undefined` when zero or several rows qualify. `gToC` returns one such row directly. `hgvsC` holds coding (`c.`) and noncoding (`n.`) names. `hgvsG` holds genomic (`g.`) and mitochondrial (`m.`) names. A ClinVar record has `conditions` and `submissions` only when you name `clinvar.records.conditions` or `clinvar.records.submissions`, which `clinvar` doesn't cover. Name `gnomad` to get how common a variant is. Check its `status` before you read a number: `not_covered` has none, and doesn't mean that the variant is rare. Select `names.mane_ensembl` or `names` in `fields` to include `maneEnsembl` when a MANE partner exists. In an annotation, `consequence` and `soTerms` are missing when the service does not send them. An empty `soTerms` array means no term matches.

**A position without its genome build can fit both builds.** `17|7577538|C|T` lies in another gene on GRCh38 than on GRCh37, where it is *TP53* R248Q. `sameNumberOnOtherBuild` then has the other place and a sentence, `message`, so show it. Give `assembly: "GRCh38"`, in the call or on the client, and it stays away. A build from `HGVS_ASSEMBLY` or a settings file keeps it. `names[].note` has a sentence too, where the genome has other bases than the transcript, so that a paper can have another name for the change.

**`no_match` doesn't always mean that ClinVar lacks the change.** It has some only together with others, or as a haplotype. `clinvarElsewhere(clinvar)` says so in a few words, such as `Only together with others`, so show it in place of "no record". `onlyTogether` and `asHaplotype` have the numbers of the records and the other changes. ClinVar's classification there isn't about the change alone.

A record at the same genomic place may describe another change on the transcript you named. On a ClinVar miss, look for `clinvar.atPlace`. Its `message` explains, `address` opens the genomic place and `hgvsC` names the change there when known. Older services omit this field.

**ClinVar lists some names for another change** than the one that the name means. *COL18A1* `NM_001379500.1:c.2832A>C` is one. `clinvar.listedByName` has those records, each with its `variantId`, the `name` and the `change`. It can stand beside `records`, so show it before the classification: whoever typed that name may mean the other change. An entry with a `place` says why nobody can tell whether it's another change.

A tumor tier has `kind` set to `somatic_clinical_impact`. A submission can have `somatic` in `origins` even when its classification is `germline`.

**A tumor tier is about one use:** diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, or for a poorer outlook, so never show it alone. `classificationSummary(classification)` gives `Tier I - Strong, for resistance to a drug (1)`, with the number of submissions. ClinVar's own words are in `classification.statements`. If the summary is the tier alone, the service doesn't say what it is about.

The first applicable `label` wins in this order — `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical), `refseq_select` (NCBI RefSeq Select outside MANE), `listed` (a private service’s list). The client preserves other text. The row’s `canonical` flag tells you whether it is the default.

## What a variant is at a glance

```js
import * as hgvs from "hgvs-sh";

const client = hgvs.createClient({ url: process.env.HGVS_URL ?? "https://hgvs.sh" });
try {
  const answer = await client.annotate("NM_004333.6:c.1799T>A");
  for (const line of answer.summary ?? []) {
    console.log(line.about, "-", line.finding, ...(line.warnings ?? []));
    if (line.about === "frequency" && line.open) console.log(await client.openLine(answer, line));
  }
} finally {
  client.close();
}
```

`summary` has a line for each kind of evidence, as on the variant's web page. `openLine` asks for everything behind a line, in one call: it returns a `Gene` for the line about a gene, and otherwise the variant with the parts that the line is about. A line without `open` has nothing more. `rest` is the rest of the line, and `source` says who found it. `nothingFound` has the sources that were searched without a finding, and `notHeld` what the service doesn't have.

One variant has its summary unless you choose `fields` or all transcripts. For a list, name `summary` in `fields`. An older service sends none, so `summary` can be missing. `about` is open: a new source brings a new word. `fields` in the reply of `info()` says what each path means.

## Find a variant by its protein change

`search` takes a gene and a protein change, or the name that a paper gives a variant:

```js
import assert from "node:assert/strict";
import * as hgvs from "hgvs-sh";

const url = process.env.HGVS_URL ?? "https://hgvs.sh";
const client = hgvs.createClient({ url, assembly: "GRCh38" });
try {
  const found = await client.search("BRAF V600E");
  assert.equal(found.kind, "changes");
  assert.deepEqual(found.changes?.map((change) => change.hgvsC), [
    "NM_004333.6:c.1799T>A",
    "NM_004333.6:c.1799_1800delinsAA",
  ]);

  const paper = await client.search("KCND3:c.1798G>A (p.Gly600Arg)");
  assert.equal(paper.kind, "variant");
  assert.equal(paper.readAs?.name, "NM_001378969.1:c.1798G>A");
  assert.equal(paper.readAs?.choseDefaultTranscript, true);
  assert.equal(paper.hgvsG, "NC_000001.11:g.111776247C>T");
} finally {
  client.close();
}
```

For a shared number such as `rs334`, read each `NumberedVariant` with its own ClinVar record. The first change has no priority. For a number such as `rs2210` the changes come from dbSNP, because ClinVar doesn't list it. They have no `variantId`, and `clinvar` says whether ClinVar has a record of the change. The optional `combinations` lists ClinVar IDs for combinations under the same number.

Several DNA changes can give one protein change. `search` lists those that we found, each with ClinVar's status. For some protein changes, such as an insertion or a frameshift, it lists only those in ClinVar. If one stands out, the service gives its `answer.address` and says why in `answer.because`. Read the reason before deciding. If none stands out or the service predates this field, `answer` is `undefined`. `kind` says which answer you have: `"changes"`, `"readings"` for an `X` that can mean a stop or any change or for a number that isn't today's, `"number"` for several changes in `variants` under one `number`, `"variant"` for one variant with `readAs` beside it, or `"unknown"` for an answer that is newer than this package. Its fields are then in `more`. `readAs` says which transcript and build the name was read on, and `notCompared` lists the parts of it that nobody checked. `input` is the name as you typed it. `annotate` takes exact names only.

**A number that isn't today's.** `SOD1 D90A` is D91A today. When the service knows exactly one change for such a name, `readings` has a single entry that `means` `"another_count"`. `variant` is today's name, `leftOut` how many amino acids the older count leaves out, and `clinvarLists` the name as ClinVar lists it. If `clinvarLists` is missing, ClinVar doesn't list the typed name. Unless today's number was typed beside it, only our count ties it to the change, and it can be a slip. Ask to check the number in the source. Show today's name with the changes, because they aren't those of the name that was typed.

Read `somaticOnly` on a ClinVar record with its germline classification. Its `count` of `total` submissions came from tumors alone. Display its `message` with that record. A gene record can also have `listedByName`. A transcript can have `geneToday` and `fromSpliceSite` (bases). In a protein search, look on the result for the symbol and on each DNA change for its distance.

For a protein beside an exact DNA name, annotation, transcript, validation, normalization and mapping results can also have `readAs`. Its `said` holds the service's sentences and `notCompared` lists what the service couldn't check.

**Don't just take the first change.** The name may not mean what you think, and three fields say so. If `fitsCanonical` is false, the name doesn't fit on the gene's default transcript, and the changes are on another one. If `olderCount` is there, the number may come from an older count, and it gives the name in today's count. `BRAF V640E` and `SOD1 V119L` are such names. If `alsoListed` is there, ClinVar lists the same name for another variant too, and a paper may mean that one: `F7 R304Q` is a pathogenic change in many papers and another one by today's numbers. For a DNA change such as `BRCA2 c.6174delT`, it's in `readAs.alsoListed`. Each of the `readings` has its own three fields.

## List a gene's variants

`gene` returns what ClinVar holds for a gene, and `geneVariants` goes through everything the service can list. Check `notListed` in the gene summary for counts of records left out by reason.

```js
import assert from "node:assert/strict";
import * as hgvs from "hgvs-sh";

const url = process.env.HGVS_URL ?? "https://hgvs.sh";
const client = hgvs.createClient({ url, assembly: "GRCh38" });
try {
  const gene = await client.gene("H3-3A");
  assert.equal(gene.gene, "H3-3A");
  const seen = [];
  for await (const variant of client.geneVariants("H3-3A")) {
    seen.push(variant.hgvsG);
  }
  assert.equal(seen.length, gene.variants);
} finally {
  client.close();
}
```

The iterator asks for the pages itself, `parallel` at a time, and keeps the service's order: along the gene's default transcript, or by position if it has none. Variants without a name on the gene come last. **It ends whole, or with an error.** If a page fails, or the service gets new data in the middle, it throws an error that says how many of the variants came. New data has the code `list_changed`, so ask again. A gene without a record in ClinVar has zero variants and no error. An unknown gene throws a `NotFoundError`. Every part keeps the fields that this version doesn't know in `more`.

## Batches and streaming

Requests start at 25 variants. A batch of 100 or more asks the service once for its limit and fills each request up to it. Use `hgvs.createClient({ batchSize: 25 })` to choose the size yourself. With an iterator, the client checks the 0.25 second wait after each item arrives. If the iterator pauses, a partly filled request can wait until the next item or the end of input.

Batch calls keep up to four requests in flight by default, or two when the service takes 500 or more variants in one. Use `hgvs.createClient({ parallel: 2 })` to set the limit per call from 1 to 64. Set it to 1 to fetch one chunk at a time. Results stay in input order.

Pass any array or iterable of strings to keep input order and preserve per-item errors as `ItemError` entries (`ok: false`) alongside results (`ok: true`). TypeScript narrows on `item.ok`. Each result has the name as you typed it in `input`, with any space around it, so you can join it to your own table. Use `annotateStream` for sync or async iterables read lazily chunk by chunk:

```js
import assert from "node:assert/strict";
import * as hgvs from "hgvs-sh";

const url = process.env.HGVS_URL ?? "https://hgvs.sh";
const client = hgvs.createClient({ url, batchSize: 2 });
try {
  const outcomes = await client.parse(["NC_000001.11:g.942934A>T", "not-hgvs"]);
  const [first, second] = outcomes;
  if (!first || !first.ok) {
    throw new Error("expected first entry to succeed");
  }
  if (!second || second.ok) {
    throw new Error("expected second entry to be an ItemError");
  }
  assert.equal(second.error.code, "invalid_input");

  async function* variants() {
    yield "chr7|140753336|A|T";
    yield "chr7|140753336|A|T";
    yield "chr7|140753336|A|T";
  }

  let count = 0;
  for await (const item of client.annotateStream(variants(), {
    transcripts: "canonical",
    fields: ["names", "clinvar"],
  })) {
    if (!item.ok) {
      throw new Error(`unexpected item error: ${item.error.code}`);
    }
    count += 1;
  }
  assert.equal(count, 3);
} finally {
  client.close();
}
```

## Protein predictions

For `cToP`, `protein.prediction` is `"known"`, `"unknown"`, or `"absent"`. An absent prediction omits `protein.hgvsP`. A refusal is an error. A change at the first or second base of a splice site usually gives [`p.?`](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/). A donor that changes from GT to GC can still work. For `NM_004333.6:c.1860+2T>C` the consequence is `splice_donor` but the prediction is `absent`. A changed start codon gives `p.(Met1?)`, because [HGVS](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/) says that its effect is unknown and doesn't allow a name such as `p.(Met1Val)`. Both have the prediction `unknown`, so read `prediction` and don't search the name for a question mark. An insertion or duplication exactly between an exon and its intron, such as `c.1860_1860+1insA` or `c.1860dup`, gives `p.?` too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site. For others inside an exon, close to its edge, the service names a protein.

A name that you type on a transcript keeps its protein where the genome has another base there: on GRCh37, `annotate` gives `NM_000051.4:c.5947dup` the protein `p.(Ser1983LysfsTer6)`. An older service refuses that name.

In an annotation, `protein.prediction` can also be `"refused"`, with details in `protein.error`. This happens where the genome has more or fewer bases than the transcript.

## Newer services

**Ask for a new source by name.** Look up its spelling in the service's `fields` with `hgvs info`. Suppose it lists `newsource`. Save the result of `await hgvs.annotate("NM_004333.6:c.1799T>A", { fields: ["newsource"] })` as `answer`. Read `answer.more?.newsource` for the whole source with its original keys. The first unfamiliar path makes the client check the list before sending a variant. The same check applies when you use saved fields.

A field that this version doesn't know stands in `more`, an object with the service's names, on the part of the answer that has it. What stands beside a list of answers is in `envelope`, an object of its own in each answer. An error has the new fields of the whole reply in `more`. Without such a field there is no `more`. For name lookups, whole numbers beyond 2^53 are rounded, as with any JSON in Node. A batch row with an unfamiliar value in a fixed list, such as a new `prediction`, comes back with `ok: false` and the code `invalid_response`, and the other rows keep their answers. In a single lookup it rejects with `TransportError`.

## Event loop, cancellation, and workers

- A native pool starts up to eight calls at a time, each with its own batch request limit, leaving Node's shared libuv pool free for `fs` and `dns` work. Time spent waiting in that queue does not count toward `timeoutMs`, which starts when a worker begins the HTTP request.
- Pass `{ signal }` with any `AbortSignal` to reject immediately with `signal.reason` and stop any later retry or batch chunk without affecting other calls on the same client.
- Pending calls keep the Node process alive (like `fetch`), even if your program keeps no reference to the client; idle clients do not.
- Each `worker_threads` worker can load and use `hgvs-sh` independently, and ending one worker does not affect any other.

## Errors

Failed requests reject with subclasses of `HgvsError` (`InvalidInputError`, `ReferenceMismatchError`, `NotFoundError`, `LimitError`, `AuthError`, `RateLimitError`, `ConfigError`, `TransportError`), all extending `Error`. Every error carries `code`, `message`, `details`, `requestId`, `status`, and `docsUrl`. When a later chunk of a batch fails, the error also carries `completed` and 1-based `firstUnfinished`:

```js
import assert from "node:assert/strict";
import * as hgvs from "hgvs-sh";

const url = process.env.HGVS_URL ?? "https://hgvs.sh";
const client = hgvs.createClient({ url });
try {
  await client.parse("not-hgvs");
  assert.fail("expected InvalidInputError");
} catch (err) {
  if (!(err instanceof hgvs.InvalidInputError)) {
    throw err;
  }
  assert.equal(err.code, "invalid_input");
  assert.equal(err.status, 422);
} finally {
  client.close();
}
```

## VCFs and tables

Start with [a small VCF](guides/node.md). Each opener accepts a path and options. Set `lookup: false` for offline work. By default a question that needs annotations, a VCF stream or an annotated VCF save sends the variant coordinates and changes to the service. A table sends names only during `annotate()`. Headers, samples, paths, unrelated cells and notes stay local. The opener keeps the service chosen by `client` from `createClient`, then `configure`, then the same settings as a name lookup. The client currently rejects nonempty API keys.

- `await openVcf(path, options)` builds an index. Options include `assembly`, `sample`, `ped`, `roles` (child, father, mother, sex, tumor, normal and overrule) and `transcripts` (canonical, all or a list). Ask `count({ filter })`, `rows({ filter, columns, order })`, `choices(field)`, `unreadable()` for skipped rows or `progress()` for held requests. Repeat a question to retry. Get the diagram counts and their filter lines with `familyCounts`, `tumorNormalCounts`, `shareBars` and `effectBars`. All four take `{ within }` and the bars also take `who` (child or tumor).
- After counting VCF matches, check `(await vcf.progress()).failed` for failed lookups. Choices and diagrams report this number in `failed` when positive. Counts can then be too low.
- With the `two_hits` filter, each indexed result adds `partners`, the list of original data row numbers (`row`, starting at one) and changes (`change`) on the opposite copy. If either change overlaps several genes, `gene` names one they share. Each partner appears once. A stream carries the same list on each alternate allele. In the diagrams, only `whole` and `total` keep their filters with `two_hits` because another condition would retest both partners.
- `setNote(row, alt, text)` changes a note on one allele. The first data row is 1. Empty text removes the note. Inspect `notes()` and `noteCounts()`. Save to another path with `save(path)`. A failed write keeps pending edits. Closing with unsaved edits issues a warning.
- `streamVcf(path, { filter, assembly })` accepts a file or `"-"` for standard input. Read with `for await` or call `save(path)` before starting the loop. Only one loop can read a stream. A stream closes on completion or error. Check `done` when using `next()` directly. A finished result has `value: undefined`. Reopen for another pass. A broken record raises `InvalidVcfError`. A service outage raises `TransportError`. Check `firstUnfinished` for the first unfinished row.
- `await openTable(path, options)` reads CSV, TSV, JSON Lines and Excel. Choose `sheet` by number or name, `assembly`, `on`, `headerRow`, `geneColumn`, `transcriptColumn`, `dnaColumn`, `proteinColumn` and `classColumn`. Inspect `plan()` before `annotate()`. Use `correct(row, text)` and `restore(row)` with one-based file rows. Read `rows()`, `summary()`, `reasons()` and `differences()` from ClinVar. Write a copy with `save(path)`.

Await each operation before starting the next on the same file. Pass `{ signal }` in the options of the call to stop. On a stream the opening signal covers the whole pass. An abort rejects with the signal's reason, normally an `AbortError`. You can keep using an index or table. A queued call that you cancel never runs. If Rust already committed a correction, restoration, note or save, the call reports success. Use `await file.close()` in `finally`, or use `Symbol.asyncDispose` where supported. A closed or busy handle raises `UsageError`. Open a separate reader in each worker.

File results keep the reader's field names. `VCF_COLUMNS` lists types and meanings. Each requested column has a value or `null`. For any column with gaps, a second column ending in `_state` gives the reason, such as `missing`, `unknown` or `refused`. File operations reject unsafe integers with `RangeError`. The digits of an identifier returned as text stay as written.
