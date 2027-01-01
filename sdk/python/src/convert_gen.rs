// Generated from schemas/*.json. Do not edit.
record!(problem_to_py, Problem, py, module, v,
    v.code,
    v.message,
    v.details.map(|x| json_value_to_py(py, x)).transpose()?,
    v.request_id,
    v.docs_url,
);

record!(service_limits_to_py, ServiceLimits, py, module, v,
    v.max_batch_size.get(),
    v.max_hgvs_len.get(),
    v.max_indel_span.get(),
    v.max_literal_insert_len.get(),
    v.max_body_bytes.get(),
    v.max_transcripts.map(|x| x.get()),
);

record!(assembly_info_to_py, AssemblyInfo, py, module, v,
    v.name,
    v.sources,
    v.fields,
    string_map_to_py(py, v.releases)?,
    v.catalogs,
    v.transcript_ranking,
);

record!(service_info_record_to_py, ServiceInfo, py, module, v,
    v.version,
    list_to_py(py, module, v.assemblies, assembly_info_to_py)?,
    v.transports,
    service_limits_to_py(py, module, v.limits)?,
    v.fields.map(|x| string_map_to_py(py, x)).transpose()?,
);

record!(parse_result_to_py, ParseResult, py, module, v,
    v.input,
    v.syntax,
    v.hgvs,
    v.molecule,
    json_map_to_py(py, v.edit)?,
    v.predicted,
    v.accession,
    v.location.map(|x| json_map_to_py(py, x)).transpose()?,
);

record!(validation_result_to_py, ValidationResult, py, module, v,
    v.input,
    v.assembly,
    v.valid,
    v.syntax_ok,
    reference(v.reference_ok),
    list_to_py(py, module, v.issues, validation_issue_to_py)?,
    v.expected_ref,
    v.observed_ref,
    v.matching_assembly,
    v.matching_name,
    v.read_as.map(|x| read_as_to_py(py, module, *x)).transpose()?,
);

record!(allele_key_to_py, AlleleKey, py, module, v,
    v.chrom,
    v.pos,
    v.reference,
    v.alt,
);

record!(normalize_result_to_py, NormalizeResult, py, module, v,
    v.input,
    v.assembly,
    v.hgvs_g,
    v.shift.to_string(),
    allele_key_to_py(py, module, v.allele_key)?,
    v.edit_kind.to_string(),
    v.moved_by,
    v.left_bound,
    v.right_bound,
    v.address,
    v.read_as.map(|x| read_as_to_py(py, module, *x)).transpose()?,
);

record!(g_to_c_result_to_py, GToCResult, py, module, v,
    v.input,
    v.assembly,
    string_map_to_py(py, v.releases)?,
    v.hgvs_g,
    v.transcript,
    v.catalog,
    v.gene,
    v.strand.to_string(),
    v.canonical,
    v.hgvs_c,
    v.canonical_set,
    v.label,
    ;
    "mane_ensembl" => v.mane_ensembl,
    "chosen_version" => v.chosen_version,
    "location" => v.location.map(|x| name_location_to_py(py, module, x)).transpose()?,
    "address" => v.address,
    "from_splice_site" => v.from_splice_site,
    "gene_today" => v.gene_today,
    "read_as" => v.read_as.map(|x| read_as_to_py(py, module, *x)).transpose()?,
);

record!(c_to_g_result_to_py, CToGResult, py, module, v,
    v.input,
    v.assembly,
    string_map_to_py(py, v.releases)?,
    v.hgvs_g,
    allele_key_to_py(py, module, v.allele_key)?,
    v.address,
    v.read_as.map(|x| read_as_to_py(py, module, *x)).transpose()?,
);

record!(projected_protein_to_py, ProjectedProtein, py, module, v,
    v.prediction.to_string(),
    v.hgvs_p,
);

record!(c_to_p_result_to_py, ProteinProjectionResult, py, module, v,
    v.input,
    v.assembly,
    string_map_to_py(py, v.releases)?,
    v.transcript,
    projected_protein_to_py(py, module, v.protein)?,
    v.consequence,
    v.so_terms,
    v.codon.map(|x| x.get()),
    v.location.map(|x| name_location_to_py(py, module, x)).transpose()?,
    v.read_as.map(|x| read_as_to_py(py, module, *x)).transpose()?,
);

record!(protein_prediction_to_py, ProteinPrediction, py, module, v,
    v.prediction.to_string(),
    v.hgvs_p,
    v.error.map(|x| problem_to_py(py, module, x)).transpose()?,
);

record!(name_location_to_py, NameLocation, py, module, v,
    v.region.map(|x| x.to_string()),
    v.number.map(|x| x.get()),
    v.total.map(|x| x.get()),
);

record!(name_note_to_py, NameNote, py, module, v,
    v.code,
    v.message,
);

record!(transcript_name_to_py, TranscriptName, py, module, v,
    v.transcript,
    v.gene,
    v.canonical,
    v.catalog,
    v.strand.map(|x| x.to_string()),
    v.label,
    v.mane_ensembl,
    v.chosen_version,
    v.hgvs_c,
    v.error.map(|x| problem_to_py(py, module, x)).transpose()?,
    v.protein.map(|x| protein_prediction_to_py(py, module, x)).transpose()?,
    v.location.map(|x| name_location_to_py(py, module, x)).transpose()?,
    ;
    "consequence" => v.consequence,
    "so_terms" => v.so_terms,
    "note" => v.note.map(|x| name_note_to_py(py, module, x)).transpose()?,
    "from_splice_site" => v.from_splice_site,
    "gene_today" => v.gene_today,
);

record!(clin_var_statement_to_py, ClinVarStatement, py, module, v,
    v.text,
    v.submissions,
    v.assertion_type,
    v.clinical_significance,
);

record!(clin_var_classification_to_py, ClinVarClassification, py, module, v,
    v.kind,
    v.text,
    v.review_status,
    v.assertion_type,
    v.clinical_significance,
    v.statements.map(|x| list_to_py(py, module, x, clin_var_statement_to_py)).transpose()?,
);

record!(clin_var_condition_to_py, ClinVarCondition, py, module, v,
    v.accession,
    v.kinds,
    v.names,
);

record!(clin_var_submission_to_py, ClinVarSubmission, py, module, v,
    v.submitter,
    list_to_py(py, module, v.classifications, clin_var_classification_to_py)?,
    v.origins,
    v.conditions,
);

record!(somatic_only_to_py, SomaticOnly, py, module, v,
    v.count,
    v.total,
    v.message,
);

record!(clin_var_record_to_py, ClinVarRecord, py, module, v,
    v.variant_id.get(),
    v.classifications.map(|x| list_to_py(py, module, x, clin_var_classification_to_py)).transpose()?,
    v.conditions.map(|x| list_to_py(py, module, x, clin_var_condition_to_py)).transpose()?,
    v.submissions.map(|x| list_to_py(py, module, x, clin_var_submission_to_py)).transpose()?,
    v.submission_count,
    v.somatic_only.map(|x| somatic_only_to_py(py, module, x)).transpose()?,
);

record!(clin_var_partner_to_py, ClinVarPartner, py, module, v,
    v.variant_id.get(),
    v.name,
    v.variant,
    v.address,
);

record!(clin_var_combination_to_py, ClinVarCombination, py, module, v,
    v.variant_id.get(),
    list_to_py(py, module, v.with, clin_var_partner_to_py)?,
);

record!(only_together_to_py, OnlyTogether, py, module, v,
    v.variant_id.get(),
    list_to_py(py, module, v.combinations, clin_var_combination_to_py)?,
);

record!(as_haplotype_to_py, AsHaplotype, py, module, v,
    v.variant_id.get(),
    v.name,
    v.classified_for,
);

record!(at_place_to_py, AtPlace, py, module, v,
    v.message,
    v.address,
    v.hgvs_c,
);

record!(listed_by_name_to_py, ListedByName, py, module, v,
    v.variant_id.get(),
    v.name,
    v.change,
    v.place,
    v.bases,
);

record!(gnomad_group_to_py, GnomadGroup, py, module, v,
    v.group,
    v.allele_count,
    v.allele_number,
    v.frequency,
    v.homozygotes,
    v.hemizygotes,
);

record!(gnomad_to_py, Gnomad, py, module, v,
    v.status.to_string(),
    v.reason,
    v.allele_count,
    v.allele_number,
    v.frequency,
    v.homozygotes,
    v.hemizygotes,
    v.highest.flatten().map(|x| gnomad_group_to_py(py, module, x)).transpose()?,
    v.groups.map(|x| list_to_py(py, module, x, gnomad_group_to_py)).transpose()?,
    v.warnings,
);

record!(same_number_to_py, SameNumber, py, module, v,
    v.assembly,
    v.hgvs_g,
    v.message,
    v.gene,
    v.hgvs_c,
);

record!(open_with_to_py, OpenWith, py, module, v,
    v.fields,
    v.transcripts,
    v.address,
);

record!(summary_line_to_py, SummaryLine, py, module, v,
    v.about,
    v.finding,
    v.warnings,
    v.rest,
    v.source,
    v.status,
    v.open.map(|x| open_with_to_py(py, module, x)).transpose()?,
    v.other_genes,
    v.other_build,
);

record!(not_held_to_py, NotHeld, py, module, v,
    v.about,
    v.finding,
);

record!(annotation_result_to_py, AnnotationResult, py, module, v,
    v.assembly,
    string_map_to_py(py, v.releases)?,
    v.input,
    v.hgvs_g,
    v.canonical_set,
    v.names.map(|x| list_to_py(py, module, x, transcript_name_to_py)).transpose()?,
    v.names_available,
    v.genes_without_canonical,
    v.clinvar.map(|x| clin_var_to_py(py, module, x)).transpose()?,
    v.gnomad.map(|x| gnomad_to_py(py, module, *x)).transpose()?,
    v.same_number_on_other_build.map(|x| same_number_to_py(py, module, *x)).transpose()?,
    v.address,
    ;
    "not_held" => v.not_held.map(|x| list_to_py(py, module, x, not_held_to_py)).transpose()?,
    "nothing_found" => v.nothing_found.map(|x| list_to_py(py, module, x, summary_line_to_py)).transpose()?,
    "read_as" => v.read_as.map(|x| read_as_to_py(py, module, *x)).transpose()?,
    "summary" => v.summary.map(|x| list_to_py(py, module, x, summary_line_to_py)).transpose()?,
);

record!(numbered_variant_to_py, NumberedVariant, py, module, v,
    v.variant_id.map(|x| x.get()),
    v.gene,
    v.hgvs_g,
    v.address,
    v.address_on_y,
    v.hgvs_g_on_y,
    v.hgvs_c,
    v.hgvs_p,
    v.clinvar_name,
    v.only_on,
    v.clinvar.map(|x| clin_var_to_py(py, module, x)).transpose()?,
);

record!(dna_change_to_py, DnaChange, py, module, v,
    v.bases_changed,
    v.transcript,
    v.canonical,
    v.hgvs_c,
    v.hgvs_p,
    v.hgvs_g,
    v.hgvs_g_on_y,
    v.bases_in_reference,
    v.clinvar.map(|x| clin_var_to_py(py, module, x)).transpose()?,
    v.error.map(|x| problem_to_py(py, module, x)).transpose()?,
    v.address,
    v.address_on_y,
    ;
    "from_splice_site" => v.from_splice_site,
);

record!(canonical_has_to_py, CanonicalHas, py, module, v,
    v.transcript,
    v.amino_acid,
);

record!(older_count_to_py, OlderCount, py, module, v,
    v.left_out,
    v.variant,
    v.clinvar.map(|x| clin_var_to_py(py, module, x)).transpose()?,
);

record!(also_listed_to_py, AlsoListed, py, module, v,
    v.name,
    v.variant,
    v.protein,
    v.clinvar.map(|x| clin_var_to_py(py, module, x)).transpose()?,
);

record!(reading_to_py, Reading, py, module, v,
    v.means,
    v.variant,
    v.gene,
    v.fits_canonical,
    v.canonical_has.map(|x| canonical_has_to_py(py, module, x)).transpose()?,
    v.older_count.map(|x| list_to_py(py, module, x, older_count_to_py)).transpose()?,
    list_to_py(py, module, v.changes, dna_change_to_py)?,
    v.also_listed.map(|x| list_to_py(py, module, x, also_listed_to_py)).transpose()?,
    v.left_out,
    v.clinvar_lists,
);

record!(other_place_to_py, OtherPlace, py, module, v,
    v.name,
    v.hgvs_g,
    v.address,
    v.classification,
);

record!(other_places_to_py, OtherPlaces, py, module, v,
    v.count,
    v.first.map(|x| other_place_to_py(py, module, x)).transpose()?,
);

record!(read_as_to_py, ReadAs, py, module, v,
    v.name,
    v.assembly,
    v.assembly_from,
    v.chose_default_transcript,
    v.protein_agrees,
    v.rsid_agrees,
    v.also_fits,
    v.not_compared,
    v.old_name,
    v.by_todays_numbers,
    v.also_listed.map(|x| list_to_py(py, module, x, also_listed_to_py)).transpose()?,
    v.protein_agrees_on,
    ;
    "said" => v.said,
    "other_places" => v.other_places.map(|x| other_places_to_py(py, module, x)).transpose()?,
);

record!(stands_out_to_py, StandsOut, py, module, v,
    v.address,
    v.because,
);

record!(search_result_to_py, SearchResult, py, module, v,
    v.assembly,
    string_map_to_py(py, v.releases)?,
    v.input,
    v.canonical_set,
    v.gene,
    v.fits_canonical,
    v.canonical_has.map(|x| canonical_has_to_py(py, module, *x)).transpose()?,
    v.older_count.map(|x| list_to_py(py, module, x, older_count_to_py)).transpose()?,
    v.changes.map(|x| list_to_py(py, module, x, dna_change_to_py)).transpose()?,
    v.readings.map(|x| list_to_py(py, module, x, reading_to_py)).transpose()?,
    v.read_as.map(|x| read_as_to_py(py, module, *x)).transpose()?,
    v.hgvs_g,
    ;
    "names" => v.names.map(|x| list_to_py(py, module, x, transcript_name_to_py)).transpose()?,
    "names_available" => v.names_available,
    "genes_without_canonical" => v.genes_without_canonical,
    "clinvar" => v.clinvar.map(|x| clin_var_to_py(py, module, *x)).transpose()?,
    "also_listed" => v.also_listed.map(|x| list_to_py(py, module, x, also_listed_to_py)).transpose()?,
    "same_number_on_other_build" => v.same_number_on_other_build.map(|x| same_number_to_py(py, module, *x)).transpose()?,
    "address" => v.address,
    "gene_today" => v.gene_today,
    "answer" => v.answer.map(|x| stands_out_to_py(py, module, *x)).transpose()?,
    "combinations" => v.combinations.map(Vec::from),
    "number" => v.number.map(String::from),
    "variants" => v.variants.map(Vec::from).map(|x| list_to_py(py, module, x, numbered_variant_to_py)).transpose()?,
);
