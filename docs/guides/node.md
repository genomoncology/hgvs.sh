# Node.js

Look up variants from JavaScript or TypeScript, one at a time or as a list.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

You need Node.js 22 or later, on Linux or macOS.

```sh
npm install hgvs-sh
```

It is an ES module with its own TypeScript types. Use `import` in a file whose name ends in `.mjs`, or set `"type": "module"` in your `package.json`.

## Your first answer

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
somatic - Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
oncogenicity - Oncogenic
ClinVar 2026_May
```

`NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Positions are GRCh38's. For GRCh37 (hg19), pass `{ assembly: "GRCh37" }`.

If you have only a gene and a protein change, use `hgvs.search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

## A list of variants

Send the whole list at once, which is much faster. An empty cell would stop it, so take those out first with `cells.filter((cell) => cell != null)`.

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
NM_004333.6:c.1799G>A - You wrote G. The reference here is T.
```

A refused variant has `ok: false` and keeps its place. A typo can be another real variant, so show people the gene and the protein.

## All variants of a gene

This prints the variants of a gene that have a tumor tier:

```js
import * as hgvs from "hgvs-sh";

const gene = await hgvs.gene("H3-3A");
console.log(gene.variants, "variants");
for await (const variant of hgvs.geneVariants("H3-3A")) {
  for (const classification of variant.clinvar.classifications) {
    if (classification.kind === "somatic") {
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

`gene` also has the counts, which variants to read first, and in `notListed` how many aren't listed and why. If a page fails in between, the loop ends with an error, so without one it has seen every variant.

## Before you rely on an answer

- **No record in ClinVar doesn't mean harmless.** `hgvs.clinvarElsewhere(answer.clinvar)` says if ClinVar has the change only together with others. `answer.clinvar.listedByName` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `classificationSummary` says it.
- **It's for research only,** not for commercial or clinical use. The service doesn't keep the variants that you send.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

A refused variant throws an error, and so does a service that can't answer. In a list, only the service does. So a list of one tells the two apart:

```js
import * as hgvs from "hgvs-sh";

try {
  const [item] = await hgvs.annotate(["NM_004333.6:c.1799G>A"]);
  console.log(item.ok ? item.names : item.error.message);
} catch (error) {
  if (!(error instanceof hgvs.HgvsError)) throw error;
  console.log("This says nothing about the variant.", error.message);
}
```

```text
You wrote G. The reference here is T.
```

**More:** [all the details](../node.md)
