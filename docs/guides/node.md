# Node.js

Open a VCF or table and look up variants from JavaScript or TypeScript.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

Node.js 22+ on Linux, macOS or Windows x64 · [Look up a name](#look-up-a-name)

```sh
npm install hgvs-sh
```

It is an ES module with its own TypeScript types. Use `import` in a `.mjs` file or set `"type": "module"` in your `package.json`.

## Count and filter a VCF

Save this as `case.vcf` with tabs between fields. The second row has two alternate alleles.

```text case.vcf
##fileformat=VCFv4.2
##reference=GRCh38
#CHROM	POS	ID	REF	ALT	QUAL	FILTER	INFO
chr1	100	.	G	A	.	PASS	.
chr1	200	.	C	A,T	12	LowQual	.
```

Opening a file sends nothing. With lookups on, a question about a gene or frequency, a stream with annotation or an annotated save sends the coordinates and changes to the configured service. Headers, samples, paths and notes stay here. Use `lookup: false` to keep every operation offline.

```js
import * as hgvs from "hgvs-sh";

const vcf = await hgvs.openVcf("case.vcf", { lookup: false });
try {
  console.log(await vcf.count(), "variants");
  const rows = await vcf.rows({ filter: "pass", columns: ["position", "alt", "quality"] });
  for (const row of rows) console.log(row.position, row.alt, row.quality ?? row.quality_state);
  await vcf.setNote(1, "A", "Review");
  await vcf.save("noted.vcf.gz");
} finally {
  await vcf.close();
}
```

```text
3 variants
100 A missing
```

Closing a VCF with unsaved notes gives a warning, which a forcibly terminated worker may lose. A missing measurement is `null`. Its companion field explains the gap. A zero measurement stays zero. To go through a large file once, read the stream. Each row keeps all its alternate alleles. A break closes the stream. Only one loop can read it.

```js
import * as hgvs from "hgvs-sh";

for await (const row of hgvs.streamVcf("noted.vcf.gz", { lookup: false })) {
  console.log(row.pos, row.alts.map(a => a.alt).join(","));
}
```

```text
100 A
200 A,T
```

With lookups on, request `gnomad_any_group_af` for the highest frequency across all gnomAD groups with at least 2,000 alleles. For a positive frequency, `gnomad_any_group` names the group. This includes the three groups that `rare` leaves out.

For your trio and pedigree, start with `const vcf = await hgvs.openVcf("family.vcf.gz", { ped: "family.ped" })`. To find changes on opposite copies of one gene in the child, send coordinates with `await vcf.rows({ filter: "two_hits" })`. Each entry in `row.partners` gives the other change and its original data row, starting at one. Then `(await vcf.choices("two_hits")).missing` counts undecided alleles separately from no.

To require both to pass, use `await vcf.familyCounts({ within: "pass and two_hits" })`. Read `count` and `unknown` on the last entry in `questions`. Each pair counts as two alleles. Only `whole` and `total` keep their filters with `two_hits`. Other conditions would retest both partners. A missing gene counts as undecided. Without the filter, the family counts and choices explain what `two_hits` needs.

For your tumor and normal pair, start with `const vcf = await hgvs.openVcf("pair.vcf.gz", { roles: { tumor: "T1", normal: "N1" } })`. Count somatic calls with `await vcf.count({ filter: "caller_somatic" })`. `caller_somatic = missing` finds undecided calls.

## Preview a table

Save this as `variants.csv`. Only `annotate()` sends questions. Check the plan first.

```text variants.csv
Gene,cDNA
KRAS,c.34G>A
```

```js
import * as hgvs from "hgvs-sh";

const table = await hgvs.openTable("variants.csv", { lookup: false });
try {
  console.log((await table.plan()).toSend.names?.join(", "));
} finally {
  await table.close();
}
```

```text
KRAS c.34G>A
```

To get today's names, open the table with lookups on. After checking the plan, run `await table.annotate()` and then `await table.save("checked.csv")` before closing it.

## Look up a name

```js
import * as hgvs from "hgvs-sh";

const answer = await hgvs.annotate("NM_004333.6:c.1799T>A");
for (const name of answer.names ?? []) {
  console.log(name.gene, name.hgvsC, name.protein?.hgvsP ?? "no protein");
}
for (const record of answer.clinvar?.records ?? []) {
  for (const found of record.classifications ?? []) console.log(found.kind, "-", hgvs.classificationSummary(found));
}
console.log("ClinVar", answer.releases?.clinvar);
```

```text
BRAF NM_004333.6:c.1799T>A NP_004324.2:p.(Val600Glu)
germline - Conflicting classifications of pathogenicity
somatic_clinical_impact - Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
oncogenicity - Oncogenic
ClinVar 2026_May
```

`NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Try `await hgvs.annotate("GRCh37-17-7577094-G-A")`. Chromosome accessions and addresses such as this one identify the build even in mixed lists (`NC_000007.13` for GRCh37, `NC_000007.14` for GRCh38). Conflicting builds are refused. Bare positions like `7-140753336-A-T` default to GRCh38. For GRCh37 (hg19), pass `{ assembly: "GRCh37" }`.

For a protein change, try `await hgvs.search("BRAF V600E")`. You get the DNA changes that we found. For some protein changes, such as an insertion or a frameshift, you get only those in ClinVar. If one stands out, the service gives its `answer.address` and says why in `answer.because`. Read the reason before deciding. If none stands out or the service predates this field, `answer` is `undefined`.

## A list of variants

Remove missing values like `null` first. An empty string gets its own error row. Use `cells.filter((cell) => cell != null)`.

```js
import * as hgvs from "hgvs-sh";

const variants = ["NM_004333.6:c.1799T>A", "chr11|5227002|T|A", "NM_004333.6:c.1799G>A"];
for (const item of await hgvs.annotate(variants)) {
  const names = item.ok ? (item.names ?? []).map((name) => `${name.gene} ${name.protein?.hgvsP ?? "no protein"}`) : [];
  console.log(item.input, "-", item.ok ? names.join(", ") || "no gene here" : item.error.message);
}
```

```text
NM_004333.6:c.1799T>A - BRAF NP_004324.2:p.(Val600Glu)
chr11|5227002|T|A - HBB NP_000509.1:p.(Glu7Val)
NM_004333.6:c.1799G>A - You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

A refused variant has `ok: false` and keeps its place. A typo can be another real variant, so show people the gene and the protein.

## List a gene’s variants

This prints the variants of a gene that have a tumor tier:

```js
import * as hgvs from "hgvs-sh";

const gene = await hgvs.gene("H3-3A");
console.log(gene.variants, "variants");
for await (const variant of hgvs.geneVariants("H3-3A")) {
  for (const classification of variant.clinvar.classifications) {
    if (classification.kind === "somatic_clinical_impact") {
      const name = variant.name?.hgvsC ?? variant.hgvsG;
      console.log(name, "-", hgvs.classificationSummary(classification));
    }
  }
}
```

```text
62 variants
NM_002107.7:c.83A>T - Tier I - Strong, for diagnosis (2)
NM_002107.7:c.103G>A - Tier I - Strong, for diagnosis (1)
NM_002107.7:c.103G>T - Tier I - Strong, for diagnosis (1)
NM_002107.7:c.103_104delinsTT - Tier I - Strong, for diagnosis (1)
```

`gene` also has the counts, which variants to read first, and in `notListed` how many aren't listed and why. If a page fails in between, the loop ends with an error, so without one it has seen everything the service can list.

## Ask for a new source

Use the name your service lists in `hgvs info`, even if the package predates it. Pass that name in `fields` to the annotation call. Read the source in `more` under the same name. [See the example](../node.md).

## Before you rely on an answer

- **No record in ClinVar doesn't mean harmless.** `hgvs.clinvarElsewhere(answer.clinvar)` says if ClinVar has the change only together with others. `answer.clinvar.listedByName` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `classificationSummary` says it.
- **It's for research only,** not for commercial or clinical use. The default service, hgvs.sh, doesn't keep your variants. Other services have their own rules. Check the address in your program and the settings in `hgvs config show`.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

A refused variant throws an error, and so does a service that can't answer. In a list, only the service does. So a list of one tells the two apart:

```js
import * as hgvs from "hgvs-sh";

try {
  const [item] = await hgvs.annotate(["NM_004333.6:c.1799G>A"]);
  if (!item) throw new Error("Missing reply");
  console.log(item.ok ? item.names : item.error.message);
} catch (error) {
  if (!(error instanceof hgvs.HgvsError)) throw error;
  console.log("This says nothing about the variant.", error.message);
}
```

```text
You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

**More:** [all the details](../node.md)
