# hgvs-sh for Python

**Look up genetic variants by any of their names, from Python.**

> **The service is currently unavailable, and this package isn't published yet.** Please come back later. Everything below shows how it works once they are.

One variant has many names. A paper writes `BRAF V600E`, a lab report `NM_004333.6:c.1799T>A`, and with the numbers of a VCF file it is `chr7|140753336|A|T`. This package reads each of them and gives you the standard names, what ClinVar says and, if you ask for it, how common the variant is in gnomAD.

You need no account and download no reference data. Lookups send names or coordinates to the service you choose. Check your client's `url` and the settings in `hgvs config show`. Opening a file sends nothing. The answers are for research, not for commercial or clinical use.

## Install

Needs Python 3.10 or later, on Linux, macOS or Windows x64.

```sh
pip install hgvs-sh
```

## Look up a variant

```python
import hgvs_sh as hgvs

answer = hgvs.annotate("NM_004333.6:c.1799T>A")
for name in answer.names or []:
    print(name.gene, name.protein.hgvs_p if name.protein else "no protein")

for change in hgvs.search("BRAF V600E").changes or []:
    print(change.hgvs_c)
```

```text
BRAF NP_004324.2:p.(Val600Glu)
NM_004333.6:c.1799T>A
NM_004333.6:c.1799_1800delinsAA
```

## Look up a list

Pass the whole list at once. That's much faster, and a wrong name in it doesn't stop the others.

```python
import hgvs_sh as hgvs

for item in hgvs.annotate(["NM_004333.6:c.1799T>A", "not a variant"]):
    if isinstance(item, hgvs.ItemError):
        print(item.input, "-", item.error.message)
    else:
        print(item.input, "-", [name.gene for name in item.names or []])
```

```text
NM_004333.6:c.1799T>A - ['BRAF']
not a variant - This isn't a name that we read. Send one such as `NM_004333.6:c.1799T>A`.
```

`annotate_iter` does the same for a list that is too long for memory. A single wrong name, or a service that can't answer, raises an `HgvsError`.

## What you can do

| You want to | Function |
|---|---|
| Get a variant's names and ClinVar | `annotate` |
| Find a variant by gene and protein change | `search` |
| See what ClinVar has for a gene | `gene` |
| Get a gene’s list of variants | `gene_variants` |
| Check that a name is right | `validate` |
| Write a genome name in its standard form | `normalize` |
| Check only how a name is written | `parse` |
| See all transcripts that a change falls on | `transcripts` |
| Go from the genome to a transcript | `g_to_c` |
| Go from a transcript to the genome | `c_to_g` |
| Predict the protein change | `c_to_p` |
| See the service's data and limits | `info` |
| Filter a VCF or save notes | `open_vcf` |
| Annotate a VCF in one pass | `stream_vcf` |
| Check a table | `open_table` |

The lookup functions are also methods of `hgvs.Client`. Pass that client to a file opener with `client=`.

## Good to know

- **An address carries its build.** Pass `GRCh37-17-7577094-G-A` alone or in a list. A conflicting assembly is refused. Look for the service’s paths in `address` and `address_on_y`. A search candidate can have both when it lies on X and Y. Older services may omit them.
- **Positions without a build are read as GRCh38** unless you say `assembly="GRCh37"`, also called hg19.
- **Several DNA changes can give one protein change.** A search returns those that we found, so don't just take the first.
- **No record in ClinVar doesn't mean harmless.** We found no record of this exact change on this genome build. The other build may have one.
- **gnomAD comes when you ask for it,** with `fields=["names", "clinvar", "gnomad"]`.

## More

- [A short guide](https://github.com/genomoncology/hgvs.sh/blob/main/docs/guides/python.md) with VCF filters, notes, tables, a whole gene and errors
- [All the details](https://github.com/genomoncology/hgvs.sh/blob/main/docs/python.md)
- [Moving from Biocommons `hgvs`](https://github.com/genomoncology/hgvs.sh/blob/main/docs/migrate-from-biocommons.md)
- [The command `hgvs`](https://github.com/genomoncology/hgvs.sh/blob/main/README.md#the-command), which also filters VCF files and brings tables up to date
- [Questions and bugs](https://github.com/genomoncology/hgvs.sh/issues)

Licensed under MIT or Apache 2.0, as you prefer.
