# Generated from schemas/*.json. Do not edit.
"""Frozen dataclasses matching the service JSON schemas."""

from __future__ import annotations

from copy import deepcopy
from dataclasses import dataclass, field, fields
import json
from typing import Any, ClassVar, Literal

from . import _native


EditKind = Literal["sub", "del", "ins", "dup", "delins", "inv", "identity"]
NamePrediction = Literal["known", "unknown", "absent", "refused"]
Prediction = Literal["known", "unknown", "absent"]
Region = Literal["exon", "intron"]
Shift = Literal["3prime", "5prime"]
GnomadStatus = Literal["seen", "zero", "not_seen", "not_covered"]
Strand = Literal["+", "-"]
TranscriptsMode = Literal["canonical", "all"]
SearchKind = Literal["changes", "readings", "variant", "number", "unknown"]
ParChromosome = Literal["X", "Y"]


@dataclass(frozen=True)
class _Part:
    """A part of an answer. A field that is newer than this client is in ``more``."""

    more: dict[str, Any] = field(default_factory=dict, kw_only=True, hash=False)

    def __setstate__(self, state: Any) -> None:
        if isinstance(state, tuple):
            mapping, slots = state
            if mapping:
                self.__dict__.update(mapping)
            for name, value in (slots or {}).items():
                object.__setattr__(self, name, value)
            if "more" not in (mapping or ()) and "more" not in (slots or ()):
                object.__setattr__(self, "more", {})
        else:
            self.__dict__.update(state)
            if "more" not in state:
                object.__setattr__(self, "more", {})

    def to_dict(self) -> dict[str, Any]:
        """The same as plain data, with the service's names."""
        out = _given(self)
        return self._newer(out) if self.more else out

    def _newer(self, out: dict[str, Any]) -> dict[str, Any]:
        if self.more:
            out.update(deepcopy(self.more))
        return out


@dataclass(frozen=True)
class Problem(_Part):
    """Structured service refusal or per-placement diagnostic."""

    code: str
    message: str
    details: Any = None
    request_id: str | None = None
    docs_url: str | None = None


@dataclass(frozen=True)
class ItemError(_Part):
    """A refused entry inside a batch result list or iterator."""

    input: str
    error: Problem

    @property
    def ok(self) -> Literal[False]:
        return False

    @property
    def status(self) -> Literal["error"]:
        return "error"

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["input"] = self.input
        out["error"] = self.error.to_dict()
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class ServiceLimits(_Part):
    """Active request limits reported by GET /info."""

    max_batch_size: int
    max_hgvs_len: int
    max_indel_span: int
    max_literal_insert_len: int
    max_body_bytes: int
    max_transcripts: int | None = None


@dataclass(frozen=True)
class AssemblyInfo(_Part):
    """Capabilities advertised for one reference assembly."""

    name: str
    sources: list[str]
    fields: list[str]
    releases: dict[str, str]
    catalogs: list[str]
    transcript_ranking: bool


@dataclass(frozen=True)
class ServiceInfo(_Part):
    """Service capabilities returned by GET /info."""

    version: str
    assemblies: list[AssemblyInfo]
    transports: list[str]
    limits: ServiceLimits
    fields: dict[str, str] | None = None


@dataclass(frozen=True)
class ParseResult(_Part):
    """Parsed variant syntax returned by POST /parse."""

    input: str
    syntax: str
    hgvs: str
    molecule: str
    edit: dict[str, Any]
    predicted: bool
    accession: str | None = None
    location: dict[str, Any] | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["input"] = self.input
        out["syntax"] = self.syntax
        out["hgvs"] = self.hgvs
        if (accession := self.accession) is not None:
            out["accession"] = accession
        out["molecule"] = self.molecule
        if (location := self.location) is not None:
            out["location"] = deepcopy(location)
        out["edit"] = deepcopy(self.edit)
        out["predicted"] = self.predicted
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class ValidationIssue(_Part):
    """A syntax or reference finding on a completed validation check."""

    code: Literal["invalid_input", "reference_mismatch"]
    message: str


@dataclass(frozen=True)
class ValidationResult(_Part):
    """Completed syntax and optional reference check returned by POST /validate.

    ``matching_assembly`` is the other build if the written bases fit there at the same number, which
    can be by chance. ``matching_name`` is the name to send with it. Both are ``None`` otherwise.
    """

    input: str
    assembly: str
    valid: bool
    syntax_ok: bool
    reference_ok: bool | None
    issues: list[ValidationIssue]
    expected_ref: str | None = None
    observed_ref: str | None = None
    matching_assembly: str | None = None
    matching_name: str | None = None
    read_as: ReadAs | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["input"] = self.input
        out["assembly"] = self.assembly
        out["valid"] = self.valid
        out["syntax_ok"] = self.syntax_ok
        out["reference_ok"] = self.reference_ok
        out["issues"] = [item.to_dict() for item in self.issues]
        if (expected_ref := self.expected_ref) is not None:
            out["expected_ref"] = expected_ref
        if (observed_ref := self.observed_ref) is not None:
            out["observed_ref"] = observed_ref
        if (matching_assembly := self.matching_assembly) is not None:
            out["matching_assembly"] = matching_assembly
        if (matching_name := self.matching_name) is not None:
            out["matching_name"] = matching_name
        if (read_as := self.read_as) is not None:
            out["read_as"] = read_as.to_dict()
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class AlleleKey(_Part):
    """Rightmost canonical allele identity within an assembly. A newer field makes no other allele."""

    chrom: str
    pos: int
    ref: str
    alt: str
    # A newer field makes no other allele.
    more: dict[str, Any] = field(default_factory=dict, kw_only=True, compare=False)


@dataclass(frozen=True)
class NormalizeResult(_Part):
    """Normalized genomic description and canonical allele key returned by POST /normalize.

    hgvs_g holds nuclear g. or mitochondrial m. names. With shift="5prime",
    the left-shifted spelling is not the HGVS name. HGVS shifts to the 3' end.
    """

    input: str
    assembly: str
    hgvs_g: str
    shift: Shift
    allele_key: AlleleKey
    edit_kind: EditKind
    moved_by: int
    left_bound: int
    right_bound: int
    address: str | None = None
    read_as: ReadAs | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["input"] = self.input
        out["assembly"] = self.assembly
        out["hgvs_g"] = self.hgvs_g
        out["shift"] = self.shift
        out["allele_key"] = self.allele_key.to_dict()
        out["edit_kind"] = self.edit_kind
        out["moved_by"] = self.moved_by
        out["left_bound"] = self.left_bound
        out["right_bound"] = self.right_bound
        if (address := self.address) is not None:
            out["address"] = address
        if (read_as := self.read_as) is not None:
            out["read_as"] = read_as.to_dict()
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class GToCResult(_Part):
    """Genomic-to-transcript projection returned by POST /map/g-to-c.

    hgvs_g holds nuclear g. or mitochondrial m. names.

    hgvs_c holds coding c. or noncoding n. names.
    label gives the first applicable designation in priority order:
    mane_select (MANE Select), mane_plus_clinical (MANE Plus Clinical),
    refseq_select (NCBI RefSeq Select outside MANE), listed (operator list).
    Other text is preserved. canonical marks the default independently.
    """

    input: str
    assembly: str
    releases: dict[str, str]
    hgvs_g: str
    transcript: str
    catalog: str
    gene: str
    strand: Strand
    canonical: bool
    hgvs_c: str
    canonical_set: str | None = None
    label: str | None = None
    mane_ensembl: str | None = None
    chosen_version: str | None = None
    location: NameLocation | None = None
    address: str | None = None
    from_splice_site: int | None = None
    gene_today: str | None = None
    read_as: ReadAs | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["input"] = self.input
        out["assembly"] = self.assembly
        out["releases"] = deepcopy(self.releases)
        out["hgvs_g"] = self.hgvs_g
        out["transcript"] = self.transcript
        out["catalog"] = self.catalog
        out["gene"] = self.gene
        out["strand"] = self.strand
        out["canonical"] = self.canonical
        out["hgvs_c"] = self.hgvs_c
        if (canonical_set := self.canonical_set) is not None:
            out["canonical_set"] = canonical_set
        if (label := self.label) is not None:
            out["label"] = label
        if (mane_ensembl := self.mane_ensembl) is not None:
            out["mane_ensembl"] = mane_ensembl
        if (chosen_version := self.chosen_version) is not None:
            out["chosen_version"] = chosen_version
        if (location := self.location) is not None:
            out["location"] = location.to_dict()
        if (address := self.address) is not None:
            out["address"] = address
        if (from_splice_site := self.from_splice_site) is not None:
            out["from_splice_site"] = from_splice_site
        if (gene_today := self.gene_today) is not None:
            out["gene_today"] = gene_today
        if (read_as := self.read_as) is not None:
            out["read_as"] = read_as.to_dict()
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class CToGResult(_Part):
    """Transcript-to-genomic projection returned by POST /map/c-to-g.

    hgvs_g holds nuclear g. or mitochondrial m. names.
    """

    input: str
    assembly: str
    releases: dict[str, str]
    hgvs_g: str
    allele_key: AlleleKey
    address: str | None = None
    read_as: ReadAs | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["input"] = self.input
        out["assembly"] = self.assembly
        out["releases"] = deepcopy(self.releases)
        out["hgvs_g"] = self.hgvs_g
        out["allele_key"] = self.allele_key.to_dict()
        if (address := self.address) is not None:
            out["address"] = address
        if (read_as := self.read_as) is not None:
            out["read_as"] = read_as.to_dict()
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class ProjectedProtein(_Part):
    """A coding-to-protein prediction. A refusal raises or yields an error."""

    prediction: Prediction
    hgvs_p: str | None = None


@dataclass(frozen=True)
class ProteinProjectionResult(_Part):
    """Coding-to-protein projection returned by POST /map/c-to-p."""

    input: str
    assembly: str
    releases: dict[str, str]
    transcript: str
    protein: ProjectedProtein
    consequence: str
    so_terms: list[str]
    codon: int | None = None
    location: NameLocation | None = None
    read_as: ReadAs | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["input"] = self.input
        out["assembly"] = self.assembly
        out["releases"] = deepcopy(self.releases)
        out["transcript"] = self.transcript
        out["protein"] = self.protein.to_dict()
        out["consequence"] = self.consequence
        out["so_terms"] = list(self.so_terms)
        if (codon := self.codon) is not None:
            out["codon"] = codon
        if (location := self.location) is not None:
            out["location"] = location.to_dict()
        if (read_as := self.read_as) is not None:
            out["read_as"] = read_as.to_dict()
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class ProteinPrediction(_Part):
    """Protein prediction for one transcript name."""

    prediction: NamePrediction
    hgvs_p: str | None = None
    error: Problem | None = None

    # Written out, as for NameLocation, because every name of an answer has one. Each field is read once.
    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["prediction"] = self.prediction
        if (hgvs_p := self.hgvs_p) is not None:
            out["hgvs_p"] = hgvs_p
        if (error := self.error) is not None:
            out["error"] = error.to_dict()
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class NameLocation(_Part):
    """Exon or intron position for one transcript name."""

    region: Region | None = None
    number: int | None = None
    total: int | None = None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        if (region := self.region) is not None:
            out["region"] = region
        if (number := self.number) is not None:
            out["number"] = number
        if (total := self.total) is not None:
            out["total"] = total
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class NameNote(_Part):
    """What to know about a name on a transcript, as a ``code`` and a sentence.

    ``other_bases`` means that the genome has other bases there than the transcript, so a paper can
    have another name for the change.
    """

    code: str
    message: str


@dataclass(frozen=True)
class TranscriptName(_Part):
    """One transcript placement with optional protein prediction and location.

    hgvs_c holds coding c. or noncoding n. names.
    label gives the first applicable designation in priority order:
    mane_select (MANE Select), mane_plus_clinical (MANE Plus Clinical),
    refseq_select (NCBI RefSeq Select outside MANE), listed (operator list).
    Other text is preserved. canonical marks the default independently.
    consequence and so_terms mean the same as in c_to_p. They are None when the
    service didn't send them. An empty so_terms list means no term matches.
    """

    transcript: str
    gene: str
    canonical: bool
    catalog: str | None = None
    strand: Strand | None = None
    label: str | None = None
    mane_ensembl: str | None = None
    chosen_version: str | None = None
    hgvs_c: str | None = None
    error: Problem | None = None
    protein: ProteinPrediction | None = None
    location: NameLocation | None = None
    consequence: str | None = None
    so_terms: list[str] | None = None
    note: NameNote | None = None
    from_splice_site: int | None = None
    gene_today: str | None = None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["transcript"] = self.transcript
        if (catalog := self.catalog) is not None:
            out["catalog"] = catalog
        out["gene"] = self.gene
        if (strand := self.strand) is not None:
            out["strand"] = strand
        out["canonical"] = self.canonical
        if (label := self.label) is not None:
            out["label"] = label
        if (mane_ensembl := self.mane_ensembl) is not None:
            out["mane_ensembl"] = mane_ensembl
        if (chosen_version := self.chosen_version) is not None:
            out["chosen_version"] = chosen_version
        if (hgvs_c := self.hgvs_c) is not None:
            out["hgvs_c"] = hgvs_c
        if (error := self.error) is not None:
            out["error"] = error.to_dict()
        if (note := self.note) is not None:
            out["note"] = note.to_dict()
        if (protein := self.protein) is not None:
            out["protein"] = protein.to_dict()
        if (consequence := self.consequence) is not None:
            out["consequence"] = consequence
        if (so_terms := self.so_terms) is not None:
            out["so_terms"] = list(so_terms)
        if (location := self.location) is not None:
            out["location"] = location.to_dict()
        if (from_splice_site := self.from_splice_site) is not None:
            out["from_splice_site"] = from_splice_site
        if (gene_today := self.gene_today) is not None:
            out["gene_today"] = gene_today
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class ClinVarStatement(_Part):
    """How many submissions give a tumor tier for the same use, in ClinVar's words.

    ``assertion_type`` is ``diagnostic``, ``prognostic`` or ``therapeutic``, and
    ``clinical_significance`` says which way, such as ``poor outcome`` or ``resistance``. Both are
    ``None`` when ClinVar gives no use, and a new word can come.
    """

    text: str | None
    submissions: int
    assertion_type: str | None = None
    clinical_significance: str | None = None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["text"] = self.text
        if (assertion_type := self.assertion_type) is not None:
            out["assertion_type"] = assertion_type
        if (clinical_significance := self.clinical_significance) is not None:
            out["clinical_significance"] = clinical_significance
        out["submissions"] = self.submissions
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class ClinVarClassification(_Part):
    """One ClinVar classification entry.

    Only a ``somatic_clinical_impact`` entry has ``statements``. A single submission has its own
    ``assertion_type`` and ``clinical_significance`` instead.
    """

    kind: str
    text: str | None
    review_status: str | None = None
    assertion_type: str | None = None
    clinical_significance: str | None = None
    statements: list[ClinVarStatement] | None = None

    def summary(self) -> str:
        """The classification in one line, with what a tumor tier is about.

        For example ``Tier I - Strong, for resistance to a drug (1)``, with the number of
        submissions. A tier alone means that the service doesn't say.
        """
        return _native.classification_summary(json.dumps(self.to_dict()))

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["kind"] = self.kind
        out["text"] = self.text
        if (review_status := self.review_status) is not None:
            out["review_status"] = review_status
        if (assertion_type := self.assertion_type) is not None:
            out["assertion_type"] = assertion_type
        if (clinical_significance := self.clinical_significance) is not None:
            out["clinical_significance"] = clinical_significance
        if (statements := self.statements) is not None:
            out["statements"] = [item.to_dict() for item in statements]
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class ClinVarCondition(_Part):
    """One condition that ClinVar lists for a variant."""

    accession: str
    kinds: list[str]
    names: list[str]


@dataclass(frozen=True)
class ClinVarSubmission(_Part):
    """What one submitter told ClinVar about a variant."""

    submitter: str | None
    classifications: list[ClinVarClassification]
    origins: list[str]
    conditions: list[str] | None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["submitter"] = self.submitter
        out["classifications"] = [item.to_dict() for item in self.classifications]
        out["origins"] = list(self.origins)
        out["conditions"] = None if self.conditions is None else list(self.conditions)
        return self._newer(out) if self.more else out


class _Open(_Part):
    """A part of an answer about a gene, read from its JSON."""

    _parts: ClassVar[dict[str, type[_Open]]] = {}

    @classmethod
    def _read(cls, said: dict[str, Any]) -> Any:
        known = {one.name for one in fields(cls)} - {"more"}  # type: ignore[arg-type]
        given: dict[str, Any] = {}
        more: dict[str, Any] = {}
        for name, value in said.items():
            part = cls._parts.get(name)
            if name not in known:
                more[name] = value
            elif part is None or value is None:
                given[name] = value
            elif isinstance(value, list):
                given[name] = [part._read(one) for one in value]
            else:
                given[name] = part._read(value)
        if more:
            given["more"] = more
        return cls(**given)


@dataclass(frozen=True)
class SomaticOnly(_Open):
    """Tumor findings among submissions filed as inherited disease, with the service's explanation."""

    count: int
    total: int
    message: str


@dataclass(frozen=True)
class ClinVarRecord(_Part):
    """One exact ClinVar VariationID and the lists that were asked for."""

    variant_id: int
    classifications: list[ClinVarClassification] | None = None
    conditions: list[ClinVarCondition] | None = None
    submissions: list[ClinVarSubmission] | None = None
    submission_count: int | None = None
    somatic_only: SomaticOnly | None = None


@dataclass(frozen=True)
class ClinVarPartner(_Part):
    """Another change of a combination. ``variant`` is the exact name to send for it, or ``None``."""

    variant_id: int
    name: str
    variant: str | None = None
    address: str | None = None


@dataclass(frozen=True)
class ClinVarCombination(_Part):
    """One haplotype or genotype with its record. ``with_`` is empty when ClinVar names no other change."""

    variant_id: int
    with_: list[ClinVarPartner]

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["variant_id"] = self.variant_id
        out["with"] = [item.to_dict() for item in self.with_]
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class OnlyTogether(_Part):
    """Where ClinVar has a change that it lists only together with others.

    ClinVar classifies the combination and not the change. ``variant_id`` is the change's own
    record, which has no classification.
    """

    variant_id: int
    combinations: list[ClinVarCombination]


@dataclass(frozen=True)
class AsHaplotype(_Part):
    """A named haplotype that is one change alone, such as ``CYP2C19*10``.

    ClinVar classifies the haplotype and not the change. ``classified_for`` is the kind of that
    classification, such as ``drug_response``.
    """

    variant_id: int
    name: str
    classified_for: str | None = None


@dataclass(frozen=True)
class AtPlace(_Part):
    """Why the ClinVar record at this genomic place may describe another change.

    ``message`` explains, ``address`` opens the place and ``hgvs_c`` names the change there when known.
    """

    message: str
    address: str
    hgvs_c: str | None = None


@dataclass(frozen=True)
class ListedByName(_Open):
    """A record that ClinVar lists under a name of the variant, and that isn't the variant's own.

    ``name`` is the name in ClinVar, and ``change`` what the record is about. That is another change,
    unless ``place`` says why nothing shows it: ``none`` if ClinVar gives the record no place on the
    genome, ``not_exact`` if no exact one, ``other_build`` if one on the other build alone,
    ``not_compared`` if the service can't compare the two, and ``no_change`` if neither the name nor
    what the record is about changes the genome. A newer service can send another word.
    ``bases`` is the size of the change, where ClinVar gives it in place of an exact one. The
    record's classification isn't here, because it isn't the variant's.
    """

    variant_id: int
    name: str
    change: str | None = None
    place: str | None = None
    bases: int | None = None


@dataclass(frozen=True)
class ClinVar(_Part):
    """Selected ClinVar result (records list or explicit no_match).

    ``no_match`` means that no record classifies the change itself. ClinVar can still have it only
    together with others (``only_together``) or as a named haplotype (``as_haplotype``), so show
    :meth:`elsewhere` in place of "no record". Both are ``None`` if the service doesn't say.

    On a miss, ``at_place`` can explain whose record is at this place.

    ``listed_by_name`` has the records that ClinVar lists under a name of the variant, and that aren't
    its own. It can stand beside ``records`` too, and is ``None`` if there aren't any. Say it before
    the classification, because somebody who typed that name may mean the other change.
    """

    records: list[ClinVarRecord] | None = None
    status: Literal["no_match"] | None = None
    only_together: OnlyTogether | None = None
    as_haplotype: AsHaplotype | None = None
    listed_by_name: list[ListedByName] | None = None
    at_place: AtPlace | None = None

    def elsewhere(self) -> str | None:
        """Where ClinVar has a change without a record of its own, in a few words, or ``None``.

        For example ``Only together with others``, ``As the haplotype CYP2C19*10`` or ``Name listed
        for another change``.
        """
        return _native.clinvar_elsewhere(json.dumps(self.to_dict()))


@dataclass(frozen=True)
class GnomadGroup(_Part):
    """What gnomAD counted in one group of people.

    ``hemizygotes`` counts people with a single X or Y, and is ``None`` everywhere else.
    ``homozygotes`` leaves them out.
    """

    group: str
    allele_count: int
    allele_number: int
    frequency: float | None
    homozygotes: int | None
    hemizygotes: int | None = None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["group"] = self.group
        out["allele_count"] = self.allele_count
        out["allele_number"] = self.allele_number
        out["frequency"] = self.frequency
        out["homozygotes"] = self.homozygotes
        if (hemizygotes := self.hemizygotes) is not None:
            out["hemizygotes"] = hemizygotes
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class Gnomad(_Part):
    """How common a variant is in gnomAD's exomes.

    ``status`` is ``seen``, ``zero`` (gnomAD lists it, but no reading of it passed the
    checks), ``not_seen`` (gnomAD checked this spot well in many people and saw it in none)
    or ``not_covered`` (gnomAD can't say, for the ``reason`` given). A field is ``None``
    when it wasn't asked for or gnomAD gives none. ``highest`` is gnomAD's own choice, and
    may be a group in which few people were read.
    """

    status: GnomadStatus
    reason: str | None = None
    allele_count: int | None = None
    allele_number: int | None = None
    frequency: float | None = None
    homozygotes: int | None = None
    hemizygotes: int | None = None
    highest: GnomadGroup | None = None
    groups: list[GnomadGroup] | None = None
    warnings: list[str] | None = None


@dataclass(frozen=True)
class SameNumber(_Part):
    """Another place that a position without its genome build can mean.

    The number is another place on the other build, and the written bases fit there too.
    ``message`` says so in a sentence. ``gene`` and ``hgvs_c`` are ``None`` where no default
    transcript lies there.
    """

    assembly: str
    hgvs_g: str
    message: str
    gene: str | None = None
    hgvs_c: str | None = None


@dataclass(frozen=True)
class OpenWith(_Part):
    """What to ask to open a line: ``fields``, and perhaps ``transcripts``, for the same variant, or an ``address``."""

    fields: list[str] | None = None
    transcripts: str | None = None
    address: str | None = None


@dataclass(frozen=True)
class SummaryLine(_Part):
    """One line of what the page of a variant says at a glance. ``Client.open_line`` asks for the rest.

    ``about`` says in one word what the line is about, such as ``frequency``, ``inherited`` or ``gene``. A
    new source brings a new word. ``finding``, ``warnings`` and ``rest`` are for people, and their words can
    change. ``status`` is the word of ``Gnomad.status``, on the line about ``frequency``.
    """

    about: str
    finding: str
    warnings: list[str] | None = None
    rest: str | None = None
    source: str | None = None
    status: str | None = None
    open: OpenWith | None = None
    other_genes: list[str] | None = None
    other_build: str | None = None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["about"] = self.about
        out["finding"] = self.finding
        if (warnings := self.warnings) is not None:
            out["warnings"] = list(warnings)
        if (rest := self.rest) is not None:
            out["more"] = rest
        if (source := self.source) is not None:
            out["source"] = source
        if (status := self.status) is not None:
            out["status"] = status
        if (open := self.open) is not None:
            out["open"] = open.to_dict()
        if (other_genes := self.other_genes) is not None:
            out["other_genes"] = list(other_genes)
        if (other_build := self.other_build) is not None:
            out["other_build"] = other_build
        return self._newer(out) if self.more else out


@dataclass(frozen=True)
class NotHeld(_Part):
    """Something that the service doesn't have, so nobody looked for it."""

    about: str
    finding: str


@dataclass(frozen=True)
class AnnotationResult(_Part):
    """Record returned by POST /annotate or POST /transcripts.

    hgvs_g holds nuclear g. or mitochondrial m. names. ``summary`` says at a glance what the
    variant is. One variant has it unless you choose ``fields`` or all transcripts, and a list has it
    when you ask for ``summary``. ``nothing_found`` has the sources without a finding, and ``not_held``
    what the service doesn't have. An older service sends none of the three.
    """

    assembly: str
    releases: dict[str, str]
    input: str
    hgvs_g: str
    canonical_set: str | None = None
    names: list[TranscriptName] | None = None
    names_available: int | None = None
    genes_without_canonical: list[str] | None = None
    clinvar: ClinVar | None = None
    gnomad: Gnomad | None = None
    same_number_on_other_build: SameNumber | None = None
    address: str | None = None
    not_held: list[NotHeld] | None = None
    nothing_found: list[SummaryLine] | None = None
    read_as: ReadAs | None = None
    summary: list[SummaryLine] | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    @property
    def canonical(self) -> TranscriptName | None:
        if self.names is None:
            return None
        hits = [row for row in self.names if row.canonical]
        return hits[0] if len(hits) == 1 else None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        out["status"] = self.status
        out["assembly"] = self.assembly
        if (canonical_set := self.canonical_set) is not None:
            out["canonical_set"] = canonical_set
        out["releases"] = deepcopy(self.releases)
        out["input"] = self.input
        out["hgvs_g"] = self.hgvs_g
        if (names := self.names) is not None:
            out["names"] = [item.to_dict() for item in names]
        if (names_available := self.names_available) is not None:
            out["names_available"] = names_available
        if (genes_without_canonical := self.genes_without_canonical) is not None:
            out["genes_without_canonical"] = list(genes_without_canonical)
        if (clinvar := self.clinvar) is not None:
            out["clinvar"] = clinvar.to_dict()
        if (gnomad := self.gnomad) is not None:
            out["gnomad"] = gnomad.to_dict()
        if (same_number_on_other_build := self.same_number_on_other_build) is not None:
            out["same_number_on_other_build"] = same_number_on_other_build.to_dict()
        if (address := self.address) is not None:
            out["address"] = address
        if (not_held := self.not_held) is not None:
            out["not_held"] = [item.to_dict() for item in not_held]
        if (nothing_found := self.nothing_found) is not None:
            out["nothing_found"] = [item.to_dict() for item in nothing_found]
        if (read_as := self.read_as) is not None:
            out["read_as"] = read_as.to_dict()
        if (summary := self.summary) is not None:
            out["summary"] = [item.to_dict() for item in summary]
        return self._newer(out) if self.more else out


_PLAIN = frozenset({str, int, bool, float})


def _given(part: _Part) -> dict[str, Any]:
    """The known values that aren't ``None``, as plain data."""
    out: dict[str, Any] = {}
    items = (
        vars(part).items()
        if not hasattr(type(part), "__slots__")
        else ((one.name, getattr(part, one.name)) for one in fields(part))
    )
    for name, value in items:
        if value is not None and name != "more":
            out[name] = value if type(value) in _PLAIN else _plain(value)
    return out


def _plain(value: Any) -> Any:
    if isinstance(value, list):
        return [item if type(item) in _PLAIN else _plain(item) for item in value]
    return value.to_dict() if isinstance(value, _Part) else deepcopy(value)


@dataclass(frozen=True)
class NumberedVariant(_Part):
    """One change under a shared number. Only another build has it when only_on is set."""

    variant_id: int | None = None
    gene: str | None = None
    hgvs_g: str | None = None
    address: str | None = None
    address_on_y: str | None = None
    hgvs_g_on_y: str | None = None
    hgvs_c: str | None = None
    hgvs_p: str | None = None
    clinvar_name: str | None = None
    only_on: str | None = None
    clinvar: ClinVar | None = None


@dataclass(frozen=True)
class DnaChange(_Part):
    """One DNA change that gives the protein change.

    ``hgvs_g`` is ``None`` when the change has no single place on the genome, and ``error``
    says why. ``bases_in_reference`` counts the new bases that this genome already has.
    ClinVar isn't looked up then.
    """

    bases_changed: int
    transcript: str
    canonical: bool
    hgvs_c: str
    hgvs_p: str
    hgvs_g: str | None = None
    hgvs_g_on_y: str | None = None
    bases_in_reference: int | None = None
    clinvar: ClinVar | None = None
    error: Problem | None = None
    address: str | None = None
    address_on_y: str | None = None
    from_splice_site: int | None = None


@dataclass(frozen=True)
class CanonicalHas(_Part):
    """What the default transcript has where the name fits only on another one."""

    transcript: str
    amino_acid: str | None = None


@dataclass(frozen=True)
class OlderCount(_Part):
    """The same name in an older count, which left out the first amino acids.

    ``clinvar`` holds the records of ``variant``, the name in today's count.
    """

    left_out: int
    variant: str
    clinvar: ClinVar | None = None


@dataclass(frozen=True)
class AlsoListed(_Part):
    """Another variant that ClinVar lists under the name that was sent.

    ``name`` is the name as ClinVar lists it, and ``variant`` the exact one of today, ready to
    send. ``protein`` is its protein change today.
    """

    name: str
    variant: str
    protein: str | None = None
    clinvar: ClinVar | None = None


@dataclass(frozen=True)
class Reading(_Part):
    """One of several meanings of a name, as for the ``X`` in ``KRAS G12X``.

    ``means`` is ``stop`` or ``any_change``, ``another_count``, or a word that is newer than this
    client. ``another_count`` stands alone and says that the number isn't today's: ``SOD1 D90A``
    is D91A. ``left_out`` is how many amino acids its count leaves out, and ``clinvar_lists`` the
    name as ClinVar lists it. ``variant`` is the name with only this meaning.
    """

    means: str
    variant: str
    gene: str | None = None
    fits_canonical: bool | None = None
    canonical_has: CanonicalHas | None = None
    older_count: list[OlderCount] | None = None
    changes: list[DnaChange] = field(default_factory=list)
    also_listed: list[AlsoListed] | None = None
    left_out: int | None = None
    clinvar_lists: str | None = None


@dataclass(frozen=True)
class OtherPlace(_Part):
    """The same DNA change on another transcript of the gene, at another place.

    ``name`` is the name there, ``address`` the path of its page, and ``classification`` is
    ClinVar's, or ``None`` if it has none.
    """

    name: str
    hgvs_g: str
    address: str
    classification: str | None = None


@dataclass(frozen=True)
class OtherPlaces(_Part):
    """Where else the DNA change of a name fits, on other transcripts of its gene.

    ``count`` is how many other places ClinVar lists. If the name has a protein change, it agrees
    there too. 0 means that the service compared and found none. ``first`` is the one with the most
    severe classification.
    """

    count: int
    first: OtherPlace | None = None


@dataclass(frozen=True)
class ReadAs(_Part):
    """How a name from a paper was read, and what in it agrees or wasn't compared.

    ``assembly_from`` is ``text`` when the name states its build, and otherwise ``request``.
    ``also_fits`` names another build on which the same position and bases fit. ``old_name`` is
    the text as ClinVar lists it, if it's an older name of this variant, and
    ``by_todays_numbers`` is the other variant that it would mean today. ``also_listed`` holds
    other variants that ClinVar lists under the text. ``protein_agrees_on`` is a transcript on
    which the protein change agrees when the gene's default one has another there, so don't say
    only that it agrees. Others can agree too. ``said`` is what the service says about the reading,
    in sentences for people, or ``None`` if it sends none. ``other_places`` is ``None`` if the name
    states a transcript, or if the service didn't compare. For a protein beside a DNA name,
    ``not_compared`` lists what nobody checked.
    """

    name: str
    assembly: str
    assembly_from: str
    chose_default_transcript: bool
    protein_agrees: bool | None = None
    rsid_agrees: bool | None = None
    also_fits: str | None = None
    not_compared: list[str] | None = None
    old_name: str | None = None
    by_todays_numbers: str | None = None
    also_listed: list[AlsoListed] | None = None
    protein_agrees_on: str | None = None
    said: list[str] | None = None
    other_places: OtherPlaces | None = None


@dataclass(frozen=True)
class StandsOut(_Part):
    """The address of the change that stands out and why, in the service's words."""

    address: str
    because: str


@dataclass(frozen=True)
class SearchResult(_Part):
    """What a name can mean, returned by POST /search.

    ``kind`` says which fields to read: ``changes`` lists the DNA changes that give a protein
    change, ``readings`` lists several meanings with their own changes, and ``variant`` is the
    one variant in ``hgvs_g``, ``names`` and ``clinvar``, with ``read_as`` beside it. For
    ``number``, ``variants`` lists all changes under that number and ``combinations``
    holds the IDs of combination records that also have it. An answer
    that is newer than this client is ``unknown``, and all its fields are in ``more``. In the
    other kinds, ``more`` has the fields that are newer. If one change stands out among
    ``changes`` or ``readings``, ``answer`` gives its address and the service's reason.
    """

    assembly: str
    releases: dict[str, str]
    input: str
    canonical_set: str | None = None
    gene: str | None = None
    fits_canonical: bool | None = None
    canonical_has: CanonicalHas | None = None
    older_count: list[OlderCount] | None = None
    changes: list[DnaChange] | None = None
    readings: list[Reading] | None = None
    read_as: ReadAs | None = None
    hgvs_g: str | None = None
    names: list[TranscriptName] | None = None
    names_available: int | None = None
    genes_without_canonical: list[str] | None = None
    clinvar: ClinVar | None = None
    also_listed: list[AlsoListed] | None = None
    same_number_on_other_build: SameNumber | None = None
    address: str | None = None
    gene_today: str | None = None
    answer: StandsOut | None = None
    combinations: list[int] | None = None
    number: str | None = None
    variants: list[NumberedVariant] | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    @property
    def kind(self) -> SearchKind:
        if self.readings is not None:
            return "readings"
        if self.changes is not None:
            return "changes"
        if self.variants is not None and self.number is not None:
            return "number"
        return "unknown" if self.hgvs_g is None else "variant"

    def to_dict(self) -> dict[str, Any]:
        return {"status": "ok", **super().to_dict()}


@dataclass(frozen=True)
class GeneStatement(_Open):
    """How many submissions give a tumor tier for the same use."""

    text: str | None
    submissions: int
    assertion_type: str | None = None
    clinical_significance: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return {"text": self.text, **super().to_dict()}


@dataclass(frozen=True)
class GeneClassification(_Open):
    """One of ClinVar's classifications of a gene's variant.

    ``kind`` is ``germline``, ``somatic_clinical_impact``, ``oncogenicity`` or ``no_classification``.
    Only a ``somatic_clinical_impact`` entry has ``statements``.
    """

    _parts = {"statements": GeneStatement}

    kind: str
    text: str | None
    review_status: str | None = None
    statements: list[GeneStatement] | None = None
    submissions: int | None = None

    def summary(self) -> str:
        """The classification in one line, with what a tumor tier is about.

        For example ``Tier I - Strong, for resistance to a drug (1)``, with the number of
        submissions.
        """
        return _native.classification_summary(json.dumps(self.to_dict()))

    def to_dict(self) -> dict[str, Any]:
        return {"text": self.text, **super().to_dict()}


@dataclass(frozen=True)
class GeneRecord(_Open):
    """ClinVar's record of one of a gene's variants."""

    _parts = {"classifications": GeneClassification, "listed_by_name": ListedByName, "somatic_only": SomaticOnly}

    variant_id: int
    classifications: list[GeneClassification]
    submissions: int
    listed_by_name: list[ListedByName] | None = None
    somatic_only: SomaticOnly | None = None


@dataclass(frozen=True)
class GeneProtein(_Open):
    """A predicted protein change. ``prediction`` says whether there is a name for it."""

    prediction: str
    hgvs_p: str | None = None


@dataclass(frozen=True)
class GeneLocation(_Open):
    """The exon or intron that a variant lies in."""

    region: str
    number: int | None = None
    total: int | None = None


@dataclass(frozen=True)
class GeneVariantName(_Open):
    """A variant's name on a gene's transcript."""

    _parts = {"protein": GeneProtein, "location": GeneLocation}

    transcript: str
    canonical: bool
    hgvs_c: str | None = None
    protein: GeneProtein | None = None
    consequence: str | None = None
    so_terms: list[str] | None = None
    location: GeneLocation | None = None
    from_splice_site: int | None = None


@dataclass(frozen=True)
class GeneVariant(_Open):
    """One of a gene's variants, with its name on the gene's transcript and ClinVar's record.

    A variant of ``gene_variants`` also has ``input``, ``gene``, ``assembly``, ``canonical_set`` and
    ``releases``. For one in ``Gene.inherited.top`` or ``Gene.tumor.top``, the ``Gene`` has them.
    """

    _parts = {"clinvar": GeneRecord, "name": GeneVariantName}

    hgvs_g: str
    position: int
    gene_from: str
    clinvar: GeneRecord
    address: str
    input: str | None = None
    gene: str | None = None
    assembly: str | None = None
    canonical_set: str | None = None
    releases: dict[str, str] | None = None
    hgvs_g_on_y: str | None = None
    name: GeneVariantName | None = None
    lies_in: list[str] | None = None


@dataclass(frozen=True)
class GeneUse(_Open):
    """How many variants have a tumor tier for one use."""

    variants: int
    assertion_type: str | None = None
    clinical_significance: str | None = None


@dataclass(frozen=True)
class GeneCount(_Open):
    """How many variants of a gene have one classification.

    The kind is ``germline``, ``somatic_clinical_impact`` or ``oncogenicity``. A variant with two uses is in both."""

    _parts = {"uses": GeneUse}

    kind: str
    text: str
    variants: int
    uses: list[GeneUse] | None = None

    def summary(self) -> str:
        """The classification with what a tumor tier is about, and how many variants have each use.

        For example ``Tier I - Strong, for diagnosis (15), a poorer outlook (1)``.
        """
        entry: dict[str, Any] = {"kind": self.kind, "text": self.text}
        if self.uses is not None:
            entry["statements"] = [
                {**_given(use), "text": self.text, "submissions": use.variants}
                for use in self.uses
            ]
        return _native.classification_summary(json.dumps(entry))


@dataclass(frozen=True)
class GeneGroup(_Open):
    """A gene's variants by classification, and up to ten to read first, in the service's order."""

    _parts = {"counts": GeneCount, "top": GeneVariant}

    counts: list[GeneCount]
    top: list[GeneVariant]


@dataclass(frozen=True)
class GeneOrigins(_Open):
    """Who puts the listed variants into a gene: ClinVar, or only a transcript that holds the change."""

    clinvar: int
    transcripts: int


@dataclass(frozen=True)
class GeneNeighbors(_Open):
    """Variants that ClinVar puts into a gene, and that lie in another one."""

    variants: int
    pathogenic: int
    genes: list[str]


@dataclass(frozen=True)
class GeneReason(_Open):
    """How many of ClinVar's records are left out for one reason, such as ``no_exact_place``."""

    reason: str
    variants: int


@dataclass(frozen=True)
class GeneTranscript(_Open):
    """A transcript of a gene."""

    transcript: str
    canonical: bool
    catalog: str
    strand: str
    label: str | None = None
    mane_ensembl: str | None = None
    protein: str | None = None


@dataclass(frozen=True)
class Gene(_Open):
    """What ClinVar holds for a gene, returned by GET /gene/{gene}.

    ``gene`` is the service's name for it, and ``input`` the one that was typed. ``clinvar_names`` are
    ClinVar's names for it, and ``None`` if ClinVar uses only the service's. ``not_listed`` says
    which of the gene's records the list can't have, and why.
    """

    _parts = {"gene_from": GeneOrigins, "inherited": GeneGroup, "tumor": GeneGroup, "not_listed": GeneReason, "without_gene": GeneReason, "transcripts": GeneTranscript, "in_other_genes": GeneNeighbors}

    gene: str
    assembly: str
    releases: dict[str, str]
    variants: int
    gene_from: GeneOrigins
    pages: int
    inherited: GeneGroup
    tumor: GeneGroup
    without_classification: int
    not_listed: list[GeneReason]
    without_gene: list[GeneReason]
    transcripts: list[GeneTranscript]
    input: str = ""
    clinvar_names: list[str] | None = None
    canonical_set: str | None = None
    in_other_genes: GeneNeighbors | None = None
    all: str | None = None

    @property
    def ok(self) -> Literal[True]:
        return True

    @property
    def status(self) -> Literal["ok"]:
        return "ok"

    def to_dict(self) -> dict[str, Any]:
        return {"status": "ok", **super().to_dict()}
