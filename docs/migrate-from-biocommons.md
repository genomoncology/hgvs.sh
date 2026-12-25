# Migrate Python code from Biocommons `hgvs`

This guide maps Biocommons `hgvs` (checked against `hgvs` 1.5.1) to `hgvs-sh` (`import hgvs_sh`).

The service answers GRCh38 (the default) and GRCh37. Pass `assembly="GRCh37"` for GRCh37 coordinates. The examples below use GRCh38.
The default address, `https://hgvs.sh`, isn't live yet. Set `HGVS_URL` to the address of a service you can use before you run the examples.
[The Python guide](guides/python.md) shows how to install the package.

## Imports while both packages are installed

The two packages use different import names:

- Biocommons `hgvs` imports as `hgvs`.
- `hgvs-sh` imports as `hgvs_sh`.

Both packages can stay installed in the same virtual environment while you migrate.
In migrated files, alias the import so calls keep the short prefix:

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"))
parsed = hgvs.parse("NC_000001.11:g.942934A>T")
assert parsed.hgvs == "NC_000001.11:g.942934A>T"
```

Do not mix `import hgvs_sh as hgvs` with `import hgvs.parser` or `import hgvs.assemblymapper` in the same file.
Importing a Biocommons submodule rebinds the name `hgvs` to the Biocommons package and hides the alias.
If one transitional module must call both packages, import `hgvs_sh` without an alias.

## What will differ

- **No objects to connect.** Delete `uta.connect()`, `Parser()`, `AssemblyMapper(...)`, `Normalizer(...)`, and `Validator(...)`, along with `UTA_DB_URL` and `HGVS_SEQREPO_DIR`. Call module functions (`hgvs.g_to_c(...)`) or reuse one `hgvs.Client(...)`.
- **Plain strings in and typed results out.** Pass HGVS strings directly. Every function returns a frozen dataclass (with `.to_dict()`), not a `SequenceVariant` object.
- **A refused variant in a list is an item, not an exception.** Passing a list or other iterable returns a `list` in the same order. Each entry is either a typed result (`item.ok is True`) or an `hgvs.ItemError` (`item.ok is False`). VS Code's type checker follows `isinstance(item, hgvs.ItemError)` and `item.ok is True`, but not a plain `if item.ok:`. Single-string calls still raise an `hgvs.HgvsError` subclass.
- **`validate` returns a result.** Bad syntax or a reference mismatch returns `ValidationResult(valid=False, ...)` instead of raising an exception. Config, network, and unavailable-assembly failures still raise `HgvsError`.
- **Transcripts come from a pinned release, so old versions may be missing.** Read `.releases["names"]` for the active RefSeq release. Older transcript versions from UTA can raise `NotFoundError`. The `.canonical` property of a transcript record is `None` when it has no default transcript or more than one.
- **Read `protein.prediction` to distinguish `known`, `unknown`, and `absent`.** Biocommons `hgvs` 1.5.1 returns `p.?` for splice-site, other intronic, and 5'/3' UTR variants. Here only a splice site's first two bases and an insertion or duplication exactly between an exon and its intron give `p.?`, with `protein.prediction == "unknown"`, because [HGVS](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/) knows no better name for a protein that nobody can predict. Other intronic and UTR variants have `protein.prediction == "absent"` and `protein.hgvs_p is None`. Check `result.consequence` and `result.so_terms` to find splice variants. For a start-codon variant such as `c.1A>G`, `protein.prediction` is `unknown` and `protein.hgvs_p` ends in `p.(Met1?)`, as [HGVS](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/) writes it. Biocommons gives `p.Met1?` by default. A `known` prediction includes the protein change, even for a synonymous substitution. For insertions and duplications inside an exon, close to its edge, the service names a protein. A name that you type on a transcript keeps its protein where the genome has another base there: on GRCh37, `annotate` gives `NM_000051.4:c.5947dup` the protein `p.(Ser1983LysfsTer6)`. An older service refuses that name.
- **No implicit `X` for pseudoautosomal genes.** Biocommons `AssemblyMapper` defaults `in_par_assume="X"`. `hgvs-sh` leaves `in_par=None` and requires an explicit `in_par="X"` or `in_par="Y"` when a transcript maps to both X and Y.
- **Every call goes to the service, so it needs a network and its limits apply.** Importing `hgvs_sh` makes no requests, but every function call (including `parse`) sends an HTTP request to `HGVS_URL` (default `https://hgvs.sh`, which isn't live yet). Call `hgvs.info()` to read the service limits (`max_batch_size`, `max_hgvs_len`, `max_indel_span`, `max_literal_insert_len`, `max_body_bytes`).

## Complete small program: before and after

This program maps a genomic BRAF variant to a coding transcript, projects it to protein, and maps it back to genomic coordinates.

**Before (Biocommons `hgvs` 1.5.1):**

<!-- biocommons -->
```python
import hgvs.assemblymapper
import hgvs.dataproviders.uta
import hgvs.exceptions
import hgvs.parser


def project_variant(genomic: str, tx: str) -> dict[str, str]:
    hdp = hgvs.dataproviders.uta.connect()
    hp = hgvs.parser.Parser()
    am = hgvs.assemblymapper.AssemblyMapper(
        hdp, assembly_name="GRCh38", normalize=True, prevalidation_level="EXTRINSIC"
    )
    try:
        var_g = hp.parse(genomic)
        var_c = am.g_to_c(var_g, tx)
        var_p = am.c_to_p(var_c)
        roundtrip_g = am.c_to_g(var_c)
        return {
            "hgvs_c": str(var_c),
            "hgvs_p": str(var_p),
            "hgvs_g": str(roundtrip_g),
        }
    except hgvs.exceptions.HGVSError as exc:
        raise RuntimeError(f"Mapping failed: {exc}") from exc
```

**After (`hgvs-sh`):**

```python
import os
import hgvs_sh as hgvs


def project_variant(client: hgvs.Client, genomic: str, transcript: str) -> dict[str, str | None]:
    try:
        mapped_c = client.g_to_c(genomic, transcript=transcript)
        assert mapped_c.hgvs_c is not None
        protein = client.c_to_p(mapped_c.hgvs_c).protein
        roundtrip_g = client.c_to_g(mapped_c.hgvs_c)
        return {
            "hgvs_c": mapped_c.hgvs_c,
            "hgvs_p": protein.hgvs_p,
            "hgvs_g": roundtrip_g.hgvs_g,
        }
    except hgvs.HgvsError as exc:
        raise RuntimeError(f"Mapping failed ({exc.code}): {exc.message}") from exc


url = os.environ.get("HGVS_URL", "https://hgvs.sh")
with hgvs.Client(url=url, assembly="GRCh38") as client:
    out = project_variant(client, "NC_000007.14:g.140753336A>T", "NM_004333.6")
    assert out == {
        "hgvs_c": "NM_004333.6:c.1799T>A",
        "hgvs_p": "NP_004324.2:p.(Val600Glu)",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
    }
```

## Pattern-by-pattern migration

### 1. Connection and configuration

Delete `uta.connect()`, `AssemblyMapper(...)`, `UTA_DB_URL`, and `HGVS_SEQREPO_DIR`.
Configure defaults once with `hgvs.configure(...)`, or pass settings to an isolated `hgvs.Client(...)` context manager to reuse connections.
Every module function (`info`, `parse`, `validate`, `normalize`, `transcripts`, `g_to_c`, `c_to_g`, `c_to_p`, `annotate`, `annotate_iter`) exists on `hgvs.Client` with the same name and arguments.
There is no `prevalidation_level` parameter: the service validates inputs on every mapping call.
Set `HGVS_URL` to point at a dedicated service.

**Before:**

<!-- biocommons -->
```python
import hgvs.assemblymapper
import hgvs.dataproviders.uta

hdp = hgvs.dataproviders.uta.connect()
am = hgvs.assemblymapper.AssemblyMapper(
    hdp,
    assembly_name="GRCh38",
    normalize=True,
    prevalidation_level="EXTRINSIC",
)
```

**After:**

```python
import os
import hgvs_sh as hgvs

url = os.environ.get("HGVS_URL", "https://hgvs.sh")

# Module-level defaults for scripts:
hgvs.configure(url=url, assembly="GRCh38")
service = hgvs.info()
assert service.limits.max_batch_size > 0

# Isolated client with a reusable connection pool for libraries and services:
with hgvs.Client(url=url, assembly="GRCh38", timeout_ms=30_000, max_retries=2) as client:
    info = client.info()
    assert any(build.name == "GRCh38" for build in info.assemblies)
```

### 2. Parsing a variant

You do not need `parse` before calling `g_to_c`, `c_to_g`, `c_to_p`, `normalize`, `validate`, or `annotate`.
Keep `hgvs.parse(s)` only when you need syntax checking, canonical spelling, or parsed fields (`accession`, `molecule`, `location`, `edit`, `predicted`).

**Before:**

<!-- biocommons -->
```python
import hgvs.parser

hp = hgvs.parser.Parser()
var = hp.parse("NP_004324.2:p.(V600E)")
canonical = str(var)
accession = var.ac
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"))
parsed = hgvs.parse("NP_004324.2:p.(V600E)")
assert parsed.hgvs == "NP_004324.2:p.(Val600Glu)"
assert parsed.accession == "NP_004324.2"
assert parsed.syntax == "hgvs.p"
assert parsed.predicted is True
```

### 3. Listing overlapping transcripts

`am.relevant_transcripts(var_g)` returns a list of accession strings.
`hgvs.transcripts(variant)` returns an `AnnotationResult` with the overlapping transcript rows in `.names`. Each row gives the accession in `.transcript`, the default flag in `.canonical` and the reason, when supplied, in `.label`. A placement refusal stays on its own row as `.error`.

**Before:**

<!-- biocommons -->
```python
import hgvs.assemblymapper
import hgvs.dataproviders.uta
import hgvs.parser

hdp = hgvs.dataproviders.uta.connect()
hp = hgvs.parser.Parser()
am = hgvs.assemblymapper.AssemblyMapper(hdp, assembly_name="GRCh38")

var_g = hp.parse("NC_000001.11:g.2000000C>T")
transcript_ids = am.relevant_transcripts(var_g)
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"), assembly="GRCh38")
res = hgvs.transcripts("NC_000001.11:g.2000000C>T")
assert res.names is not None
transcript_ids = [row.transcript for row in res.names]
mane_select = [row.transcript for row in res.names if row.label == "mane_select"]

assert transcript_ids == ["NM_001304360.2", "NM_001304360.1"]
assert mane_select == ["NM_001304360.2"]
assert res.canonical is not None and res.canonical.transcript == "NM_001304360.2"
assert bool(res.releases["names"])  # Catalog release label (changes as data updates)
```

### 4. Genomic to transcript (`g_to_c`, `g_to_n`, `g_to_t`)

One function (`hgvs.g_to_c`) replaces `am.g_to_c`, `am.g_to_n`, and `am.g_to_t`.
Pass `transcript="..."` to pick an exact transcript version, or omit `transcript` to let the service choose when ranking is active.
`normalize` defaults to `True` (pass `normalize=False` to disable normalization; a service without unnormalized placement returns `source_unavailable`).
Read `res.hgvs_c` for both coding (`c.`) and noncoding (`n.`) names. The genomic name in `res.hgvs_g` can be a `g.` or mitochondrial `m.` name.

**Before:**

<!-- biocommons -->
```python
import hgvs.assemblymapper
import hgvs.dataproviders.uta
import hgvs.parser

hdp = hgvs.dataproviders.uta.connect()
hp = hgvs.parser.Parser()
am = hgvs.assemblymapper.AssemblyMapper(hdp, assembly_name="GRCh38")

var_g = hp.parse("NC_000007.14:g.140753336A>T")
var_c = am.g_to_c(var_g, "NM_004333.6")
var_t = am.g_to_t(var_g, "NM_004333.6")
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"), assembly="GRCh38")

explicit = hgvs.g_to_c("NC_000007.14:g.140753336A>T", transcript="NM_004333.6")
assert explicit.transcript == "NM_004333.6"
assert explicit.canonical and explicit.label == "mane_select"
assert explicit.hgvs_c == "NM_004333.6:c.1799T>A"

# Omit transcript to use service transcript selection:
selected = hgvs.g_to_c("NC_000007.14:g.140753336A>T")
assert selected.transcript == "NM_004333.6"
assert selected.hgvs_c == "NM_004333.6:c.1799T>A"
```

### 5. Transcript to genomic (`c_to_g`, `n_to_g`, `t_to_g`) and PAR genes

One function (`hgvs.c_to_g`) replaces `am.c_to_g`, `am.n_to_g`, and `am.t_to_g`.
`normalize` defaults to `True`, and `res.hgvs_g` is always a `str` alongside `res.allele_key` (`chrom`, `pos`, `ref`, `alt`).
`in_par` is a per-call argument (not a `Client` or `configure` setting).
For transcripts in the pseudoautosomal regions of X and Y, pass `in_par="X"` or `in_par="Y"` explicitly.

**Before:**

<!-- biocommons -->
```python
import hgvs.assemblymapper
import hgvs.dataproviders.uta
import hgvs.parser

hdp = hgvs.dataproviders.uta.connect()
hp = hgvs.parser.Parser()
am_x = hgvs.assemblymapper.AssemblyMapper(hdp, assembly_name="GRCh38", in_par_assume="X")
am_y = hgvs.assemblymapper.AssemblyMapper(hdp, assembly_name="GRCh38", in_par_assume="Y")

var_g = am_x.c_to_g(hp.parse("NM_004333.6:c.1799T>A"))
par_g = am_y.c_to_g(hp.parse("NM_002186.2:c.27A>T"))
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"), assembly="GRCh38")

mapped = hgvs.c_to_g("NM_004333.6:c.1799T>A")
assert mapped.hgvs_g == "NC_000007.14:g.140753336A>T"
assert (mapped.allele_key.chrom, mapped.allele_key.pos) == ("7", 140753336)
assert (mapped.allele_key.ref, mapped.allele_key.alt) == ("A", "T")

par_mapped = hgvs.c_to_g("NM_002186.2:c.27A>T", in_par="Y")
assert par_mapped.allele_key.chrom == "Y"
```

### 6. Coding to protein (`c_to_p`)

Pass `three_letter` (default `True`) and `predicted` (default `True`) directly to `hgvs.c_to_p` instead of calling `var_p.format(conf=...)` or changing `hgvs.global_config`.
Always check `result.protein.prediction` (`"known"`, `"unknown"`, or `"absent"`) before assuming `result.protein.hgvs_p` is a string. An `unknown` prediction has one, `p.?` or `p.(Met1?)`, so don't look for a question mark in the name either.

Notice how splice-site, non-coding-region and start-codon variants compare with Biocommons `hgvs` 1.5.1:

- **Splice-site variants**, on the first or second base of a splice site (`+1`, `+2`, `-1` or `-2`, such as `c.1860+1G>A`), return `protein.prediction == "unknown"` and `protein.hgvs_p == "NP_004324.2:p.?"`, as in Biocommons 1.5.1. HGVS says that [`p.?` is the best name](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/) when nobody knows what to expect. An older service returns `"absent"` and `None`. A donor site that changes from GT to GC can still work, so `c.1860+2T>C` returns `"absent"`. An insertion or duplication exactly between an exon and its intron, such as `c.1860_1860+1insA` or `c.1860dup`, returns `p.?` too, because nobody knows whether the new base ends up in the exon. So does one that changes or copies the first two bases of a splice site.
- **Other intronic and 5'/3' UTR variants** return `protein.prediction == "absent"` and `protein.hgvs_p is None` here. Biocommons 1.5.1 returns `p.?` for all of them. Do not match `p.?` to find splice variants — check `result.consequence` (such as `"splice_donor"`) or `result.so_terms` (such as `"SO:0001575"`) instead.
- **Start-codon variants** (such as `c.1A>G`) return `protein.prediction == "unknown"`, `protein.hgvs_p == "NP_004324.2:p.(Met1?)"`, and `consequence == "start_codon"`. HGVS says that [the effect is unknown](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/) and doesn't allow a name such as `p.(Met1Val)`. Biocommons 1.5.1 returns `p.Met1?` by default (`p_init_met=True`), or `p.?` when `p_init_met=False`. An older service returns `p.?`.

**Before:**

<!-- biocommons -->
```python
import hgvs.assemblymapper
import hgvs.dataproviders.uta
import hgvs.parser

hdp = hgvs.dataproviders.uta.connect()
hp = hgvs.parser.Parser()
am = hgvs.assemblymapper.AssemblyMapper(hdp, assembly_name="GRCh38")

var_p = am.c_to_p(hp.parse("NM_004333.6:c.1799T>A"))
three_letter = str(var_p)
one_letter = var_p.format(conf={"p_3_letter": False})
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"), assembly="GRCh38")

known = hgvs.c_to_p("NM_004333.6:c.1799T>A")
assert known.protein.prediction == "known"
assert known.protein.hgvs_p == "NP_004324.2:p.(Val600Glu)"

one_letter = hgvs.c_to_p("NM_004333.6:c.1799T>A", three_letter=False)
assert one_letter.protein.hgvs_p == "NP_004324.2:p.(V600E)"

unparenthesized = hgvs.c_to_p(
    "NM_004333.6:c.1799T>A", three_letter=False, predicted=False
)
assert unparenthesized.protein.hgvs_p == "NP_004324.2:p.V600E"

unknown = hgvs.c_to_p("NM_004333.6:c.1A>G")
assert unknown.protein.prediction == "unknown"
assert unknown.protein.hgvs_p == "NP_004324.2:p.(Met1?)"
assert unknown.consequence == "start_codon"

splice_site = hgvs.c_to_p("NM_004333.6:c.1860+1G>A")
assert splice_site.protein.prediction == "unknown"
assert splice_site.protein.hgvs_p == "NP_004324.2:p.?"
assert splice_site.consequence == "splice_donor"
assert splice_site.so_terms == ["SO:0001575"]

absent = hgvs.c_to_p("NM_004333.6:c.1860+20T>C")
assert absent.protein.prediction == "absent"
assert absent.protein.hgvs_p is None
assert absent.consequence == "intronic"
```

### 7. Normalization

Map `shuffle_direction=3` to `shift="3prime"` (the default) and `shuffle_direction=5` to `shift="5prime"`.
`hgvs.normalize` takes genomic HGVS (`g.` or `m.`) or a VCF row such as `chr7|140753336|A|T`.
Both directions return the same rightmost `allele_key` for matching alleles on the same assembly.

**Before:**

<!-- biocommons -->
```python
import hgvs.dataproviders.uta
import hgvs.normalizer
import hgvs.parser

hdp = hgvs.dataproviders.uta.connect()
hp = hgvs.parser.Parser()
var = hp.parse("NC_000001.11:g.12722688_12722689delTT")

norm_3 = hgvs.normalizer.Normalizer(hdp, shuffle_direction=3).normalize(var)
norm_5 = hgvs.normalizer.Normalizer(hdp, shuffle_direction=5).normalize(var)
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"), assembly="GRCh38")

norm_3 = hgvs.normalize("NC_000001.11:g.12722688_12722689delTT", shift="3prime")
assert norm_3.hgvs_g == "NC_000001.11:g.12722695_12722696del"
assert norm_3.moved_by == 7

norm_5 = hgvs.normalize("NC_000001.11:g.12722688_12722689delTT", shift="5prime")
assert norm_5.hgvs_g == "NC_000001.11:g.12722683_12722684del"
assert norm_5.moved_by == -5
assert norm_3.allele_key == norm_5.allele_key
```

### 8. Validation

Biocommons `Validator(hdp).validate(var)` returns `True` or raises `HGVSInvalidVariantError`.
`hgvs.validate(variant, check_ref=True)` returns a `ValidationResult` where `valid` and `syntax_ok` are always `bool`, `reference_ok` is `bool | None` (`None` when `check_ref=False` or syntax failed), and `expected_ref`, `observed_ref`, and `issues` describe any problem. `matching_assembly` and `matching_name` say if the written bases fit the other genome build.
Pass `check_ref=False` to check syntax alone.

**Before:**

<!-- biocommons -->
```python
import hgvs.dataproviders.uta
import hgvs.exceptions
import hgvs.parser
import hgvs.validator

hdp = hgvs.dataproviders.uta.connect()
hp = hgvs.parser.Parser()
hv = hgvs.validator.Validator(hdp)

try:
    is_valid = hv.validate(hp.parse("NC_000001.11:g.942934A>T"))
except (hgvs.exceptions.HGVSParseError, hgvs.exceptions.HGVSInvalidVariantError):
    is_valid = False
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"), assembly="GRCh38")

mismatch = hgvs.validate("NC_000001.11:g.942934A>T", check_ref=True)
assert mismatch.valid is False
assert mismatch.syntax_ok is True
assert mismatch.reference_ok is False
assert (mismatch.expected_ref, mismatch.observed_ref) == ("A", "G")
assert mismatch.issues[0].code == "reference_mismatch"

syntax_only = hgvs.validate("NC_000001.11:g.942934A>T", check_ref=False)
assert syntax_only.valid is True
assert syntax_only.reference_ok is None
```

### 9. Replacing loops with batch calls and streaming

Every `hgvs-sh` function accepts either one string or an iterable of strings.
Passing an empty list returns `[]` and makes no HTTP request.
Larger iterables are split into requests automatically, up to the service's own limit. Set `batch_size` to choose the size yourself.
Use `client.c_to_p(variants)` when you need `c_to_p` options (`three_letter`, `predicted`) or fields (`consequence`, `codon`, `location`).
Use `client.annotate(variants, ...)` or `client.annotate_iter(variants, ...)` when you want transcript names, protein predictions, and ClinVar records in one request (by default `transcripts="canonical"` and `fields=["names", "clinvar"]`, accepting genomic HGVS, VCF rows, or transcript HGVS).

**Before:**

<!-- biocommons -->
```python
import hgvs.assemblymapper
import hgvs.dataproviders.uta
import hgvs.exceptions
import hgvs.parser

hdp = hgvs.dataproviders.uta.connect()
hp = hgvs.parser.Parser()
am = hgvs.assemblymapper.AssemblyMapper(hdp, assembly_name="GRCh38")

variants = ["NM_004333.6:c.1799T>A", "not-hgvs"]
proteins: list[str | None] = []
for raw in variants:
    try:
        proteins.append(str(am.c_to_p(hp.parse(raw))))
    except hgvs.exceptions.HGVSError:
        proteins.append(None)
```

**After:**

```python
import os
import hgvs_sh as hgvs

url = os.environ.get("HGVS_URL", "https://hgvs.sh")
variants = ["NM_004333.6:c.1799T>A", "not-hgvs"]

with hgvs.Client(url=url, assembly="GRCh38") as client:
    # Batch c_to_p keeps input order and returns ItemError for bad rows:
    outcomes = client.c_to_p(variants)
    proteins: list[str | None] = []
    errors: list[str] = []
    for item in outcomes:
        if isinstance(item, hgvs.ItemError):
            proteins.append(None)
            errors.append(item.error.code)
        else:
            proteins.append(item.protein.hgvs_p)

    assert proteins == ["NP_004324.2:p.(Val600Glu)", None]
    assert errors == ["invalid_input"]
    assert client.c_to_p([]) == []

    # Use annotate / annotate_iter to get names, protein, and ClinVar in one call:
    streamed = list(
        client.annotate_iter(
            ["chr7|140753336|A|T"],
            transcripts="canonical",
            fields=["names", "clinvar"],
        )
    )
    assert len(streamed) == 1
    first = streamed[0]
    assert isinstance(first, hgvs.AnnotationResult)
    assert first.canonical is not None
    assert first.canonical.protein is not None
    assert first.canonical.protein.hgvs_p == "NP_004324.2:p.(Val600Glu)"
    assert first.clinvar is not None
    assert first.clinvar.records is not None
    assert first.clinvar.records[0].variant_id == 13961
```

### 10. Catching errors

Replace `except hgvs.exceptions.HGVSError` with `except hgvs.HgvsError` or a narrower subclass.
Every exception carries `code`, `message`, `details`, `request_id`, and `status`.
If a later chunk of a multi-chunk batch fails, the exception also carries `completed` (items finished before the failure) and `first_unfinished` (1-based index of the first unfinished input).

**Before:**

<!-- biocommons -->
```python
import hgvs.exceptions
import hgvs.parser

hp = hgvs.parser.Parser()
try:
    hp.parse("not-hgvs")
except hgvs.exceptions.HGVSParseError as exc:
    message = str(exc)
```

**After:**

```python
import os
import hgvs_sh as hgvs

hgvs.configure(url=os.environ.get("HGVS_URL", "https://hgvs.sh"))
try:
    hgvs.parse("not-hgvs")
except hgvs.InvalidInputError as exc:
    assert exc.code == "invalid_input"
    assert exc.status == 422
    assert exc.request_id is not None
```

## Error mapping table

Checked against all exceptions in `hgvs.exceptions` (`hgvs` 1.5.1):

| Biocommons `hgvs.exceptions` | `hgvs_sh` equivalent | Notes |
|---|---|---|
| `HGVSError` | `hgvs.HgvsError` | Base class for all client and service errors. |
| `HGVSParseError` | `hgvs.InvalidInputError` | `code="invalid_input"`. Also for an inversion whose length doesn't fit its range, such as `c.76_77inv3`. In `validate`, returns `ValidationResult(valid=False, syntax_ok=False)` instead of raising. In batches, returns `ItemError`. |
| `HGVSInvalidVariantError` | `hgvs.ReferenceMismatchError`, `hgvs.InvalidInputError`, or `ValidationResult(valid=False)` | Reference mismatch raises `ReferenceMismatchError` on mapping calls and sets `reference_ok=False` in `validate`. Malformed or inconsistent edits raise `InvalidInputError`. |
| `HGVSInvalidIntervalError` | `hgvs.InvalidInputError` | Out-of-bounds or inverted coordinates are refused as invalid input. |
| `HGVSDataNotAvailableError` | `hgvs.NotFoundError` or `hgvs.HgvsError` (`code="source_unavailable"`) | Missing accession or transcript version raises `NotFoundError`. An unavailable assembly or catalog raises `HgvsError` with `code="source_unavailable"`. |
| `HGVSNormalizationError` | `hgvs.InvalidInputError` or `hgvs.HgvsError` | Input that cannot be normalized returns a typed refusal. |
| `HGVSUnsupportedOperationError` | `hgvs.InvalidInputError` | `code="unsupported_syntax"` for syntax or operations the service does not support. |
| `HGVSUsageError` | `hgvs.ConfigError` or `hgvs.InvalidInputError` | Invalid client settings raise `ConfigError` locally. Conflicting call options (such as a conflicting `in_par`) raise `InvalidInputError` or `HgvsError`. |
| `HGVSInternalError` | `hgvs.TransportError` | `code="internal_error"` (HTTP 5xx), plus connection failures, timeouts, and broken replies. |
| `HGVSVerifyFailedError` | *(none)* | There is no local UTA cache to drift from a remote database. |

`hgvs_sh` also raises client and service classes with no Biocommons equivalent:

- `hgvs.ConfigError`: bad URL, unreadable config file, unknown profile, or invalid setting.
- `hgvs.LimitError`: request or reply passed a limit (`413`, `limit_exceeded`, `limit.indel_span`, `response_too_large`).
- `hgvs.RateLimitError`: HTTP `429` after retries are exhausted (`details["retry_after_seconds"]` when sent).
- `hgvs.AuthError`: HTTP `401` or `403` from a protected endpoint.
- `hgvs.TransportError`: DNS, TLS, connection reset, timeout, non-JSON reply, or HTTP `5xx`.

## What to check on your own variants

Run these checks against a sample of your real variants before switching production traffic:

1. **Transcript versions.** Compare your old UTA transcript list against `hgvs.transcripts(...)`. Record any older RefSeq versions that now raise `NotFoundError` under the service's pinned `.releases["names"]`.
2. **Protein predictions.** Audit any code that checks for `p.?` to find splice-site, intronic, or UTR variants. Biocommons 1.5.1 returns `p.?` for them. Here only the first two bases of a splice site and an insertion or duplication exactly between an exon and its intron do, and the others give `protein.prediction == "absent"` and `protein.hgvs_p is None` (use `consequence` / `so_terms` instead). Check start-codon callers that expect `p.Met1?` (`protein.prediction == "unknown"` and `p.(Met1?)` here, or `p.Met1?` with `predicted=False`), verify `three_letter` and `predicted` parentheses, and inspect insertions and duplications inside an exon, close to its edge, where the service names a protein.
3. **PAR genes on X and Y.** Find every call that relied on Biocommons's default `in_par_assume="X"` and pass `in_par="X"` or `in_par="Y"` explicitly.
4. **Normalization direction and scope.** Confirm whether downstream matching expects `shift="3prime"`, `shift="5prime"`, or `allele_key`, and verify all `normalize` inputs are genomic (`g.` or `m.`) HGVS or VCF rows.
5. **Service limits.** Call `hgvs.info().limits` and check `max_batch_size`, `max_indel_span`, `max_literal_insert_len`, and `max_body_bytes` against your largest inputs.
6. **Batch error handling.** Verify every batch caller checks `item.ok` (or `isinstance(item, hgvs.ItemError)`) and handles `exc.completed` and `exc.first_unfinished` on multi-chunk failures.

## Migration checklist

1. Install `hgvs-sh` as [the Python guide](guides/python.md#install) shows, then remove `hgvs`, `biocommons.seqrepo`, and `uta` from `pyproject.toml`, `requirements.txt`, and Dockerfiles once migration is complete.
2. Delete `uta.connect()`, `SeqRepo` setup, `UTA_DB_URL`, `HGVS_SEQREPO_DIR`, and database health checks.
3. Replace `import hgvs.*` with `import hgvs_sh as hgvs` (do not mix both in one file while both packages are installed).
4. Delete `Parser()`, `AssemblyMapper(...)`, `Normalizer(...)`, and `Validator(...)`; pass plain HGVS strings to module functions or a shared `hgvs.Client(...)`.
5. Replace per-variant loops and `try/except HGVSError` blocks with batch list calls (`hgvs.g_to_c(variants)`, `hgvs.c_to_p(variants)`, `hgvs.annotate(variants, ...)`), checking `item.ok` for `ItemError` items.
6. Update `c_to_p` callers for `protein.prediction` (`"known"`, `"unknown"`, `"absent"`), `three_letter`, and `predicted`. Replace any `p.?` checks that detect splice-site, intronic, or UTR variants with `consequence` / `so_terms` checks (apart from a splice site's first two bases and an insertion exactly at an exon's edge, they return `protein.prediction == "absent"` and `protein.hgvs_p is None` here), and check start-codon callers expecting `p.Met1?` (`unknown` / `p.(Met1?)` here).
7. Add explicit `in_par="X"` or `in_par="Y"` on `c_to_g` calls for PAR genes.
8. Run your test suite on each reference build you use and review every check in [What to check on your own variants](#what-to-check-on-your-own-variants).
