"""Type stubs for the compiled PyO3 extension hgvs_sh._native."""

from __future__ import annotations

from ._types import (
    AnnotationResult,
    CToGResult,
    GToCResult,
    ItemError,
    NormalizeResult,
    ParseResult,
    ProteinProjectionResult,
    SearchResult,
    ServiceInfo,
    ValidationResult,
)


def classification_summary(entry: str) -> str: ...
def clinvar_elsewhere(clinvar: str) -> str | None: ...


class NativeGeneVariants:
    def next_page(self) -> str | None: ...


class NativeClient:
    def __init__(
        self,
        url: str | None = None,
        config: str | None = None,
        profile: str | None = None,
        assembly: str | None = None,
        fields: list[str] | None = None,
        batch_size: int | None = None,
        parallel: int | None = None,
        max_retries: int | None = None,
        timeout_ms: int | None = None,
        api_key: str | None = None,
        allow_insecure_http: bool | None = None,
    ) -> None: ...

    @property
    def batch_window(self) -> int: ...

    def fresh(self) -> NativeClient: ...
    def close(self) -> None: ...

    def info(self) -> ServiceInfo: ...

    def parse(self, variant: str) -> ParseResult: ...
    def parse_batch(self, variants: list[str]) -> list[ParseResult | ItemError]: ...

    def validate(
        self, variant: str, assembly: str | None, check_ref: bool
    ) -> ValidationResult: ...
    def validate_batch(
        self, variants: list[str], assembly: str | None, check_ref: bool
    ) -> list[ValidationResult | ItemError]: ...

    def normalize(
        self, variant: str, assembly: str | None, shift: str
    ) -> NormalizeResult: ...
    def normalize_batch(
        self, variants: list[str], assembly: str | None, shift: str
    ) -> list[NormalizeResult | ItemError]: ...

    def search(self, variant: str, assembly: str | None) -> SearchResult: ...
    def search_batch(
        self, variants: list[str], assembly: str | None
    ) -> list[SearchResult | ItemError]: ...

    def gene(self, gene: str, assembly: str | None) -> str: ...
    def gene_variants(self, gene: str, assembly: str | None) -> NativeGeneVariants: ...

    def transcripts(
        self, variant: str, assembly: str | None
    ) -> AnnotationResult: ...
    def transcripts_batch(
        self, variants: list[str], assembly: str | None
    ) -> list[AnnotationResult | ItemError]: ...

    def g_to_c(
        self,
        variant: str,
        transcript: str | None,
        assembly: str | None,
        normalize: bool,
    ) -> GToCResult: ...
    def g_to_c_batch(
        self,
        variants: list[str],
        transcript: str | None,
        assembly: str | None,
        normalize: bool,
    ) -> list[GToCResult | ItemError]: ...

    def c_to_g(
        self,
        variant: str,
        assembly: str | None,
        in_par: str | None,
        normalize: bool,
    ) -> CToGResult: ...
    def c_to_g_batch(
        self,
        variants: list[str],
        assembly: str | None,
        in_par: str | None,
        normalize: bool,
    ) -> list[CToGResult | ItemError]: ...

    def c_to_p(
        self,
        variant: str,
        assembly: str | None,
        three_letter: bool,
        predicted: bool,
    ) -> ProteinProjectionResult: ...
    def c_to_p_batch(
        self,
        variants: list[str],
        assembly: str | None,
        three_letter: bool,
        predicted: bool,
    ) -> list[ProteinProjectionResult | ItemError]: ...

    def annotate(
        self,
        variant: str,
        assembly: str | None,
        transcripts: str | list[str] | None,
        fields: list[str] | None,
    ) -> AnnotationResult: ...
    def annotate_batch(
        self,
        variants: list[str],
        assembly: str | None,
        transcripts: str | list[str] | None,
        fields: list[str] | None,
    ) -> list[AnnotationResult | ItemError]: ...
