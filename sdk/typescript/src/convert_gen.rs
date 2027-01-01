// Generated from schemas/*.json. Do not edit.
fn problem_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::Problem)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.code);
    obj.set(cx, "code", value)?;
    let value = cx.string(v.message);
    obj.set(cx, "message", value)?;
    if let Some(x) = v.details {
        let value = json_to_js::<_, JsValue>(cx, x)?;
        obj.set(cx, "details", value)?;
    }
    if let Some(x) = v.request_id {
        let value = cx.string(x);
        obj.set(cx, "requestId", value)?;
    }
    if let Some(x) = v.docs_url {
        let value = cx.string(x);
        obj.set(cx, "docsUrl", value)?;
    }
    Ok(obj)
}

fn service_limits_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ServiceLimits)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.max_batch_size.get() as f64);
    obj.set(cx, "maxBatchSize", value)?;
    let value = cx.number(v.max_hgvs_len.get() as f64);
    obj.set(cx, "maxHgvsLen", value)?;
    let value = cx.number(v.max_indel_span.get() as f64);
    obj.set(cx, "maxIndelSpan", value)?;
    let value = cx.number(v.max_literal_insert_len.get() as f64);
    obj.set(cx, "maxLiteralInsertLen", value)?;
    let value = cx.number(v.max_body_bytes.get() as f64);
    obj.set(cx, "maxBodyBytes", value)?;
    if let Some(x) = v.max_transcripts {
        let value = cx.number(x.get() as f64);
        obj.set(cx, "maxTranscripts", value)?;
    }
    Ok(obj)
}

fn assembly_info_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::AssemblyInfo)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.name);
    obj.set(cx, "name", value)?;
    let value = string_vec_to_js(cx, v.sources)?;
    obj.set(cx, "sources", value)?;
    let value = string_vec_to_js(cx, v.fields)?;
    obj.set(cx, "fields", value)?;
    let value = json_to_js::<_, JsValue>(cx, v.releases)?;
    obj.set(cx, "releases", value)?;
    let value = string_vec_to_js(cx, v.catalogs)?;
    obj.set(cx, "catalogs", value)?;
    let value = cx.boolean(v.transcript_ranking);
    obj.set(cx, "transcriptRanking", value)?;
    Ok(obj)
}

pub(crate) fn service_info_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ServiceInfo)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.version);
    obj.set(cx, "version", value)?;
    let value = list_to_js(cx, v.assemblies, assembly_info_to_js)?;
    obj.set(cx, "assemblies", value)?;
    let value = string_vec_to_js(cx, v.transports)?;
    obj.set(cx, "transports", value)?;
    let value = service_limits_to_js(cx, v.limits)?;
    obj.set(cx, "limits", value)?;
    if let Some(x) = v.fields {
        let value = json_to_js::<_, JsValue>(cx, x)?;
        obj.set(cx, "fields", value)?;
    }
    Ok(obj)
}

pub(crate) fn parse_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ParseResult)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    set_ok_status(cx, &obj)?;
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    let value = cx.string(v.syntax);
    obj.set(cx, "syntax", value)?;
    let value = cx.string(v.hgvs);
    obj.set(cx, "hgvs", value)?;
    if let Some(x) = v.accession {
        let value = cx.string(x);
        obj.set(cx, "accession", value)?;
    }
    let value = cx.string(v.molecule);
    obj.set(cx, "molecule", value)?;
    if let Some(x) = v.location {
        let value = json_to_js::<_, JsValue>(cx, x)?;
        obj.set(cx, "location", value)?;
    }
    let value = json_to_js::<_, JsValue>(cx, v.edit)?;
    obj.set(cx, "edit", value)?;
    let value = cx.boolean(v.predicted);
    obj.set(cx, "predicted", value)?;
    Ok(obj)
}

pub(crate) fn validation_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ValidationResult)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    set_ok_status(cx, &obj)?;
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    let value = cx.boolean(v.valid);
    obj.set(cx, "valid", value)?;
    let value = cx.boolean(v.syntax_ok);
    obj.set(cx, "syntaxOk", value)?;
    let value = reference(cx, v.reference_ok);
    obj.set(cx, "referenceOk", value)?;
    let value = list_to_js(cx, v.issues, validation_issue_to_js)?;
    obj.set(cx, "issues", value)?;
    if let Some(x) = v.expected_ref {
        let value = cx.string(x);
        obj.set(cx, "expectedRef", value)?;
    }
    if let Some(x) = v.observed_ref {
        let value = cx.string(x);
        obj.set(cx, "observedRef", value)?;
    }
    if let Some(x) = v.matching_assembly {
        let value = cx.string(x);
        obj.set(cx, "matchingAssembly", value)?;
    }
    if let Some(x) = v.matching_name {
        let value = cx.string(x);
        obj.set(cx, "matchingName", value)?;
    }
    if let Some(x) = v.read_as {
        let value = read_as_to_js(cx, *x)?;
        obj.set(cx, "readAs", value)?;
    }
    Ok(obj)
}

fn allele_key_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::AlleleKey)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.chrom);
    obj.set(cx, "chrom", value)?;
    let value = cx.number(v.pos as f64);
    obj.set(cx, "pos", value)?;
    let value = cx.string(v.reference);
    obj.set(cx, "ref", value)?;
    let value = cx.string(v.alt);
    obj.set(cx, "alt", value)?;
    Ok(obj)
}

pub(crate) fn normalize_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::NormalizeResult)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    set_ok_status(cx, &obj)?;
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    let value = cx.string(v.hgvs_g);
    obj.set(cx, "hgvsG", value)?;
    let value = cx.string(v.shift.to_string());
    obj.set(cx, "shift", value)?;
    let value = allele_key_to_js(cx, v.allele_key)?;
    obj.set(cx, "alleleKey", value)?;
    let value = cx.string(v.edit_kind.to_string());
    obj.set(cx, "editKind", value)?;
    let value = cx.number(v.moved_by as f64);
    obj.set(cx, "movedBy", value)?;
    let value = cx.number(v.left_bound as f64);
    obj.set(cx, "leftBound", value)?;
    let value = cx.number(v.right_bound as f64);
    obj.set(cx, "rightBound", value)?;
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    if let Some(x) = v.read_as {
        let value = read_as_to_js(cx, *x)?;
        obj.set(cx, "readAs", value)?;
    }
    Ok(obj)
}

pub(crate) fn g_to_c_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::GToCResult)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.transcript);
    obj.set(cx, "transcript", value)?;
    let value = cx.string(v.catalog);
    obj.set(cx, "catalog", value)?;
    let value = cx.string(v.gene);
    obj.set(cx, "gene", value)?;
    let value = cx.string(v.strand.to_string());
    obj.set(cx, "strand", value)?;
    let value = cx.boolean(v.canonical);
    obj.set(cx, "canonical", value)?;
    if let Some(x) = v.label {
        let value = cx.string(x);
        obj.set(cx, "label", value)?;
    }
    if let Some(x) = v.mane_ensembl {
        let value = cx.string(x);
        obj.set(cx, "maneEnsembl", value)?;
    }
    if let Some(x) = v.chosen_version {
        let value = cx.string(x);
        obj.set(cx, "chosenVersion", value)?;
    }
    let value = cx.string(v.hgvs_c);
    obj.set(cx, "hgvsC", value)?;
    if let Some(x) = v.location {
        let value = name_location_to_js(cx, x)?;
        obj.set(cx, "location", value)?;
    }
    set_ok_status(cx, &obj)?;
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    let value = json_to_js::<_, JsValue>(cx, v.releases)?;
    obj.set(cx, "releases", value)?;
    let value = cx.string(v.hgvs_g);
    obj.set(cx, "hgvsG", value)?;
    if let Some(x) = v.canonical_set {
        let value = cx.string(x);
        obj.set(cx, "canonicalSet", value)?;
    }
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    if let Some(x) = v.from_splice_site {
        let value = cx.number(x as f64);
        obj.set(cx, "fromSpliceSite", value)?;
    }
    if let Some(x) = v.gene_today {
        let value = cx.string(x);
        obj.set(cx, "geneToday", value)?;
    }
    if let Some(x) = v.read_as {
        let value = read_as_to_js(cx, *x)?;
        obj.set(cx, "readAs", value)?;
    }
    Ok(obj)
}

pub(crate) fn c_to_g_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::CToGResult)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    set_ok_status(cx, &obj)?;
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    let value = json_to_js::<_, JsValue>(cx, v.releases)?;
    obj.set(cx, "releases", value)?;
    let value = cx.string(v.hgvs_g);
    obj.set(cx, "hgvsG", value)?;
    let value = allele_key_to_js(cx, v.allele_key)?;
    obj.set(cx, "alleleKey", value)?;
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    if let Some(x) = v.read_as {
        let value = read_as_to_js(cx, *x)?;
        obj.set(cx, "readAs", value)?;
    }
    Ok(obj)
}

pub(crate) fn c_to_p_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ProteinProjectionResult)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    set_ok_status(cx, &obj)?;
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    let value = json_to_js::<_, JsValue>(cx, v.releases)?;
    obj.set(cx, "releases", value)?;
    let value = cx.string(v.transcript);
    obj.set(cx, "transcript", value)?;
    let value = projected_protein_to_js(cx, v.protein)?;
    obj.set(cx, "protein", value)?;
    let value = cx.string(v.consequence);
    obj.set(cx, "consequence", value)?;
    let value = string_vec_to_js(cx, v.so_terms)?;
    obj.set(cx, "soTerms", value)?;
    if let Some(x) = v.codon {
        let value = cx.number(x.get() as f64);
        obj.set(cx, "codon", value)?;
    }
    if let Some(x) = v.location {
        let value = name_location_to_js(cx, x)?;
        obj.set(cx, "location", value)?;
    }
    if let Some(x) = v.read_as {
        let value = read_as_to_js(cx, *x)?;
        obj.set(cx, "readAs", value)?;
    }
    Ok(obj)
}

fn projected_protein_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ProjectedProtein)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.prediction.to_string());
    obj.set(cx, "prediction", value)?;
    if let Some(x) = v.hgvs_p {
        let value = cx.string(x);
        obj.set(cx, "hgvsP", value)?;
    }
    Ok(obj)
}

fn protein_prediction_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ProteinPrediction)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.prediction.to_string());
    obj.set(cx, "prediction", value)?;
    if let Some(x) = v.hgvs_p {
        let value = cx.string(x);
        obj.set(cx, "hgvsP", value)?;
    }
    if let Some(x) = v.error {
        let value = problem_to_js(cx, x)?;
        obj.set(cx, "error", value)?;
    }
    Ok(obj)
}

fn name_location_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::NameLocation)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    if let Some(x) = v.region {
        let value = cx.string(x.to_string());
        obj.set(cx, "region", value)?;
    }
    if let Some(x) = v.number {
        let value = cx.number(x.get() as f64);
        obj.set(cx, "number", value)?;
    }
    if let Some(x) = v.total {
        let value = cx.number(x.get() as f64);
        obj.set(cx, "total", value)?;
    }
    Ok(obj)
}

fn name_note_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::NameNote)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.code);
    obj.set(cx, "code", value)?;
    let value = cx.string(v.message);
    obj.set(cx, "message", value)?;
    Ok(obj)
}

fn transcript_name_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::TranscriptName)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.transcript);
    obj.set(cx, "transcript", value)?;
    if let Some(x) = v.catalog {
        let value = cx.string(x);
        obj.set(cx, "catalog", value)?;
    }
    let value = cx.string(v.gene);
    obj.set(cx, "gene", value)?;
    if let Some(x) = v.strand {
        let value = cx.string(x.to_string());
        obj.set(cx, "strand", value)?;
    }
    let value = cx.boolean(v.canonical);
    obj.set(cx, "canonical", value)?;
    if let Some(x) = v.label {
        let value = cx.string(x);
        obj.set(cx, "label", value)?;
    }
    if let Some(x) = v.mane_ensembl {
        let value = cx.string(x);
        obj.set(cx, "maneEnsembl", value)?;
    }
    if let Some(x) = v.chosen_version {
        let value = cx.string(x);
        obj.set(cx, "chosenVersion", value)?;
    }
    if let Some(x) = v.hgvs_c {
        let value = cx.string(x);
        obj.set(cx, "hgvsC", value)?;
    }
    if let Some(x) = v.error {
        let value = problem_to_js(cx, x)?;
        obj.set(cx, "error", value)?;
    }
    if let Some(x) = v.note {
        let value = name_note_to_js(cx, x)?;
        obj.set(cx, "note", value)?;
    }
    if let Some(x) = v.protein {
        let value = protein_prediction_to_js(cx, x)?;
        obj.set(cx, "protein", value)?;
    }
    if let Some(x) = v.consequence {
        let value = cx.string(x);
        obj.set(cx, "consequence", value)?;
    }
    if let Some(x) = v.so_terms {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "soTerms", value)?;
    }
    if let Some(x) = v.location {
        let value = name_location_to_js(cx, x)?;
        obj.set(cx, "location", value)?;
    }
    if let Some(x) = v.from_splice_site {
        let value = cx.number(x as f64);
        obj.set(cx, "fromSpliceSite", value)?;
    }
    if let Some(x) = v.gene_today {
        let value = cx.string(x);
        obj.set(cx, "geneToday", value)?;
    }
    Ok(obj)
}

fn clin_var_classification_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ClinVarClassification)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.kind);
    obj.set(cx, "kind", value)?;
    let value: Handle<JsValue> = match v.text {
        Some(item) => cx.string(item).upcast(),
        None => cx.null().upcast(),
    };
    obj.set(cx, "text", value)?;
    if let Some(x) = v.review_status {
        let value = cx.string(x);
        obj.set(cx, "reviewStatus", value)?;
    }
    if let Some(x) = v.assertion_type {
        let value = cx.string(x);
        obj.set(cx, "assertionType", value)?;
    }
    if let Some(x) = v.clinical_significance {
        let value = cx.string(x);
        obj.set(cx, "clinicalSignificance", value)?;
    }
    if let Some(x) = v.statements {
        let value = list_to_js(cx, x, clin_var_statement_to_js)?;
        obj.set(cx, "statements", value)?;
    }
    Ok(obj)
}

fn clin_var_statement_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ClinVarStatement)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value: Handle<JsValue> = match v.text {
        Some(item) => cx.string(item).upcast(),
        None => cx.null().upcast(),
    };
    obj.set(cx, "text", value)?;
    if let Some(x) = v.assertion_type {
        let value = cx.string(x);
        obj.set(cx, "assertionType", value)?;
    }
    if let Some(x) = v.clinical_significance {
        let value = cx.string(x);
        obj.set(cx, "clinicalSignificance", value)?;
    }
    let value = cx.number(v.submissions as f64);
    obj.set(cx, "submissions", value)?;
    Ok(obj)
}

fn clin_var_condition_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ClinVarCondition)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.accession);
    obj.set(cx, "accession", value)?;
    let value = string_vec_to_js(cx, v.kinds)?;
    obj.set(cx, "kinds", value)?;
    let value = string_vec_to_js(cx, v.names)?;
    obj.set(cx, "names", value)?;
    Ok(obj)
}

fn clin_var_submission_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ClinVarSubmission)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value: Handle<JsValue> = match v.submitter {
        Some(item) => cx.string(item).upcast(),
        None => cx.null().upcast(),
    };
    obj.set(cx, "submitter", value)?;
    let value = list_to_js(cx, v.classifications, clin_var_classification_to_js)?;
    obj.set(cx, "classifications", value)?;
    let value = string_vec_to_js(cx, v.origins)?;
    obj.set(cx, "origins", value)?;
    let value: Handle<JsValue> = match v.conditions {
        Some(item) => string_vec_to_js(cx, item)?.upcast(),
        None => cx.null().upcast(),
    };
    obj.set(cx, "conditions", value)?;
    Ok(obj)
}

fn somatic_only_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::SomaticOnly)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.count as f64);
    obj.set(cx, "count", value)?;
    let value = cx.number(v.total as f64);
    obj.set(cx, "total", value)?;
    let value = cx.string(v.message);
    obj.set(cx, "message", value)?;
    Ok(obj)
}

fn clin_var_record_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ClinVarRecord)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.variant_id.get() as f64);
    obj.set(cx, "variantId", value)?;
    if let Some(x) = v.classifications {
        let value = list_to_js(cx, x, clin_var_classification_to_js)?;
        obj.set(cx, "classifications", value)?;
    }
    if let Some(x) = v.conditions {
        let value = list_to_js(cx, x, clin_var_condition_to_js)?;
        obj.set(cx, "conditions", value)?;
    }
    if let Some(x) = v.submissions {
        let value = list_to_js(cx, x, clin_var_submission_to_js)?;
        obj.set(cx, "submissions", value)?;
    }
    if let Some(x) = v.submission_count {
        let value = cx.number(x as f64);
        obj.set(cx, "submissionCount", value)?;
    }
    if let Some(x) = v.somatic_only {
        let value = somatic_only_to_js(cx, x)?;
        obj.set(cx, "somaticOnly", value)?;
    }
    Ok(obj)
}

fn clin_var_partner_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ClinVarPartner)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.variant_id.get() as f64);
    obj.set(cx, "variantId", value)?;
    let value = cx.string(v.name);
    obj.set(cx, "name", value)?;
    if let Some(x) = v.variant {
        let value = cx.string(x);
        obj.set(cx, "variant", value)?;
    }
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    Ok(obj)
}

fn clin_var_combination_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ClinVarCombination)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.variant_id.get() as f64);
    obj.set(cx, "variantId", value)?;
    let value = list_to_js(cx, v.with, clin_var_partner_to_js)?;
    obj.set(cx, "with", value)?;
    Ok(obj)
}

fn only_together_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::OnlyTogether)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.variant_id.get() as f64);
    obj.set(cx, "variantId", value)?;
    let value = list_to_js(cx, v.combinations, clin_var_combination_to_js)?;
    obj.set(cx, "combinations", value)?;
    Ok(obj)
}

fn as_haplotype_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::AsHaplotype)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.variant_id.get() as f64);
    obj.set(cx, "variantId", value)?;
    let value = cx.string(v.name);
    obj.set(cx, "name", value)?;
    if let Some(x) = v.classified_for {
        let value = cx.string(x);
        obj.set(cx, "classifiedFor", value)?;
    }
    Ok(obj)
}

fn listed_by_name_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ListedByName)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.variant_id.get() as f64);
    obj.set(cx, "variantId", value)?;
    let value = cx.string(v.name);
    obj.set(cx, "name", value)?;
    if let Some(x) = v.change {
        let value = cx.string(x);
        obj.set(cx, "change", value)?;
    }
    if let Some(x) = v.place {
        let value = cx.string(x);
        obj.set(cx, "place", value)?;
    }
    if let Some(x) = v.bases {
        let value = cx.number(x as f64);
        obj.set(cx, "bases", value)?;
    }
    Ok(obj)
}

fn at_place_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::AtPlace)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.message);
    obj.set(cx, "message", value)?;
    let value = cx.string(v.address);
    obj.set(cx, "address", value)?;
    if let Some(x) = v.hgvs_c {
        let value = cx.string(x);
        obj.set(cx, "hgvsC", value)?;
    }
    Ok(obj)
}

fn gnomad_group_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::GnomadGroup)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.group);
    obj.set(cx, "group", value)?;
    let value: Handle<JsValue> = match v.frequency {
        Some(item) => cx.number(item).upcast(),
        None => cx.null().upcast(),
    };
    obj.set(cx, "frequency", value)?;
    let value: Handle<JsValue> = match v.homozygotes {
        Some(item) => cx.number(item as f64).upcast(),
        None => cx.null().upcast(),
    };
    obj.set(cx, "homozygotes", value)?;
    let value = cx.number(v.allele_count as f64);
    obj.set(cx, "alleleCount", value)?;
    let value = cx.number(v.allele_number as f64);
    obj.set(cx, "alleleNumber", value)?;
    if let Some(x) = v.hemizygotes {
        let value = cx.number(x as f64);
        obj.set(cx, "hemizygotes", value)?;
    }
    Ok(obj)
}

fn gnomad_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::Gnomad)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.status.to_string());
    obj.set(cx, "status", value)?;
    if let Some(x) = v.reason {
        let value = cx.string(x);
        obj.set(cx, "reason", value)?;
    }
    if let Some(x) = v.allele_count {
        let value = cx.number(x as f64);
        obj.set(cx, "alleleCount", value)?;
    }
    if let Some(x) = v.allele_number {
        let value = cx.number(x as f64);
        obj.set(cx, "alleleNumber", value)?;
    }
    if let Some(x) = v.frequency {
        let value = cx.number(x);
        obj.set(cx, "frequency", value)?;
    }
    if let Some(x) = v.homozygotes {
        let value = cx.number(x as f64);
        obj.set(cx, "homozygotes", value)?;
    }
    if let Some(x) = v.hemizygotes {
        let value = cx.number(x as f64);
        obj.set(cx, "hemizygotes", value)?;
    }
    if let Some(x) = v.highest {
        let value: Handle<JsValue> = match x {
            Some(item) => gnomad_group_to_js(cx, item)?.upcast(),
            None => cx.null().upcast(),
        };
        obj.set(cx, "highest", value)?;
    }
    if let Some(x) = v.groups {
        let value = list_to_js(cx, x, gnomad_group_to_js)?;
        obj.set(cx, "groups", value)?;
    }
    if let Some(x) = v.warnings {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "warnings", value)?;
    }
    Ok(obj)
}

fn same_number_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::SameNumber)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    let value = cx.string(v.hgvs_g);
    obj.set(cx, "hgvsG", value)?;
    if let Some(x) = v.gene {
        let value = cx.string(x);
        obj.set(cx, "gene", value)?;
    }
    if let Some(x) = v.hgvs_c {
        let value = cx.string(x);
        obj.set(cx, "hgvsC", value)?;
    }
    let value = cx.string(v.message);
    obj.set(cx, "message", value)?;
    Ok(obj)
}

fn open_with_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::OpenWith)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    if let Some(x) = v.fields {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "fields", value)?;
    }
    if let Some(x) = v.transcripts {
        let value = cx.string(x);
        obj.set(cx, "transcripts", value)?;
    }
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    Ok(obj)
}

fn summary_line_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::SummaryLine)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.about);
    obj.set(cx, "about", value)?;
    let value = cx.string(v.finding);
    obj.set(cx, "finding", value)?;
    if let Some(x) = v.warnings {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "warnings", value)?;
    }
    if let Some(x) = v.rest {
        let value = cx.string(x);
        obj.set(cx, "rest", value)?;
    }
    if let Some(x) = v.source {
        let value = cx.string(x);
        obj.set(cx, "source", value)?;
    }
    if let Some(x) = v.status {
        let value = cx.string(x);
        obj.set(cx, "status", value)?;
    }
    if let Some(x) = v.open {
        let value = open_with_to_js(cx, x)?;
        obj.set(cx, "open", value)?;
    }
    if let Some(x) = v.other_genes {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "otherGenes", value)?;
    }
    if let Some(x) = v.other_build {
        let value = cx.string(x);
        obj.set(cx, "otherBuild", value)?;
    }
    Ok(obj)
}

fn not_held_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::NotHeld)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.about);
    obj.set(cx, "about", value)?;
    let value = cx.string(v.finding);
    obj.set(cx, "finding", value)?;
    Ok(obj)
}

pub(crate) fn annotation_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::AnnotationResult)
    -> JsResult<'a, JsObject> {
    let canonical = v.canonical_index();
    let obj = part(cx, v.more)?;
    set_ok_status(cx, &obj)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    if let Some(x) = v.canonical_set {
        let value = cx.string(x);
        obj.set(cx, "canonicalSet", value)?;
    }
    let value = json_to_js::<_, JsValue>(cx, v.releases)?;
    obj.set(cx, "releases", value)?;
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    let value = cx.string(v.hgvs_g);
    obj.set(cx, "hgvsG", value)?;
    if let Some(x) = v.names {
        set_names(cx, obj, x, canonical)?;
    }
    if let Some(x) = v.names_available {
        let value = cx.number(x as f64);
        obj.set(cx, "namesAvailable", value)?;
    }
    if let Some(x) = v.genes_without_canonical {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "genesWithoutCanonical", value)?;
    }
    if let Some(x) = v.clinvar {
        let value = clin_var_to_js(cx, x)?;
        obj.set(cx, "clinvar", value)?;
    }
    if let Some(x) = v.gnomad {
        let value = gnomad_to_js(cx, *x)?;
        obj.set(cx, "gnomad", value)?;
    }
    if let Some(x) = v.same_number_on_other_build {
        let value = same_number_to_js(cx, *x)?;
        obj.set(cx, "sameNumberOnOtherBuild", value)?;
    }
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    if let Some(x) = v.not_held {
        let value = list_to_js(cx, x, not_held_to_js)?;
        obj.set(cx, "notHeld", value)?;
    }
    if let Some(x) = v.nothing_found {
        let value = list_to_js(cx, x, summary_line_to_js)?;
        obj.set(cx, "nothingFound", value)?;
    }
    if let Some(x) = v.read_as {
        let value = read_as_to_js(cx, *x)?;
        obj.set(cx, "readAs", value)?;
    }
    if let Some(x) = v.summary {
        let value = list_to_js(cx, x, summary_line_to_js)?;
        obj.set(cx, "summary", value)?;
    }
    Ok(obj)
}

fn numbered_variant_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::NumberedVariant)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    if let Some(x) = v.variant_id {
        let value = cx.number(x.get() as f64);
        obj.set(cx, "variantId", value)?;
    }
    if let Some(x) = v.gene {
        let value = cx.string(x);
        obj.set(cx, "gene", value)?;
    }
    if let Some(x) = v.hgvs_g {
        let value = cx.string(x);
        obj.set(cx, "hgvsG", value)?;
    }
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    if let Some(x) = v.address_on_y {
        let value = cx.string(x);
        obj.set(cx, "addressOnY", value)?;
    }
    if let Some(x) = v.hgvs_g_on_y {
        let value = cx.string(x);
        obj.set(cx, "hgvsGOnY", value)?;
    }
    if let Some(x) = v.hgvs_c {
        let value = cx.string(x);
        obj.set(cx, "hgvsC", value)?;
    }
    if let Some(x) = v.hgvs_p {
        let value = cx.string(x);
        obj.set(cx, "hgvsP", value)?;
    }
    if let Some(x) = v.clinvar_name {
        let value = cx.string(x);
        obj.set(cx, "clinvarName", value)?;
    }
    if let Some(x) = v.only_on {
        let value = cx.string(x);
        obj.set(cx, "onlyOn", value)?;
    }
    if let Some(x) = v.clinvar {
        let value = clin_var_to_js(cx, x)?;
        obj.set(cx, "clinvar", value)?;
    }
    Ok(obj)
}

fn dna_change_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::DnaChange)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.bases_changed as f64);
    obj.set(cx, "basesChanged", value)?;
    if let Some(x) = v.bases_in_reference {
        let value = cx.number(x as f64);
        obj.set(cx, "basesInReference", value)?;
    }
    let value = cx.boolean(v.canonical);
    obj.set(cx, "canonical", value)?;
    let value = cx.string(v.transcript);
    obj.set(cx, "transcript", value)?;
    let value = cx.string(v.hgvs_c);
    obj.set(cx, "hgvsC", value)?;
    let value = cx.string(v.hgvs_p);
    obj.set(cx, "hgvsP", value)?;
    if let Some(x) = v.hgvs_g {
        let value = cx.string(x);
        obj.set(cx, "hgvsG", value)?;
    }
    if let Some(x) = v.hgvs_g_on_y {
        let value = cx.string(x);
        obj.set(cx, "hgvsGOnY", value)?;
    }
    if let Some(x) = v.clinvar {
        let value = clin_var_to_js(cx, x)?;
        obj.set(cx, "clinvar", value)?;
    }
    if let Some(x) = v.error {
        let value = problem_to_js(cx, x)?;
        obj.set(cx, "error", value)?;
    }
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    if let Some(x) = v.address_on_y {
        let value = cx.string(x);
        obj.set(cx, "addressOnY", value)?;
    }
    if let Some(x) = v.from_splice_site {
        let value = cx.number(x as f64);
        obj.set(cx, "fromSpliceSite", value)?;
    }
    Ok(obj)
}

fn canonical_has_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::CanonicalHas)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.transcript);
    obj.set(cx, "transcript", value)?;
    if let Some(x) = v.amino_acid {
        let value = cx.string(x);
        obj.set(cx, "aminoAcid", value)?;
    }
    Ok(obj)
}

fn older_count_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::OlderCount)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.left_out as f64);
    obj.set(cx, "leftOut", value)?;
    let value = cx.string(v.variant);
    obj.set(cx, "variant", value)?;
    if let Some(x) = v.clinvar {
        let value = clin_var_to_js(cx, x)?;
        obj.set(cx, "clinvar", value)?;
    }
    Ok(obj)
}

fn also_listed_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::AlsoListed)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.name);
    obj.set(cx, "name", value)?;
    let value = cx.string(v.variant);
    obj.set(cx, "variant", value)?;
    if let Some(x) = v.protein {
        let value = cx.string(x);
        obj.set(cx, "protein", value)?;
    }
    if let Some(x) = v.clinvar {
        let value = clin_var_to_js(cx, x)?;
        obj.set(cx, "clinvar", value)?;
    }
    Ok(obj)
}

fn reading_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::Reading)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.means);
    obj.set(cx, "means", value)?;
    let value = cx.string(v.variant);
    obj.set(cx, "variant", value)?;
    if let Some(x) = v.clinvar_lists {
        let value = cx.string(x);
        obj.set(cx, "clinvarLists", value)?;
    }
    if let Some(x) = v.left_out {
        let value = cx.number(x as f64);
        obj.set(cx, "leftOut", value)?;
    }
    if let Some(x) = v.gene {
        let value = cx.string(x);
        obj.set(cx, "gene", value)?;
    }
    if let Some(x) = v.fits_canonical {
        let value = cx.boolean(x);
        obj.set(cx, "fitsCanonical", value)?;
    }
    if let Some(x) = v.canonical_has {
        let value = canonical_has_to_js(cx, x)?;
        obj.set(cx, "canonicalHas", value)?;
    }
    if let Some(x) = v.older_count {
        let value = list_to_js(cx, x, older_count_to_js)?;
        obj.set(cx, "olderCount", value)?;
    }
    if let Some(x) = v.also_listed {
        let value = list_to_js(cx, x, also_listed_to_js)?;
        obj.set(cx, "alsoListed", value)?;
    }
    let value = list_to_js(cx, v.changes, dna_change_to_js)?;
    obj.set(cx, "changes", value)?;
    Ok(obj)
}

fn other_place_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::OtherPlace)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.name);
    obj.set(cx, "name", value)?;
    let value = cx.string(v.hgvs_g);
    obj.set(cx, "hgvsG", value)?;
    let value = cx.string(v.address);
    obj.set(cx, "address", value)?;
    if let Some(x) = v.classification {
        let value = cx.string(x);
        obj.set(cx, "classification", value)?;
    }
    Ok(obj)
}

fn other_places_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::OtherPlaces)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.number(v.count as f64);
    obj.set(cx, "count", value)?;
    if let Some(x) = v.first {
        let value = other_place_to_js(cx, x)?;
        obj.set(cx, "first", value)?;
    }
    Ok(obj)
}

fn read_as_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::ReadAs)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.name);
    obj.set(cx, "name", value)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    let value = cx.string(v.assembly_from);
    obj.set(cx, "assemblyFrom", value)?;
    if let Some(x) = v.protein_agrees_on {
        let value = cx.string(x);
        obj.set(cx, "proteinAgreesOn", value)?;
    }
    if let Some(x) = v.also_fits {
        let value = cx.string(x);
        obj.set(cx, "alsoFits", value)?;
    }
    if let Some(x) = v.old_name {
        let value = cx.string(x);
        obj.set(cx, "oldName", value)?;
    }
    if let Some(x) = v.by_todays_numbers {
        let value = cx.string(x);
        obj.set(cx, "byTodaysNumbers", value)?;
    }
    let value = cx.boolean(v.chose_default_transcript);
    obj.set(cx, "choseDefaultTranscript", value)?;
    if let Some(x) = v.protein_agrees {
        let value = cx.boolean(x);
        obj.set(cx, "proteinAgrees", value)?;
    }
    if let Some(x) = v.rsid_agrees {
        let value = cx.boolean(x);
        obj.set(cx, "rsidAgrees", value)?;
    }
    if let Some(x) = v.not_compared {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "notCompared", value)?;
    }
    if let Some(x) = v.said {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "said", value)?;
    }
    if let Some(x) = v.also_listed {
        let value = list_to_js(cx, x, also_listed_to_js)?;
        obj.set(cx, "alsoListed", value)?;
    }
    if let Some(x) = v.other_places {
        let value = other_places_to_js(cx, x)?;
        obj.set(cx, "otherPlaces", value)?;
    }
    Ok(obj)
}

fn stands_out_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::StandsOut)
    -> JsResult<'a, JsObject> {
    let obj = part(cx, v.more)?;
    let value = cx.string(v.address);
    obj.set(cx, "address", value)?;
    let value = cx.string(v.because);
    obj.set(cx, "because", value)?;
    Ok(obj)
}

pub(crate) fn search_result_to_js<'a>(cx: &mut Cx<'a>, v: hgvs_sh::SearchResult)
    -> JsResult<'a, JsObject> {
    let kind = cx.string(v.kind().to_string());
    let obj = part(cx, v.more)?;
    set_ok_status(cx, &obj)?;
    obj.set(cx, "kind", kind)?;
    let value = cx.string(v.assembly);
    obj.set(cx, "assembly", value)?;
    if let Some(x) = v.canonical_set {
        let value = cx.string(x);
        obj.set(cx, "canonicalSet", value)?;
    }
    let value = cx.string(v.input);
    obj.set(cx, "input", value)?;
    if let Some(x) = v.hgvs_g {
        let value = cx.string(x);
        obj.set(cx, "hgvsG", value)?;
    }
    let value = json_to_js::<_, JsValue>(cx, v.releases)?;
    obj.set(cx, "releases", value)?;
    if let Some(x) = v.gene {
        let value = cx.string(x);
        obj.set(cx, "gene", value)?;
    }
    if let Some(x) = v.fits_canonical {
        let value = cx.boolean(x);
        obj.set(cx, "fitsCanonical", value)?;
    }
    if let Some(x) = v.canonical_has {
        let value = canonical_has_to_js(cx, *x)?;
        obj.set(cx, "canonicalHas", value)?;
    }
    if let Some(x) = v.older_count {
        let value = list_to_js(cx, x, older_count_to_js)?;
        obj.set(cx, "olderCount", value)?;
    }
    if let Some(x) = v.also_listed {
        let value = list_to_js(cx, x, also_listed_to_js)?;
        obj.set(cx, "alsoListed", value)?;
    }
    if let Some(x) = v.changes {
        let value = list_to_js(cx, x, dna_change_to_js)?;
        obj.set(cx, "changes", value)?;
    }
    if let Some(x) = v.readings {
        let value = list_to_js(cx, x, reading_to_js)?;
        obj.set(cx, "readings", value)?;
    }
    if let Some(x) = v.read_as {
        let value = read_as_to_js(cx, *x)?;
        obj.set(cx, "readAs", value)?;
    }
    if let Some(x) = v.names {
        let value = list_to_js(cx, x, transcript_name_to_js)?;
        obj.set(cx, "names", value)?;
    }
    if let Some(x) = v.names_available {
        let value = cx.number(x as f64);
        obj.set(cx, "namesAvailable", value)?;
    }
    if let Some(x) = v.genes_without_canonical {
        let value = string_vec_to_js(cx, x)?;
        obj.set(cx, "genesWithoutCanonical", value)?;
    }
    if let Some(x) = v.clinvar {
        let value = clin_var_to_js(cx, *x)?;
        obj.set(cx, "clinvar", value)?;
    }
    if let Some(x) = v.same_number_on_other_build {
        let value = same_number_to_js(cx, *x)?;
        obj.set(cx, "sameNumberOnOtherBuild", value)?;
    }
    if let Some(x) = v.address {
        let value = cx.string(x);
        obj.set(cx, "address", value)?;
    }
    if let Some(x) = v.answer {
        let value = stands_out_to_js(cx, *x)?;
        obj.set(cx, "answer", value)?;
    }
    if let Some(x) = v.combinations.map(Vec::from) {
        let value = json_to_js::<_, JsArray>(cx, x)?;
        obj.set(cx, "combinations", value)?;
    }
    if let Some(x) = v.gene_today {
        let value = cx.string(x);
        obj.set(cx, "geneToday", value)?;
    }
    if let Some(x) = v.number.map(String::from) {
        let value = cx.string(x);
        obj.set(cx, "number", value)?;
    }
    if let Some(x) = v.variants.map(Vec::from) {
        let value = list_to_js(cx, x, numbered_variant_to_js)?;
        obj.set(cx, "variants", value)?;
    }
    Ok(obj)
}
