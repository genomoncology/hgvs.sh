"""Strictly typed usage examples checked with mypy --strict."""

from __future__ import annotations

import hgvs_sh as hgvs
from hgvs_sh import (
    AnnotationResult,
    AssemblyInfo,
    AuthError,
    Client,
    ConfigError,
    CToGResult,
    GToCResult,
    HgvsError,
    InvalidInputError,
    ItemError,
    LimitError,
    NormalizeResult,
    NotFoundError,
    ParseResult,
    ProteinProjectionResult,
    RateLimitError,
    ReferenceMismatchError,
    SearchResult,
    ServiceInfo,
    TransportError,
    ValidationResult,
)


def exercise_module_level(url: str) -> None:
    hgvs.configure(url=url, assembly="GRCh38", batch_size=10)

    info: ServiceInfo = hgvs.info()
    _first_build: AssemblyInfo = info.assemblies[0]
    _build_name: str = _first_build.name
    _ranked: bool = _first_build.transcript_ranking
    _max_batch: int = info.limits.max_batch_size

    parsed: ParseResult = hgvs.parse("NC_000001.11:g.942934A>T")
    _canon: str = parsed.hgvs
    _parsed_dict: dict[str, object] = parsed.to_dict()

    parsed_batch: list[ParseResult | ItemError] = hgvs.parse(["NC_000001.11:g.942934A>T"])
    for item in parsed_batch:
        if isinstance(item, ItemError):
            _code: str = item.error.code
        else:
            _c: str = item.hgvs

    validated: ValidationResult = hgvs.validate("NC_000001.11:g.942934A>T", check_ref=True)
    _is_valid: bool = validated.valid
    _ref_ok: bool | None = validated.reference_ok

    normalized: NormalizeResult = hgvs.normalize(
        "NC_000001.11:g.12722688_12722689delTT", shift="5prime"
    )
    _pos: int = normalized.allele_key.pos

    found: SearchResult = hgvs.search("BRAF V600E")
    _reason: str | None = found.answer.because if found.answer else None
    for change in found.changes or []:
        _change: str = change.hgvs_c
    searched: list[SearchResult | ItemError] = hgvs.search(["BRAF V600E", "KRAS G12X"])
    _inputs: list[str] = [item.input for item in searched]

    txs: AnnotationResult = hgvs.transcripts("NC_000001.11:g.2000000C>T")
    _selected: str | None = txs.canonical.transcript if txs.canonical else None

    mapped_c: GToCResult = hgvs.g_to_c("NC_000007.14:g.140753336A>T", transcript="NM_004333.6")
    _hgvs_c: str | None = mapped_c.hgvs_c

    mapped_g: CToGResult = hgvs.c_to_g("NM_004333.6:c.1799T>A", in_par=None, normalize=True)
    _hgvs_g: str = mapped_g.hgvs_g

    projection: ProteinProjectionResult = hgvs.c_to_p(
        "NM_004333.6:c.1799T>A", three_letter=True, predicted=True
    )
    _hgvs_p: str | None = projection.protein.hgvs_p

    ann: AnnotationResult = hgvs.annotate(
        "chr7|140753336|A|T",
        transcripts="canonical",
        fields=["names", "clinvar"],
    )
    if ann.canonical is not None and ann.canonical.protein is not None:
        _pred: str = ann.canonical.protein.prediction
    if ann.clinvar is not None and ann.clinvar.records is not None:
        _vid: int = ann.clinvar.records[0].variant_id

    for entry in hgvs.annotate_iter(["chr7|140753336|A|T"]):
        if entry.ok is True:
            _inp: str = entry.input
        else:
            _msg: str = entry.error.message


def exercise_client(url: str) -> None:
    with Client(url=url, assembly="GRCh38", max_retries=1, timeout_ms=5000) as client:
        try:
            _res: ParseResult = client.parse("NC_000001.11:g.942934A>T")
        except (
            InvalidInputError,
            ReferenceMismatchError,
            NotFoundError,
            LimitError,
            AuthError,
            RateLimitError,
            ConfigError,
            TransportError,
            HgvsError,
        ) as exc:
            _code: str = exc.code
            _msg: str = exc.message
            _rid: str | None = exc.request_id
            _status: int | None = exc.status
            _first: int | None = exc.first_unfinished
            _done: list[object] | None = exc.completed


def read_file(client: hgvs.Client, path: str) -> int | None:
    with hgvs.open_vcf(path, client=client, transcripts="all") as vcf:
        rows: list[hgvs.VcfRecord] = vcf.rows(columns=["position", "father.genotype"])
        for row in rows:
            if row.get("father.genotype") == "het":
                return row.get("position")
    return None
