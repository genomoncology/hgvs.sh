# Python

Look up variants from Python, one at a time or as a data frame.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

You need Python 3.10 or later, on Linux or macOS.

```sh
pip install hgvs-sh
```

If `pip` says that the environment is externally managed, run `python3 -m venv .venv` and `. .venv/bin/activate` first.

## Your first answer

```python
import hgvs_sh as hgvs

answer = hgvs.annotate("NM_004333.6:c.1799T>A")
for name in answer.names or []:
    print(name.gene, name.hgvs_c, name.protein.hgvs_p if name.protein else "no protein")
if answer.clinvar:
    for record in answer.clinvar.records or []:
        for classification in record.classifications or []:
            print(classification.kind, "-", classification.summary())
print("ClinVar", answer.releases["clinvar"])
```

```text
BRAF NM_004333.6:c.1799T>A NP_004324.2:p.(Val600Glu)
germline - Conflicting classifications of pathogenicity
somatic - Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
oncogenicity - Oncogenic
ClinVar 2026_May
```

`NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Positions are GRCh38's. For GRCh37 (hg19), add `assembly="GRCh37"`.

If you have only a gene and a protein change, use `hgvs.search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

## A list of variants, as a data frame

Send the whole list at once, which is much faster. This example also needs `pip install pandas`. An empty cell would stop it, so take those out first with `cells.dropna()`.

```python
import hgvs_sh as hgvs
import pandas as pd

variants = ["NM_004333.6:c.1799T>A", "chr11|5227002|T|A", "NM_004333.6:c.1799G>A"]
rows: list[dict[str, str | bool]] = []
for item in hgvs.annotate(variants):
    row: dict[str, str | bool] = {"variant": item.input, "gene": "", "protein": "", "clinvar": "", "pathogenic": "", "note": "", "problem": ""}
    if isinstance(item, hgvs.ItemError):
        row["problem"] = item.error.message
    else:
        names = item.names or []
        row["gene"] = ", ".join(name.gene for name in names)
        row["protein"] = ", ".join(name.protein.hgvs_p or "" for name in names if name.protein)
        if item.clinvar:
            found = [c for record in item.clinvar.records or [] for c in record.classifications or []]
            row["clinvar"] = "; ".join(f"{c.kind}: {c.summary()}" for c in found) or item.clinvar.elsewhere() or "no record"
            inherited = [part.strip() for c in found if c.kind == "germline" for part in (c.text or "").split(";")]
            row["pathogenic"] = any(part.startswith(("Pathogenic", "Likely pathogenic")) for part in inherited)
            listed = item.clinvar.listed_by_name or []
            row["note"] = "; ".join(f"ClinVar lists {one.name} in record {one.variant_id}" for one in listed)
        if not names:
            row["problem"] = "No gene here. Is it the right build?"
    rows.append(row)

table = pd.DataFrame(rows)
table.to_csv("answers.csv", index=False)
print(table[["gene", "pathogenic", "problem"]])
```

```text
   gene pathogenic                                problem
0  BRAF      False                                       
1   HBB       True                                       
2                   You wrote G. The reference here is T.
```

A refused variant keeps its row. `pathogenic` is about inherited disease. Don't search the text for that word instead, because BRAF's "Conflicting classifications of pathogenicity" has it too.

## All variants of a gene

This prints the variants of a gene that have a tumor tier:

```python
import hgvs_sh as hgvs

gene = hgvs.gene("H3-3A")
print(gene.variants, "variants")
for variant in hgvs.gene_variants("H3-3A"):
    for classification in variant.clinvar.classifications:
        if classification.kind == "somatic":
            name = variant.name.hgvs_c if variant.name and variant.name.hgvs_c else variant.hgvs_g
            print(name, "-", classification.summary())
```

```text
62 variants
NM_002107.7:c.83A>T - Tier I - Strong, for diagnosis (2)
NM_002107.7:c.103G>A - Tier I - Strong, for diagnosis (1)
NM_002107.7:c.103G>T - Tier I - Strong, for diagnosis (1)
NM_002107.7:c.103_104delinsTT - Tier I - Strong, for diagnosis (1)
```

`gene` also has the counts, which variants to read first, and in `not_listed` how many aren't listed and why. If a page fails in between, the loop ends with an error, so without one it has seen every variant.

## Before you rely on an answer

- **No record in ClinVar doesn't mean harmless.** `clinvar.elsewhere()` says if ClinVar has the change only together with others. `clinvar.listed_by_name` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `summary()` says it.
- **It's for research only,** not for commercial or clinical use. The service doesn't keep the variants that you send.

[What an answer means](../answers.md) has the rest in two minutes.

## Errors

A refused variant raises an error, and so does a service that can't answer. In a list, only the service does. So a list of one tells the two apart:

```python
import hgvs_sh as hgvs

try:
    [item] = hgvs.annotate(["NM_004333.6:c.1799G>A"])
except hgvs.HgvsError as error:
    print("This says nothing about the variant.", error)
else:
    print(item.error.message if isinstance(item, hgvs.ItemError) else item.names)
```

```text
You wrote G. The reference here is T.
```

**More:** [all the details](../python.md) · [moving from Biocommons `hgvs`](../migrate-from-biocommons.md)
