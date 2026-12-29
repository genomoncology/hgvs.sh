"""Client, module configuration, and typed single/batch/streaming functions."""

from __future__ import annotations

from collections.abc import Iterable, Iterator
import json
import os
from pathlib import Path
import sys
import sysconfig
import threading
from time import monotonic as _now
from typing import Any, overload

from ._errors import ConfigError, HgvsError

try:
    from ._native import NativeClient
except ImportError as error:
    free_threaded = sysconfig.get_config_var("Py_GIL_DISABLED")
    if free_threaded or sys.implementation.name != "cpython":
        kind = "free-threaded CPython" if free_threaded else sys.implementation.name
        raise ImportError(
            f"hgvs-sh doesn't support this kind of Python ({kind} {sys.version_info.major}.{sys.version_info.minor}). "
            "Use the usual CPython, 3.10 to 3.14."
        ) from error
    raise ImportError(
        f"hgvs-sh doesn't support this system ({sysconfig.get_platform()}). Use macOS 11 or later, or Linux with "
        "glibc 2.28 or later, on x86-64 or arm64, or Windows on x64. Use Debian instead of Alpine."
    ) from error

from ._types import (
    AnnotationResult,
    CToGResult,
    GToCResult,
    Gene,
    GeneVariant,
    ItemError,
    NormalizeResult,
    ParChromosome,
    ParseResult,
    ProteinProjectionResult,
    SearchResult,
    ServiceInfo,
    Shift,
    SummaryLine,
    TranscriptsMode,
    ValidationResult,
)

_ENV_KEYS = (
    "HGVS_URL",
    "HGVS_ALLOW_INSECURE_HTTP",
    "HGVS_CONFIG",
    "HGVS_PROFILE",
    "HGVS_ASSEMBLY",
    "HGVS_FIELDS",
    "HGVS_BATCH_SIZE",
    "HGVS_PARALLEL",
    "HGVS_MAX_RETRIES",
    "HGVS_TIMEOUT_MS",
    "HGVS_API_KEY",
    "XDG_CONFIG_HOME",
    "HOME",
    *(("APPDATA",) if os.name == "nt" else ()),
)

# Longest that a stream's first item waits for others to share its request, in seconds.
_LONGEST_WAIT = 0.25

_fork_gen = 0
_module_lock = threading.Lock()
_module_client: Client | None = None
_module_explicit = False
_module_env_snapshot: tuple[str | None, ...] | None = None


def _after_fork_in_child() -> None:
    global _fork_gen, _module_lock, _module_client, _module_env_snapshot
    _fork_gen += 1
    _module_lock = threading.Lock()
    if _module_client is not None:
        # Leave _module_client reference intact so its resolved settings remain,
        # while _fork_gen forces a fresh native pool on its next call.
        _module_client._reset_lock_after_fork()
    _module_env_snapshot = None


if hasattr(os, "register_at_fork"):
    os.register_at_fork(after_in_child=_after_fork_in_child)


def _env_snapshot() -> tuple[str | None, ...]:
    return tuple(os.environ.get(k) for k in _ENV_KEYS)


def _as_str_list(value: Iterable[str] | None, name: str) -> list[str] | None:
    if value is None:
        return None
    if isinstance(value, (str, bytes, bytearray)):
        raise ConfigError("invalid_config", f"{name} must be a sequence of strings, not a string.")
    items: list[str] = []
    for entry in value:
        if not isinstance(entry, str):
            raise TypeError(f"{name} entries must be str, got {type(entry).__name__}")
        items.append(entry)
    return items


def _as_transcripts(
    value: TranscriptsMode | Iterable[str] | None,
) -> str | list[str] | None:
    if value is None:
        return None
    if isinstance(value, str):
        return value
    if isinstance(value, (bytes, bytearray)):
        raise TypeError("transcripts must be 'canonical', 'all', or an iterable of str, not bytes")
    items: list[str] = []
    for entry in value:
        if not isinstance(entry, str):
            raise TypeError(f"transcripts entries must be str, got {type(entry).__name__}")
        items.append(entry)
    return items


def _collect_variants(variants: Iterable[str]) -> list[str]:
    if isinstance(variants, (bytes, bytearray)):
        raise TypeError("variants must be a str or an iterable of str, not bytes")
    items: list[str] = []
    for position, item in enumerate(variants, start=1):
        if not isinstance(item, str):
            raise TypeError(f"variant {position} must be str, got {type(item).__name__}")
        items.append(item)
    return items


def _normalize_path(config: str | os.PathLike[str] | None) -> str | None:
    if config is None:
        return None
    return os.fspath(Path(config))


class Client:
    """Isolated hgvs.sh client with its own settings and reusable connection pool.

    ``allow_insecure_http=True`` allows a plain ``http://`` address that isn't on this
    computer. Others on the network can read what is sent.
    """

    def __init__(
        self,
        *,
        url: str | None = None,
        config: str | os.PathLike[str] | None = None,
        profile: str | None = None,
        assembly: str | None = None,
        fields: Iterable[str] | None = None,
        batch_size: int | None = None,
        parallel: int | None = None,
        max_retries: int | None = None,
        timeout_ms: int | None = None,
        api_key: str | None = None,
        allow_insecure_http: bool | None = None,
    ) -> None:
        self._lock = threading.Lock()
        self._closed = False
        self._native = NativeClient(
            url=url,
            config=_normalize_path(config),
            profile=profile,
            assembly=assembly,
            fields=_as_str_list(fields, "fields"),
            batch_size=batch_size,
            parallel=parallel,
            max_retries=max_retries,
            timeout_ms=timeout_ms,
            api_key=api_key,
            allow_insecure_http=allow_insecure_http,
        )
        self._gen = _fork_gen
        self._pid = os.getpid()

    def _reset_lock_after_fork(self) -> None:
        self._lock = threading.Lock()

    def _ensure_native(self) -> NativeClient:
        if self._closed:
            raise ConfigError("client_closed", "Client has been closed.")
        if self._gen == _fork_gen and self._pid == os.getpid():
            return self._native
        with self._lock:
            if self._closed:
                raise ConfigError("client_closed", "Client has been closed.")
            if self._gen != _fork_gen or self._pid != os.getpid():
                # Never call close()/shutdown() on an inherited handle after fork:
                # drop the child's fd copy cleanly and open a fresh connection pool.
                self._native = self._native.fresh()
                self._gen = _fork_gen
                self._pid = os.getpid()
            return self._native

    def close(self) -> None:
        """Close the client's connection pool."""
        with self._lock:
            if not self._closed:
                self._closed = True
                if self._gen == _fork_gen and self._pid == os.getpid():
                    self._native.close()

    def __enter__(self) -> Client:
        return self

    def __exit__(self, *_: object) -> None:
        self.close()

    def info(self) -> ServiceInfo:
        """Inspect service capabilities via explicit GET /info."""
        return self._ensure_native().info()

    @overload
    def parse(self, variant: str) -> ParseResult: ...

    @overload
    def parse(self, variant: Iterable[str]) -> list[ParseResult | ItemError]: ...

    def parse(self, variant: str | Iterable[str]) -> ParseResult | list[ParseResult | ItemError]:
        """Check the syntax of a variant and return its parts and canonical spelling.

        The reference sequence isn't checked. Use ``validate`` for that.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.parse(variant)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.parse_batch(items)

    @overload
    def validate(
        self,
        variant: str,
        *,
        assembly: str | None = None,
        check_ref: bool = True,
    ) -> ValidationResult: ...

    @overload
    def validate(
        self,
        variant: Iterable[str],
        *,
        assembly: str | None = None,
        check_ref: bool = True,
    ) -> list[ValidationResult | ItemError]: ...

    def validate(
        self,
        variant: str | Iterable[str],
        *,
        assembly: str | None = None,
        check_ref: bool = True,
    ) -> ValidationResult | list[ValidationResult | ItemError]:
        """Check a variant's syntax and, unless ``check_ref`` is false, its reference bases.

        A wrong variant is an answer with ``valid=False``, not an exception.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.validate(variant, assembly, check_ref)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.validate_batch(items, assembly, check_ref)

    @overload
    def normalize(
        self,
        variant: str,
        *,
        assembly: str | None = None,
        shift: Shift = "3prime",
    ) -> NormalizeResult: ...

    @overload
    def normalize(
        self,
        variant: Iterable[str],
        *,
        assembly: str | None = None,
        shift: Shift = "3prime",
    ) -> list[NormalizeResult | ItemError]: ...

    def normalize(
        self,
        variant: str | Iterable[str],
        *,
        assembly: str | None = None,
        shift: Shift = "3prime",
    ) -> NormalizeResult | list[NormalizeResult | ItemError]:
        """Move a genomic variant to its standard place and return a key to compare it by.

        ``shift="3prime"`` moves it as far right as it goes, and ``"5prime"`` as far left.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.normalize(variant, assembly, shift)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.normalize_batch(items, assembly, shift)

    @overload
    def search(
        self,
        variant: str,
        *,
        assembly: str | None = None,
    ) -> SearchResult: ...

    @overload
    def search(
        self,
        variant: Iterable[str],
        *,
        assembly: str | None = None,
    ) -> list[SearchResult | ItemError]: ...

    def search(
        self,
        variant: str | Iterable[str],
        *,
        assembly: str | None = None,
    ) -> SearchResult | list[SearchResult | ItemError]:
        """List what a gene and protein change, or the name in a paper, can mean.

        ``search("BRAF V600E")`` lists every DNA change that gives it, with ClinVar's status, and
        gives the service’s reason in ``answer.because`` when one stands out. ``search("KCND3:c.1798G>A (p.Gly600Arg)")`` gives the one variant,
        and ``read_as`` says how the name was read. The result's ``kind`` says which of these it is.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.search(variant, assembly)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.search_batch(items, assembly)

    def gene(self, gene: str, *, assembly: str | None = None) -> Gene:
        """Count a gene's variants in ClinVar, for inherited disease and for tumors apart.

        The answer also has up to ten variants of each to read first, what isn't listed and why, and the
        gene's transcripts. A gene without a record is an answer with ``variants=0``. ``NotFoundError``
        means that we have nothing under this name.
        """
        said: Gene = Gene._read(json.loads(self._ensure_native().gene(gene, assembly)))
        return said

    def gene_variants(self, gene: str, *, assembly: str | None = None) -> Iterator[GeneVariant]:
        """Go through the variants the service can list for a gene, in its order.

        The pages are asked for while you read, ``parallel`` at once. A loop that ends without an
        exception has seen every listed variant. If a page fails or the service gets new data in the middle,
        ``HgvsError`` says how far the list got, in its message and in ``first_unfinished``.
        """
        pages = self._ensure_native().gene_variants(gene, assembly)
        seen = 0
        while True:
            try:
                page = pages.next_page()
            except HgvsError as exc:
                exc.completed = []
                exc.first_unfinished = seen + 1
                raise
            if page is None:
                return
            for row in json.loads(page):
                seen += 1
                yield GeneVariant._read(row)

    @overload
    def transcripts(
        self,
        variant: str,
        *,
        assembly: str | None = None,
    ) -> AnnotationResult: ...

    @overload
    def transcripts(
        self,
        variant: Iterable[str],
        *,
        assembly: str | None = None,
    ) -> list[AnnotationResult | ItemError]: ...

    def transcripts(
        self,
        variant: str | Iterable[str],
        *,
        assembly: str | None = None,
    ) -> AnnotationResult | list[AnnotationResult | ItemError]:
        """List the transcripts that a genomic variant overlaps, with its name on each.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.transcripts(variant, assembly)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.transcripts_batch(items, assembly)

    @overload
    def g_to_c(
        self,
        variant: str,
        *,
        transcript: str | None = None,
        assembly: str | None = None,
        normalize: bool = True,
    ) -> GToCResult: ...

    @overload
    def g_to_c(
        self,
        variant: Iterable[str],
        *,
        transcript: str | None = None,
        assembly: str | None = None,
        normalize: bool = True,
    ) -> list[GToCResult | ItemError]: ...

    def g_to_c(
        self,
        variant: str | Iterable[str],
        *,
        transcript: str | None = None,
        assembly: str | None = None,
        normalize: bool = True,
    ) -> GToCResult | list[GToCResult | ItemError]:
        """Give a genomic variant its name on a transcript.

        Without ``transcript``, the service picks the default one for the gene.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.g_to_c(variant, transcript, assembly, normalize)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.g_to_c_batch(items, transcript, assembly, normalize)

    @overload
    def c_to_g(
        self,
        variant: str,
        *,
        assembly: str | None = None,
        in_par: ParChromosome | None = None,
        normalize: bool = True,
    ) -> CToGResult: ...

    @overload
    def c_to_g(
        self,
        variant: Iterable[str],
        *,
        assembly: str | None = None,
        in_par: ParChromosome | None = None,
        normalize: bool = True,
    ) -> list[CToGResult | ItemError]: ...

    def c_to_g(
        self,
        variant: str | Iterable[str],
        *,
        assembly: str | None = None,
        in_par: ParChromosome | None = None,
        normalize: bool = True,
    ) -> CToGResult | list[CToGResult | ItemError]:
        """Give a transcript variant its genomic name.

        ``in_par`` picks chromosome ``"X"`` or ``"Y"`` for a transcript that lies on both.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.c_to_g(variant, assembly, in_par, normalize)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.c_to_g_batch(items, assembly, in_par, normalize)

    @overload
    def c_to_p(
        self,
        variant: str,
        *,
        assembly: str | None = None,
        three_letter: bool = True,
        predicted: bool = True,
    ) -> ProteinProjectionResult: ...

    @overload
    def c_to_p(
        self,
        variant: Iterable[str],
        *,
        assembly: str | None = None,
        three_letter: bool = True,
        predicted: bool = True,
    ) -> list[ProteinProjectionResult | ItemError]: ...

    def c_to_p(
        self,
        variant: str | Iterable[str],
        *,
        assembly: str | None = None,
        three_letter: bool = True,
        predicted: bool = True,
    ) -> ProteinProjectionResult | list[ProteinProjectionResult | ItemError]:
        """Predict the protein change of a coding variant.

        ``three_letter=False`` gives names such as ``V600E``, and ``predicted=False`` leaves
        out the parentheses. ``protein.prediction`` says whether the change is known.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        if isinstance(variant, str):
            return native.c_to_p(variant, assembly, three_letter, predicted)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.c_to_p_batch(items, assembly, three_letter, predicted)

    @overload
    def annotate(
        self,
        variant: str,
        *,
        assembly: str | None = None,
        transcripts: TranscriptsMode | Iterable[str] | None = None,
        fields: Iterable[str] | None = None,
    ) -> AnnotationResult: ...

    @overload
    def annotate(
        self,
        variant: Iterable[str],
        *,
        assembly: str | None = None,
        transcripts: TranscriptsMode | Iterable[str] | None = None,
        fields: Iterable[str] | None = None,
    ) -> list[AnnotationResult | ItemError]: ...

    def annotate(
        self,
        variant: str | Iterable[str],
        *,
        assembly: str | None = None,
        transcripts: TranscriptsMode | Iterable[str] | None = None,
        fields: Iterable[str] | None = None,
    ) -> AnnotationResult | list[AnnotationResult | ItemError]:
        """Look up a variant's transcript names, protein change and ClinVar records in one call.

        One variant also comes with its ``summary``, what the variant is at a glance, and ``open_line``
        opens a line of it. Ask for ``["summary"]`` to get it for a list.

        ``transcripts`` is ``"canonical"``, ``"all"`` or a list of accessions. ``fields``
        limits the answer, as in ``["names", "clinvar"]``.

        One string returns one result, and raises ``HgvsError`` if the service refuses it.
        A list returns a list in the same order, with an ``ItemError`` for each refused entry.
        """
        native = self._ensure_native()
        tx_arg = _as_transcripts(transcripts)
        fld_list = _as_str_list(fields, "fields")
        if isinstance(variant, str):
            return native.annotate(variant, assembly, tx_arg, fld_list)
        items = _collect_variants(variant)
        if not items:
            return []
        return native.annotate_batch(items, assembly, tx_arg, fld_list)

    def open_line(self, answer: AnnotationResult, line: SummaryLine) -> AnnotationResult | Gene:
        """Ask for everything behind a line of ``answer.summary``.

        The line about a gene gives a ``Gene``. Any other gives the variant with the parts that the line
        is about, or the same variant on another genome build.
        """
        native, what = self._ensure_native(), line.open
        said = native.open_line(
            answer.input,
            answer.assembly,
            what and what.fields,
            what and what.transcripts,
            what and what.address,
        )
        return Gene._read(json.loads(said)) if isinstance(said, str) else said

    def annotate_iter(
        self,
        variants: Iterable[str],
        *,
        assembly: str | None = None,
        transcripts: TranscriptsMode | Iterable[str] | None = None,
        fields: Iterable[str] | None = None,
    ) -> Iterator[AnnotationResult | ItemError]:
        """Yield annotation outcomes chunk by chunk, reading input only as consumed."""
        if isinstance(variants, (str, bytes, bytearray)):
            raise TypeError("annotate_iter expects an iterable of variant strings, not a single string or bytes")
        tx_arg = _as_transcripts(transcripts)
        fld_list = _as_str_list(fields, "fields")
        return self._annotate_iter_gen(variants, assembly, tx_arg, fld_list)

    def _annotate_iter_gen(
        self,
        variants: Iterable[str],
        assembly: str | None,
        transcripts: str | list[str] | None,
        fields: list[str] | None,
    ) -> Iterator[AnnotationResult | ItemError]:
        iterator = iter(variants)
        seen = 0
        while True:
            native = self._ensure_native()
            limit = native.batch_window
            chunk: list[str] = []
            started = 0.0
            for _ in range(limit):
                try:
                    item = next(iterator)
                except StopIteration:
                    break
                if not isinstance(item, str):
                    position = seen + len(chunk) + 1
                    raise TypeError(f"variant {position} must be str, got {type(item).__name__}")
                chunk.append(item)
                # A slow input can't be interrupted, so look at the time after each item.
                now = _now()
                if len(chunk) == 1:
                    started = now
                elif now - started >= _LONGEST_WAIT:
                    break
            if not chunk:
                return
            try:
                outcomes = native.annotate_batch(chunk, assembly, transcripts, fields)
            except HgvsError as exc:
                for outcome in exc.completed or []:
                    seen += 1
                    yield outcome
                exc.completed = []
                exc.first_unfinished = seen + 1
                raise
            for outcome in outcomes:
                seen += 1
                yield outcome


def _get_module_client(client: Client | None = None) -> Client:
    if client is not None:
        return client
    global _module_client, _module_env_snapshot
    with _module_lock:
        if _module_explicit and _module_client is not None:
            return _module_client
        snap = _env_snapshot()
        if _module_client is None or _module_env_snapshot != snap:
            _module_client = Client()
            _module_env_snapshot = snap
        return _module_client


def configure(
    *,
    url: str | None = None,
    config: str | os.PathLike[str] | None = None,
    profile: str | None = None,
    assembly: str | None = None,
    fields: Iterable[str] | None = None,
    batch_size: int | None = None,
    parallel: int | None = None,
    max_retries: int | None = None,
    timeout_ms: int | None = None,
    api_key: str | None = None,
    allow_insecure_http: bool | None = None,
) -> None:
    """Configure module-level defaults. Calling with no arguments resets to environment/file defaults."""
    global _module_client, _module_explicit, _module_env_snapshot
    explicit = any(
        val is not None
        for val in (
            url,
            config,
            profile,
            assembly,
            fields,
            batch_size,
            parallel,
            max_retries,
            timeout_ms,
            api_key,
            allow_insecure_http,
        )
    )
    if not explicit:
        with _module_lock:
            _module_client = None
            _module_explicit = False
            _module_env_snapshot = None
        return

    client = Client(
        url=url,
        config=config,
        profile=profile,
        assembly=assembly,
        fields=fields,
        batch_size=batch_size,
        parallel=parallel,
        max_retries=max_retries,
        timeout_ms=timeout_ms,
        api_key=api_key,
        allow_insecure_http=allow_insecure_http,
    )
    with _module_lock:
        _module_client = client
        _module_explicit = True
        _module_env_snapshot = None


def info() -> ServiceInfo:
    """Inspect configured service capabilities via explicit GET /info."""
    return _get_module_client().info()


@overload
def parse(variant: str) -> ParseResult: ...


@overload
def parse(variant: Iterable[str]) -> list[ParseResult | ItemError]: ...


def parse(variant: str | Iterable[str]) -> ParseResult | list[ParseResult | ItemError]:
    """Check the syntax of a variant and return its parts and canonical spelling.

    The reference sequence isn't checked. Use ``validate`` for that.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().parse(variant)


@overload
def validate(
    variant: str,
    *,
    assembly: str | None = None,
    check_ref: bool = True,
) -> ValidationResult: ...


@overload
def validate(
    variant: Iterable[str],
    *,
    assembly: str | None = None,
    check_ref: bool = True,
) -> list[ValidationResult | ItemError]: ...


def validate(
    variant: str | Iterable[str],
    *,
    assembly: str | None = None,
    check_ref: bool = True,
) -> ValidationResult | list[ValidationResult | ItemError]:
    """Check a variant's syntax and, unless ``check_ref`` is false, its reference bases.

    A wrong variant is an answer with ``valid=False``, not an exception.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().validate(variant, assembly=assembly, check_ref=check_ref)


@overload
def normalize(
    variant: str,
    *,
    assembly: str | None = None,
    shift: Shift = "3prime",
) -> NormalizeResult: ...


@overload
def normalize(
    variant: Iterable[str],
    *,
    assembly: str | None = None,
    shift: Shift = "3prime",
) -> list[NormalizeResult | ItemError]: ...


def normalize(
    variant: str | Iterable[str],
    *,
    assembly: str | None = None,
    shift: Shift = "3prime",
) -> NormalizeResult | list[NormalizeResult | ItemError]:
    """Move a genomic variant to its standard place and return a key to compare it by.

    ``shift="3prime"`` moves it as far right as it goes, and ``"5prime"`` as far left.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().normalize(variant, assembly=assembly, shift=shift)


@overload
def search(
    variant: str,
    *,
    assembly: str | None = None,
) -> SearchResult: ...


@overload
def search(
    variant: Iterable[str],
    *,
    assembly: str | None = None,
) -> list[SearchResult | ItemError]: ...


def search(
    variant: str | Iterable[str],
    *,
    assembly: str | None = None,
) -> SearchResult | list[SearchResult | ItemError]:
    """List what a gene and protein change, or the name in a paper, can mean.

    ``search("BRAF V600E")`` lists every DNA change that gives it, with ClinVar's status, and
    gives the service’s reason in ``answer.because`` when one stands out. ``search("KCND3:c.1798G>A (p.Gly600Arg)")`` gives the one variant,
    and ``read_as`` says how the name was read. The result's ``kind`` says which of these it is.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().search(variant, assembly=assembly)


def gene(gene: str, *, assembly: str | None = None) -> Gene:
    """Count a gene's variants in ClinVar, for inherited disease and for tumors apart.

    The answer also has up to ten variants of each to read first, what isn't listed and why, and the
    gene's transcripts. A gene without a record is an answer with ``variants=0``. ``NotFoundError``
    means that we have nothing under this name.
    """
    return _get_module_client().gene(gene, assembly=assembly)


def gene_variants(gene: str, *, assembly: str | None = None) -> Iterator[GeneVariant]:
    """Go through the variants the service can list for a gene, in its order.

    The pages are asked for while you read, ``parallel`` at once. A loop that ends without an
    exception has seen every listed variant. If a page fails or the service gets new data in the middle,
    ``HgvsError`` says how far the list got, in its message and in ``first_unfinished``.
    """
    return _get_module_client().gene_variants(gene, assembly=assembly)


@overload
def transcripts(
    variant: str,
    *,
    assembly: str | None = None,
) -> AnnotationResult: ...


@overload
def transcripts(
    variant: Iterable[str],
    *,
    assembly: str | None = None,
) -> list[AnnotationResult | ItemError]: ...


def transcripts(
    variant: str | Iterable[str],
    *,
    assembly: str | None = None,
) -> AnnotationResult | list[AnnotationResult | ItemError]:
    """List the transcripts that a genomic variant overlaps, with its name on each.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().transcripts(
        variant, assembly=assembly
    )


@overload
def g_to_c(
    variant: str,
    *,
    transcript: str | None = None,
    assembly: str | None = None,
    normalize: bool = True,
) -> GToCResult: ...


@overload
def g_to_c(
    variant: Iterable[str],
    *,
    transcript: str | None = None,
    assembly: str | None = None,
    normalize: bool = True,
) -> list[GToCResult | ItemError]: ...


def g_to_c(
    variant: str | Iterable[str],
    *,
    transcript: str | None = None,
    assembly: str | None = None,
    normalize: bool = True,
) -> GToCResult | list[GToCResult | ItemError]:
    """Give a genomic variant its name on a transcript.

    Without ``transcript``, the service picks the default one for the gene.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().g_to_c(
        variant,
        transcript=transcript,
        assembly=assembly,
        normalize=normalize,
    )


@overload
def c_to_g(
    variant: str,
    *,
    assembly: str | None = None,
    in_par: ParChromosome | None = None,
    normalize: bool = True,
) -> CToGResult: ...


@overload
def c_to_g(
    variant: Iterable[str],
    *,
    assembly: str | None = None,
    in_par: ParChromosome | None = None,
    normalize: bool = True,
) -> list[CToGResult | ItemError]: ...


def c_to_g(
    variant: str | Iterable[str],
    *,
    assembly: str | None = None,
    in_par: ParChromosome | None = None,
    normalize: bool = True,
) -> CToGResult | list[CToGResult | ItemError]:
    """Give a transcript variant its genomic name.

    ``in_par`` picks chromosome ``"X"`` or ``"Y"`` for a transcript that lies on both.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().c_to_g(
        variant, assembly=assembly, in_par=in_par, normalize=normalize
    )


@overload
def c_to_p(
    variant: str,
    *,
    assembly: str | None = None,
    three_letter: bool = True,
    predicted: bool = True,
) -> ProteinProjectionResult: ...


@overload
def c_to_p(
    variant: Iterable[str],
    *,
    assembly: str | None = None,
    three_letter: bool = True,
    predicted: bool = True,
) -> list[ProteinProjectionResult | ItemError]: ...


def c_to_p(
    variant: str | Iterable[str],
    *,
    assembly: str | None = None,
    three_letter: bool = True,
    predicted: bool = True,
) -> ProteinProjectionResult | list[ProteinProjectionResult | ItemError]:
    """Predict the protein change of a coding variant.

    ``three_letter=False`` gives names such as ``V600E``, and ``predicted=False`` leaves
    out the parentheses. ``protein.prediction`` says whether the change is known.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().c_to_p(
        variant,
        assembly=assembly,
        three_letter=three_letter,
        predicted=predicted,
    )


@overload
def annotate(
    variant: str,
    *,
    assembly: str | None = None,
    transcripts: TranscriptsMode | Iterable[str] | None = None,
    fields: Iterable[str] | None = None,
) -> AnnotationResult: ...


@overload
def annotate(
    variant: Iterable[str],
    *,
    assembly: str | None = None,
    transcripts: TranscriptsMode | Iterable[str] | None = None,
    fields: Iterable[str] | None = None,
) -> list[AnnotationResult | ItemError]: ...


def annotate(
    variant: str | Iterable[str],
    *,
    assembly: str | None = None,
    transcripts: TranscriptsMode | Iterable[str] | None = None,
    fields: Iterable[str] | None = None,
) -> AnnotationResult | list[AnnotationResult | ItemError]:
    """Look up a variant's transcript names, protein change and ClinVar records in one call.

    One variant also comes with its ``summary``, what the variant is at a glance, and ``open_line``
    opens a line of it. Ask for ``["summary"]`` to get it for a list.

    ``transcripts`` is ``"canonical"``, ``"all"`` or a list of accessions. ``fields``
    limits the answer, as in ``["names", "clinvar"]``.

    One string returns one result, and raises ``HgvsError`` if the service refuses it.
    A list returns a list in the same order, with an ``ItemError`` for each refused entry.
    """
    return _get_module_client().annotate(
        variant, assembly=assembly, transcripts=transcripts, fields=fields
    )


def open_line(answer: AnnotationResult, line: SummaryLine) -> AnnotationResult | Gene:
    """Ask for everything behind a line of ``answer.summary``.

    The line about a gene gives a ``Gene``. Any other gives the variant with the parts that the line
    is about, or the same variant on another genome build.
    """
    return _get_module_client().open_line(answer, line)


def annotate_iter(
    variants: Iterable[str],
    *,
    assembly: str | None = None,
    transcripts: TranscriptsMode | Iterable[str] | None = None,
    fields: Iterable[str] | None = None,
) -> Iterator[AnnotationResult | ItemError]:
    return _get_module_client().annotate_iter(
        variants, assembly=assembly, transcripts=transcripts, fields=fields
    )
