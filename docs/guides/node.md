# Node.js

Look up variants from JavaScript or TypeScript, one at a time or as a list.

The variants that you look up are sent to `https://hgvs.sh`, which doesn't keep them. The answers are for research only, not for commercial or clinical use. Don't decide on anyone's care from them.

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` to the address of a service you can use before running these examples.

## Install

It needs Node.js 22 or later, on Linux or macOS.

**Not released yet.**

```sh
npm install hgvs-sh
```

It has its own TypeScript types. It is an ES module, so use `import` in a file whose name ends in `.mjs`, or set `"type": "module"` in your `package.json`.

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

ClinVar can classify a variant in three ways: `germline` is about inherited disease, `somatic` about the clinical impact on a tumor, and `oncogenicity` about causing cancer. A tumor tier is about a use: diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, so never show it alone. The numbers count submissions.

If you have only a gene and a protein change, use `hgvs.search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

You can also write `NC_000007.14:g.140753336A>T` or `chr7|140753336|A|T`. Positions are GRCh38's. For GRCh37, also called hg19, pass `{ assembly: "GRCh37" }`, with exactly that value. It holds for the whole call. With the wrong one, a position is refused, names another variant, or seems to have no record.

## A list of variants

Send the whole list at once, which is much faster. An empty cell would stop it, so take those out first, with `cells.filter((cell) => cell != null)`.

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

A refused variant has `ok: false` in its place in the list, so the others are still answered. A typo can also be another real variant, and that is answered without a warning. So show people the gene and the protein.

## All variants of a gene

This counts a gene's variants, then goes through all of them and prints those with a tumor tier:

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

`gene` also has the counts for each classification, the ones to read first, and what isn't listed and why. The order is the service's. If a page fails in between, the loop ends with an error that says how far it got. Without one, it has seen every variant.

## What an answer means

- **No record in ClinVar doesn't mean harmless.** Our copy of ClinVar has no record of this exact change. Then `answer.clinvar.status` says `"no_match"`.
- **ClinVar has some changes only together with others,** or as a haplotype such as CYP2C19*10. The status is the same, so show `hgvs.clinvarElsewhere(answer.clinvar)` first, which says so in a few words. The numbers of the records are in `onlyTogether` and `asHaplotype`.
- **ClinVar lists some names for another change** than the one that the name means. `answer.clinvar.listedByName` has those records. Look at it before the classification.
- **The name can differ from yours.** You get the standard name. If you name a transcript, you get that one, also in an older version such as `NM_004333.5`. For a position you get the gene's default transcript, or all of them if it has none.
- **Parentheses mark a prediction.** `p.(Val600Glu)` follows from the DNA. Nobody has to have seen the protein.

## Errors

A single variant that is refused throws an error, and so does a service that can't answer. In a list, only the service does. So a list of one tells the two apart:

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
