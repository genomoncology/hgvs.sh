# Python

Look up variants from Python, one at a time or as a table.

The variants that you look up are sent to `https://hgvs.sh`, which doesn't keep them. The answers are for research only, not for commercial or clinical use. Don't decide on anyone's care from them.

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` to the address of a service you can use before running these examples.

## Install

It needs Python 3.10 or later, on Linux or macOS.

**Not released yet.**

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

ClinVar can classify a variant in three ways: `germline` is about inherited disease, `somatic` about the clinical impact on a tumor, and `oncogenicity` about causing cancer. A tumor tier is about a use: diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, so never show it alone. The numbers count submissions.

If you have only a gene and a protein change, use `hgvs.search("BRAF V600E")`. Several DNA changes can give one protein change, so you get them all.

You can also write `NC_000007.14:g.140753336A>T` or `chr7|140753336|A|T`. Positions are GRCh38's. For GRCh37, also called hg19, add `assembly="GRCh37"`, with exactly that value. It holds for the whole call. With the wrong one, a position is refused, names another variant, or seems to have no record.

## A list of variants, as a data frame

Send the whole list at once, which is much faster. An empty cell would stop it, so take those out first, with `cells.dropna()` for a column of a data frame. This example also needs `pip install pandas`.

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
            inherited = [c.text or "" for c in found if c.kind == "germline"]
            row["pathogenic"] = any(text.startswith(("Pathogenic", "Likely pathogenic")) for text in inherited)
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

`pathogenic` is about inherited disease. It is true for "Pathogenic", "Likely pathogenic" and both together, but not for BRAF's "Conflicting classifications of pathogenicity". So don't search for that word.

## All variants of a gene

This counts a gene's variants, then goes through all of them and prints those with a tumor tier:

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

`gene` also has the counts for each classification, the ones to read first, and what isn't listed and why. The order is the service's. If a page fails in between, the loop ends with an error that says how far it got. Without one, it has seen every variant.

## What an answer means

- **No record in ClinVar doesn't mean harmless.** Our copy of ClinVar has no record of this exact change.
- **ClinVar has some changes only together with others,** or as a haplotype such as CYP2C19*10. `clinvar.elsewhere()` says so in a few words, and is `None` otherwise. The numbers of the records are in `only_together` and `as_haplotype`.
- **ClinVar lists some names for another change** than the one that the name means. `clinvar.listed_by_name` has those records. Look at it before the classification.
- **The name can differ from yours.** You get the standard name. If you name a transcript, you get that one, also in an older version such as `NM_004333.5`. For a position you get the gene's default transcript, or all of them if it has none.
- **Parentheses mark a prediction.** `p.(Val600Glu)` follows from the DNA. Nobody has to have seen the protein.

## Errors

A single variant that is refused raises an error, and so does a service that can't answer. In a list, only the service does. So a list of one tells the two apart:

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
