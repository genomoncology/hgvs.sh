"""File handles own their Rust reader until close or the end of a with block."""

from __future__ import annotations

import warnings
import weakref
from importlib import import_module
from os import PathLike, getpid
from typing import Any, Generic, TypeVar, cast

from . import _native
from ._client import Client, _get_module_client
from ._file_types import Difference, OneReason, OneRow, Plan, Saved, Summary, Choices, Counts, DiagramData, Note, Unreadables, VcfProgress, VcfRecord, VcfRow

_Path = str | PathLike[str]
_T = TypeVar("_T", bound=_native.NativeVcf | _native.NativeStream | _native.NativeTable)
_Self = TypeVar("_Self", bound="_File[Any]")


_file_pid: int | None = None


def _file_client(client: Client | None, lookup: bool) -> _native.NativeClient | None:
    global _file_pid
    # A fork can inherit native thread state even after the last reader closes.
    if _file_pid is not None and _file_pid != getpid():
        raise RuntimeError("Cannot open files after fork. Use spawn or forkserver.")
    _file_pid = getpid()
    return _get_module_client(client)._ensure_native() if lookup else None


class _File(Generic[_T]):
    def __init__(self, reader: _T) -> None:
        self._reader: _T | None = reader

    @property
    def _open(self) -> _T:
        if self._reader is None:
            raise ValueError("The file is closed.")
        return self._reader

    def __enter__(self: _Self) -> _Self:
        self._open.check_owner()
        return self

    def __exit__(self, *exc: object) -> None:
        try:
            self.close()
        except ResourceWarning:
            if exc[0] is None:
                raise

    def __copy__(self) -> None:
        raise TypeError("Cannot copy an open file. Open a separate reader.")

    def __deepcopy__(self, memo: object) -> None:
        self.__copy__()

    def close(self) -> None:
        """Release this file. Repeated closes are harmless."""
        if self._reader is not None:
            self._reader.check_owner()
            self._reader = None


def _library(name: str) -> Any:
    try:
        return import_module(name)
    except ModuleNotFoundError as e:
        if e.name != name:
            raise
        raise ImportError(f"Install {name} with 'pip install {name}' to create this data frame.") from e


def _warn_unsaved(reader: _native.NativeVcf, pid: int) -> None:
    if getpid() == pid and reader.unsaved():
        warnings.warn("Closing a VCF with unsaved notes.", ResourceWarning, stacklevel=2)


class Vcf(_File[_native.NativeVcf]):
    """An indexed VCF for repeated questions on the opening thread."""

    def __init__(self, reader: _native.NativeVcf) -> None:
        super().__init__(reader)
        self._finish = weakref.finalize(self, _warn_unsaved, reader, getpid())

    def close(self) -> None:
        super().close()
        self._finish()

    def count(self, *, filter: str | None = None) -> int:
        """Count matching alternate alleles."""
        return self._open.count(filter)

    def rows(self, *, filter: str | None = None, columns: list[str] | None = None, order: str | None = None) -> list[VcfRecord]:
        """Return typed dictionaries with the same keys and nulls as a frame."""
        data = self._open.frame(filter, columns, order)
        rows = zip(*(values for _, values in data.values()))
        return [cast(VcfRecord, dict(zip(data, row))) for row in rows]

    def to_polars(self, *, filter: str | None = None, columns: list[str] | None = None, order: str | None = None) -> Any:
        """Return a Polars data frame with nullable columns and reasons for gaps."""
        pl = _library("polars")
        types = {"integer": pl.UInt64, "number": pl.Float64, "boolean": pl.Boolean, "string": pl.String,
                 "array": pl.List(pl.Struct({"row": pl.UInt64, "change": pl.String}))}
        data = self._open.frame(filter, columns, order)
        return pl.DataFrame([pl.Series(key, values, dtype=types[kind]) for key, (kind, values) in data.items()])

    def to_pandas(self, *, filter: str | None = None, columns: list[str] | None = None, order: str | None = None) -> Any:
        """Return a pandas data frame with nullable columns and reasons for gaps."""
        pd = _library("pandas")
        types = {"integer": "UInt64", "number": "Float64", "boolean": "boolean", "string": "string", "array": "object"}
        data = self._open.frame(filter, columns, order)
        return pd.DataFrame({key: pd.array(values, dtype=types[kind]) for key, (kind, values) in data.items()})

    def choices(self, field: str) -> Choices:
        """Count each value across the whole file."""
        return Choices(self._open.choices(field))

    def family_counts(self, *, within: str | None = None) -> DiagramData:
        """Count the seven family groups and unresolved calls."""
        return DiagramData(self._open.diagram("family", within, None))

    def tumor_normal_counts(self, *, within: str | None = None) -> DiagramData:
        """Count tumor and normal groups and unresolved calls."""
        return DiagramData(self._open.diagram("tumor_normal", within, None))

    def share_bars(self, *, within: str | None = None, who: str | None = None) -> DiagramData:
        """Count shares of reads for a child or tumor."""
        return DiagramData(self._open.diagram("shares", within, who))

    def effect_bars(self, *, within: str | None = None, who: str | None = None) -> DiagramData:
        """Look up and count effects for a child or tumor."""
        return DiagramData(self._open.diagram("effects", within, who))

    @property
    def unreadable(self) -> Unreadables:
        """Skipped lines, with examples and reasons."""
        return Unreadables(self._open.unreadable())

    def progress(self) -> VcfProgress:
        """Return the last question's progress, including held requests."""
        return VcfProgress(self._open.progress())

    def notes(self) -> list[Note]:
        """List notes with their allele and save state."""
        return [Note(note) for note in self._open.notes()]

    def note_counts(self) -> Counts:
        """Count notes and unsaved edits."""
        return Counts(self._open.note_counts())

    def set_note(self, row: int, alt: str, note: str) -> None:
        """Set or clear a note on one alternate allele, counting rows from one."""
        self._open.set_note(row, alt, note)

    def save(self, path: _Path) -> None:
        """Save the whole file with notes, adding annotations if lookup is enabled."""
        self._open.save(path)


def open_vcf(path: _Path, *, client: Client | None = None, lookup: bool = True, ped: _Path | None = None,
             sample: str | None = None, assembly: str | None = None,
             transcripts: str | list[str] | None = None,
             child: str | None = None, father: str | None = None, mother: str | None = None,
             sex: str | None = None, tumor: str | None = None, normal: str | None = None) -> Vcf:
    """Open a VCF locally. With lookup=False, questions needing the service fail."""
    roles = dict(child=child, father=father, mother=mother, sex=sex, tumor=tumor, normal=normal)
    return Vcf(_native.NativeVcf(path, _file_client(client, lookup), roles, ped, sample, assembly, transcripts))


class VcfStream(_File[_native.NativeStream]):
    """Read a VCF once. A broken row stops iteration. Ctrl+C raises KeyboardInterrupt."""

    def __iter__(self) -> VcfStream:
        return self

    def __next__(self) -> VcfRow:
        row = self._open.next()
        if row is None:
            raise StopIteration
        return VcfRow(row)

    def save(self, path: _Path) -> dict[str, object]:
        """Consume the stream, returning the Rust reader's summary."""
        return self._open.save(path)


def stream_vcf(path: _Path, *, client: Client | None = None, lookup: bool = True, filter: str | None = None,
               assembly: str | None = None) -> VcfStream:
    """Read once from a file or '-' for stdin. By default coordinates are looked up."""
    return VcfStream(_native.NativeStream(path, _file_client(client, lookup), filter, assembly))


class Table(_File[_native.NativeTable]):
    """A CSV, TSV, JSON Lines or Excel table held locally."""

    def plan(self) -> Plan:
        """Preview pending names, possible follow-ups and columns kept local."""
        return Plan(self._open.plan())

    def annotate(self) -> None:
        """Send outstanding questions and add the answers to the table."""
        self._open.annotate()

    def rows(self) -> list[OneRow]:
        """Inspect the original cells and the answers alongside them."""
        rows: list[OneRow] = []
        while page := self._open.rows(len(rows)):
            rows.extend(OneRow(row) for row in page)
        return rows

    def correct(self, row: int, text: str) -> OneRow:
        """Read one file row using this text, keeping the original cells."""
        return OneRow(self._open.correct(row, text))

    def restore(self, row: int) -> OneRow:
        """Use the original cells again for this one-based file row."""
        return OneRow(self._open.restore(row))

    def reasons(self) -> list[OneReason]:
        """List reasons to check rows, with counts and examples."""
        return [OneReason(item) for item in self._open.reasons()]

    def differences(self) -> list[Difference]:
        """List rows where ClinVar and the table put a variant in different groups."""
        return [Difference(item) for item in self._open.differences()]

    def summary(self) -> Summary:
        """Count outcomes, including unanswered rows."""
        return Summary(self._open.summary())

    def save(self, path: _Path) -> Saved:
        """Write a copy with the answers beside the original cells."""
        return Saved(self._open.save(path))


def open_table(path: _Path, *, client: Client | None = None, lookup: bool = True,
               sheet: str | int | None = None, assembly: str | None = None, on: str | None = None,
               header_row: int | None = None, gene_column: str | None = None,
               transcript_column: str | None = None, dna_column: str | None = None,
               protein_column: str | None = None, class_column: str | None = None) -> Table:
    """Open a table locally. Only annotate() sends questions."""
    return Table(_native.NativeTable(
        path, _file_client(client, lookup), None if sheet is None else str(sheet), assembly, on,
        header_row, gene_column, transcript_column, dna_column, protein_column, class_column,
    ))
