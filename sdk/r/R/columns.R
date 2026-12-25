# Schema-verified field registry matching schemas/*.json.
# sdk/r/scripts/check_schema_columns.py compares the two.
.hgvs_schema_fields <- list(
  info = c(
    "version", "assemblies", "transports", "limits"
  ),
  info_assembly = c(
    "name", "sources", "fields", "releases",
    "catalogs", "transcript_ranking"
  ),
  info_limits = c(
    "max_batch_size", "max_hgvs_len", "max_indel_span",
    "max_literal_insert_len", "max_body_bytes", "max_transcripts"
  ),
  parse = c(
    "input", "syntax", "hgvs", "accession", "molecule",
    "location", "edit", "predicted"
  ),
  validate = c(
    "input", "assembly", "valid", "syntax_ok", "reference_ok",
    "issues", "expected_ref", "observed_ref", "matching_assembly", "matching_name"
  ),
  validate_issue = c("code", "message"),
  normalize = c(
    "input", "assembly", "hgvs_g", "shift", "allele_key",
    "edit_kind", "moved_by", "left_bound", "right_bound"
  ),
  allele_key = c("chrom", "pos", "ref", "alt"),
  g_to_c = c(
    "assembly", "canonical_set", "releases", "input", "hgvs_g",
    "transcript", "catalog", "gene", "strand", "canonical", "label",
    "mane_ensembl", "chosen_version", "hgvs_c", "location"
  ),
  c_to_g = c(
    "input", "assembly", "releases", "hgvs_g", "allele_key"
  ),
  c_to_p = c(
    "input", "assembly", "releases", "transcript", "protein",
    "consequence", "so_terms", "codon", "location"
  ),
  projected_protein = c("prediction", "hgvs_p"),
  search = c(
    "input", "assembly", "canonical_set", "releases", "gene",
    "fits_canonical", "canonical_has", "older_count", "also_listed",
    "changes", "readings", "read_as", "hgvs_g", "names", "names_available",
    "genes_without_canonical", "clinvar", "same_number_on_other_build"
  ),
  search_change = c(
    "bases_changed", "transcript", "canonical", "hgvs_c", "hgvs_p", "hgvs_g",
    "hgvs_g_on_y", "bases_in_reference", "clinvar", "error"
  ),
  search_canonical_has = c("transcript", "amino_acid"),
  search_older_count = c("left_out", "variant", "clinvar"),
  search_also_listed = c("name", "variant", "protein", "clinvar"),
  search_reading = c(
    "means", "variant", "left_out", "clinvar_lists", "gene", "fits_canonical", "canonical_has", "older_count",
    "also_listed", "changes"
  ),
  search_read_as = c(
    "name", "assembly", "assembly_from", "chose_default_transcript", "protein_agrees",
    "protein_agrees_on", "rsid_agrees", "also_fits", "not_compared", "old_name", "by_todays_numbers",
    "also_listed", "said"
  ),
  gene = c(
    "all", "assembly", "canonical_set", "clinvar_names", "gene", "gene_from",
    "in_other_genes", "inherited", "input", "not_listed", "pages", "releases",
    "transcripts", "tumor", "variants", "without_classification", "without_gene"
  ),
  gene_classification = c(
    "kind", "review_status", "statements", "submissions", "text"
  ),
  gene_count = c(
    "kind", "text", "uses", "variants"
  ),
  gene_group = c(
    "counts", "top"
  ),
  gene_location = c(
    "number", "region", "total"
  ),
  gene_neighbors = c(
    "genes", "pathogenic", "variants"
  ),
  gene_origins = c(
    "clinvar", "transcripts"
  ),
  gene_protein = c(
    "hgvs_p", "prediction"
  ),
  gene_reason = c(
    "reason", "variants"
  ),
  gene_record = c(
    "classifications", "submissions", "variant_id"
  ),
  gene_statement = c(
    "assertion_type", "clinical_significance", "submissions", "text"
  ),
  gene_transcript = c(
    "canonical", "catalog", "label", "mane_ensembl", "protein", "strand", "transcript"
  ),
  gene_use = c(
    "assertion_type", "clinical_significance", "variants"
  ),
  gene_variant = c(
    "address", "assembly", "canonical_set", "clinvar", "gene", "gene_from", "hgvs_g",
    "hgvs_g_on_y", "input", "lies_in", "name", "position", "releases"
  ),
  gene_variant_name = c(
    "canonical", "consequence", "hgvs_c", "location", "protein", "so_terms", "transcript"
  ),
  annotate = c(
    "assembly", "canonical_set", "releases", "input", "hgvs_g",
    "names", "names_available", "genes_without_canonical", "clinvar",
    "gnomad", "same_number_on_other_build"
  ),
  annotate_name = c(
    "transcript", "catalog", "gene", "strand", "canonical",
    "label", "mane_ensembl", "chosen_version", "hgvs_c", "error", "note", "protein",
    "consequence", "so_terms", "location"
  ),
  name_note = c("code", "message"),
  same_number = c("assembly", "hgvs_g", "gene", "hgvs_c", "message"),
  annotate_protein = c("prediction", "hgvs_p", "error"),
  annotate_location = c("region", "number", "total"),
  annotate_clinvar = c("records", "status", "only_together", "as_haplotype", "listed_by_name"),
  annotate_clinvar_only_together = c("variant_id", "combinations"),
  annotate_clinvar_combination = c("variant_id", "with"),
  annotate_clinvar_partner = c("variant_id", "name", "variant"),
  annotate_clinvar_as_haplotype = c("variant_id", "name", "classified_for"),
  annotate_clinvar_listed_by_name = c("variant_id", "name", "change", "place", "bases"),
  annotate_clinvar_record = c("variant_id", "classifications", "conditions", "submissions", "submission_count"),
  annotate_clinvar_condition = c("accession", "kinds", "names"),
  annotate_clinvar_submission = c("submitter", "classifications", "origins", "conditions"),
  annotate_clinvar_classification = c(
    "kind", "text", "review_status", "assertion_type", "clinical_significance", "statements"
  ),
  annotate_clinvar_statement = c("text", "assertion_type", "clinical_significance", "submissions"),
  annotate_gnomad = c(
    "status", "reason", "allele_count", "allele_number", "frequency", "homozygotes",
    "hemizygotes", "highest", "groups", "warnings"
  ),
  annotate_gnomad_group = c(
    "group", "allele_count", "allele_number", "frequency", "homozygotes", "hemizygotes"
  ),
  problem = c("code", "message", "details", "request_id", "docs_url")
)
