# hgvs-sh for Node.js

**Open a VCF or table and look up variants from JavaScript or TypeScript.**

> **The service is currently unavailable, and this package isn't published yet.** Please come back later. Everything below shows how it works once they are.

One variant has many names. A paper writes `BRAF V600E`, a lab report `NM_004333.6:c.1799T>A`, and with the numbers of a VCF file it is `chr7|140753336|A|T`. This package reads each of them and gives you the standard names, what ClinVar says and, if you ask for it, how common the variant is in gnomAD.

You need no account and download no reference data. Name lookups send variants to the configured service. You can also open a VCF with `openVcf`, read it once with `streamVcf` or check a table with `openTable`. Use `{ lookup: false }` to work offline. By default, only coordinates and change names needed for lookups leave the computer. The answers are for research, not for commercial or clinical use.

## Install

Needs Node.js 22 or later, on Linux, macOS or Windows x64. TypeScript types are included.

```sh
npm install hgvs-sh
```

## Look up a variant

```js
import * as hgvs from "hgvs-sh";

const answer = await hgvs.annotate("NM_004333.6:c.1799T>A");
for (const name of answer.names ?? []) {
  console.log(name.gene, name.protein?.hgvsP ?? "no protein");
}

const found = await hgvs.search("BRAF V600E");
for (const change of found.changes ?? []) console.log(change.hgvsC);
```

```text
BRAF NP_004324.2:p.(Val600Glu)
NM_004333.6:c.1799T>A
NM_004333.6:c.1799_1800delinsAA
```

This is an ES module, so use `import` in a file whose name ends in `.mjs`, or set `"type": "module"` in your `package.json`.

## Look up a list

Pass the whole list at once. That's much faster, and a wrong name in it doesn't stop the others.

```js
import * as hgvs from "hgvs-sh";

for (const item of await hgvs.annotate(["NM_004333.6:c.1799T>A", "not a variant"])) {
  if (item.ok) console.log(item.input, "-", item.names?.map((name) => name.gene));
  else console.log(item.input, "-", item.error.message);
}
```

```text
NM_004333.6:c.1799T>A - [ 'BRAF' ]
not a variant - This isn't a name that we read. Send one such as `NM_004333.6:c.1799T>A`.
```

A single wrong name, or a service that can't answer, throws an `HgvsError`.

## What you can do

| You want to | Function |
|---|---|
| Get a variant's names and ClinVar | `annotate` |
| Find a variant by gene and protein change | `search` |
| See what ClinVar has for a gene | `gene` |
| Get a gene’s list of variants | `geneVariants` |
| Check that a name is right | `validate` |
| Write a genome name in its standard form | `normalize` |
| Check only how a name is written | `parse` |
| See all transcripts that a change falls on | `transcripts` |
| Go from the genome to a transcript | `gToC` |
| Go from a transcript to the genome | `cToG` |
| Predict the protein change | `cToP` |
| See the service's data and limits | `info` |

Each is also a method of `createClient()`, for settings of its own.

## Good to know

- **An address carries its build.** Pass `GRCh37-17-7577094-G-A` alone or in a list. A conflicting assembly is refused. Look for the service’s paths in `address` and `addressOnY`. A search candidate can have both when it lies on X and Y. Older services may omit them.
- **Positions without a build are read as GRCh38** unless you say `{ assembly: "GRCh37" }`, also called hg19.
- **Several DNA changes can give one protein change.** A search returns those that we found, so don't just take the first.
- **No record in ClinVar doesn't mean harmless.** We found no record of this exact change on this genome build. The other build may have one.
- **gnomAD comes when you ask for it,** with `{ fields: ["names", "clinvar", "gnomad"] }`.

## More

- [A short guide](https://github.com/genomoncology/hgvs.sh/blob/main/docs/guides/node.md) with a data table, a whole gene and errors
- [All the details](https://github.com/genomoncology/hgvs.sh/blob/main/docs/node.md)
- [The command `hgvs`](https://github.com/genomoncology/hgvs.sh/blob/main/README.md#the-command), which also filters VCF files and brings tables up to date
- [Questions and bugs](https://github.com/genomoncology/hgvs.sh/issues)

Licensed under MIT or Apache 2.0, as you prefer.
