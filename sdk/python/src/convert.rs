//! Convert validated Rust SDK results directly into Python frozen dataclasses.

use hgvs_sh::{
    AlleleKey, AlsoListed, AnnotationResult, AsHaplotype, AssemblyInfo, BatchItem, CToGResult,
    CanonicalHas, ClinVar, ClinVarClassification, ClinVarCombination, ClinVarCondition,
    ClinVarPartner, ClinVarRecord, ClinVarStatement, ClinVarSubmission, DnaChange, GToCResult,
    Gnomad, GnomadGroup, ListedByName, NameLocation, NormalizeResult, OlderCount, OnlyTogether,
    ParseResult, Problem, ProteinPrediction, ProteinProjectionResult, ReadAs, Reading,
    ReferenceCheck, SameNumber, SearchResult, ServiceInfo, ServiceLimits, TranscriptName,
    ValidationIssue, ValidationResult,
};
use pyo3::{
    Bound, IntoPyObject, IntoPyObjectExt, PyAny, PyResult, Python,
    call::PyCallArgs,
    intern,
    types::{
        PyAnyMethods, PyDict, PyDictMethods, PyList, PyListMethods, PyModule, PyString, PyTuple,
    },
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

fn types_mod(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    PyModule::import(py, "hgvs_sh._types")
}

pub(crate) fn json_value_to_py(py: Python<'_>, value: Value) -> PyResult<Bound<'_, PyAny>> {
    match value {
        Value::Null => py.None().into_bound_py_any(py),
        Value::Bool(flag) => flag.into_bound_py_any(py),
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                i.into_bound_py_any(py)
            } else if let Some(u) = num.as_u64() {
                u.into_bound_py_any(py)
            } else if let Some(f) = num.as_f64() {
                f.into_bound_py_any(py)
            } else {
                num.to_string().into_bound_py_any(py)
            }
        }
        Value::String(text) => text.into_bound_py_any(py),
        Value::Array(items) => {
            let list = PyList::empty(py);
            for item in items {
                list.append(json_value_to_py(py, item)?)?;
            }
            Ok(list.into_any())
        }
        Value::Object(entries) => {
            let dict = PyDict::new(py);
            for (k, v) in entries {
                dict.set_item(k, json_value_to_py(py, v)?)?;
            }
            Ok(dict.into_any())
        }
    }
}

fn json_map_to_py(py: Python<'_>, map: BTreeMap<String, Value>) -> PyResult<Bound<'_, PyDict>> {
    let dict = PyDict::new(py);
    for (k, v) in map {
        dict.set_item(k, json_value_to_py(py, v)?)?;
    }
    Ok(dict)
}

fn string_map_to_py(py: Python<'_>, map: BTreeMap<String, String>) -> PyResult<Bound<'_, PyDict>> {
    let dict = PyDict::new(py);
    for (k, v) in map {
        dict.set_item(k, v)?;
    }
    Ok(dict)
}

/// The class of a part of an answer, with the fields that this version doesn't know.
struct Part<'py>(Bound<'py, PyAny>, Map<String, Value>);

fn part<'py>(
    module: &Bound<'py, PyModule>,
    name: impl IntoPyObject<'py, Target = PyString>,
    more: Map<String, Value>,
) -> PyResult<Part<'py>> {
    Ok(Part(module.getattr(name)?, more))
}

impl<'py> Part<'py> {
    fn call1(self, values: impl PyCallArgs<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.call(values, None)
    }

    fn call(
        self,
        values: impl PyCallArgs<'py>,
        named: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if self.1.is_empty() {
            return self.0.call(values, named);
        }
        let more = json_value_to_py(self.0.py(), Value::Object(self.1))?;
        match named {
            Some(dict) => {
                dict.set_item("more", more)?;
                self.0.call(values, Some(dict))
            }
            None => {
                let dict = PyDict::new(self.0.py());
                dict.set_item("more", more)?;
                self.0.call(values, Some(&dict))
            }
        }
    }
}

fn problem_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    problem: Problem,
) -> PyResult<Bound<'py, PyAny>> {
    let details = match problem.details {
        Some(value) => Some(json_value_to_py(py, value)?),
        None => None,
    };
    part(module, "Problem", problem.more)?.call1((
        problem.code,
        problem.message,
        details,
        problem.request_id,
        problem.docs_url,
    ))
}

pub(crate) fn batch_list_to_py<'py, T>(
    py: Python<'py>,
    items: Vec<BatchItem<T>>,
    convert: impl Fn(Python<'py>, &Bound<'py, PyModule>, T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let module = types_mod(py)?;
    let list = PyList::empty(py);
    for item in items {
        let entry = match item {
            BatchItem::Ok { result } => convert(py, &module, result)?,
            BatchItem::Error { input, error, more } => {
                let error = problem_to_py(py, &module, error)?;
                part(&module, "ItemError", more)?.call1((input, error))?
            }
        };
        list.append(entry)?;
    }
    Ok(list)
}

fn allele_key_to_py<'py>(
    module: &Bound<'py, PyModule>,
    key: AlleleKey,
) -> PyResult<Bound<'py, PyAny>> {
    part(module, "AlleleKey", key.more)?.call1((key.chrom, key.pos, key.reference, key.alt))
}

pub(crate) fn service_info_to_py(py: Python<'_>, info: ServiceInfo) -> PyResult<Bound<'_, PyAny>> {
    let module = types_mod(py)?;
    let assemblies = PyList::empty(py);
    for AssemblyInfo {
        name,
        sources,
        fields,
        releases,
        catalogs,
        transcript_ranking,
        more,
    } in info.assemblies
    {
        let py_releases = string_map_to_py(py, releases)?;
        assemblies.append(part(&module, "AssemblyInfo", more)?.call1((
            name,
            sources,
            fields,
            py_releases,
            catalogs,
            transcript_ranking,
        ))?)?;
    }
    let ServiceLimits {
        max_batch_size,
        max_hgvs_len,
        max_indel_span,
        max_literal_insert_len,
        max_body_bytes,
        max_transcripts,
        more,
    } = info.limits;
    let limits = part(&module, "ServiceLimits", more)?.call1((
        max_batch_size.get(),
        max_hgvs_len.get(),
        max_indel_span.get(),
        max_literal_insert_len.get(),
        max_body_bytes.get(),
        max_transcripts.map(std::num::NonZeroU64::get),
    ))?;
    part(&module, "ServiceInfo", info.more)?.call1((
        info.version,
        assemblies,
        info.transports,
        limits,
    ))
}

pub(crate) fn parse_result_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: ParseResult,
) -> PyResult<Bound<'py, PyAny>> {
    let edit = json_map_to_py(py, res.edit)?;
    let location = match res.location {
        Some(map) => Some(json_map_to_py(py, map)?),
        None => None,
    };
    part(module, "ParseResult", res.more)?.call1((
        res.input,
        res.syntax,
        res.hgvs,
        res.molecule,
        edit,
        res.predicted,
        res.accession,
        location,
    ))
}

pub(crate) fn validation_result_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: ValidationResult,
) -> PyResult<Bound<'py, PyAny>> {
    let issues = PyList::empty(py);
    for issue in res.issues {
        let (code, message, more) = match issue {
            ValidationIssue::InvalidInput { message, more } => ("invalid_input", message, more),
            ValidationIssue::ReferenceMismatch { message, more } => {
                ("reference_mismatch", message, more)
            }
        };
        issues.append(part(module, "ValidationIssue", more)?.call1((code, message))?)?;
    }
    let reference_ok = match res.reference_ok {
        ReferenceCheck::Checked(flag) => Some(flag),
        ReferenceCheck::Unchecked => None,
    };
    part(module, "ValidationResult", res.more)?.call1((
        res.input,
        res.assembly,
        res.valid,
        res.syntax_ok,
        reference_ok,
        issues,
        res.expected_ref,
        res.observed_ref,
        res.matching_assembly,
        res.matching_name,
    ))
}

pub(crate) fn normalize_result_to_py<'py>(
    _py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: NormalizeResult,
) -> PyResult<Bound<'py, PyAny>> {
    let key = allele_key_to_py(module, res.allele_key)?;
    part(module, "NormalizeResult", res.more)?.call1((
        res.input,
        res.assembly,
        res.hgvs_g,
        res.shift.to_string(),
        key,
        res.edit_kind.to_string(),
        res.moved_by,
        res.left_bound,
        res.right_bound,
    ))
}

fn location_to_py<'py>(
    module: &Bound<'py, PyModule>,
    location: Option<NameLocation>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    Ok(match location {
        Some(NameLocation {
            region,
            number,
            total,
            more,
        }) => Some(
            part(module, intern!(module.py(), "NameLocation"), more)?.call1((
                region.map(|r| r.to_string()),
                number.map(std::num::NonZeroU32::get),
                total.map(std::num::NonZeroU32::get),
            ))?,
        ),
        None => None,
    })
}

pub(crate) fn g_to_c_result_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: GToCResult,
) -> PyResult<Bound<'py, PyAny>> {
    let args = PyTuple::new(
        py,
        [
            res.input.into_bound_py_any(py)?,
            res.assembly.into_bound_py_any(py)?,
            string_map_to_py(py, res.releases)?.into_any(),
            res.hgvs_g.into_bound_py_any(py)?,
            res.transcript.into_bound_py_any(py)?,
            res.catalog.into_bound_py_any(py)?,
            res.gene.into_bound_py_any(py)?,
            res.strand.to_string().into_bound_py_any(py)?,
            res.canonical.into_bound_py_any(py)?,
            res.hgvs_c.into_bound_py_any(py)?,
            res.canonical_set.into_bound_py_any(py)?,
            res.label.into_bound_py_any(py)?,
            res.mane_ensembl.into_bound_py_any(py)?,
            res.chosen_version.into_bound_py_any(py)?,
            location_to_py(module, res.location)?.into_bound_py_any(py)?,
        ],
    )?;
    part(module, "GToCResult", res.more)?.call1(args)
}

pub(crate) fn c_to_g_result_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: CToGResult,
) -> PyResult<Bound<'py, PyAny>> {
    let key = allele_key_to_py(module, res.allele_key)?;
    part(module, "CToGResult", res.more)?.call1((
        res.input,
        res.assembly,
        string_map_to_py(py, res.releases)?,
        res.hgvs_g,
        key,
    ))
}

pub(crate) fn c_to_p_result_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: ProteinProjectionResult,
) -> PyResult<Bound<'py, PyAny>> {
    part(module, "ProteinProjectionResult", res.more)?.call1((
        res.input,
        res.assembly,
        string_map_to_py(py, res.releases)?,
        res.transcript,
        part(module, "ProjectedProtein", res.protein.more)?
            .call1((res.protein.prediction.to_string(), res.protein.hgvs_p))?,
        res.consequence,
        res.so_terms,
        res.codon.map(std::num::NonZeroU32::get),
        location_to_py(module, res.location)?,
    ))
}

fn statements_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    entries: Vec<ClinVarStatement>,
) -> PyResult<Bound<'py, PyList>> {
    let list = PyList::empty(py);
    for ClinVarStatement {
        text,
        assertion_type,
        clinical_significance,
        submissions,
        more,
    } in entries
    {
        list.append(part(module, "ClinVarStatement", more)?.call1((
            text,
            submissions,
            assertion_type,
            clinical_significance,
        ))?)?;
    }
    Ok(list)
}

fn classifications_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    entries: Vec<ClinVarClassification>,
) -> PyResult<Bound<'py, PyList>> {
    let list = PyList::empty(py);
    for ClinVarClassification {
        kind,
        text,
        review_status,
        assertion_type,
        clinical_significance,
        statements,
        more,
    } in entries
    {
        let statements = statements
            .map(|entries| statements_to_py(py, module, entries))
            .transpose()?;
        list.append(part(module, "ClinVarClassification", more)?.call1((
            kind,
            text,
            review_status,
            assertion_type,
            clinical_significance,
            statements,
        ))?)?;
    }
    Ok(list)
}

fn conditions_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    entries: Vec<ClinVarCondition>,
) -> PyResult<Bound<'py, PyList>> {
    let list = PyList::empty(py);
    for ClinVarCondition {
        accession,
        kinds,
        names,
        more,
    } in entries
    {
        list.append(part(module, "ClinVarCondition", more)?.call1((accession, kinds, names))?)?;
    }
    Ok(list)
}

fn submissions_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    entries: Vec<ClinVarSubmission>,
) -> PyResult<Bound<'py, PyList>> {
    let list = PyList::empty(py);
    for ClinVarSubmission {
        submitter,
        classifications,
        origins,
        conditions,
        more,
    } in entries
    {
        let classifications = classifications_to_py(py, module, classifications)?;
        list.append(part(module, "ClinVarSubmission", more)?.call1((
            submitter,
            classifications,
            origins,
            conditions,
        ))?)?;
    }
    Ok(list)
}

fn clinvar_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    clinvar: ClinVar,
) -> PyResult<Bound<'py, PyAny>> {
    let (records, status, only_together, as_haplotype, listed_by_name, more) = match clinvar {
        ClinVar::Records {
            records,
            only_together,
            as_haplotype,
            listed_by_name,
            more,
        } => {
            let list = PyList::empty(py);
            for ClinVarRecord {
                variant_id,
                classifications,
                conditions,
                submissions,
                submission_count,
                more,
            } in records
            {
                let classifications = classifications
                    .map(|entries| classifications_to_py(py, module, entries))
                    .transpose()?;
                let conditions = conditions
                    .map(|entries| conditions_to_py(py, module, entries))
                    .transpose()?;
                let submissions = submissions
                    .map(|entries| submissions_to_py(py, module, entries))
                    .transpose()?;
                list.append(part(module, "ClinVarRecord", more)?.call1((
                    variant_id.get(),
                    classifications,
                    conditions,
                    submissions,
                    submission_count,
                ))?)?;
            }
            let none = Option::<&str>::None;
            (
                Some(list),
                none,
                only_together,
                as_haplotype,
                listed_by_name,
                more,
            )
        }
        ClinVar::Empty {
            only_together,
            as_haplotype,
            listed_by_name,
            more,
            ..
        } => {
            let status = Some("no_match");
            (
                None,
                status,
                only_together,
                as_haplotype,
                listed_by_name,
                more,
            )
        }
    };
    let together = only_together
        .map(|found| only_together_to_py(py, module, *found))
        .transpose()?;
    let haplotype = as_haplotype.map(|found| {
        let AsHaplotype {
            more: newer,
            variant_id,
            name,
            classified_for,
        } = *found;
        part(module, "AsHaplotype", newer)?.call1((variant_id.get(), name, classified_for))
    });
    let haplotype = haplotype.transpose()?;
    let listed = listed_by_name_to_py(py, module, listed_by_name)?;
    part(module, "ClinVar", more)?.call1((records, status, together, haplotype, listed))
}

/// The records, or None if there aren't any.
fn listed_by_name_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    listed: Vec<ListedByName>,
) -> PyResult<Option<Bound<'py, PyList>>> {
    if listed.is_empty() {
        return Ok(None);
    }
    let record = |_, module: &Bound<'py, PyModule>, one: ListedByName| {
        part(module, "ListedByName", one.more)?.call1((
            one.variant_id.get(),
            one.name,
            one.change,
            one.place,
            one.bases,
        ))
    };
    list_to_py(py, module, listed, record).map(Some)
}

fn only_together_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    found: OnlyTogether,
) -> PyResult<Bound<'py, PyAny>> {
    let partner = |_, module: &Bound<'py, PyModule>, other: ClinVarPartner| {
        part(module, "ClinVarPartner", other.more)?.call1((
            other.variant_id.get(),
            other.name,
            other.variant,
        ))
    };
    let combination = |py, module: &Bound<'py, PyModule>, one: ClinVarCombination| {
        let with = list_to_py(py, module, one.with, partner)?;
        part(module, "ClinVarCombination", one.more)?.call1((one.variant_id.get(), with))
    };
    let combinations = list_to_py(py, module, found.combinations, combination)?;
    part(module, "OnlyTogether", found.more)?.call1((found.variant_id.get(), combinations))
}

fn transcript_name_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    row: TranscriptName,
) -> PyResult<Bound<'py, PyAny>> {
    let error = match row.error {
        Some(problem) => Some(problem_to_py(py, module, problem)?),
        None => None,
    };
    let protein = match row.protein {
        Some(ProteinPrediction {
            prediction,
            hgvs_p,
            error,
            more,
        }) => {
            let py_error = match error {
                Some(problem) => Some(problem_to_py(py, module, problem)?),
                None => None,
            };
            Some(
                part(module, intern!(py, "ProteinPrediction"), more)?.call1((
                    prediction.to_string(),
                    hgvs_p,
                    py_error,
                ))?,
            )
        }
        None => None,
    };
    let note = row
        .note
        .map(|note| part(module, "NameNote", note.more)?.call1((note.code, note.message)))
        .transpose()?;
    // PyO3 takes at most 12 positional values from a tuple.
    let sent = PyDict::new(py);
    sent.set_item(intern!(py, "consequence"), row.consequence)?;
    sent.set_item(intern!(py, "so_terms"), row.so_terms)?;
    sent.set_item(intern!(py, "note"), note)?;
    let positional = (
        row.transcript,
        row.gene,
        row.canonical,
        row.catalog,
        row.strand.map(|s| s.to_string()),
        row.label,
        row.mane_ensembl,
        row.chosen_version,
        row.hgvs_c,
        error,
        protein,
        location_to_py(module, row.location)?,
    );
    part(module, intern!(py, "TranscriptName"), row.more)?.call(positional, Some(&sent))
}

fn same_number_to_py<'py>(
    module: &Bound<'py, PyModule>,
    there: SameNumber,
) -> PyResult<Bound<'py, PyAny>> {
    part(module, "SameNumber", there.more)?.call1((
        there.assembly,
        there.hgvs_g,
        there.message,
        there.gene,
        there.hgvs_c,
    ))
}

fn gnomad_group_to_py<'py>(
    module: &Bound<'py, PyModule>,
    entry: GnomadGroup,
) -> PyResult<Bound<'py, PyAny>> {
    part(module, "GnomadGroup", entry.more)?.call1((
        entry.group,
        entry.allele_count,
        entry.allele_number,
        entry.frequency,
        entry.homozygotes,
        entry.hemizygotes,
    ))
}

fn gnomad_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    gnomad: Gnomad,
) -> PyResult<Bound<'py, PyAny>> {
    let highest = gnomad.highest.flatten();
    let highest = highest
        .map(|group| gnomad_group_to_py(module, group))
        .transpose()?;
    let groups = gnomad
        .groups
        .map(|entries| {
            let list = PyList::empty(py);
            for entry in entries {
                list.append(gnomad_group_to_py(module, entry)?)?;
            }
            PyResult::Ok(list)
        })
        .transpose()?;
    part(module, "Gnomad", gnomad.more)?.call1((
        gnomad.status.to_string(),
        gnomad.reason,
        gnomad.allele_count,
        gnomad.allele_number,
        gnomad.frequency,
        gnomad.homozygotes,
        gnomad.hemizygotes,
        highest,
        groups,
        gnomad.warnings,
    ))
}

pub(crate) fn annotation_result_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: AnnotationResult,
) -> PyResult<Bound<'py, PyAny>> {
    let releases = string_map_to_py(py, res.releases)?;
    let names = res
        .names
        .map(|rows| list_to_py(py, module, rows, transcript_name_to_py))
        .transpose()?;
    let clinvar = res
        .clinvar
        .map(|hit| clinvar_to_py(py, module, hit))
        .transpose()?;
    let gnomad = res
        .gnomad
        .map(|gnomad| gnomad_to_py(py, module, *gnomad))
        .transpose()?;
    let same_number = res
        .same_number_on_other_build
        .map(|there| same_number_to_py(module, *there))
        .transpose()?;
    part(module, "AnnotationResult", res.more)?.call1((
        res.assembly,
        releases,
        res.input,
        res.hgvs_g,
        res.canonical_set,
        names,
        res.names_available,
        res.genes_without_canonical,
        clinvar,
        gnomad,
        same_number,
    ))
}

fn list_to_py<'py, T>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    entries: Vec<T>,
    convert: impl Fn(Python<'py>, &Bound<'py, PyModule>, T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let list = PyList::empty(py);
    for entry in entries {
        list.append(convert(py, module, entry)?)?;
    }
    Ok(list)
}

fn dna_change_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    change: DnaChange,
) -> PyResult<Bound<'py, PyAny>> {
    let clinvar = change
        .clinvar
        .map(|hit| clinvar_to_py(py, module, hit))
        .transpose()?;
    let error = change
        .error
        .map(|error| problem_to_py(py, module, error))
        .transpose()?;
    part(module, "DnaChange", change.more)?.call1((
        change.bases_changed,
        change.transcript,
        change.canonical,
        change.hgvs_c,
        change.hgvs_p,
        change.hgvs_g,
        change.hgvs_g_on_y,
        change.bases_in_reference,
        clinvar,
        error,
    ))
}

fn canonical_has_to_py<'py>(
    module: &Bound<'py, PyModule>,
    has: CanonicalHas,
) -> PyResult<Bound<'py, PyAny>> {
    part(module, "CanonicalHas", has.more)?.call1((has.transcript, has.amino_acid))
}

fn older_count_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    count: OlderCount,
) -> PyResult<Bound<'py, PyAny>> {
    let clinvar = count
        .clinvar
        .map(|hit| clinvar_to_py(py, module, hit))
        .transpose()?;
    part(module, "OlderCount", count.more)?.call1((count.left_out, count.variant, clinvar))
}

fn also_listed_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    other: AlsoListed,
) -> PyResult<Bound<'py, PyAny>> {
    let clinvar = other
        .clinvar
        .map(|hit| clinvar_to_py(py, module, hit))
        .transpose()?;
    part(module, "AlsoListed", other.more)?.call1((
        other.name,
        other.variant,
        other.protein,
        clinvar,
    ))
}

fn reading_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    reading: Reading,
) -> PyResult<Bound<'py, PyAny>> {
    part(module, "Reading", reading.more)?.call1((
        reading.means,
        reading.variant,
        reading.gene,
        reading.fits_canonical,
        reading
            .canonical_has
            .map(|has| canonical_has_to_py(module, has))
            .transpose()?,
        reading
            .older_count
            .map(|counts| list_to_py(py, module, counts, older_count_to_py))
            .transpose()?,
        list_to_py(py, module, reading.changes, dna_change_to_py)?,
        reading
            .also_listed
            .map(|others| list_to_py(py, module, others, also_listed_to_py))
            .transpose()?,
        reading.left_out,
        reading.clinvar_lists,
    ))
}

fn read_as_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    read: ReadAs,
) -> PyResult<Bound<'py, PyAny>> {
    let also_listed = read
        .also_listed
        .map(|others| list_to_py(py, module, others, also_listed_to_py))
        .transpose()?;
    // PyO3 takes at most 12 positional values from a tuple.
    let sent = PyDict::new(py);
    sent.set_item("said", read.said)?;
    let positional = (
        read.name,
        read.assembly,
        read.assembly_from,
        read.chose_default_transcript,
        read.protein_agrees,
        read.rsid_agrees,
        read.also_fits,
        read.not_compared,
        read.old_name,
        read.by_todays_numbers,
        also_listed,
        read.protein_agrees_on,
    );
    part(module, "ReadAs", read.more)?.call(positional, Some(&sent))
}

pub(crate) fn search_result_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    res: SearchResult,
) -> PyResult<Bound<'py, PyAny>> {
    let canonical_has = res
        .canonical_has
        .map(|has| canonical_has_to_py(module, *has))
        .transpose()?;
    let older_count = res
        .older_count
        .map(|counts| list_to_py(py, module, counts, older_count_to_py))
        .transpose()?;
    let also_listed = res
        .also_listed
        .map(|others| list_to_py(py, module, others, also_listed_to_py))
        .transpose()?;
    let changes = res
        .changes
        .map(|changes| list_to_py(py, module, changes, dna_change_to_py))
        .transpose()?;
    let readings = res
        .readings
        .map(|readings| list_to_py(py, module, readings, reading_to_py))
        .transpose()?;
    let names = res
        .names
        .map(|rows| list_to_py(py, module, rows, transcript_name_to_py))
        .transpose()?;
    let clinvar = res
        .clinvar
        .map(|hit| clinvar_to_py(py, module, hit))
        .transpose()?;
    let read_as = res
        .read_as
        .map(|read| read_as_to_py(py, module, *read))
        .transpose()?;
    let fields = PyDict::new(py);
    fields.set_item("assembly", res.assembly)?;
    fields.set_item("releases", string_map_to_py(py, res.releases)?)?;
    fields.set_item("input", res.input)?;
    fields.set_item("canonical_set", res.canonical_set)?;
    fields.set_item("gene", res.gene)?;
    fields.set_item("fits_canonical", res.fits_canonical)?;
    fields.set_item("canonical_has", canonical_has)?;
    fields.set_item("older_count", older_count)?;
    fields.set_item("also_listed", also_listed)?;
    fields.set_item("changes", changes)?;
    fields.set_item("readings", readings)?;
    fields.set_item("read_as", read_as)?;
    fields.set_item("hgvs_g", res.hgvs_g)?;
    fields.set_item("names", names)?;
    fields.set_item("names_available", res.names_available)?;
    fields.set_item("genes_without_canonical", res.genes_without_canonical)?;
    fields.set_item("clinvar", clinvar)?;
    let same_number = res
        .same_number_on_other_build
        .map(|there| same_number_to_py(module, *there))
        .transpose()?;
    fields.set_item("same_number_on_other_build", same_number)?;
    part(module, "SearchResult", res.more)?.call((), Some(&fields))
}

pub(crate) fn single_to_py<'py, T>(
    py: Python<'py>,
    value: T,
    convert: impl FnOnce(Python<'py>, &Bound<'py, PyModule>, T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let module = types_mod(py)?;
    convert(py, &module, value)
}
