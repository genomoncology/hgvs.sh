# Python

Open a file locally or look up variants one at a time or as a data frame.

> **`https://hgvs.sh` isn't live yet, and the packages aren't published.** Please come back later. If you have the address of a service, put it into `HGVS_URL`.

## Install

Python 3.10+ on Linux, macOS or Windows x64 · [Your first answer](#your-first-answer)

```sh
pip install hgvs-sh
```

If `pip` says that the environment is externally managed, run `python3 -m venv .venv` and `. .venv/bin/activate` first.

## Count variants in a VCF

Save this as `case.vcf` with tabs between fields. The second row has two alternate alleles. Counting them needs no service.

```text case.vcf
##fileformat=VCFv4.2
##reference=GRCh38
#CHROM	POS	ID	REF	ALT	QUAL	FILTER	INFO
7	140753336	.	A	T	.	PASS	.
chr1	200	.	C	A,T	12	LowQual	.
```

```python
import gzip
from pathlib import Path
import hgvs_sh as hgvs

Path("case.vcf.gz").write_bytes(gzip.compress(Path("case.vcf").read_bytes()))
with hgvs.open_vcf("case.vcf.gz") as vcf:
    print(vcf.count(), "variants")
```

```text
3 variants
```

Opening a file sends nothing. The three openers take `client=` for your own `hgvs.Client`. Without it they use `hgvs.configure` and then the computer's settings, just like a lookup by name. They keep the choice made at open. With lookups on, a question about a gene or frequency, streaming with annotation and saving an annotated VCF send the places and changes to the service. Headers, sample names and notes stay here. Use `lookup=False` for local work.

## Keep the variants that passed

Use a fresh stream for each pass. Each row holds all its alternate alleles. Use `"-"` for standard input. The save sends passing variants for annotation.

```python
import gzip
import hgvs_sh as hgvs

with hgvs.stream_vcf("case.vcf.gz", lookup=False, filter="pass") as rows:
    for row in rows:
        print(row.chrom, row.pos, row.ref, row.alts[0].alt)

hgvs.stream_vcf("case.vcf.gz", filter="pass").save("out.vcf.gz")
with gzip.open("out.vcf.gz", "rt") as saved:
    [line] = [row_text for row_text in saved if not row_text.startswith("#")]
    info = line.rstrip().split("\t")[7].split(";")
    print(next(field for field in info if field.startswith("HGVS_status=")))
```

```text
7 140753336 A T
HGVS_status=ok
```

Broken rows raise `InvalidVcfError`. After a `TransportError`, restart a save from the beginning. No partial file was saved. Resume an iterator at `first_unfinished` only if you kept all earlier results. Ctrl+C raises `KeyboardInterrupt` and discards an unfinished save. Reopen a stream. With `open_vcf` or `open_table`, retry on the same open file. Pending notes and completed table annotations survive an interrupted save.

## Ask again and save a note

For repeated questions use `open_vcf`. It reads past broken rows and reports them in `vcf.unreadable`. After an outage, check `vcf.progress().held` and repeat the question to retry. Use each file on the thread that opened it. Once a process has opened a file, even if it has since closed it, a forked child cannot use or reopen a file. Use the multiprocessing start method `spawn` or `forkserver` and open the file in the new process. File handles cannot be copied.

```python
import hgvs_sh as hgvs

with hgvs.open_vcf("case.vcf.gz", lookup=False) as vcf:
    print(vcf.count(filter="pass"))
    vcf.set_note(2, "T", "Read again")
    vcf.save("noted.vcf.gz")

with hgvs.open_vcf("noted.vcf.gz", lookup=False) as again:
    for note in again.notes():
        print(note.row, note.alt, note.note)
```

```text
1
2 T Read again
```

Notes belong to an alternate allele on a data row, counting from one. Save before leaving the block. An unsaved note raises a `ResourceWarning` on close. Run Python with `-W default` to see these warnings.

For your trio and pedigree, use `with hgvs.open_vcf("family.vcf.gz", ped="family.ped") as vcf:`. Try `vcf.choices("father.genotype")`, `vcf.count(filter="new_in_child and well_read")` or `vcf.family_counts(within="rare")`. Use `share_bars` for the share of reads and `effect_bars` for effects on transcripts.

With lookups on, request `gnomad_any_group_af` for the highest frequency across all gnomAD groups with at least 2,000 alleles. For a positive frequency, `gnomad_any_group` names the group. This includes the three groups that `rare` leaves out.

In the trio block, find changes on opposite copies of one gene in the child by sending coordinates with `vcf.rows(filter="two_hits")`. Each entry in `row["partners"]` gives the other change and its original data row, starting at one. Then `vcf.choices("two_hits").missing` counts undecided alleles separately from no.

To require both to pass, use `vcf.family_counts(within="pass and two_hits")`. Read `count` and `unknown` on the last entry in `questions`. Each pair counts as two alleles. Only `whole` and `total` keep their filters with `two_hits`. Other conditions would retest both partners. A missing gene counts as undecided. Without the filter, the family counts and choices explain what `two_hits` needs.

For your tumor and normal pair, use `with hgvs.open_vcf("pair.vcf.gz", tumor="T1", normal="N1") as vcf:`. Try `vcf.tumor_normal_counts()` or count somatic calls with `vcf.count(filter="caller_somatic")`. `caller_somatic = missing` finds undecided calls.

## Read selected columns

Use `rows` for typed dictionaries. They have the keys you request, including names such as `father.genotype`. For a missing value you get `None` and a reason in a second column. Each matching transcript can give a separate row. To request every transcript, pass `transcripts="all"` to `open_vcf`.

```python
import hgvs_sh as hgvs

with hgvs.open_vcf("case.vcf.gz", lookup=False) as vcf:
    for row in vcf.rows(filter="pass", columns=["position", "id"], order="position desc"):
        print(row.get("position"), row.get("id"), row.get("id_state"))
```

```text
140753336 None missing
```

## Read a data frame

Run `pip install pandas` for this example and the list below. Here you can also use Polars.

```python
import hgvs_sh as hgvs

with hgvs.open_vcf("case.vcf.gz", lookup=False) as vcf:
    frame = vcf.to_pandas(filter="pass", columns=["position", "alt", "quality"])
    print(frame["position"].to_list(), frame["quality_state"][0])
```

```text
[140753336] missing
```

For Polars, change `to_pandas` to `to_polars` and keep `to_list()`. See `hgvs.VCF_COLUMNS` for each column's type and meaning. Positions are integers. When a column has gaps, a second column such as `quality_state` says why. For example, a missing measurement, an unknown frequency and a refused lookup have the reasons `missing`, `unknown` and `refused`. Their values are null.

## Check a table before sending anything

Save this as `variants.csv`. TSV, JSON Lines and Excel work too.

```text variants.csv
Gene,cDNA
KRAS,c.34G>A
```

```python
import hgvs_sh as hgvs

with hgvs.open_table("variants.csv") as table:
    plan = table.plan()
    print(plan.to_send.names)
```

```text
['KRAS c.34G>A']
```

Review the names and possible follow-up questions in the plan. Only what reads as a gene, a transcript, a place, a change or an rs number leaves the machine. A person's name can read so too, such as ADA. To proceed, call `table.annotate()` and then `table.save("checked.csv")` inside the block. The new columns go beside the cells you wrote.

Choose a worksheet by name or number with `sheet`. If the headings are on line two, try `header_row=2`. You can give `assembly="GRCh38"` and name a column with `gene_column`, `transcript_column`, `dna_column`, `protein_column` or `class_column`. If the table has no gene or transcript, give one with `on`.

Read a row differently with `table.correct(2, "KRAS c.35G>A")`. File rows count from one, including headings. Use `table.restore(2)` to return to the original reading. Check the plan again before annotating. Inspect the answers with `table.rows()`, doubts with `table.reasons()` and disagreements with ClinVar with `table.differences()`.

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
somatic_clinical_impact - Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)
oncogenicity - Oncogenic
ClinVar 2026_May
```

`NC_000007.14:g.140753336A>T` and `chr7|140753336|A|T` work as well. Try `hgvs.annotate("GRCh37-17-7577094-G-A")`. Chromosome accessions and addresses such as this one identify the build even in mixed lists (`NC_000007.13` for GRCh37, `NC_000007.14` for GRCh38). Conflicting builds are refused. Bare positions like `7-140753336-A-T` default to GRCh38. For GRCh37 (hg19), add `assembly="GRCh37"`.

For a protein change, try `hgvs.search("BRAF V600E")`. You get the DNA changes that we found. For some protein changes, such as an insertion or a frameshift, you get only those in ClinVar. If one stands out, the service gives its `answer.address` and says why in `answer.because`. Read the reason before deciding. If none stands out or the service predates this field, `answer` is `None`.

## A list of variants, as a data frame

Send the list at once. Remove missing values like `None` with `cells.dropna()` first. An empty string gets its own error row.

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
            records = item.clinvar.records or []
            found = [c for record in records for c in record.classifications or []]
            if records:
                row["clinvar"] = "; ".join(f"{c.kind}: {c.summary()}" for c in found) or "No classification"
            else:
                row["clinvar"] = item.clinvar.elsewhere() or "no record"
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
   gene pathogenic                                            problem
0  BRAF      False                                                   
1   HBB       True                                                   
2                   You wrote G. The reference here is T. Did you ...
```

A refused variant keeps its row. `pathogenic` is about inherited disease. Don't search the text for that word instead, because BRAF's "Conflicting classifications of pathogenicity" has it too.

## List a gene’s variants

This prints the variants of a gene that have a tumor tier:

```python
import hgvs_sh as hgvs

gene = hgvs.gene("H3-3A")
print(gene.variants, "variants")
for variant in hgvs.gene_variants("H3-3A"):
    for classification in variant.clinvar.classifications:
        if classification.kind == "somatic_clinical_impact":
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

`gene` also has the counts, which variants to read first, and in `not_listed` how many aren't listed and why. If a page fails in between, the loop ends with an error, so without one it has seen everything the service can list.

## Ask for a new source

Use the name your service lists in `hgvs info`, even if the package predates it. Pass that name in `fields` to the annotation call. Read the source in `more` under the same name. [See the example](../python.md).

## Before you rely on an answer

- **No record in ClinVar doesn't mean harmless.** `clinvar.elsewhere()` says if ClinVar has the change only together with others. `clinvar.listed_by_name` says if it lists your name for another change.
- **Read what a tumor tier is for.** "Tier I - Strong" can stand for a drug that works, or for one that doesn't. `summary()` says it.
- **It's for research only,** not for commercial or clinical use. The default service, hgvs.sh, doesn't keep your variants. Other services have their own rules. Check the address in your program and the settings in `hgvs config show`.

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
You wrote G. The reference here is T. Did you mean `NM_004333.6:c.1799T>A` on GRCh38? That is BRAF V600E, c.1799T>A.
```

**More:** [all the details](../python.md) · [moving from Biocommons `hgvs`](../migrate-from-biocommons.md)
