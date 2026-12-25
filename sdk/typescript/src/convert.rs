//! Convert validated Rust SDK results into camelCase JavaScript objects.

use hgvs_sh::{
    AlleleKey, AlsoListed, AnnotationResult, AssemblyInfo, BatchItem, CToGResult, CanonicalHas,
    ClinVar, ClinVarClassification, ClinVarCombination, ClinVarCondition, ClinVarPartner,
    ClinVarRecord, ClinVarStatement, ClinVarSubmission, DnaChange, GToCResult, Gnomad, GnomadGroup,
    ListedByName, NameLocation, NormalizeResult, OlderCount, OnlyTogether, ParseResult, Problem,
    ProteinPrediction, ProteinProjectionResult, ReadAs, Reading, ReferenceCheck, SameNumber,
    SearchResult, ServiceInfo, ServiceLimits, TranscriptName, ValidationIssue, ValidationResult,
};
use neon::{
    context::Cx,
    prelude::{
        Context, Handle, JsArray, JsFunction, JsObject, JsResult, JsValue, NeonResult, Object,
        Value,
    },
};
use serde::Serialize;
use std::num::NonZeroU64;

fn set_ok_status<'a, C: Context<'a>>(cx: &mut C, obj: &Handle<'a, JsObject>) -> NeonResult<()> {
    let ok = cx.boolean(true);
    let status = cx.string("ok");
    obj.set(cx, "ok", ok)?;
    obj.set(cx, "status", status)?;
    Ok(())
}

fn string_vec_to_js<'a, C: Context<'a>>(cx: &mut C, items: Vec<String>) -> JsResult<'a, JsArray> {
    let arr = cx.empty_array();
    for (idx, item) in items.into_iter().enumerate() {
        let js_item = cx.string(item);
        arr.set(cx, idx as u32, js_item)?;
    }
    Ok(arr)
}

/// JSON as Node itself reads it. So every name becomes a field of the object's own, `__proto__` too.
pub(crate) fn json_to_js<'a, C: Context<'a>, T: Value>(
    cx: &mut C,
    json: impl Serialize,
) -> JsResult<'a, T> {
    let text = serde_json::to_string(&json).or_else(|error| cx.throw_error(error.to_string()))?;
    let text = cx.string(text);
    let reader: Handle<JsObject> = cx.global("JSON")?;
    let read: Handle<JsFunction> = reader.get(cx, "parse")?;
    read.call_with(cx).arg(text).apply(cx)
}

/// An object for a part of an answer, with the fields that this version doesn't know.
pub(crate) fn part<'a, C: Context<'a>>(
    cx: &mut C,
    more: serde_json::Map<String, serde_json::Value>,
) -> JsResult<'a, JsObject> {
    let obj = cx.empty_object();
    if !more.is_empty() {
        let more: Handle<JsObject> = json_to_js(cx, more)?;
        obj.set(cx, "more", more)?;
    }
    Ok(obj)
}

fn problem_to_js<'a, C: Context<'a>>(cx: &mut C, problem: Problem) -> JsResult<'a, JsObject> {
    let obj = part(cx, problem.more)?;
    let code = cx.string(problem.code);
    let message = cx.string(problem.message);
    obj.set(cx, "code", code)?;
    obj.set(cx, "message", message)?;
    if let Some(details) = problem.details {
        let val: Handle<JsValue> = json_to_js(cx, details)?;
        obj.set(cx, "details", val)?;
    }
    if let Some(request_id) = problem.request_id {
        let val = cx.string(request_id);
        obj.set(cx, "requestId", val)?;
    }
    if let Some(docs_url) = problem.docs_url {
        let val = cx.string(docs_url);
        obj.set(cx, "docsUrl", val)?;
    }
    Ok(obj)
}

pub(crate) fn batch_list_to_js<'a, T>(
    cx: &mut Cx<'a>,
    items: Vec<BatchItem<T>>,
    convert: impl Fn(&mut Cx<'a>, T) -> JsResult<'a, JsObject>,
) -> JsResult<'a, JsArray> {
    let arr = cx.empty_array();
    for (idx, item) in items.into_iter().enumerate() {
        let entry = match item {
            BatchItem::Ok { result } => convert(cx, result)?,
            BatchItem::Error { input, error, more } => {
                let obj = part(cx, more)?;
                let input = cx.string(input);
                let ok = cx.boolean(false);
                let status = cx.string("error");
                let error = problem_to_js(cx, error)?;
                obj.set(cx, "ok", ok)?;
                obj.set(cx, "status", status)?;
                obj.set(cx, "input", input)?;
                obj.set(cx, "error", error)?;
                obj
            }
        };
        arr.set(cx, idx as u32, entry)?;
    }
    Ok(arr)
}

fn allele_key_to_js<'a, C: Context<'a>>(cx: &mut C, key: AlleleKey) -> JsResult<'a, JsObject> {
    let obj = part(cx, key.more)?;
    let chrom = cx.string(key.chrom);
    let pos = cx.number(key.pos as f64);
    let reference = cx.string(key.reference);
    let alt = cx.string(key.alt);
    obj.set(cx, "chrom", chrom)?;
    obj.set(cx, "pos", pos)?;
    obj.set(cx, "ref", reference)?;
    obj.set(cx, "alt", alt)?;
    Ok(obj)
}

pub(crate) fn service_info_to_js<'a>(cx: &mut Cx<'a>, info: ServiceInfo) -> JsResult<'a, JsObject> {
    let assemblies = cx.empty_array();
    for (idx, assembly) in info.assemblies.into_iter().enumerate() {
        let AssemblyInfo {
            name,
            sources,
            fields,
            releases,
            catalogs,
            transcript_ranking,
            more,
        } = assembly;
        let entry = part(cx, more)?;
        let js_name = cx.string(name);
        let js_sources = string_vec_to_js(cx, sources)?;
        let js_fields = string_vec_to_js(cx, fields)?;
        let js_releases: Handle<JsObject> = json_to_js(cx, releases)?;
        let js_catalogs = string_vec_to_js(cx, catalogs)?;
        let js_transcript_ranking = cx.boolean(transcript_ranking);
        entry.set(cx, "name", js_name)?;
        entry.set(cx, "sources", js_sources)?;
        entry.set(cx, "fields", js_fields)?;
        entry.set(cx, "releases", js_releases)?;
        entry.set(cx, "catalogs", js_catalogs)?;
        entry.set(cx, "transcriptRanking", js_transcript_ranking)?;
        assemblies.set(cx, idx as u32, entry)?;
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
    let limits = part(cx, more)?;
    let v1 = cx.number(max_batch_size.get() as f64);
    let v2 = cx.number(max_hgvs_len.get() as f64);
    let v3 = cx.number(max_indel_span.get() as f64);
    let v4 = cx.number(max_literal_insert_len.get() as f64);
    let v5 = cx.number(max_body_bytes.get() as f64);
    limits.set(cx, "maxBatchSize", v1)?;
    limits.set(cx, "maxHgvsLen", v2)?;
    limits.set(cx, "maxIndelSpan", v3)?;
    limits.set(cx, "maxLiteralInsertLen", v4)?;
    limits.set(cx, "maxBodyBytes", v5)?;
    if let Some(max_transcripts) = max_transcripts {
        let val = cx.number(max_transcripts.get() as f64);
        limits.set(cx, "maxTranscripts", val)?;
    }

    let obj = part(cx, info.more)?;
    let version = cx.string(info.version);
    let transports = string_vec_to_js(cx, info.transports)?;
    obj.set(cx, "version", version)?;
    obj.set(cx, "assemblies", assemblies)?;
    obj.set(cx, "transports", transports)?;
    obj.set(cx, "limits", limits)?;
    Ok(obj)
}

pub(crate) fn parse_result_to_js<'a>(cx: &mut Cx<'a>, res: ParseResult) -> JsResult<'a, JsObject> {
    let obj = part(cx, res.more)?;
    set_ok_status(cx, &obj)?;
    let input = cx.string(res.input);
    let syntax = cx.string(res.syntax);
    let hgvs = cx.string(res.hgvs);
    let molecule = cx.string(res.molecule);
    let edit: Handle<JsObject> = json_to_js(cx, res.edit)?;
    let predicted = cx.boolean(res.predicted);
    obj.set(cx, "input", input)?;
    obj.set(cx, "syntax", syntax)?;
    obj.set(cx, "hgvs", hgvs)?;
    if let Some(accession) = res.accession {
        let val = cx.string(accession);
        obj.set(cx, "accession", val)?;
    }
    obj.set(cx, "molecule", molecule)?;
    if let Some(location) = res.location {
        let val: Handle<JsObject> = json_to_js(cx, location)?;
        obj.set(cx, "location", val)?;
    }
    obj.set(cx, "edit", edit)?;
    obj.set(cx, "predicted", predicted)?;
    Ok(obj)
}

pub(crate) fn validation_result_to_js<'a>(
    cx: &mut Cx<'a>,
    res: ValidationResult,
) -> JsResult<'a, JsObject> {
    let issues = cx.empty_array();
    for (idx, issue) in res.issues.into_iter().enumerate() {
        let (code, message, more) = match issue {
            ValidationIssue::InvalidInput { message, more } => ("invalid_input", message, more),
            ValidationIssue::ReferenceMismatch { message, more } => {
                ("reference_mismatch", message, more)
            }
        };
        let entry = part(cx, more)?;
        let js_code = cx.string(code);
        let js_msg = cx.string(message);
        entry.set(cx, "code", js_code)?;
        entry.set(cx, "message", js_msg)?;
        issues.set(cx, idx as u32, entry)?;
    }
    let obj = part(cx, res.more)?;
    set_ok_status(cx, &obj)?;
    let input = cx.string(res.input);
    let assembly = cx.string(res.assembly);
    let valid = cx.boolean(res.valid);
    let syntax_ok = cx.boolean(res.syntax_ok);
    obj.set(cx, "input", input)?;
    obj.set(cx, "assembly", assembly)?;
    obj.set(cx, "valid", valid)?;
    obj.set(cx, "syntaxOk", syntax_ok)?;
    match res.reference_ok {
        ReferenceCheck::Checked(flag) => {
            let val = cx.boolean(flag);
            obj.set(cx, "referenceOk", val)?;
        }
        ReferenceCheck::Unchecked => {
            let val = cx.null();
            obj.set(cx, "referenceOk", val)?;
        }
    }
    obj.set(cx, "issues", issues)?;
    if let Some(expected_ref) = res.expected_ref {
        let val = cx.string(expected_ref);
        obj.set(cx, "expectedRef", val)?;
    }
    if let Some(observed_ref) = res.observed_ref {
        let val = cx.string(observed_ref);
        obj.set(cx, "observedRef", val)?;
    }
    if let Some(matching_assembly) = res.matching_assembly {
        let val = cx.string(matching_assembly);
        obj.set(cx, "matchingAssembly", val)?;
    }
    if let Some(matching_name) = res.matching_name {
        let val = cx.string(matching_name);
        obj.set(cx, "matchingName", val)?;
    }
    Ok(obj)
}

pub(crate) fn normalize_result_to_js<'a>(
    cx: &mut Cx<'a>,
    res: NormalizeResult,
) -> JsResult<'a, JsObject> {
    let obj = part(cx, res.more)?;
    set_ok_status(cx, &obj)?;
    let input = cx.string(res.input);
    let assembly = cx.string(res.assembly);
    let hgvs_g = cx.string(res.hgvs_g);
    let shift = cx.string(res.shift.to_string());
    let allele_key = allele_key_to_js(cx, res.allele_key)?;
    let edit_kind = cx.string(res.edit_kind.to_string());
    let moved_by = cx.number(res.moved_by as f64);
    let left_bound = cx.number(res.left_bound as f64);
    let right_bound = cx.number(res.right_bound as f64);
    obj.set(cx, "input", input)?;
    obj.set(cx, "assembly", assembly)?;
    obj.set(cx, "hgvsG", hgvs_g)?;
    obj.set(cx, "shift", shift)?;
    obj.set(cx, "alleleKey", allele_key)?;
    obj.set(cx, "editKind", edit_kind)?;
    obj.set(cx, "movedBy", moved_by)?;
    obj.set(cx, "leftBound", left_bound)?;
    obj.set(cx, "rightBound", right_bound)?;
    Ok(obj)
}

pub(crate) fn g_to_c_result_to_js<'a>(cx: &mut Cx<'a>, res: GToCResult) -> JsResult<'a, JsObject> {
    let obj = transcript_name_to_js(cx, res.name())?;
    set_ok_status(cx, &obj)?;
    let input = cx.string(res.input);
    let assembly = cx.string(res.assembly);
    let releases: Handle<JsObject> = json_to_js(cx, res.releases)?;
    let hgvs_g = cx.string(res.hgvs_g);
    obj.set(cx, "input", input)?;
    obj.set(cx, "assembly", assembly)?;
    obj.set(cx, "releases", releases)?;
    obj.set(cx, "hgvsG", hgvs_g)?;
    if let Some(canonical_set) = res.canonical_set {
        let val = cx.string(canonical_set);
        obj.set(cx, "canonicalSet", val)?;
    }
    Ok(obj)
}

pub(crate) fn c_to_g_result_to_js<'a>(cx: &mut Cx<'a>, res: CToGResult) -> JsResult<'a, JsObject> {
    let obj = part(cx, res.more)?;
    set_ok_status(cx, &obj)?;
    let input = cx.string(res.input);
    let assembly = cx.string(res.assembly);
    let releases: Handle<JsObject> = json_to_js(cx, res.releases)?;
    let hgvs_g = cx.string(res.hgvs_g);
    let allele_key = allele_key_to_js(cx, res.allele_key)?;
    obj.set(cx, "input", input)?;
    obj.set(cx, "assembly", assembly)?;
    obj.set(cx, "releases", releases)?;
    obj.set(cx, "hgvsG", hgvs_g)?;
    obj.set(cx, "alleleKey", allele_key)?;
    Ok(obj)
}

pub(crate) fn c_to_p_result_to_js<'a>(
    cx: &mut Cx<'a>,
    res: ProteinProjectionResult,
) -> JsResult<'a, JsObject> {
    let obj = part(cx, res.more)?;
    set_ok_status(cx, &obj)?;
    let input = cx.string(res.input);
    let assembly = cx.string(res.assembly);
    let releases: Handle<JsObject> = json_to_js(cx, res.releases)?;
    let transcript = cx.string(res.transcript);
    let consequence = cx.string(res.consequence);
    let so_terms = string_vec_to_js(cx, res.so_terms)?;
    obj.set(cx, "input", input)?;
    obj.set(cx, "assembly", assembly)?;
    obj.set(cx, "releases", releases)?;
    obj.set(cx, "transcript", transcript)?;
    let protein = part(cx, res.protein.more)?;
    protein_to_js(cx, protein, res.protein.prediction, res.protein.hgvs_p)?;
    obj.set(cx, "protein", protein)?;
    obj.set(cx, "consequence", consequence)?;
    obj.set(cx, "soTerms", so_terms)?;
    if let Some(codon) = res.codon {
        let val = cx.number(f64::from(codon.get()));
        obj.set(cx, "codon", val)?;
    }
    set_location(cx, &obj, res.location)?;
    Ok(obj)
}

fn protein_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    prot: Handle<'a, JsObject>,
    prediction: impl std::fmt::Display,
    hgvs_p: Option<String>,
) -> NeonResult<()> {
    let js_pred = cx.string(prediction.to_string());
    prot.set(cx, "prediction", js_pred)?;
    if let Some(hgvs) = hgvs_p {
        let val = cx.string(hgvs);
        prot.set(cx, "hgvsP", val)?;
    }
    Ok(())
}

fn nullable_to_js<'a, C: Context<'a>>(cx: &mut C, text: Option<String>) -> Handle<'a, JsValue> {
    match text {
        Some(text) => cx.string(text).upcast(),
        None => cx.null().upcast(),
    }
}

fn list_to_js<'a, C: Context<'a>, T>(
    cx: &mut C,
    entries: Vec<T>,
    convert: impl Fn(&mut C, T) -> JsResult<'a, JsObject>,
) -> JsResult<'a, JsArray> {
    let list = cx.empty_array();
    for (idx, entry) in entries.into_iter().enumerate() {
        let item = convert(cx, entry)?;
        list.set(cx, idx as u32, item)?;
    }
    Ok(list)
}

fn classification_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    entry: ClinVarClassification,
) -> JsResult<'a, JsObject> {
    let ClinVarClassification {
        kind,
        text,
        review_status,
        assertion_type,
        clinical_significance,
        statements,
        more,
    } = entry;
    let item = part(cx, more)?;
    let kind = cx.string(kind);
    item.set(cx, "kind", kind)?;
    let text = nullable_to_js(cx, text);
    item.set(cx, "text", text)?;
    if let Some(review) = review_status {
        let review = cx.string(review);
        item.set(cx, "reviewStatus", review)?;
    }
    use_to_js(cx, &item, assertion_type, clinical_significance)?;
    if let Some(statements) = statements {
        let statements = list_to_js(cx, statements, statement_to_js)?;
        item.set(cx, "statements", statements)?;
    }
    Ok(item)
}

/// What a tier is about and which way, where ClinVar says so.
fn use_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    item: &Handle<'a, JsObject>,
    assertion_type: Option<String>,
    clinical_significance: Option<String>,
) -> NeonResult<()> {
    let words = [
        ("assertionType", assertion_type),
        ("clinicalSignificance", clinical_significance),
    ];
    for (name, word) in words {
        if let Some(word) = word {
            let word = cx.string(word);
            item.set(cx, name, word)?;
        }
    }
    Ok(())
}

fn statement_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    entry: ClinVarStatement,
) -> JsResult<'a, JsObject> {
    let ClinVarStatement {
        text,
        assertion_type,
        clinical_significance,
        submissions,
        more,
    } = entry;
    let item = part(cx, more)?;
    let text = nullable_to_js(cx, text);
    item.set(cx, "text", text)?;
    use_to_js(cx, &item, assertion_type, clinical_significance)?;
    let submissions = cx.number(submissions);
    item.set(cx, "submissions", submissions)?;
    Ok(item)
}

fn condition_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    entry: ClinVarCondition,
) -> JsResult<'a, JsObject> {
    let ClinVarCondition {
        accession,
        kinds,
        names,
        more,
    } = entry;
    let item = part(cx, more)?;
    let accession = cx.string(accession);
    item.set(cx, "accession", accession)?;
    let kinds = string_vec_to_js(cx, kinds)?;
    item.set(cx, "kinds", kinds)?;
    let names = string_vec_to_js(cx, names)?;
    item.set(cx, "names", names)?;
    Ok(item)
}

fn submission_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    entry: ClinVarSubmission,
) -> JsResult<'a, JsObject> {
    let ClinVarSubmission {
        submitter,
        classifications,
        origins,
        conditions,
        more,
    } = entry;
    let item = part(cx, more)?;
    let submitter = nullable_to_js(cx, submitter);
    item.set(cx, "submitter", submitter)?;
    let classifications = list_to_js(cx, classifications, classification_to_js)?;
    item.set(cx, "classifications", classifications)?;
    let origins = string_vec_to_js(cx, origins)?;
    item.set(cx, "origins", origins)?;
    let conditions: Handle<'a, JsValue> = match conditions {
        Some(names) => string_vec_to_js(cx, names)?.upcast(),
        None => cx.null().upcast(),
    };
    item.set(cx, "conditions", conditions)?;
    Ok(item)
}

fn clinvar_record_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    record: ClinVarRecord,
) -> JsResult<'a, JsObject> {
    let ClinVarRecord {
        variant_id,
        classifications,
        conditions,
        submissions,
        submission_count,
        more,
    } = record;
    let rec = part(cx, more)?;
    let id = cx.number(variant_id.get() as f64);
    rec.set(cx, "variantId", id)?;
    if let Some(entries) = classifications {
        let list = list_to_js(cx, entries, classification_to_js)?;
        rec.set(cx, "classifications", list)?;
    }
    if let Some(entries) = conditions {
        let list = list_to_js(cx, entries, condition_to_js)?;
        rec.set(cx, "conditions", list)?;
    }
    if let Some(entries) = submissions {
        let list = list_to_js(cx, entries, submission_to_js)?;
        rec.set(cx, "submissions", list)?;
    }
    numbers_to_js(
        cx,
        rec,
        &[("submissionCount", submission_count.map(f64::from))],
    )?;
    Ok(rec)
}

fn numbers_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    obj: Handle<'a, JsObject>,
    numbers: &[(&str, Option<f64>)],
) -> NeonResult<()> {
    for (name, number) in numbers {
        if let Some(number) = number {
            let number = cx.number(*number);
            obj.set(cx, *name, number)?;
        }
    }
    Ok(())
}

fn gnomad_group_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    entry: GnomadGroup,
) -> JsResult<'a, JsObject> {
    let item = part(cx, entry.more)?;
    let group = cx.string(entry.group);
    item.set(cx, "group", group)?;
    let count = |count: u64| count as f64;
    // These two are null when gnomAD gives none.
    for (name, number) in [
        ("frequency", entry.frequency),
        ("homozygotes", entry.homozygotes.map(count)),
    ] {
        let number: Handle<'a, JsValue> = match number {
            Some(number) => cx.number(number).upcast(),
            None => cx.null().upcast(),
        };
        item.set(cx, name, number)?;
    }
    let numbers = [
        ("alleleCount", Some(count(entry.allele_count))),
        ("alleleNumber", Some(count(entry.allele_number))),
        ("hemizygotes", entry.hemizygotes.map(count)),
    ];
    numbers_to_js(cx, item, &numbers)?;
    Ok(item)
}

fn gnomad_to_js<'a, C: Context<'a>>(cx: &mut C, gnomad: Gnomad) -> JsResult<'a, JsObject> {
    let obj = part(cx, gnomad.more)?;
    let status = cx.string(gnomad.status.to_string());
    obj.set(cx, "status", status)?;
    if let Some(reason) = gnomad.reason {
        let reason = cx.string(reason);
        obj.set(cx, "reason", reason)?;
    }
    let count = |count: Option<u64>| count.map(|count| count as f64);
    let numbers = [
        ("alleleCount", count(gnomad.allele_count)),
        ("alleleNumber", count(gnomad.allele_number)),
        ("frequency", gnomad.frequency),
        ("homozygotes", count(gnomad.homozygotes)),
        ("hemizygotes", count(gnomad.hemizygotes)),
    ];
    numbers_to_js(cx, obj, &numbers)?;
    if let Some(highest) = gnomad.highest {
        let highest: Handle<'a, JsValue> = match highest {
            Some(group) => gnomad_group_to_js(cx, group)?.upcast(),
            None => cx.null().upcast(),
        };
        obj.set(cx, "highest", highest)?;
    }
    if let Some(groups) = gnomad.groups {
        let groups = list_to_js(cx, groups, gnomad_group_to_js)?;
        obj.set(cx, "groups", groups)?;
    }
    if let Some(warnings) = gnomad.warnings {
        let warnings = string_vec_to_js(cx, warnings)?;
        obj.set(cx, "warnings", warnings)?;
    }
    Ok(obj)
}

fn clinvar_to_js<'a, C: Context<'a>>(cx: &mut C, clinvar: ClinVar) -> JsResult<'a, JsObject> {
    let obj;
    let (only_together, as_haplotype, listed_by_name) = match clinvar {
        ClinVar::Records {
            records,
            only_together,
            as_haplotype,
            listed_by_name,
            more,
        } => {
            obj = part(cx, more)?;
            let records = list_to_js(cx, records, clinvar_record_to_js)?;
            obj.set(cx, "records", records)?;
            (only_together, as_haplotype, listed_by_name)
        }
        ClinVar::Empty {
            only_together,
            as_haplotype,
            listed_by_name,
            more,
            ..
        } => {
            obj = part(cx, more)?;
            let status = cx.string("no_match");
            obj.set(cx, "status", status)?;
            (only_together, as_haplotype, listed_by_name)
        }
    };
    if let Some(found) = only_together {
        let found = only_together_to_js(cx, *found)?;
        obj.set(cx, "onlyTogether", found)?;
    }
    if let Some(found) = as_haplotype {
        let texts = [
            ("name", Some(found.name)),
            ("classifiedFor", found.classified_for),
        ];
        let found = with_id(cx, found.variant_id, texts, found.more)?;
        obj.set(cx, "asHaplotype", found)?;
    }
    listed_by_name_to_js(cx, obj, listed_by_name)?;
    Ok(obj)
}

/// Put the records into the object, if there are any.
fn listed_by_name_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    clinvar: Handle<'a, JsObject>,
    listed: Vec<ListedByName>,
) -> NeonResult<()> {
    if listed.is_empty() {
        return Ok(());
    }
    let listed = list_to_js(cx, listed, |cx: &mut C, one: ListedByName| {
        let texts = [
            ("name", Some(one.name)),
            ("change", one.change),
            ("place", one.place),
        ];
        let obj = with_id(cx, one.variant_id, texts, one.more)?;
        if let Some(bases) = one.bases {
            let bases = cx.number(bases as f64);
            obj.set(cx, "bases", bases)?;
        }
        Ok(obj)
    })?;
    clinvar.set(cx, "listedByName", listed)?;
    Ok(())
}

/// A part with ClinVar's Variation ID and some texts.
fn with_id<'a, C: Context<'a>>(
    cx: &mut C,
    variant_id: NonZeroU64,
    texts: impl IntoIterator<Item = (&'static str, Option<String>)>,
    more: serde_json::Map<String, serde_json::Value>,
) -> JsResult<'a, JsObject> {
    let obj = part(cx, more)?;
    let id = cx.number(variant_id.get() as f64);
    obj.set(cx, "variantId", id)?;
    texts_to_js(cx, obj, texts)?;
    Ok(obj)
}

fn only_together_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    found: OnlyTogether,
) -> JsResult<'a, JsObject> {
    let partner = |cx: &mut C, other: ClinVarPartner| {
        let texts = [("name", Some(other.name)), ("variant", other.variant)];
        with_id(cx, other.variant_id, texts, other.more)
    };
    let combination = |cx: &mut C, one: ClinVarCombination| {
        let obj = with_id(cx, one.variant_id, [], one.more)?;
        let with = list_to_js(cx, one.with, partner)?;
        obj.set(cx, "with", with)?;
        Ok(obj)
    };
    let obj = with_id(cx, found.variant_id, [], found.more)?;
    let combinations = list_to_js(cx, found.combinations, combination)?;
    obj.set(cx, "combinations", combinations)?;
    Ok(obj)
}

fn transcript_name_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    row: TranscriptName,
) -> JsResult<'a, JsObject> {
    let obj = part(cx, row.more)?;
    let transcript = cx.string(row.transcript);
    let gene = cx.string(row.gene);
    let canonical = cx.boolean(row.canonical);
    obj.set(cx, "transcript", transcript)?;
    if let Some(catalog) = row.catalog {
        let val = cx.string(catalog);
        obj.set(cx, "catalog", val)?;
    }
    obj.set(cx, "gene", gene)?;
    if let Some(strand) = row.strand {
        let val = cx.string(strand.to_string());
        obj.set(cx, "strand", val)?;
    }
    obj.set(cx, "canonical", canonical)?;
    if let Some(label) = row.label {
        let val = cx.string(label);
        obj.set(cx, "label", val)?;
    }
    if let Some(ensembl) = row.mane_ensembl {
        let val = cx.string(ensembl);
        obj.set(cx, "maneEnsembl", val)?;
    }
    if let Some(chosen_version) = row.chosen_version {
        let val = cx.string(chosen_version);
        obj.set(cx, "chosenVersion", val)?;
    }
    if let Some(hgvs_c) = row.hgvs_c {
        let val = cx.string(hgvs_c);
        obj.set(cx, "hgvsC", val)?;
    }
    if let Some(error) = row.error {
        let val = problem_to_js(cx, error)?;
        obj.set(cx, "error", val)?;
    }
    if let Some(note) = row.note {
        let said = part(cx, note.more)?;
        let texts = [("code", Some(note.code)), ("message", Some(note.message))];
        texts_to_js(cx, said, texts)?;
        obj.set(cx, "note", said)?;
    }
    if let Some(ProteinPrediction {
        prediction,
        hgvs_p,
        error,
        more,
    }) = row.protein
    {
        let prot = part(cx, more)?;
        protein_to_js(cx, prot, prediction, hgvs_p)?;
        if let Some(problem) = error {
            let val = problem_to_js(cx, problem)?;
            prot.set(cx, "error", val)?;
        }
        obj.set(cx, "protein", prot)?;
    }
    if let Some(consequence) = row.consequence {
        let val = cx.string(consequence);
        obj.set(cx, "consequence", val)?;
    }
    if let Some(so_terms) = row.so_terms {
        let val = string_vec_to_js(cx, so_terms)?;
        obj.set(cx, "soTerms", val)?;
    }
    set_location(cx, &obj, row.location)?;
    Ok(obj)
}

fn set_location<'a, C: Context<'a>>(
    cx: &mut C,
    obj: &Handle<'a, JsObject>,
    location: Option<NameLocation>,
) -> NeonResult<()> {
    if let Some(NameLocation {
        region,
        number,
        total,
        more,
    }) = location
    {
        let loc = part(cx, more)?;
        if let Some(region) = region {
            let js_region = cx.string(region.to_string());
            loc.set(cx, "region", js_region)?;
        }
        if let Some(number) = number {
            let js_number = cx.number(f64::from(number.get()));
            loc.set(cx, "number", js_number)?;
        }
        if let Some(total) = total {
            let js_total = cx.number(f64::from(total.get()));
            loc.set(cx, "total", js_total)?;
        }
        obj.set(cx, "location", loc)?;
    }
    Ok(())
}

pub(crate) fn annotation_result_to_js<'a>(
    cx: &mut Cx<'a>,
    res: AnnotationResult,
) -> JsResult<'a, JsObject> {
    let canonical_idx = res.canonical_index();
    let obj = part(cx, res.more)?;
    set_ok_status(cx, &obj)?;
    let assembly = cx.string(res.assembly);
    let releases: Handle<JsObject> = json_to_js(cx, res.releases)?;
    let input = cx.string(res.input);
    let hgvs_g = cx.string(res.hgvs_g);
    obj.set(cx, "assembly", assembly)?;
    if let Some(canonical_set) = res.canonical_set {
        let val = cx.string(canonical_set);
        obj.set(cx, "canonicalSet", val)?;
    }
    obj.set(cx, "releases", releases)?;
    obj.set(cx, "input", input)?;
    obj.set(cx, "hgvsG", hgvs_g)?;
    if let Some(rows) = res.names {
        let arr = cx.empty_array();
        let mut canonical_obj: Option<Handle<'a, JsObject>> = None;
        for (idx, row) in rows.into_iter().enumerate() {
            let entry = transcript_name_to_js(cx, row)?;
            if canonical_idx == Some(idx) {
                canonical_obj = Some(entry);
            }
            arr.set(cx, idx as u32, entry)?;
        }
        obj.set(cx, "names", arr)?;
        if let Some(canon) = canonical_obj {
            obj.set(cx, "canonical", canon)?;
        }
    }
    if let Some(avail) = res.names_available {
        let val = cx.number(avail as f64);
        obj.set(cx, "namesAvailable", val)?;
    }
    if let Some(missing) = res.genes_without_canonical {
        let val = string_vec_to_js(cx, missing)?;
        obj.set(cx, "genesWithoutCanonical", val)?;
    }
    if let Some(hit) = res.clinvar {
        let val = clinvar_to_js(cx, hit)?;
        obj.set(cx, "clinvar", val)?;
    }
    if let Some(gnomad) = res.gnomad {
        let gnomad = gnomad_to_js(cx, *gnomad)?;
        obj.set(cx, "gnomad", gnomad)?;
    }
    same_number_to_js(cx, obj, res.same_number_on_other_build)?;
    Ok(obj)
}

fn same_number_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    obj: Handle<'a, JsObject>,
    there: Option<Box<SameNumber>>,
) -> NeonResult<()> {
    let Some(there) = there else { return Ok(()) };
    let place = part(cx, there.more)?;
    let texts = [
        ("assembly", Some(there.assembly)),
        ("hgvsG", Some(there.hgvs_g)),
        ("gene", there.gene),
        ("hgvsC", there.hgvs_c),
        ("message", Some(there.message)),
    ];
    texts_to_js(cx, place, texts)?;
    obj.set(cx, "sameNumberOnOtherBuild", place)?;
    Ok(())
}

fn texts_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    obj: Handle<'a, JsObject>,
    texts: impl IntoIterator<Item = (&'static str, Option<String>)>,
) -> NeonResult<()> {
    for (name, text) in texts {
        if let Some(text) = text {
            let text = cx.string(text);
            obj.set(cx, name, text)?;
        }
    }
    Ok(())
}

fn flags_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    obj: Handle<'a, JsObject>,
    flags: &[(&str, Option<bool>)],
) -> NeonResult<()> {
    for (name, flag) in flags {
        if let Some(flag) = flag {
            let flag = cx.boolean(*flag);
            obj.set(cx, *name, flag)?;
        }
    }
    Ok(())
}

fn dna_change_to_js<'a, C: Context<'a>>(cx: &mut C, change: DnaChange) -> JsResult<'a, JsObject> {
    let obj = part(cx, change.more)?;
    let numbers = [
        ("basesChanged", Some(f64::from(change.bases_changed))),
        ("basesInReference", change.bases_in_reference.map(f64::from)),
    ];
    numbers_to_js(cx, obj, &numbers)?;
    flags_to_js(cx, obj, &[("canonical", Some(change.canonical))])?;
    let texts = [
        ("transcript", Some(change.transcript)),
        ("hgvsC", Some(change.hgvs_c)),
        ("hgvsP", Some(change.hgvs_p)),
        ("hgvsG", change.hgvs_g),
        ("hgvsGOnY", change.hgvs_g_on_y),
    ];
    texts_to_js(cx, obj, texts)?;
    if let Some(clinvar) = change.clinvar {
        let clinvar = clinvar_to_js(cx, clinvar)?;
        obj.set(cx, "clinvar", clinvar)?;
    }
    if let Some(error) = change.error {
        let error = problem_to_js(cx, error)?;
        obj.set(cx, "error", error)?;
    }
    Ok(obj)
}

/// Set the other variants that ClinVar lists under a name, if there are any.
fn also_listed_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    obj: Handle<'a, JsObject>,
    others: Option<Vec<AlsoListed>>,
) -> NeonResult<()> {
    let Some(others) = others else {
        return Ok(());
    };
    let others = list_to_js(cx, others, |cx, other| {
        let item = part(cx, other.more)?;
        let texts = [
            ("name", Some(other.name)),
            ("variant", Some(other.variant)),
            ("protein", other.protein),
        ];
        texts_to_js(cx, item, texts)?;
        if let Some(clinvar) = other.clinvar {
            let clinvar = clinvar_to_js(cx, clinvar)?;
            item.set(cx, "clinvar", clinvar)?;
        }
        Ok(item)
    })?;
    obj.set(cx, "alsoListed", others)?;
    Ok(())
}

/// What is said about all the candidates of a name, or of one of its meanings.
struct About {
    gene: Option<String>,
    fits_canonical: Option<bool>,
    canonical_has: Option<CanonicalHas>,
    older_count: Option<Vec<OlderCount>>,
    also_listed: Option<Vec<AlsoListed>>,
    changes: Option<Vec<DnaChange>>,
}

fn about_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    obj: Handle<'a, JsObject>,
    about: About,
) -> NeonResult<()> {
    texts_to_js(cx, obj, [("gene", about.gene)])?;
    flags_to_js(cx, obj, &[("fitsCanonical", about.fits_canonical)])?;
    if let Some(has) = about.canonical_has {
        let there = part(cx, has.more)?;
        let texts = [
            ("transcript", Some(has.transcript)),
            ("aminoAcid", has.amino_acid),
        ];
        texts_to_js(cx, there, texts)?;
        obj.set(cx, "canonicalHas", there)?;
    }
    if let Some(counts) = about.older_count {
        let counts = list_to_js(cx, counts, |cx, count| {
            let item = part(cx, count.more)?;
            numbers_to_js(cx, item, &[("leftOut", Some(f64::from(count.left_out)))])?;
            texts_to_js(cx, item, [("variant", Some(count.variant))])?;
            if let Some(clinvar) = count.clinvar {
                let clinvar = clinvar_to_js(cx, clinvar)?;
                item.set(cx, "clinvar", clinvar)?;
            }
            Ok(item)
        })?;
        obj.set(cx, "olderCount", counts)?;
    }
    also_listed_to_js(cx, obj, about.also_listed)?;
    if let Some(changes) = about.changes {
        let changes = list_to_js(cx, changes, dna_change_to_js)?;
        obj.set(cx, "changes", changes)?;
    }
    Ok(())
}

fn reading_to_js<'a, C: Context<'a>>(cx: &mut C, reading: Reading) -> JsResult<'a, JsObject> {
    let obj = part(cx, reading.more)?;
    let texts = [
        ("means", Some(reading.means)),
        ("variant", Some(reading.variant)),
        ("clinvarLists", reading.clinvar_lists),
    ];
    texts_to_js(cx, obj, texts)?;
    numbers_to_js(cx, obj, &[("leftOut", reading.left_out.map(f64::from))])?;
    let about = About {
        gene: reading.gene,
        fits_canonical: reading.fits_canonical,
        canonical_has: reading.canonical_has,
        older_count: reading.older_count,
        also_listed: reading.also_listed,
        changes: Some(reading.changes),
    };
    about_to_js(cx, obj, about)?;
    Ok(obj)
}

fn read_as_to_js<'a, C: Context<'a>>(cx: &mut C, read: ReadAs) -> JsResult<'a, JsObject> {
    let obj = part(cx, read.more)?;
    let texts = [
        ("name", Some(read.name)),
        ("assembly", Some(read.assembly)),
        ("assemblyFrom", Some(read.assembly_from)),
        ("proteinAgreesOn", read.protein_agrees_on),
        ("alsoFits", read.also_fits),
        ("oldName", read.old_name),
        ("byTodaysNumbers", read.by_todays_numbers),
    ];
    texts_to_js(cx, obj, texts)?;
    let flags = [
        (
            "choseDefaultTranscript",
            Some(read.chose_default_transcript),
        ),
        ("proteinAgrees", read.protein_agrees),
        ("rsidAgrees", read.rsid_agrees),
    ];
    flags_to_js(cx, obj, &flags)?;
    for (name, texts) in [("notCompared", read.not_compared), ("said", read.said)] {
        if let Some(texts) = texts {
            let texts = string_vec_to_js(cx, texts)?;
            obj.set(cx, name, texts)?;
        }
    }
    also_listed_to_js(cx, obj, read.also_listed)?;
    Ok(obj)
}

pub(crate) fn search_result_to_js<'a>(
    cx: &mut Cx<'a>,
    res: SearchResult,
) -> JsResult<'a, JsObject> {
    let kind = res.kind().to_string();
    let obj = part(cx, res.more)?;
    set_ok_status(cx, &obj)?;
    let texts = [
        ("kind", Some(kind)),
        ("assembly", Some(res.assembly)),
        ("canonicalSet", res.canonical_set),
        ("input", Some(res.input)),
        ("hgvsG", res.hgvs_g),
    ];
    texts_to_js(cx, obj, texts)?;
    let releases: Handle<JsObject> = json_to_js(cx, res.releases)?;
    obj.set(cx, "releases", releases)?;
    let about = About {
        gene: res.gene,
        fits_canonical: res.fits_canonical,
        canonical_has: res.canonical_has.map(|has| *has),
        older_count: res.older_count,
        also_listed: res.also_listed,
        changes: res.changes,
    };
    about_to_js(cx, obj, about)?;
    if let Some(readings) = res.readings {
        let readings = list_to_js(cx, readings, reading_to_js)?;
        obj.set(cx, "readings", readings)?;
    }
    if let Some(read) = res.read_as {
        let read = read_as_to_js(cx, *read)?;
        obj.set(cx, "readAs", read)?;
    }
    if let Some(names) = res.names {
        let names = list_to_js(cx, names, transcript_name_to_js)?;
        obj.set(cx, "names", names)?;
    }
    let available = res.names_available.map(|count| count as f64);
    numbers_to_js(cx, obj, &[("namesAvailable", available)])?;
    if let Some(genes) = res.genes_without_canonical {
        let genes = string_vec_to_js(cx, genes)?;
        obj.set(cx, "genesWithoutCanonical", genes)?;
    }
    if let Some(clinvar) = res.clinvar {
        let clinvar = clinvar_to_js(cx, clinvar)?;
        obj.set(cx, "clinvar", clinvar)?;
    }
    same_number_to_js(cx, obj, res.same_number_on_other_build)?;
    Ok(obj)
}
