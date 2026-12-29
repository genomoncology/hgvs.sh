list(parse = structure(list(input = c("NC_000001.11:g.942934A>T",
"NC_000001.11:g.942934A>", NA), syntax = c("hgvs.g", NA, NA),
    hgvs = c("NC_000001.11:g.942934A>T", NA, NA), accession = c("NC_000001.11",
    NA, NA), molecule = c("genomic", NA, NA), location = list(
        list(point = list(anchor = list(number = 942934))), NULL,
        NULL), edit = list(list(substitution = list(from = "A",
        to = "T")), NULL, NULL), predicted = c(FALSE, NA, NA),
    error_code = c(NA, "invalid_input", "invalid_input"), error_message = c(NA,
    "Unexpected end of HGVS expression.", "Variant input is NA."
    ), error_request_id = c(NA_character_, NA_character_, NA_character_
    )), class = "data.frame", row.names = c(NA, -3L)), validate = structure(list(
    input = c("NC_000001.11:g.942934A>T", "NC_000001.11:g.1_200000del",
    NA), assembly = c("GRCh38", NA, NA), valid = c(FALSE, NA,
    NA), syntax_ok = c(TRUE, NA, NA), reference_ok = c(FALSE,
    NA, NA), expected_ref = c("A", NA, NA), observed_ref = c("G",
    NA, NA), issues = list(structure(list(code = "reference_mismatch",
        message = "You wrote A. The reference here is G. On GRCh37, position 942934 has the base you wrote, perhaps by chance. If you mean GRCh37, send `NC_000001.10:g.942934A>T` with assembly GRCh37."), class = "data.frame", row.names = c(NA,
    -1L)), NULL, NULL), error_code = c(NA, "limit.indel_span",
    "invalid_input"), error_message = c(NA, "This change is too long. The limit is 50,000 reference bases. Send a shorter change.",
    "Variant input is NA."), error_request_id = c(NA_character_,
    NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
-3L)), normalize = structure(list(input = c("NC_000001.11:g.12722688_12722689delTT",
"NC_000001.11:g.12722683_12722684delAA", NA), assembly = c("GRCh38",
NA, NA), hgvs_g = c("NC_000001.11:g.12722695_12722696del", NA,
NA), shift = c("3prime", NA, NA), allele_key = list(list(chrom = "1",
    pos = 12722695, ref = "TT", alt = ""), NULL, NULL), edit_kind = c("del",
NA, NA), moved_by = c(7, NA, NA), left_bound = c(12722683, NA,
NA), right_bound = c(12722695, NA, NA), error_code = c(NA, "reference_mismatch",
"invalid_input"), error_message = c(NA, "The stated reference differs from the indexed sequence.",
"Variant input is NA."), error_request_id = c(NA_character_,
NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
-3L)), transcripts = structure(list(input = c("NC_000001.11:g.2000000C>T",
"NC_000001.11:g.942934A>T", NA), assembly = c("GRCh38", NA, NA
), hgvs_g = c("NC_000001.11:g.2000000C>T", NA, NA), canonical_set = c("mane",
NA, NA), names = list(structure(list(transcript = c("NM_001304360.2",
"NM_001304360.1"), catalog = c("refseq", "refseq"), gene = c("CFAP74",
"CFAP74"), strand = c("-", "-"), canonical = c(TRUE, FALSE),
    label = c("mane_select", NA), chosen_version = c(NA_character_,
    NA_character_), hgvs_c = c("NM_001304360.2:c.-20+3701G>A",
    "NM_001304360.1:c.-20+3701G>A"), protein_prediction = c(NA_character_,
    NA_character_), hgvs_p = c(NA_character_, NA_character_),
    protein_error_code = c(NA_character_, NA_character_), protein_error_message = c(NA_character_,
    NA_character_), protein_error_request_id = c(NA_character_,
    NA_character_), location_region = c("intron", "intron"),
    location_number = c(1L, 1L), location_total = c(38L, 38L),
    mane_ensembl = c("ENST00000682832.2", NA), consequence = c(NA_character_,
    NA_character_), so_terms = list(NULL, NULL), error_code = c(NA_character_,
    NA_character_), error_message = c(NA_character_, NA_character_
    ), error_request_id = c(NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
-2L)), NULL, NULL), names_available = c(2, NA, NA), genes_without_canonical = list(
    NULL, NULL, NULL), releases = list(c(names = "2026-12-23"), NULL,
    NULL), error_code = c(NA, "reference_mismatch", "invalid_input"
), error_message = c(NA, "The stated reference differs from the indexed sequence.",
"Variant input is NA."), error_request_id = c(NA_character_,
NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
-3L)), g_to_c = structure(list(input = c("NC_000007.14:g.140753336A>T",
"NC_000001.11:g.942934A>T", NA), assembly = c("GRCh38", NA, NA
), canonical_set = c("mane", NA, NA), releases = list(c(names = "2026-12-23"),
    NULL, NULL), hgvs_g = c("NC_000007.14:g.140753336A>T", NA,
NA), transcript = c("NM_004333.6", NA, NA), catalog = c("refseq",
NA, NA), gene = c("BRAF", NA, NA), strand = c("-", NA, NA), canonical = c(TRUE,
NA, NA), label = c("mane_select", NA, NA), mane_ensembl = c("ENST00000646891.2",
NA, NA), chosen_version = c(NA_character_, NA_character_, NA_character_
), hgvs_c = c("NM_004333.6:c.1799T>A", NA, NA), location_region = c("exon",
NA, NA), location_number = c(15L, NA, NA), location_total = c(18L,
NA, NA), error_code = c(NA, "reference_mismatch", "invalid_input"
), error_message = c(NA, "The stated reference differs from the indexed sequence.",
"Variant input is NA."), error_request_id = c(NA_character_,
NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
-3L)), c_to_g = structure(list(input = c("NM_004333.6:c.1799T>A",
"NM_000000.1:c.1A>T", NA), assembly = c("GRCh38", NA, NA), releases = list(
    c(names = "2026-12-23"), NULL, NULL), hgvs_g = c("NC_000007.14:g.140753336A>T",
NA, NA), allele_key = list(list(chrom = "7", pos = 140753336,
    ref = "A", alt = "T"), NULL, NULL), error_code = c(NA, "not_found",
"invalid_input"), error_message = c(NA, "Transcript NM_000000.1 was not found in the active catalog.",
"Variant input is NA."), error_request_id = c(NA_character_,
NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
-3L)), c_to_p = structure(list(input = c("NM_004333.6:c.1799T>A",
"NM_004333.6:c.1799A>T", NA), assembly = c("GRCh38", NA, NA),
    releases = list(c(names = "2026-12-23"), NULL, NULL), transcript = c("NM_004333.6",
    NA, NA), protein_prediction = c("known", NA, NA), hgvs_p = c("NP_004324.2:p.(Val600Glu)",
    NA, NA), consequence = c("missense", NA, NA), so_terms = list(
        "SO:0001583", NULL, NULL), codon = c(600L, NA, NA), location_region = c("exon",
    NA, NA), location_number = c(15L, NA, NA), location_total = c(18L,
    NA, NA), error_code = c(NA, "reference_mismatch", "invalid_input"
    ), error_message = c(NA, "The stated reference differs from the indexed sequence.",
    "Variant input is NA."), error_request_id = c(NA_character_,
    NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
-3L)), annotate = structure(list(input = c("chr7|140753336|A|T",
"NC_000001.11:g.942934A>T", NA), assembly = c("GRCh38", NA, NA
), hgvs_g = c("NC_000007.14:g.140753336A>T", NA, NA), canonical_set = c("mane",
NA, NA), names = list(structure(list(transcript = "NM_004333.6",
    catalog = "refseq", gene = "BRAF", strand = "-", canonical = TRUE,
    label = "mane_select", chosen_version = NA_character_, hgvs_c = "NM_004333.6:c.1799T>A",
    protein_prediction = "known", hgvs_p = "NP_004324.2:p.(Val600Glu)",
    protein_error_code = NA_character_, protein_error_message = NA_character_,
    protein_error_request_id = NA_character_, location_region = "exon",
    location_number = 15L, location_total = 18L, mane_ensembl = "ENST00000646891.2",
    consequence = "missense", so_terms = list("SO:0001583"), error_code = NA_character_,
    error_message = NA_character_, error_request_id = NA_character_), class = "data.frame", row.names = c(NA,
-1L)), NULL, NULL), names_available = c(17, NA, NA), genes_without_canonical = list(
    NULL, NULL, NULL), clinvar_status = c(NA_character_, NA_character_,
NA_character_), clinvar = list(structure(list(variant_id = 13961,
    classifications = list(structure(list(kind = c("germline",
    "somatic_clinical_impact", "oncogenicity"), text = c("Conflicting classifications of pathogenicity",
    "Tier I - Strong", "Oncogenic"), review_status = c("criteria provided, conflicting classifications",
    "criteria provided, multiple submitters", "criteria provided, single submitter"
    )), class = "data.frame", row.names = c(NA, -3L)))), class = "data.frame", row.names = c(NA,
-1L)), NULL, NULL), releases = list(c(clinvar = "2026_May", names = "2026-12-23"
), NULL, NULL), error_code = c(NA, "reference_mismatch", "invalid_input"
), error_message = c(NA, "The stated bases differ from the reference sequence.",
"Variant input is NA."), error_request_id = c(NA, "req-mixed-2",
NA)), class = "data.frame", row.names = c(NA, -3L)), unplaced = structure(list(
    input = "chr7|140753336|A|T", assembly = "GRCh38", hgvs_g = "NC_000007.14:g.140753336A>T",
    canonical_set = "mane", names = list(structure(list(transcript = c("NM_004333.6",
    "NM_900000003.1"), catalog = c("refseq", "refseq"), gene = c("BRAF",
    "BRAF"), strand = c("-", "-"), canonical = c(TRUE, FALSE),
        label = c("mane_select", NA), chosen_version = c(NA_character_,
        NA_character_), hgvs_c = c("NM_004333.6:c.1799T>A", NA
        ), protein_prediction = c("known", NA), hgvs_p = c("NP_004324.2:p.(Val600Glu)",
        NA), protein_error_code = c(NA_character_, NA_character_
        ), protein_error_message = c(NA_character_, NA_character_
        ), protein_error_request_id = c(NA_character_, NA_character_
        ), location_region = c("exon", NA), location_number = c(15L,
        NA), location_total = c(18L, NA), mane_ensembl = c("ENST00000646891.2",
        NA), consequence = c(NA_character_, NA_character_), so_terms = list(
            NULL, NULL), error_code = c(NA, "placement_failed"
        ), error_message = c(NA, "Variant falls outside the transcript alignment."
        ), error_request_id = c(NA_character_, NA_character_)), class = "data.frame", row.names = c(NA,
    -2L))), names_available = 2, genes_without_canonical = list(
        NULL), clinvar_status = "no_match", clinvar = list(structure(list(
        variant_id = numeric(0), classifications = list()), class = "data.frame", row.names = integer(0))),
    releases = list(c(clinvar = "2026_May", names = "2026-12-23")),
    error_code = NA_character_, error_message = NA_character_,
    error_request_id = NA_character_), class = "data.frame", row.names = c(NA,
-1L)), protein_refused = structure(list(input = "NC_000009.12:g.133257521T>C",
    assembly = "GRCh38", hgvs_g = "NC_000009.12:g.133257521T>C",
    canonical_set = "mane", names = list(structure(list(transcript = "NM_020469.2",
        catalog = "refseq", gene = "ABO", strand = "-", canonical = FALSE,
        label = NA_character_, chosen_version = NA_character_,
        hgvs_c = "NM_020469.2:c.262A>G", protein_prediction = "refused",
        hgvs_p = NA_character_, protein_error_code = "other_bases",
        protein_error_message = "On GRCh38 the genome has more or fewer bases here than NM_020469.2. They can shift the reading frame or undo a shift, so our protein name could be wrong.",
        protein_error_request_id = NA_character_, location_region = "exon",
        location_number = 6L, location_total = 7L, mane_ensembl = NA_character_,
        consequence = NA_character_, so_terms = list(NULL), error_code = NA_character_,
        error_message = NA_character_, error_request_id = NA_character_), class = "data.frame", row.names = c(NA,
    -1L))), names_available = 1, genes_without_canonical = list(
        "ABO"), releases = list(c(names = "2026-12-23")), error_code = NA_character_,
    error_message = NA_character_, error_request_id = NA_character_), class = "data.frame", row.names = c(NA,
-1L)))
