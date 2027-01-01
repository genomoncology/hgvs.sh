# Outside-in tests for the installed hgvssh R package.
# Runs against the package installed from the source tarball into an empty library.

server_url <- Sys.getenv("HGVS_TEST_URL", unset = "")
server_b_url <- Sys.getenv("HGVS_TEST_URL_B", unset = "")
repo_root <- Sys.getenv("HGVS_REPO_ROOT", unset = "")
tarball_path <- Sys.getenv("HGVS_TARBALL_PATH", unset = "")
install_lib <- Sys.getenv("HGVS_INSTALL_LIB", unset = "")
python_bin <- Sys.getenv("HGVS_PYTHON", unset = "python3")

if (!nzchar(server_url)) {
  stop("HGVS_TEST_URL must be set by run_tests.py")
}

.libPaths(c(install_lib, .libPaths()))

assert_true <- function(cond, msg = "assertion failed") {
  if (!isTRUE(cond)) {
    stop(paste("FAIL:", msg), call. = FALSE)
  }
}

assert_eq <- function(actual, expected, msg = "") {
  if (!identical(actual, expected)) {
    stop(
      sprintf(
        "FAIL: %s\n  actual:   %s\n  expected: %s",
        msg,
        paste(deparse(actual), collapse = " "),
        paste(deparse(expected), collapse = " ")
      ),
      call. = FALSE
    )
  }
}

assert_no_factors <- function(df, label) {
  assert_true(is.data.frame(df), paste(label, "must be a data.frame"))
  for (nm in names(df)) {
    col <- df[[nm]]
    assert_true(!is.factor(col), paste(label, "column", nm, "must not be a factor"))
    if (is.list(col)) {
      for (elt in col) {
        if (is.data.frame(elt)) {
          assert_no_factors(elt, paste0(label, "$", nm))
        }
      }
    }
  }
}

# The documented type of each column. A list is a table or named list, and
# each(type) is a list column whose filled entries all have that type.
each <- function(type) structure(list(type), class = "each")

error_types <- function(prefix = "") {
  setNames(as.list(rep("character", 3L)), paste0(prefix, c("error_code", "error_message", "error_request_id")))
}
error_fact_types <- function(prefix = "", details = each("list")) {
  setNames(list(details, "character"), paste0(prefix, c("error_details", "error_docs_url")))
}
location_types <- list(location_region = "character", location_number = "integer", location_total = "integer")
allele_types <- list(chrom = "character", pos = "double", ref = "character", alt = "character")
issue_types <- list(code = "character", message = "character")
name_types <- c(
  list(
    transcript = "character", catalog = "character", gene = "character", strand = "character",
    canonical = "logical", label = "character", chosen_version = "character", hgvs_c = "character",
    protein_prediction = "character", hgvs_p = "character"
  ),
  error_types("protein_"),
  location_types,
  list(mane_ensembl = "character", consequence = "character", so_terms = each("character")),
  error_types(),
  error_fact_types(),
  error_fact_types("protein_"),
  list(note_code = "character", note_message = "character", gene_today = "character", from_splice_site = "double")
)
same_number_types <- setNames(
  as.list(rep("character", 5L)), paste0("same_number_", c("assembly", "hgvs_g", "gene", "hgvs_c", "message"))
)
clinvar_types <- list(
  variant_id = "double",
  classifications = each(list(
    kind = "character", text = "character", review_status = "character", assertion_type = "character",
    clinical_significance = "character",
    statements = each(list(
      text = "character", assertion_type = "character", clinical_significance = "character", submissions = "double"
    )),
    about = "character"
  ))
)
# With the two columns that come only when their fields are named.
evidence_types <- c(clinvar_types, list(
  conditions = each(list(accession = "character", kinds = each("character"), names = each("character"))),
  submissions = each(list(
    submitter = "character", classifications = clinvar_types$classifications,
    origins = each("character"), conditions = each("character")
  ))
))
gnomad_group_types <- list(
  group = "character", allele_count = "double", allele_number = "double", frequency = "double",
  homozygotes = "double", hemizygotes = "double"
)
gnomad_types <- list(
  gnomad_status = "character", gnomad_reason = "character", gnomad_allele_count = "double",
  gnomad_allele_number = "double", gnomad_frequency = "double", gnomad_homozygotes = "double",
  gnomad_hemizygotes = "double", gnomad_highest = each(gnomad_group_types),
  gnomad_groups = each(gnomad_group_types), gnomad_warnings = each("character")
)
annotate_types <- function(names = TRUE, clinvar = TRUE, gnomad = FALSE, same_number = TRUE) {
  c(
    list(row = "integer", input = "character", assembly = "character", hgvs_g = "character"),
    if (names) {
      list(
        canonical_set = "character", names = each(name_types), names_available = "double",
        genes_without_canonical = each("character")
      )
    },
    if (clinvar) list(clinvar_status = "character", clinvar = each(clinvar_types)),
    if (gnomad) gnomad_types,
    list(releases = each("character")),
    error_types(),
    error_fact_types(),
    if (same_number) c(same_number_types, note = "character"),
    list(address = "character"),
    if (same_number) list(summary = "list", nothing_found = "list", not_held = "list")
  )
}
table_types <- list(
  parse = c(
    list(
      row = "integer", input = "character", syntax = "character", hgvs = "character", accession = "character",
      molecule = "character", location = each("list"), edit = each("list"), predicted = "logical"
    ),
    error_types(),
    error_fact_types()
  ),
  validate = c(
    list(
      row = "integer", input = "character", assembly = "character", valid = "logical", syntax_ok = "logical",
      reference_ok = "logical", expected_ref = "character", observed_ref = "character",
      issues = each(issue_types)
    ),
    error_types(),
    error_fact_types(),
    list(matching_assembly = "character", matching_name = "character", note = "character")
  ),
  normalize = c(
    list(
      row = "integer", input = "character", assembly = "character", hgvs_g = "character", shift = "character",
      allele_key = each(allele_types), edit_kind = "character", moved_by = "double",
      left_bound = "double", right_bound = "double"
    ),
    error_types(),
    error_fact_types(),
    list(address = "character", note = "character")
  ),
  transcripts = annotate_types(clinvar = FALSE, same_number = FALSE),
  search = c(
    list(
      row = "integer", input = "character", assembly = "character", canonical_set = "character", kind = "character",
      means = "character", gene = "character", transcript = "character", canonical = "logical",
      hgvs_c = "character", hgvs_p = "character", hgvs_g = "character", hgvs_g_on_y = "character",
      hgvs_g_error_code = "character", hgvs_g_error_message = "character", bases_changed = "integer",
      bases_in_reference = "integer", fits_canonical = "logical",
      canonical_has_transcript = "character", canonical_has_amino_acid = "character",
      older_count = "character", also_listed_name = "character", also_listed_variant = "character",
      also_listed_protein = "character", also_listed_clinvar_variant_id = "character",
      also_listed_clinvar_classifications = "character", also_listed_clinvar_review_status = "character",
      clinvar_status = "character", clinvar_variant_id = "character",
      clinvar_classifications = "character", clinvar_review_status = "character", clinvar_statements = "character",
      clinvar_submission_count = "character", read_as_name = "character", read_as_assembly = "character",
      read_as_assembly_from = "character", read_as_chose_default_transcript = "logical",
      read_as_other_places_count = "integer", read_as_other_places_first_name = "character",
      read_as_other_places_first_hgvs_g = "character", read_as_other_places_first_classification = "character",
      read_as_protein_agrees = "logical", read_as_rsid_agrees = "logical", read_as_also_fits = "character",
      read_as_not_compared = "character", read_as_old_name = "character",
      read_as_by_todays_numbers = "character", more = "character", note = "character", releases = "character",
      read_as_protein_agrees_on = "character"
    ),
    error_types(),
    error_fact_types(),
    same_number_types,
    list(address = "character", address_on_y = "character", answer = "list")
  ),
  g_to_c = c(
    list(
      row = "integer", input = "character", assembly = "character", canonical_set = "character", releases = each("character"),
      hgvs_g = "character", transcript = "character", catalog = "character", gene = "character",
      strand = "character", canonical = "logical", label = "character", mane_ensembl = "character",
      chosen_version = "character", hgvs_c = "character"
    ),
    location_types,
    error_types(),
    error_fact_types(),
    list(address = "character", from_splice_site = "double", gene_today = "character", note = "character")
  ),
  c_to_g = c(
    list(
      row = "integer", input = "character", assembly = "character", releases = each("character"), hgvs_g = "character",
      allele_key = each(allele_types)
    ),
    error_types(),
    error_fact_types(),
    list(address = "character", note = "character")
  ),
  c_to_p = c(
    list(
      row = "integer", input = "character", assembly = "character", releases = each("character"), transcript = "character",
      protein_prediction = "character", hgvs_p = "character", consequence = "character",
      so_terms = each("character"), codon = "integer"
    ),
    location_types,
    error_types(),
    error_fact_types(),
    list(note = "character")
  ),
  annotate = annotate_types(),
  info_assemblies = list(
    name = "character", sources = each("character"), fields = each("character"),
    releases = each("character"), catalogs = each("character"), transcript_ranking = "logical"
  )
)

# List columns the service can leave out of a reply.
unfilled <- c("so_terms", "genes_without_canonical", "error_details", "protein_error_details")

# Compares a table with the types above. Comparing two replies can't catch a wrong type they share.
# Every list column must have a filled entry to look inside, unless `missing` names it.
assert_types <- function(actual, expected, label, missing = character(0)) {
  if (is.character(expected)) {
    assert_eq(typeof(actual), expected, paste(label, "type"))
    return(invisible())
  }
  assert_eq(names(actual), names(expected), paste(label, "columns"))
  for (nm in names(expected)) {
    here <- paste0(label, "$", nm)
    type <- expected[[nm]]
    if (!inherits(type, "each")) {
      assert_types(actual[[nm]], type, here, missing)
      next
    }
    assert_eq(typeof(actual[[nm]]), "list", paste(here, "type"))
    filled <- Filter(Negate(is.null), actual[[nm]])
    # Only a tumor tier has `statements`, and a_tumor_tier_says_what_it_is_about checks their types.
    assert_true(length(filled) > 0L || nm %in% c(missing, "statements"), paste(here, "has no filled entry to check"))
    for (entry in filled) {
      assert_types(entry, type[[1L]], here, missing)
    }
  }
}

# system2 with stdout = TRUE can split a JSON line at 8,095 bytes.
python_lines <- function(code, ...) {
  output <- tempfile()
  on.exit(unlink(output))
  status <- system2(python_bin, c("-c", shQuote(code), shQuote(c(...))), stdout = output)
  if (status != 0L) stop("Python helper exited with status ", status)
  readLines(output, encoding = "UTF-8")
}

control_post <- function(base_url, path, json_body = "{}") {
  url <- paste0(base_url, path)
  body <- tempfile()
  on.exit(unlink(body))
  writeBin(charToRaw(enc2utf8(json_body)), body)
  py_code <- paste(
    "import sys, urllib.request;",
    "req = urllib.request.Request(sys.argv[1], data=open(sys.argv[2], 'rb').read(), method='POST', headers={'Content-Type': 'application/json'});",
    "print(urllib.request.urlopen(req).read().decode())"
  )
  out <- python_lines(py_code, url, body)
  paste(out, collapse = "\n")
}

control_get_calls <- function(base_url) {
  url <- paste0(base_url, "/_control/calls")
  py_code <- paste(
    "import json, sys, urllib.request",
    "data = json.loads(urllib.request.urlopen(sys.argv[1]).read().decode())",
    "print(len(data['calls']))",
    "for c in data['calls']:",
    "    print(c['method'], c['path'], c['client_port'], c['body'])",
    sep = "\n"
  )
  out <- python_lines(py_code, url)
  count <- as.integer(out[1])
  list(count = count, lines = if (length(out) > 1L) out[-1] else character(0))
}

control_reset <- function(base_url) {
  invisible(control_post(base_url, "/_control/reset"))
}

control_enqueue <- function(base_url, json_body) {
  invisible(control_post(base_url, "/_control/enqueue", json_body))
}

failures <- character()
run_test <- function(name, fn) {
  cat(sprintf("TEST %s ... ", name))
  tryCatch({
    control_reset(server_url)
    if (nzchar(server_b_url)) {
      control_reset(server_b_url)
    }
    fn()
    cat("ok\n")
  }, error = function(e) {
    failures <<- c(failures, name)
    message("FAILED ", name, " ", conditionMessage(e))
  })
}

# 1. Table row: Package — installed from tarball into empty library, registered C interface, R >= 4.2, licenses, no CLI, no request at load.
run_test("package_installed_registered_and_no_load_request", function() {
  suppressPackageStartupMessages(library(hgvssh, lib.loc = install_lib))

  pkg_dir <- normalizePath(find.package("hgvssh"), mustWork = TRUE)
  src_dir <- normalizePath(file.path(repo_root, "sdk", "r"), mustWork = FALSE)
  assert_true(!startsWith(pkg_dir, src_dir), paste("Loaded from source tree instead of clean library:", pkg_dir))

  desc <- packageDescription("hgvssh")
  assert_eq(desc$Package, "hgvssh", "Package name")
  assert_true(grepl("R \\(>= 4\\.2\\)", desc$Depends), paste("Depends must declare R (>= 4.2):", desc$Depends))

  routines <- getDLLRegisteredRoutines("hgvssh")
  assert_true(length(routines$.Call) > 0L, "Expected registered .Call routines")

  exports <- getNamespaceExports("hgvssh")
  assert_true(!("hgvs_p_to_c" %in% exports), "hgvs_p_to_c must not be exported yet")
  expected_exports <- c(
    "hgvs_configure", "hgvs_client",
    "hgvs_parse", "hgvs_validate", "hgvs_normalize", "hgvs_search", "hgvs_transcripts",
    "hgvs_gene", "hgvs_gene_variants",
    "hgvs_g_to_c", "hgvs_c_to_g", "hgvs_c_to_p", "hgvs_annotate", "hgvs_canonical", "hgvs_flatten", "hgvs_info"
  )
  for (fn_name in expected_exports) {
    assert_true(fn_name %in% exports, paste("Missing export:", fn_name))
  }

  # Loading hgvssh makes zero network requests even if HGVS_URL points to a closed port.
  status <- system2(
    file.path(R.home("bin"), "Rscript"),
    c("--vanilla", "-e", shQuote(sprintf("Sys.setenv(HGVS_URL='http://127.0.0.1:1'); library(hgvssh, lib.loc = %s)", deparse(install_lib))))
  )
  assert_eq(status, 0L, "Package load must not contact network")
})

# 2. Table row: Functions — all 9 functions, session & explicit client, one POST per single lookup.
run_test("all_nine_functions_one_post_per_single_lookup", function() {
  hgvs_configure(url = server_url, assembly = "GRCh38")

  # 1. hgvs_info
  info <- hgvs_info()
  assert_eq(info$version, "0.1.0", "info version")
  assert_eq(info$limits$max_batch_size, 25, "info max_batch_size")
  assert_no_factors(info$assemblies, "info assemblies")
  assert_eq(info$assemblies$name, c("GRCh38", "GRCh37"), "info assembly names")
  assert_eq(info$assemblies$catalogs[[1L]], "refseq", "info catalogs")
  assert_eq(info$assemblies$transcript_ranking, c(TRUE, FALSE), "info transcript_ranking")
  assert_eq(unname(info$assemblies$releases[[1L]]["names"]), "2026-12-23", "info releases names")

  # 2. hgvs_parse
  p <- hgvs_parse("NC_000001.11:g.942934A>T")
  assert_no_factors(p, "parse")
  assert_eq(nrow(p), 1L, "parse single nrow")
  assert_eq(p$hgvs, "NC_000001.11:g.942934A>T", "parse hgvs")
  assert_eq(p$syntax, "hgvs.g", "parse syntax")
  assert_eq(p$predicted, FALSE, "parse predicted")
  assert_true(is.na(p$error_code), "parse error_code NA")

  # 3. hgvs_validate
  v <- hgvs_validate("NC_000001.11:g.942934A>T", assembly = "GRCh38", check_ref = FALSE)
  assert_no_factors(v, "validate")
  assert_eq(nrow(v), 1L, "validate single nrow")
  assert_eq(v$valid, TRUE, "validate valid")
  assert_true(is.na(v$reference_ok), "validate unchecked reference_ok NA")

  # 4. hgvs_normalize
  n <- hgvs_normalize("NC_000001.11:g.12722688_12722689delTT", shift = "5prime")
  assert_no_factors(n, "normalize")
  assert_eq(nrow(n), 1L, "normalize single nrow")
  assert_eq(n$moved_by, -5, "normalize moved_by")
  assert_eq(n$allele_key[[1]]$pos, 12722695, "normalize allele_key pos")

  # 5. hgvs_transcripts
  txs <- hgvs_transcripts("NC_000001.11:g.2000000C>T")
  assert_no_factors(txs, "transcripts")
  assert_eq(nrow(txs), 1L, "transcripts single nrow")
  assert_true(is.data.frame(txs$names[[1]]), "transcripts list col holds data.frame")
  assert_eq(nrow(txs$names[[1]]), 2L, "transcripts hit count")
  assert_eq(txs$names[[1]]$label, c("mane_select", NA_character_), "transcripts label")
  assert_eq(txs$names[[1]]$canonical, c(TRUE, FALSE), "transcripts default")
  assert_eq(hgvs_canonical(txs)$mane_ensembl, "ENST00000682832.2", "transcripts MANE partner")

  unknown <- tryCatch(hgvs_g_to_c("NC_000007.14:g.140753336A>T", tx = "NM_001374258.1"), error = identity)
  assert_true(inherits(unknown, "error") && grepl("tx", conditionMessage(unknown)), "reject unknown tx")

  # 6. hgvs_g_to_c
  g2c <- hgvs_g_to_c("NC_000007.14:g.140753336A>T", transcript = "NM_004333.6", assembly = "GRCh38", normalize = TRUE)
  assert_no_factors(g2c, "g_to_c")
  assert_eq(g2c$transcript, "NM_004333.6", "g_to_c explicit transcript")
  assert_eq(g2c$label, "mane_select", "g_to_c label")
  assert_eq(g2c$canonical, TRUE, "g_to_c canonical")
  assert_eq(g2c$hgvs_c, "NM_004333.6:c.1799T>A", "g_to_c hgvs_c")
  assert_eq(g2c$mane_ensembl, "ENST00000646891.2", "g_to_c MANE partner")
  assert_eq(g2c$location_number, 15L, "g_to_c number")

  # 7. hgvs_c_to_g
  c2g <- hgvs_c_to_g("NM_004333.6:c.1799T>A", in_par = "X", normalize = TRUE)
  assert_no_factors(c2g, "c_to_g")
  assert_eq(c2g$hgvs_g, "NC_000007.14:g.140753336A>T", "c_to_g hgvs_g")
  assert_eq(c2g$allele_key[[1]]$chrom, "X", "c_to_g in_par chrom")

  # 8. hgvs_c_to_p
  c2p <- hgvs_c_to_p("NM_004333.6:c.1799T>A", three_letter = FALSE, predicted = FALSE)
  assert_no_factors(c2p, "c_to_p")
  assert_eq(c2p$hgvs_p, "NP_004324.2:p.V600E", "c_to_p hgvs_p")
  assert_eq(c2p$protein_prediction, "known", "c_to_p prediction")
  assert_eq(c2p$codon, 600L, "c_to_p codon")
  assert_eq(c2p$location_region, "exon", "c_to_p region")
  assert_eq(c2p$location_number, 15L, "c_to_p number")
  assert_eq(c2p$location_total, 18L, "c_to_p total")
  assert_eq(c2p$so_terms[[1]], "SO:0001583", "c_to_p so_terms")

  # 9. hgvs_annotate
  ann <- hgvs_annotate(
    "chr7|140753336|A|T",
    assembly = "GRCh38",
    transcripts = "canonical",
    fields = c("names", "clinvar")
  )
  assert_no_factors(ann, "annotate")
  assert_eq(nrow(ann), 1L, "annotate single nrow")
  canon <- hgvs_canonical(ann)
  assert_eq(canon$protein_prediction, "known", "annotate protein_prediction")
  assert_eq(canon$hgvs_p, "NP_004324.2:p.(Val600Glu)", "annotate hgvs_p")
  assert_eq(ann$clinvar[[1L]]$variant_id[1L], 13961, "annotate clinvar variant_id")

  # Exactly 9 HTTP calls total (1 per lookup, zero discovery calls).
  calls <- control_get_calls(server_url)
  assert_eq(calls$count, 9L, "Expected exactly 9 HTTP calls for 9 single operations")
  assert_true(grepl('"transcript"[ ]*:[ ]*"NM_004333[.]6"', calls$lines[[6L]]), "g_to_c sends explicit transcript")

  # Same 9 operations via isolated client.
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  assert_eq(hgvs_info(client = cli)$version, "0.1.0", "client info")
  assert_eq(hgvs_parse("NP_004324.2:p.(V600E)", client = cli)$hgvs, "NP_004324.2:p.(Val600Glu)", "client parse")
  assert_eq(hgvs_validate("NC_000001.11:g.942934A>T", client = cli)$valid, FALSE, "client validate mismatch")
  assert_eq(hgvs_normalize("NC_000001.11:g.12722688_12722689delTT", client = cli)$shift, "3prime", "client normalize")
  assert_eq(hgvs_transcripts("NC_000001.11:g.2000000C>T", client = cli)$canonical_set, "mane", "client transcripts")
  assert_eq(hgvs_g_to_c("NC_000007.14:g.140753336A>T", client = cli)$transcript, "NM_004333.6", "client g_to_c")
  assert_eq(hgvs_c_to_g("NM_004333.6:c.1799T>A", client = cli)$hgvs_g, "NC_000007.14:g.140753336A>T", "client c_to_g")
  assert_eq(hgvs_c_to_p("NM_004333.6:c.1799T>A", client = cli)$codon, 600L, "client c_to_p")
  assert_eq(
    hgvs_annotate(
      "chr7|140753336|A|T",
      transcripts = "canonical",
      fields = c("names", "clinvar"),
      client = cli
    )$clinvar[[1L]]$variant_id[1L],
    13961,
    "client annotate"
  )
  calls2 <- control_get_calls(server_url)
  assert_eq(calls2$count, 18L, "Expected 18 total HTTP calls")
  hgvs_configure()
})

# 3. Table row: Settings — precedence (argument > env > profile > file > default), isolation, API key refusal without leak.
run_test("settings_precedence_isolation_and_secret_hygiene", function() {
  cfg <- tempfile(fileext = ".toml")
  on.exit(unlink(cfg), add = TRUE)
  writeLines(c(
    sprintf('url = "%s"', server_url),
    'assembly = "GRCh37"',
    'profile = "clinvar_only"',
    'fields = ["names.protein.hgvs_p"]',
    'batch_size = 5',
    'max_retries = 0',
    '',
    '[profiles.clinvar_only]',
    'assembly = "GRCh38"',
    'fields = ["clinvar.records.variant_id"]',
    'batch_size = 3',
    '',
    '[profiles.both]',
    sprintf('url = "%s"', server_b_url),
    'fields = ["names", "clinvar"]'
  ), cfg)

  # File + default profile ("clinvar_only").
  c_file <- hgvs_client(config = cfg)
  ann_file <- hgvs_annotate("NM_999999999.1:c.4G>A", client = c_file)
  assert_eq(ann_file$assembly, "GRCh38", "profile assembly")
  assert_true("clinvar" %in% names(ann_file), "profile clinvar column")
  assert_true(!("names" %in% names(ann_file)), "profile omits names")
  close(c_file)

  # Env overrides profile/file.
  old_env <- Sys.getenv(c("HGVS_CONFIG", "HGVS_PROFILE", "HGVS_ASSEMBLY", "HGVS_FIELDS", "HGVS_API_KEY"), unset = NA)
  on.exit({
    for (nm in names(old_env)) {
      if (is.na(old_env[[nm]])) Sys.unsetenv(nm) else do.call(Sys.setenv, setNames(list(old_env[[nm]]), nm))
    }
    hgvs_configure()
  }, add = TRUE)

  Sys.setenv(HGVS_CONFIG = cfg, HGVS_PROFILE = "both", HGVS_ASSEMBLY = "GRCh37", HGVS_FIELDS = "clinvar.records.variant_id")
  c_env <- hgvs_client()
  ann_env <- hgvs_annotate("NM_999999999.1:c.4G>A", client = c_env)
  assert_eq(ann_env$assembly, "GRCh37", "env assembly override")
  assert_eq(control_get_calls(server_b_url)$count, 1L, "env profile routes to server_b")
  close(c_env)

  # Explicit client isolated from hgvs_configure().
  hgvs_configure(url = server_url, assembly = "GRCh38", fields = "names")
  c_arg <- hgvs_client(
    url = server_b_url,
    assembly = "GRCh38",
    fields = c("names.protein.hgvs_p", "clinvar.records.classifications")
  )
  ann_arg <- hgvs_annotate("NM_999999999.1:c.4G>A", client = c_arg)
  recs <- ann_arg$clinvar[[1L]]
  assert_true(is.data.frame(recs), "clinvar records is data.frame")
  assert_eq(recs$classifications[[1L]]$text, c("Pathogenic", NA_character_), "classification null preserved as NA")
  close(c_arg)

  ann_sess <- hgvs_annotate("NM_999999999.1:c.4G>A")
  assert_true("names" %in% names(ann_sess), "session client stayed isolated")
  assert_true(!("clinvar" %in% names(ann_sess)), "session client kept names-only")

  # Sentinel API key is refused locally without sending requests or leaking sentinel.
  sentinel <- "super-secret-sentinel-value-r"
  Sys.setenv(HGVS_API_KEY = sentinel)
  before_calls <- control_get_calls(server_url)$count
  err <- tryCatch({
    hgvs_client(url = server_url)
    NULL
  }, error = function(e) e)
  assert_true(inherits(err, "hgvs_config_error"), "API key error class")
  assert_true(inherits(err, "hgvs_error"), "API key error inherits hgvs_error")
  assert_true(!grepl(sentinel, conditionMessage(err), fixed = TRUE), "Sentinel leaked in error message")
  assert_eq(control_get_calls(server_url)$count, before_calls, "No request sent when API key refused")
  Sys.unsetenv("HGVS_API_KEY")

  # Plain HTTP on a private network needs allow_insecure_http. LOCALHOST reaches this computer,
  # but isn't one of the names for it that the client knows.
  private_url <- sub("127.0.0.1", "LOCALHOST", server_url, fixed = TRUE)
  err_http <- tryCatch({ hgvs_client(url = private_url); NULL }, error = function(e) e)
  assert_true(inherits(err_http, "hgvs_config_error"), "plain HTTP error class")
  assert_true(grepl("allow_insecure_http", conditionMessage(err_http), fixed = TRUE), "plain HTTP names the setting")
  err_key <- tryCatch({
    hgvs_client(url = private_url, allow_insecure_http = TRUE, api_key = sentinel)
    NULL
  }, error = function(e) e)
  assert_true(inherits(err_key, "hgvs_config_error"), "no key goes over plain HTTP")
  assert_eq(control_get_calls(server_url)$count, before_calls, "no request over plain HTTP yet")
  c_http <- hgvs_client(url = private_url, allow_insecure_http = TRUE)
  assert_true(is.na(hgvs_parse("NC_000001.11:g.942934A>T", client = c_http)$error_code), "allowed plain HTTP answers")
  close(c_http)

  # Setting validation messages match the shared SDK wording.
  err_bs <- tryCatch({ hgvs_client(url = server_url, batch_size = 0L); NULL }, error = function(e) e)
  assert_eq(conditionMessage(err_bs), "batch_size must be a positive whole number (1 or greater).", "batch_size error message")
  err_mr <- tryCatch({ hgvs_client(url = server_url, max_retries = -1L); NULL }, error = function(e) e)
  assert_eq(conditionMessage(err_mr), "max_retries must be a whole number from 0 to 4294967295.", "max_retries error message")
  err_to <- tryCatch({ hgvs_client(url = server_url, timeout_ms = 0L); NULL }, error = function(e) e)
  assert_eq(conditionMessage(err_to), "timeout_ms must be a whole number of milliseconds from 1 to 4294967295.", "timeout_ms error message")
  typo <- hgvs_client(url = server_url, fields = "clnvar")
  on.exit(close(typo), add = TRUE)
  err_fld <- tryCatch(hgvs_annotate("test", client = typo), error = identity)
  assert_true(inherits(err_fld, "hgvs_config_error"), "bad field error class")
  assert_true(grepl("clnvar", conditionMessage(err_fld), fixed = TRUE) && grepl("clinvar", conditionMessage(err_fld), fixed = TRUE), "bad field message names value and suggests nearest")
})

# 4. Table rows: Reply (1 row per input, duplicates kept, no factors), Columns (identical types for rbind), Refused input (single & batch), NA in input (not sent), character(0) (no request).
run_test("reply_columns_rbind_refused_na_and_empty", function() {
  cli <- hgvs_client(url = server_url, batch_size = 25L)
  on.exit(close(cli), add = TRUE)

  # character(0) makes zero requests across all 9 vectorized functions.
  empty_parse <- hgvs_parse(character(0), client = cli)
  empty_val <- hgvs_validate(character(0), client = cli)
  empty_norm <- hgvs_normalize(character(0), client = cli)
  empty_search <- hgvs_search(character(0), client = cli)
  empty_tx <- hgvs_transcripts(character(0), client = cli)
  empty_g2c <- hgvs_g_to_c(character(0), client = cli)
  empty_c2g <- hgvs_c_to_g(character(0), client = cli)
  empty_c2p <- hgvs_c_to_p(character(0), client = cli)
  explicit <- hgvs_annotate(character(0), fields = c("names", "clinvar"), client = cli)
  assert_types(explicit, annotate_types(), "explicit names and ClinVar", missing = names(explicit))
  empty_ann <- hgvs_annotate(character(0), client = cli)
  assert_eq(control_get_calls(server_url)$count, 0L, "character(0) must send zero requests")
  empties <- list(
    parse = empty_parse, validate = empty_val, normalize = empty_norm, search = empty_search,
    transcripts = empty_tx,
    g_to_c = empty_g2c, c_to_g = empty_c2g, c_to_p = empty_c2p, annotate = empty_ann
  )
  for (op in names(empties)) {
    df <- empties[[op]]
    assert_no_factors(df, "empty")
    assert_eq(nrow(df), 0L, "empty nrow must be 0")
    assert_types(df, table_types[[op]], paste("empty", op), missing = names(df))
  }

  # All-NA vector makes zero requests and returns error rows.
  na_only <- hgvs_parse(c(NA_character_, NA_character_), client = cli)
  assert_eq(control_get_calls(server_url)$count, 0L, "all-NA input must send zero requests")
  assert_eq(nrow(na_only), 2L, "all-NA nrow")
  assert_true(all(is.na(na_only$input)), "all-NA input column is NA")
  assert_eq(na_only$error_code, c("invalid_input", "invalid_input"), "all-NA error_code")
  assert_true(all(!is.na(na_only$error_message)), "all-NA error_message populated")
  assert_true(all(is.na(na_only$hgvs)), "all-NA answer columns NA")

  # Single refused input returns 1-row data.frame with error_code/error_message and NA elsewhere.
  single_bad <- hgvs_parse("not-hgvs", client = cli)
  assert_eq(nrow(single_bad), 1L, "single refused nrow")
  assert_eq(single_bad$input, "not-hgvs", "single refused input")
  assert_eq(single_bad$error_code, "invalid_input", "single refused error_code")
  assert_true(nzchar(single_bad$error_message), "single refused error_message")
  assert_true(is.na(single_bad$syntax), "single refused syntax NA")
  assert_true(is.na(single_bad$hgvs), "single refused hgvs NA")
  assert_true(is.na(single_bad$predicted), "single refused predicted NA")
  assert_true(is.null(single_bad$edit[[1]]), "single refused edit NULL")

  # Every HTTP 422 for a single variant acts like a refused batch row (including limit codes),
  # while HTTP 413 stays an error.
  control_enqueue(
    server_url,
    paste0(
      '[',
      '{"status":422,"body":{"status":"error","error":{"code":"limit_exceeded","message":"Variant exceeds max_hgvs_len"}}},',
      '{"status":200,"body":{"results":[',
        '{"status":"ok","input":"NC_000001.11:g.942934A>T","syntax":"hgvs.g","hgvs":"NC_000001.11:g.942934A>T","accession":"NC_000001.11","molecule":"g","location":{"kind":"point","pos":942934},"edit":{"kind":"sub","ref":"A","alt":"T"},"predicted":false},',
        '{"status":"error","input":"too-long-variant","error":{"code":"limit_exceeded","message":"Variant exceeds max_hgvs_len"}}',
      ']}},',
      '{"status":422,"body":{"status":"error","error":{"code":"limit.indel_span","message":"Indel span exceeds limit"}}},',
      '{"status":422,"body":{"status":"error","error":{"code":"future_refusal_code","message":"Future 422 code"}}}',
      ']'
    )
  )
  single_lim <- hgvs_parse("too-long-variant", client = cli)
  batch_lim <- hgvs_parse(c("NC_000001.11:g.942934A>T", "too-long-variant"), client = cli)
  batch_lim_row <- batch_lim[2L, , drop = FALSE]
  row.names(batch_lim_row) <- NULL
  assert_eq(c(single_lim$row, batch_lim_row$row), 1:2, "each row says its own position")
  batch_lim_row$row <- 1L
  assert_eq(single_lim, batch_lim_row, "single 422 limit_exceeded matches batch row")

  single_span <- hgvs_normalize("NC_000001.11:g.1_200000del", client = cli)
  assert_eq(nrow(single_span), 1L, "single 422 limit.indel_span nrow")
  assert_eq(single_span$error_code, "limit.indel_span", "single 422 limit.indel_span code")
  assert_true(is.na(single_span$hgvs_g), "single 422 limit.indel_span hgvs_g NA")

  single_future <- hgvs_parse("future-refusal", client = cli)
  assert_eq(nrow(single_future), 1L, "single 422 arbitrary code nrow")
  assert_eq(single_future$error_code, "future_refusal_code", "single 422 arbitrary code")

  # Mixed vector with duplicates, refused input, protein without location, and NA (NA not sent).
  control_reset(server_url)
  mixed_in <- c(
    "NC_000001.11:g.942934A>T",
    NA_character_,
    "not-hgvs",
    "NP_004324.2:p.(V600E)",
    "NC_000001.11:g.942934A>T"
  )
  mixed <- hgvs_parse(mixed_in, client = cli)
  assert_no_factors(mixed, "mixed parse")
  assert_eq(nrow(mixed), 5L, "mixed nrow preserves duplicates and NA")
  assert_eq(mixed$input, mixed_in, "mixed input column matches caller vector")
  assert_eq(mixed$hgvs[c(1, 4, 5)], c("NC_000001.11:g.942934A>T", "NP_004324.2:p.(Val600Glu)", "NC_000001.11:g.942934A>T"), "mixed hgvs")
  assert_true(is.na(mixed$error_code[1]) && is.na(mixed$error_code[4]) && is.na(mixed$error_code[5]), "good rows have NA error_code")
  assert_eq(mixed$error_code[c(2, 3)], c("invalid_input", "invalid_input"), "NA and refused rows have error_code")
  assert_true(is.null(mixed$location[[4]]), "protein parse has NULL location")
  assert_true(!is.null(mixed$location[[1]]), "genomic parse has non-NULL location")

  # Verify NA was NOT sent over the wire (only 4 variants sent in 1 batch POST).
  sent <- control_get_calls(server_url)
  assert_eq(sent$count, 1L, "Mixed vector sent in one batch POST")
  assert_true(!grepl("null", sent$lines[1], fixed = TRUE), "NA must not be sent as null")
  assert_true(grepl("NP_004324.2", sent$lines[1], fixed = TRUE), "Valid variants sent")

  # Column set & types match across empty, single ok, single bad, NA-only, and mixed -> rbind works!
  single_ok <- hgvs_parse("NC_000001.11:g.942934A>T", client = cli)
  for (df in list(single_ok, single_bad, na_only, mixed)) {
    assert_eq(names(df), names(empty_parse), "parse column names identical")
    assert_eq(vapply(df, typeof, ""), vapply(empty_parse, typeof, ""), "parse column types identical")
  }
  combined <- rbind(empty_parse, single_ok, single_bad, na_only, mixed)
  assert_eq(nrow(combined), 9L, "rbind combined nrow")
  assert_no_factors(combined, "rbind combined")
})

# 5. Table row: Nested answers (transcripts data.frame per row, empty search, refused placement, validate issues).
run_test("nested_answers_transcripts_and_validate_issues", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)

  # Synthetic names exercise the empty, unassigned and refused placements.
  empty_tx_reply <- paste0(
    '{"status":"ok","input":"NC_000001.11:g.1A>T","assembly":"GRCh38",',
    '"hgvs_g":"NC_000001.11:g.1A>T","releases":{"names":"2026-12-23"},"names_available":0,"names":[]}'
  )
  mixed_tx_reply <- paste0(
    '{"status":"ok","input":"NC_000001.11:g.2A>T","assembly":"GRCh38",',
    '"hgvs_g":"NC_000001.11:g.2A>T","releases":{"names":"2026-12-23"},"names_available":2,"names":[',
    '{"transcript":"NM_001.1","gene":"G1","catalog":"refseq","strand":"+","canonical":true,',
    '"label":"future designation","hgvs_c":"NM_001.1:c.1A>T"},',
    '{"transcript":"NM_002.1","gene":"G2","catalog":"refseq","strand":"-","canonical":false,',
    '"error":{"code":"not_found","message":"Unmapped"}}',
    ']}'
  )
  control_enqueue(server_url, sprintf('[{"status":200,"body":%s},{"status":200,"body":%s}]', empty_tx_reply, mixed_tx_reply))

  tx_empty <- hgvs_transcripts("NC_000001.11:g.1A>T", client = cli)
  tx_mixed <- hgvs_transcripts("NC_000001.11:g.2A>T", client = cli)
  tx_overlap <- hgvs_transcripts("NC_000001.11:g.2000000C>T", client = cli)

  assert_eq(nrow(tx_empty$names[[1]]), 0L, "empty search has 0-row inner data.frame")
  assert_eq(names(tx_empty$names[[1]]), names(tx_overlap$names[[1]]), "inner transcript columns match")
  assert_eq(vapply(tx_empty$names[[1]], typeof, ""), vapply(tx_overlap$names[[1]], typeof, ""), "inner transcript types match")

  inner_joined <- rbind(tx_empty$names[[1]], tx_mixed$names[[1]], tx_overlap$names[[1]])
  assert_eq(nrow(inner_joined), 4L, "rbind of inner transcript data.frames")
  assert_eq(is.na(inner_joined$hgvs_c), c(FALSE, TRUE, FALSE, FALSE), "refused placement has no description")
  assert_eq(is.na(inner_joined$error_code), c(TRUE, FALSE, TRUE, TRUE), "only the refused placement has an error")
  assert_eq(hgvs_canonical(tx_mixed)$label, "future designation", "preserve unknown label")
  assert_eq(inner_joined$error_code[2], "not_found", "refused placement error_code")
  assert_true(is.na(inner_joined$location_region[1]), "unassigned placement region NA")

  # Validate mismatch returns valid = FALSE with issues data.frame (not an error row).
  val <- hgvs_validate("NC_000001.11:g.942934A>T", check_ref = TRUE, client = cli)
  assert_eq(val$valid, FALSE, "validate mismatch valid=FALSE")
  assert_true(is.na(val$error_code), "validate mismatch is not a refusal row")
  assert_true(is.data.frame(val$issues[[1]]), "validate issues is data.frame")
  assert_eq(val$issues[[1]]$code, "reference_mismatch", "validate issue code")
})

# 6. Table row: Protein answer — prediction is known/unknown/absent, hgvs_p is NA when absent.
run_test("protein_three_way_prediction", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)

  vars <- c("NM_004333.6:c.1799T>A", "NM_004333.6:c.1A>G", "NM_004333.6:c.1860+1G>A", "NM_004333.6:c.1860+20T>C")
  c2p <- hgvs_c_to_p(vars, client = cli)
  assert_eq(c2p$protein_prediction, c("known", "unknown", "unknown", "absent"), "c_to_p 3-way prediction")
  assert_eq(
    c2p$hgvs_p, c("NP_004324.2:p.(Val600Glu)", "NP_004324.2:p.(Met1?)", "NP_004324.2:p.?", NA_character_),
    "c_to_p hgvs_p NA when absent"
  )
  assert_eq(c2p$consequence, c("missense", "start_codon", "splice_donor", "intronic"), "c_to_p consequences")

  # What an older service says about three of them.
  vars <- vars[1:3]
  ann_batch <- paste0(
    '{"assembly":"GRCh38","canonical_set":"mane","releases":{"names":"2026-12-23"},"results":[',
    '{"status":"ok","input":"NM_004333.6:c.1799T>A","hgvs_g":"NC_000007.14:g.140753336A>T",',
    '"names":[{"transcript":"NM_004333.6","gene":"BRAF","canonical":true,',
    '"hgvs_c":"NM_004333.6:c.1799T>A","protein":{"prediction":"known","hgvs_p":"NP_004324.2:p.(Val600Glu)"}}],"names_available":1},',
    '{"status":"ok","input":"NM_004333.6:c.1A>G","hgvs_g":"NC_000007.14:g.140924703T>C",',
    '"names":[{"transcript":"NM_004333.6","gene":"BRAF","canonical":true,',
    '"hgvs_c":"NM_004333.6:c.1A>G","protein":{"prediction":"unknown","hgvs_p":"NP_004324.2:p.?"}}],"names_available":1},',
    '{"status":"ok","input":"NM_004333.6:c.1860+1G>A","hgvs_g":"NC_000007.14:g.140753274C>T",',
    '"names":[{"transcript":"NM_004333.6","gene":"BRAF","canonical":true,',
    '"hgvs_c":"NM_004333.6:c.1860+1G>A","protein":{"prediction":"absent"}}],"names_available":1}',
    ']}'
  )
  control_enqueue(server_url, sprintf('[{"status":200,"body":%s}]', ann_batch))

  ann <- hgvs_annotate(vars, fields = "names.protein.hgvs_p", client = cli)
  canons <- hgvs_canonical(ann)
  assert_eq(vapply(canons, function(x) x$protein_prediction, character(1L)), c("known", "unknown", "absent"), "annotate 3-way prediction")
  assert_eq(vapply(canons, function(x) x$hgvs_p, character(1L)), c("NP_004324.2:p.(Val600Glu)", "NP_004324.2:p.?", NA_character_), "annotate hgvs_p NA when absent")
})

# 7. Table row: Failed request — R conditions, class chain, metadata, and later chunk completed + first_unfinished.
run_test("failed_request_conditions_and_later_chunk_partial", function() {
  cli <- hgvs_client(url = server_url, batch_size = 2L, parallel = 1L, max_retries = 0L)
  on.exit(close(cli), add = TRUE)

  # 401 -> hgvs_auth_error
  control_enqueue(server_url, '[{"status":401,"headers":{"X-Request-Id":"req-auth"},"body":{"error":{"code":"auth_required","message":"Missing token"}}}]')
  err_auth <- tryCatch({ hgvs_parse("v1", client = cli); NULL }, error = function(e) e)
  assert_eq(class(err_auth)[1:3], c("hgvs_auth_error", "hgvs_error", "error"), "auth error classes")
  assert_eq(err_auth$code, "auth_required", "auth code")
  assert_eq(err_auth$status, 401L, "auth status")
  assert_eq(err_auth$request_id, "req-auth", "auth request_id")

  # 429 -> hgvs_rate_limit_error with retry_after_seconds in details
  control_enqueue(server_url, '[{"status":429,"headers":{"Retry-After":"7","X-Request-Id":"req-429"},"body":{"error":{"code":"rate_limited","message":"Slow down"}}}]')
  err_rl <- tryCatch({ hgvs_parse("v1", client = cli); NULL }, error = function(e) e)
  assert_eq(class(err_rl)[1:3], c("hgvs_rate_limit_error", "hgvs_error", "error"), "rate limit classes")
  assert_eq(err_rl$status, 429L, "rate limit status")
  assert_eq(err_rl$details$retry_after_seconds, 7, "rate limit retry_after_seconds")

  # 413 -> hgvs_limit_error
  control_enqueue(server_url, '[{"status":413,"body":{"error":{"code":"limit_exceeded","message":"Batch too large","details":{"dimension":"batch_size"}}}}]')
  err_lim <- tryCatch({ hgvs_parse("v1", client = cli); NULL }, error = function(e) e)
  assert_eq(class(err_lim)[1:3], c("hgvs_limit_error", "hgvs_error", "error"), "limit error classes")
  assert_eq(err_lim$details$dimension, "batch_size", "limit error details")

  # A field that nobody knows is kept as JSON.
  control_enqueue(server_url, '[{"status":503,"body":{"error":{"code":"service_unavailable","message":"Later","new_field":{"b":1,"a":2}},"beside_it":[1]}}]')
  err_newer <- tryCatch(hgvs_parse("chr7|1|A|T", client = cli), error = identity)
  assert_eq(c(err_newer$code, err_newer$more), c("service_unavailable", '{"beside_it":[1],"error":{"new_field":{"a":2,"b":1}}}'), "a newer field of an error")

  # 502 non-JSON -> hgvs_transport_error
  control_enqueue(server_url, '[{"status":502,"body":"<html>Bad Gateway</html>"}]')
  err_502 <- tryCatch({ hgvs_parse("v1", client = cli); NULL }, error = function(e) e)
  assert_eq(class(err_502)[1:3], c("hgvs_transport_error", "hgvs_error", "error"), "502 transport classes")
  assert_eq(err_502$status, 502L, "502 status")

  # 404 on hgvs_info -> hgvs_not_found_error
  control_enqueue(server_url, '[{"status":404,"body":{"error":{"code":"not_found","message":"Missing"}}}]')
  err_nf <- tryCatch({ hgvs_info(client = cli); NULL }, error = function(e) e)
  assert_eq(class(err_nf)[1:3], c("hgvs_not_found_error", "hgvs_error", "error"), "not_found classes")

  # Later chunk failure carries completed data.frame and 1-based first_unfinished.
  chunk1 <- paste0(
    '{"assembly":"GRCh38","releases":{"clinvar":"synthetic"},"results":[',
    '{"status":"ok","input":"v1","hgvs_g":"NC_000001.11:g.1A>G","clinvar":{"records":[{"variant_id":101}]}},',
    '{"status":"error","input":"v2","error":{"code":"invalid_input","message":"Bad input v2"}}',
    ']}'
  )
  chunk2 <- '{"error":{"code":"service_unavailable","message":"Backend down"}}'
  control_enqueue(
    server_url,
    sprintf('[{"status":200,"body":%s},{"status":503,"headers":{"X-Request-Id":"req-chunk-2"},"body":%s}]', chunk1, chunk2)
  )
  err_chunk <- tryCatch({
    hgvs_annotate(c("v1", "v2", "v3", "v4", "v5"), fields = "clinvar.records.variant_id", client = cli)
    NULL
  }, error = function(e) e)
  assert_eq(class(err_chunk)[1:3], c("hgvs_transport_error", "hgvs_error", "error"), "chunk2 error classes")
  assert_eq(err_chunk$code, "service_unavailable", "chunk2 code")
  assert_eq(err_chunk$status, 503L, "chunk2 status")
  assert_eq(err_chunk$request_id, "req-chunk-2", "chunk2 request_id")
  assert_eq(err_chunk$first_unfinished, 3L, "chunk2 first_unfinished")
  assert_true(is.data.frame(err_chunk$completed), "chunk2 completed is data.frame")
  assert_eq(nrow(err_chunk$completed), 2L, "chunk2 completed nrow")
  assert_eq(err_chunk$completed$row, 1:2, "chunk2 completed row")
  assert_eq(err_chunk$completed$clinvar[[1L]]$variant_id, 101, "chunk2 completed row 1 value")
  assert_true(is.null(err_chunk$completed$clinvar[[2L]]), "chunk2 completed row 2 NULL")
  assert_eq(err_chunk$completed$error_code, c(NA_character_, "invalid_input"), "chunk2 completed error_code")
})

# 8. Table row: parallel::mclapply — child opens its own connection.
run_test("parallel_mclapply_child_opens_own_connection", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)

  # Parent call establishes keep-alive connection.
  p0 <- hgvs_parse("NC_000001.11:g.942934A>T", client = cli)
  assert_eq(p0$hgvs, "NC_000001.11:g.942934A>T", "parent parse before workers")
  parent_calls <- control_get_calls(server_url)
  parent_port <- strsplit(parent_calls$lines[1], " ")[[1]][3]

  if (.Platform$OS.type == "windows") {
    pool <- parallel::makePSOCKcluster(2L)
    on.exit(parallel::stopCluster(pool), add = TRUE)
    res <- parallel::clusterCall(pool, function() {
      library(hgvssh, lib.loc = Sys.getenv("HGVS_INSTALL_LIB"))
      child <- hgvs_client(url = Sys.getenv("HGVS_TEST_URL"))
      on.exit(close(child))
      df <- hgvs_parse("NC_000001.11:g.942934A>T", client = child)
      list(pid = Sys.getpid(), hgvs = df$hgvs)
    })
  } else {
    res <- parallel::mclapply(
      1:2,
      function(i) {
        df <- hgvs_parse("NC_000001.11:g.942934A>T", client = cli)
        list(pid = Sys.getpid(), hgvs = df$hgvs)
      },
      mc.cores = 2L
    )
  }
  assert_eq(length(res), 2L, "parallel worker returned 2 results")
  for (item in res) {
    assert_true(is.list(item) && !inherits(item, "try-error"), "parallel worker child succeeded")
    assert_eq(item$hgvs, "NC_000001.11:g.942934A>T", "parallel worker child hgvs")
    assert_true(item$pid != Sys.getpid(), "parallel worker ran in child process")
  }

  all_calls <- control_get_calls(server_url)
  assert_eq(all_calls$count, 3L, "parent + 2 child calls")
  child_ports <- vapply(all_calls$lines[2:3], function(line) strsplit(line, " ")[[1]][3], "")
  assert_true(all(child_ports != parent_port), paste("Child reused parent socket port:", parent_port, paste(child_ports, collapse = ",")))

  # Parent client still works after mclapply.
  p1 <- hgvs_parse("NP_004324.2:p.(V600E)", client = cli)
  assert_eq(p1$hgvs, "NP_004324.2:p.(Val600Glu)", "parent parse after workers")
})

# 9. Table row: Client saved with saveRDS and read back — clear error, not a crash.
run_test("saveRDS_readRDS_client_clear_error_not_crash", function() {
  cli <- hgvs_client(url = server_url)
  rds_path <- tempfile(fileext = ".rds")
  on.exit({ close(cli); unlink(rds_path) }, add = TRUE)

  saveRDS(cli, rds_path)
  restored <- readRDS(rds_path)

  err <- tryCatch({
    hgvs_parse("NC_000001.11:g.942934A>T", client = restored)
    NULL
  }, error = function(e) e)
  assert_true(inherits(err, "hgvs_config_error"), "restored client throws hgvs_config_error")
  assert_true(inherits(err, "hgvs_error"), "restored client inherits hgvs_error")
  assert_true(grepl("serializ|restor|saveRDS", conditionMessage(err), ignore.case = TRUE), paste("Expected clear message, got:", conditionMessage(err)))

  # Closing a restored client must not crash either.
  invisible(close(restored))
})

# 10. Non-quadratic 10,000-row column construction test.
run_test("ten_thousand_variants_column_construction", function() {
  cli <- hgvs_client(url = server_url, batch_size = 2000L)
  on.exit(close(cli), add = TRUE)

  n <- 10000L
  inputs <- rep("NC_000001.11:g.942934A>T", n)
  df <- hgvs_parse(inputs, client = cli)
  assert_no_factors(df, "10k parse")
  assert_eq(nrow(df), n, "10k nrow")
  assert_eq(df$hgvs[1], "NC_000001.11:g.942934A>T", "10k first row")
  assert_eq(df$hgvs[n], "NC_000001.11:g.942934A>T", "10k last row")
  assert_eq(control_get_calls(server_url)$count, 5L, "10k variants sent in 5 chunks of 2000")
})

read_fixture <- function(rel) {
  paste(readLines(file.path(repo_root, "conformance", rel), warn = FALSE), collapse = "\n")
}

enqueue_fixtures <- function(paths) {
  bodies <- vapply(paths, read_fixture, character(1L))
  replies <- sprintf('{"status":200,"body":%s}', bodies)
  control_enqueue(server_url, paste0("[", paste(replies, collapse = ","), "]"))
}

run_test("recorded_projection", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  enqueue_fixtures("map/protein-gene.json")
  assert_eq(hgvs_c_to_p("NM_004333.6(BRAF):c.1799T>A", client = cli)$hgvs_p, "NP_004324.2:p.(Val600Glu)")
})

run_test("recorded_wrong_gene", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  enqueue_fixtures("validate/wrong-gene.json")
  v <- hgvs_validate("NM_004333.6(TP53):c.1799T>A", client = cli)
  assert_eq(c(v$valid, v$syntax_ok, v$reference_ok), c(FALSE, TRUE, NA))
  assert_eq(v$issues[[1]]$code, "invalid_input")
})

run_test("recorded_number", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  enqueue_fixtures("search/number.json")
  v <- hgvs_search("rs334", client = cli)
  assert_eq(v$kind, c("number", "number"))
  assert_eq(v$hgvs_c, c("NM_000518.5:c.20A>C", "NM_000518.5:c.20A>T"))
  assert_eq(v$clinvar_variant_id, c("15175", "15333"))
  assert_eq(v$address, c("/variant/GRCh38-11-5227002-T-G", "/variant/GRCh38-11-5227002-T-A"))
  enqueue_fixtures("search/number-dbsnp.json")
  v <- hgvs_search("rs2210", client = cli)
  assert_eq(v$kind, c("number", "number"))
  assert_eq(v$hgvs_c, c("NR_120307.1:n.252+87922G>C", "NR_120307.1:n.252+87922G>A"))
  assert_eq(v$clinvar_status, c("no_match", "no_match"))
})

# The fixture sources and rules are in conformance/README.md.
run_test("shared_mixed_batches_and_name_kinds", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  g <- "NC_000007.14:g.140753336A>T"
  coding <- "NM_004333.6:c.1799T>A"
  mismatch <- "NC_000001.11:g.942934A>T"
  batches <- list(
    list("parse/mixed-batch.json", hgvs_parse, mismatch, "NC_000001.11:g.942934A>", "invalid_input", "parse"),
    list("validate/mixed-batch.json", hgvs_validate, mismatch, "NC_000001.11:g.1_200000del", "limit.indel_span", "validate"),
    list("normalize/mixed-batch.json", hgvs_normalize, "NC_000001.11:g.12722688_12722689delTT", "NC_000001.11:g.12722683_12722684delAA", "reference_mismatch", "normalize"),
    list("transcripts/mixed-batch.json", hgvs_transcripts, "NC_000001.11:g.2000000C>T", mismatch, "reference_mismatch", "transcripts"),
    list("map/to-transcript-batch.json", hgvs_g_to_c, g, mismatch, "reference_mismatch", "g_to_c"),
    list("map/to-genome-batch.json", hgvs_c_to_g, coding, "NM_000000.1:c.1A>T", "not_found", "c_to_g"),
    list("map/protein-batch.json", hgvs_c_to_p, coding, "NM_004333.6:c.1799A>T", "reference_mismatch", "c_to_p")
  )
  enqueue_fixtures(c(vapply(batches, `[[`, character(1L), 1L), "map/to-transcript-noncoding.json", "normalize/mitochondrial.json"))
  for (case in batches) {
    variants <- c(case[[3L]], case[[4L]])
    out <- case[[2L]](variants, client = cli)
    assert_eq(out$input, variants, case[[1L]])
    assert_eq(out$error_code, c(NA_character_, case[[5L]]), case[[1L]])
    assert_types(out, table_types[[case[[6L]]]], case[[1L]], missing = if (case[[6L]] == "transcripts") unfilled else "error_details")
    if (grepl("^(transcripts|map)/", case[[1L]])) {
      assert_eq(out$releases[[1L]], c(names = "2026-12-23"), case[[1L]])
    }
  }
  noncoding <- hgvs_g_to_c("NC_000015.10:g.23363682T>C", transcript = "NR_038843.1", client = cli)
  assert_eq(noncoding$hgvs_c, "NR_038843.1:n.1646T>C", "noncoding transcript")
  mt <- hgvs_normalize("NC_012920.1:m.3243A>G", client = cli)
  assert_eq(mt$hgvs_g, "NC_012920.1:m.3243A>G", "mitochondrial name")
  assert_eq(mt$allele_key[[1L]]$chrom, "MT", "mitochondrial chromosome")
})

run_test("whole_numbers_in_service_replies", function() {
  cli <- hgvs_client(url = server_url, max_retries = 0L)
  on.exit(close(cli))
  for (n in c("-9007199254740993", "9007199254740994")) {
    body <- sprintf('{"error":{"code":"not_found","message":"Missing","details":{"value":%s}}}', n)
    control_enqueue(server_url, sprintf('[{"status":404,"body":%s}]', body))
    e <- tryCatch(hgvs_info(client = cli), hgvs_error = identity)
    if (n == "-9007199254740993") {
      stopifnot(inherits(e, "hgvs_error"), grepl(n, conditionMessage(e), fixed = TRUE))
    } else stopifnot(identical(sprintf("%.0f", e$details$value), n))
  }
})

# 11. Per-build info capabilities and contract refusals.
run_test("info_per_build_capabilities_and_refusals", function() {
  cli <- hgvs_client(url = server_url, max_retries = 0L)
  on.exit(close(cli), add = TRUE)

  one_build <- read_fixture("info/one-build.json")
  two_equal <- read_fixture("info/two-equal-builds.json")
  two_builds <- read_fixture("info/two-builds.json")

  old_flat <- paste0(
    '{"version":"0.1.0","assemblies":["GRCh38","GRCh37"],',
    '"sources":["names","clinvar"],',
    '"fields":["names.protein.hgvs_p","clinvar.records.variant_id"],',
    '"releases":{"names":"2026-12-23","clinvar":"2026_May"},',
    '"catalogs":["refseq"],"transcript_ranking":true,',
    '"transports":["json"],',
    '"limits":{"max_batch_size":25,"max_hgvs_len":1000,"max_indel_span":100000,',
    '"max_literal_insert_len":10000,"max_body_bytes":1048576}}'
  )
  repeated <- sub('"name": "GRCh37"', '"name": "GRCh38"', two_equal, fixed = TRUE)
  empty_list <- paste0(
    '{"version":"0.1.0","assemblies":[],"transports":["json"],',
    '"limits":{"max_batch_size":25,"max_hgvs_len":1000,"max_indel_span":100000,',
    '"max_literal_insert_len":10000,"max_body_bytes":1048576}}'
  )
  missing_source <- sub(
    '"fields": ["names.protein.hgvs_p"]',
    '"fields": ["names.protein.hgvs_p", "clinvar.records.variant_id"]',
    two_builds,
    fixed = TRUE
  )

  queue_json <- sprintf(
    '[{"status":200,"body":%s},{"status":200,"body":%s},{"status":200,"body":%s},{"status":200,"body":%s},{"status":200,"body":%s},{"status":200,"body":%s},{"status":200,"body":%s}]',
    one_build, two_equal, two_builds, old_flat, repeated, empty_list, missing_source
  )
  control_enqueue(server_url, queue_json)

  res_one <- hgvs_info(client = cli)
  assert_no_factors(res_one$assemblies, "one-build assemblies")
  assert_types(res_one$assemblies, table_types$info_assemblies, "one-build assemblies")
  assert_eq(nrow(res_one$assemblies), 1L, "one-build nrow")
  assert_eq(res_one$assemblies$name, "GRCh38", "one-build name")
  assert_eq(res_one$assemblies$sources[[1L]], c("names", "clinvar"), "one-build sources")
  assert_eq(res_one$assemblies$transcript_ranking, TRUE, "one-build ranking")

  res_equal <- hgvs_info(client = cli)
  assert_no_factors(res_equal$assemblies, "two-equal assemblies")
  assert_eq(res_equal$assemblies$name, c("GRCh38", "GRCh37"), "two-equal names")
  assert_eq(res_equal$assemblies$sources[[1L]], res_equal$assemblies$sources[[2L]], "two-equal sources")
  assert_eq(res_equal$assemblies$transcript_ranking, c(TRUE, TRUE), "two-equal ranking")

  res_diff <- hgvs_info(client = cli)
  assert_no_factors(res_diff$assemblies, "two-builds assemblies")
  assert_eq(res_diff$assemblies$name, c("GRCh38", "GRCh37"), "two-builds names")
  assert_eq(res_diff$assemblies$sources[[1L]], c("names", "clinvar"), "GRCh38 sources")
  assert_eq(res_diff$assemblies$sources[[2L]], "names", "GRCh37 sources")
  assert_eq(res_diff$assemblies$fields[[2L]], "names.protein.hgvs_p", "GRCh37 fields")
  assert_eq(res_diff$assemblies$releases[[2L]], c(names = "2026-12-23"), "GRCh37 releases")
  assert_eq(res_diff$assemblies$transcript_ranking, c(TRUE, FALSE), "two-builds ranking")

  for (label in c("old_flat", "repeated_build_name", "empty_list", "missing_source")) {
    err <- tryCatch({
      hgvs_info(client = cli)
      NULL
    }, error = function(e) e)
    assert_true(inherits(err, "hgvs_transport_error"), paste(label, "must throw hgvs_transport_error"))
    assert_eq(err$code, "invalid_response", paste(label, "code"))
  }
})

# The service may add these fields. An empty list of terms is not a missing one.
run_test("consequence_so_terms_and_transcript_limit", function() {
  cli <- hgvs_client(url = server_url, max_retries = 0L)
  on.exit(close(cli), add = TRUE)
  enqueue_fixtures(c(
    "annotate/consequence.json", "annotate/consequence-batch.json", "annotate/protein-refused.json",
    "info/max-transcripts.json", "info/one-build.json"
  ))
  reply <- hgvs_annotate("NC_000015.10:g.23363682T>C", fields = "names", client = cli)
  assert_types(reply, annotate_types(clinvar = FALSE), "consequence", missing = c("error_details", "protein_error_details"))
  single <- reply$names[[1L]]
  assert_eq(single$consequence, c("synonymous", "synonymous", "noncoding"), "consequence column")
  assert_eq(single$so_terms[[3L]], "SO:0001619", "noncoding so_terms")

  inputs <- c("chr7|140753336|A|T", "NM_004333.6:c.1860+1G>A", "NM_004333.6:c.1A>G")
  rows <- lapply(hgvs_annotate(inputs, fields = "names", client = cli)$names, hgvs_canonical)
  assert_eq(rows[[1L]]$consequence, "missense", "coding consequence")
  assert_eq(rows[[1L]]$so_terms[[1L]], "SO:0001583", "coding so_terms")
  assert_eq(rows[[2L]]$consequence, "splice_donor", "splice consequence")
  assert_eq(rows[[3L]]$consequence, "start_codon", "start codon consequence")
  assert_eq(rows[[3L]]$so_terms[[1L]], character(0), "empty so_terms stays an empty vector")

  # Nobody can predict this protein, so the service leaves both fields out.
  plain <- hgvs_annotate("NC_000009.12:g.133257521T>C", fields = "names", client = cli)$names[[1L]]
  assert_eq(plain$consequence, NA_character_, "missing consequence is NA")
  assert_true(is.null(plain$so_terms[[1L]]), "missing so_terms is NULL")

  assert_eq(hgvs_info(client = cli)$limits$max_transcripts, 100, "max_transcripts")
  assert_eq(hgvs_info(client = cli)$limits$max_transcripts, NA_real_, "missing max_transcripts is NA")
})

# Each column comes only when its field is named. An empty list is a table without rows.
run_test("clinvar_conditions_and_submissions", function() {
  cli <- hgvs_client(url = server_url, max_retries = 0L)
  on.exit(close(cli), add = TRUE)
  enqueue_fixtures(paste0("annotate/", c("clinvar-evidence", "clinvar-evidence-batch", "clinvar-only"), ".json"))
  fields <- c("clinvar.records.conditions", "clinvar.records.submissions")
  reply <- hgvs_annotate("NC_000005.10:g.1295113G>T", fields = fields, client = cli)
  record <- reply$clinvar[[1L]]
  assert_types(record, evidence_types, "evidence", missing = "classifications")
  conditions <- record$conditions[[1L]]
  assert_eq(conditions$accession, c("RCV006254709", "RCV006254710", "RCV006254711"), "condition accessions")
  assert_eq(conditions$names[[3L]], "Giant cell glioblastoma", "condition names")
  assert_eq(conditions$kinds[[1L]], "somatic_clinical_impact", "condition kinds")
  submissions <- record$submissions[[1L]]
  assert_eq(submissions$classifications[[2L]]$text, "Tier II - Potential", "submission classification")
  assert_eq(submissions$origins[[1L]], "somatic", "submission origins")
  assert_eq(submissions$conditions[[1L]], "Giant cell glioblastoma", "submission conditions")

  inputs <- c("NC_000001.11:g.942934G>T", "NC_000001.11:g.942935G>T", "NC_000001.11:g.10001T>A")
  rows <- hgvs_annotate(inputs, fields = fields, client = cli)$clinvar
  assert_eq(rows[[1L]]$submissions[[1L]]$submitter, "Labcorp Genetics (formerly Invitae), Labcorp", "submitter")
  assert_eq(nrow(rows[[2L]]$conditions[[1L]]), 0L, "no conditions")
  assert_eq(nrow(rows[[2L]]$submissions[[1L]]), 0L, "no submissions")
  assert_eq(rows[[2L]]$conditions[[2L]]$names[[1L]], c("First condition", "Second condition"), "two names")
  assert_eq(rows[[2L]]$submissions[[2L]]$submitter[[1L]], NA_character_, "missing submitter")
  assert_eq(rows[[2L]]$submissions[[2L]]$conditions[[1L]], character(0), "no condition given")
  assert_true(is.null(rows[[2L]]$submissions[[2L]]$conditions[[2L]]), "condition unknown")

  plain <- hgvs_annotate("chr7|140753336|A|T", fields = "clinvar", client = cli)$clinvar[[1L]]
  assert_eq(names(plain), c("variant_id", "classifications"), "columns when neither is asked for")
})

# A count of zero is not a missing one, and a group table comes only when it is asked for.
run_test("gnomad_keeps_its_four_answers_apart", function() {
  cli <- hgvs_client(url = server_url, max_retries = 0L)
  on.exit(close(cli), add = TRUE)
  enqueue_fixtures(paste0("annotate/", c("gnomad", "gnomad-batch"), ".json"))
  common <- hgvs_annotate("NC_000007.14:g.117559592_117559594del", fields = "gnomad", client = cli)
  assert_types(common, annotate_types(FALSE, FALSE, TRUE), "gnomad", missing = "error_details")
  assert_eq(common$gnomad_allele_count, 18037, "copies")
  assert_eq(common$gnomad_highest[[1L]]$group, "nfe", "gnomAD's highest group")
  assert_eq(nrow(common$gnomad_groups[[1L]]), 9L, "groups")
  assert_eq(common$gnomad_groups[[1L]]$frequency[[1L]], 0.00230236, "a group's frequency")
  assert_eq(common$gnomad_hemizygotes, NA_real_, "chromosome 7 has two copies in everybody")
  assert_eq(common$gnomad_warnings[[1L]], character(0), "no warning")

  inputs <- c("NC_000007.14:g.117559401G>A", "NC_000017.11:g.7669497T>G", "NC_000017.11:g.7669496C>T", "NC_000023.11:g.154031133C>G")
  rows <- hgvs_annotate(inputs, fields = "gnomad", client = cli)
  assert_eq(rows$gnomad_status, c("zero", "not_seen", "not_covered", "seen"), "answers")
  assert_eq(rows$gnomad_allele_count, c(0, NA, NA, 645), "copies in a batch")
  assert_eq(rows$gnomad_reason, c(NA, NA, "gnomAD read too few people well enough here", NA), "reason")
  assert_eq(rows$gnomad_hemizygotes, c(NA, NA, NA, 206), "people with one X")
  assert_eq(nrow(rows$gnomad_highest[[1L]]), 0L, "gnomAD names no highest group")
  assert_true(is.null(rows$gnomad_groups[[2L]]), "never seen, so no groups")

  flat <- hgvs_flatten(rows)
  assert_eq(flat$gnomad_highest, c("", NA, NA, "eas:0.020498"), "flat highest group")
  assert_true(startsWith(flat$gnomad_groups[[4L]], "afr:0|amr:0|"), "flat groups")
  assert_eq(flat$gnomad_warnings, c("AC0", NA, NA, ""), "flat warnings")
  assert_eq(flat$gnomad_allele_number, c(857804L, NA, NA, 1096032L), "flat numbers are whole")
})

# Queue one changed reply for each entry of a shared table, after its good reply when asked.
enqueue_table <- function(rel, good_first = FALSE) {
  py_expand <- paste(
    "import json, pathlib, sys, urllib.request",
    "root = pathlib.Path(sys.argv[1]) / 'conformance'",
    "table = json.loads((root / sys.argv[3]).read_text())",
    "queue = []",
    "specs = []",
    "def unknown(part, path, value):",
    "    name, *rest = path",
    "    if rest: value = unknown({} if name == 'envelope' else part[name], rest, value)",
    "    return [value if at == name else {} for at in range(len(part))] if isinstance(part, list) else {name: value}",
    "def merge(base, added):",
    "    out = dict(base)",
    "    for k, v in added.items():",
    "        out[k] = merge(out[k], v) if isinstance(out.get(k), dict) and isinstance(v, dict) else v",
    "    return out",
    "def base_more(part):",
    "    said = (part.get('read_as') or {}).get('said')",
    "    return {'read_as': {'said': said}} if said is not None else {}",
    "def newer(body, path, value):",
    "    # What the answer to each input says about the added field. What stands beside a list is said of each answer in it.",
    "    if path[-2:-1] == ['releases']: return ['releases']",
    "    of = lambda part, path: json.dumps(merge(base_more(part), unknown(part, path, value)), separators=(',', ':'), sort_keys=True)",
    "    only_base = lambda part: json.dumps(base_more(part), separators=(',', ':'), sort_keys=True) if base_more(part) else 'NA'",
    "    if 'results' not in body: return [of(body, path)]",
    "    if path[0] == 'results': return [of(row, path[2:]) if at == path[1] else only_base(row) for at, row in enumerate(body['results'])]",
    "    assert len(path) == 1",
    "    return [of(row, ['envelope', path[0]]) for row in body['results']]",
    "for entry in table:",
    "    operation = entry.get('operation', 'annotate')",
    "    path = entry['fixture']",
    "    if '/' not in path: path = 'annotate/' + path",
    "    if sys.argv[4] == 'TRUE': queue.append({'status': 200, 'body': json.loads((root / path).read_text())})",
    "    body = json.loads((root / path).read_text())",
    "    op = entry.get('op', 'set')",
    "    if op != 'none':",
    "        cur = body",
    "        path = entry['path']",
    "        for seg in path[:-1]: cur = cur[seg]",
    "        if op == 'set': cur[path[-1]] = entry['value']",
    "        elif op == 'delete': del cur[path[-1]]",
    "    queue.append({'status': 200, 'body': body})",
    "    req = entry['request']",
    "    variants = req.get('variants') or [req.get('variant', '')]",
    "    transcript = req.get('transcripts', req.get('transcript'))",
    "    tx_str = '' if transcript is None else (transcript if isinstance(transcript, str) else ','.join(transcript))",
    "    flds = req.get('fields')",
    "    flds_str = '' if flds is None else ','.join(flds)",
    "    specs.append('\\t'.join([entry['name'], operation, ';'.join(variants), tx_str, flds_str, str(entry.get('row', '')), entry.get('message', ''), '|'.join(newer(body, entry['path'], entry['value'])) if sys.argv[4] == 'TRUE' and 'row' not in entry else '.']))",
    "req_http = urllib.request.Request(sys.argv[2] + '/_control/enqueue', data=json.dumps(queue).encode(), method='POST', headers={'Content-Type': 'application/json'})",
    "urllib.request.urlopen(req_http).read()",
    "print('\\n'.join(specs))",
    sep = "\n"
  )
  spec_lines <- python_lines(py_expand, repo_root, server_url, rel, good_first)
  assert_true(length(spec_lines) > 0L, paste(rel, "must yield cases"))
  lapply(strsplit(spec_lines, "\t", fixed = TRUE), function(parts) {
    names(parts) <- c("name", "operation", "variants", "transcripts", "fields", "row", "message", "more")
    as.list(parts)
  })
}

ask <- function(entry, cli) {
  operation <- gsub("-", "_", entry$operation, fixed = TRUE)
  args <- list(client = cli)
  if (operation != "info") args$variants <- strsplit(entry$variants, ";", fixed = TRUE)[[1L]]
  if (nzchar(entry$transcripts)) {
    key <- if (operation == "annotate") "transcripts" else "transcript"
    args[[key]] <- strsplit(entry$transcripts, ",", fixed = TRUE)[[1L]]
  }
  if (nzchar(entry$fields)) args$fields <- strsplit(entry$fields, ",", fixed = TRUE)[[1L]]
  do.call(paste0("hgvs_", operation), args)
}

run_test("an_added_field_stands_beside_the_table_and_changes_nothing_in_it", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  wrong <- character(0)
  for (entry in enqueue_table("additions/extra-fields.json", good_first = TRUE)) {
    good <- ask(entry, cli)
    newer <- tryCatch(ask(entry, cli), error = function(e) e)
    more <- strsplit(entry$more, "|", fixed = TRUE)[[1L]]
    if (identical(more, "releases")) {
      # The releases are data, so an added one stands among them.
      answered <- if (is.null(good$error_code)) TRUE else is.na(good$error_code)
      added <- if (is.list(good$releases)) {
        lapply(good$releases, function(one) if (is.null(one)) one else c(added_later = "2026-12-25", one))
      } else {
        ifelse(answered, paste0("added_later=2026-12-25|", good$releases), good$releases)
      }
      good[["releases"]] <- added
    } else {
      attr(good, "more") <- ifelse(more == "NA", NA_character_, more)
    }
    if (!identical(newer, good)) wrong <- c(wrong, entry$name)
  }
  assert_eq(wrong, character(0), paste(length(wrong), "added fields are wrong"))
})

run_test("an_unfamiliar_value_fails_only_its_own_row", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  for (entry in enqueue_table("additions/unknown-values.json", good_first = TRUE)) {
    good <- ask(entry, cli)
    if (!nzchar(entry$row)) {
      err <- tryCatch({
        ask(entry, cli)
        NULL
      }, error = function(e) e)
      assert_true(inherits(err, "hgvs_transport_error"), paste(entry$name, "must throw hgvs_transport_error"))
      assert_eq(err$code, "invalid_response", paste(entry$name, "code"))
      assert_eq(err$message, entry$message, paste(entry$name, "message"))
      next
    }
    got <- ask(entry, cli)
    row <- as.integer(entry$row) + 1L
    assert_eq(names(got), names(good), paste(entry$name, "columns"))
    assert_eq(vapply(got, typeof, ""), vapply(good, typeof, ""), paste(entry$name, "types"))
    assert_eq(got[-row, ], good[-row, ], paste(entry$name, "other rows"))
    assert_eq(got$input[row], good$input[row], paste(entry$name, "input"))
    assert_eq(got$error_code[row], "invalid_response", paste(entry$name, "code"))
    assert_eq(got$error_message[row], entry$message, paste(entry$name, "message"))
  }
})

# 12. One-call annotate conformance fixtures, chosen_version, hgvs_canonical(), and shared refusals table.
run_test("one_call_annotate_conformance_canonical_and_rule_7_refusals", function() {
  cli <- hgvs_client(url = server_url, max_retries = 0L)
  on.exit(close(cli), add = TRUE)

  enqueue_fixtures(paste0("annotate/", c(
    "one-gene", "two-genes", "no-canonical", "all-transcripts", "unplaced-row",
    "protein-refused", "no-clinvar-match", "names-only", "clinvar-only", "deep-path",
    "chosen-version", "non-overlapping-list", "mixed-batch", "mane-partner", "mane-plus-clinical"
  ), ".json"))

  r1 <- hgvs_annotate("chr7|140753336|A|T", client = cli)
  assert_eq(hgvs_canonical(r1)$transcript, "NM_004333.6", "one-gene canonical")
  assert_eq(hgvs_canonical(r1$names[[1L]])$transcript, "NM_004333.6", "canonical on names df")
  assert_eq(r1$clinvar[[1L]]$variant_id[1L], 13961, "one-gene clinvar id")

  r2 <- hgvs_annotate("NC_000001.11:g.1000000A>G", client = cli)
  assert_true(is.null(hgvs_canonical(r2)), "two-genes canonical is NULL")

  r3 <- hgvs_annotate("NC_000015.10:g.23363682T>C", client = cli)
  assert_true(is.null(hgvs_canonical(r3)), "no-canonical is NULL")
  assert_eq(nrow(r3$names[[1L]]), 3L, "no-canonical has all three GOLGA8S rows")
  assert_eq(r3$names[[1L]]$canonical, c(FALSE, FALSE, FALSE), "no-canonical rows have canonical=FALSE")
  assert_eq(r3$genes_without_canonical[[1L]], "GOLGA8S", "genes_without_canonical")

  r4 <- hgvs_annotate("NC_000013.11:g.32340301del", transcripts = "all", client = cli)
  assert_eq(nrow(r4$names[[1L]]), 2L, "all-transcripts row count")
  assert_eq(hgvs_canonical(r4)$transcript, "NM_000059.4", "all-transcripts canonical")

  r5 <- hgvs_annotate("chr7|140753336|A|T", transcripts = c("NM_004333.6", "NM_900000003.1"), client = cli)
  assert_true(is.na(r5$names[[1L]]$hgvs_c[2L]), "unplaced hgvs_c is NA")
  assert_eq(r5$names[[1L]]$error_code[2L], "placement_failed", "unplaced error_code")

  r_ref <- hgvs_annotate("NC_000009.12:g.133257521T>C", fields = "names", client = cli)
  abo <- r_ref$names[[1L]]
  assert_eq(abo$protein_prediction, "refused", "protein-refused prediction")
  assert_true(is.na(abo$hgvs_p), "protein-refused hgvs_p is NA")
  assert_eq(abo$protein_error_request_id, NA_character_, "missing protein request ID")
  assert_eq(abo$protein_error_code, "other_bases", "protein-refused error_code")
  assert_eq(abo$protein_error_message, "On GRCh38 the genome has more or fewer bases here than NM_020469.2. They can shift the reading frame or undo a shift, so our protein name could be wrong.", "protein-refused error_message")

  r6 <- hgvs_annotate("NM_004333.6:c.1860+1G>A", client = cli)
  assert_eq(r6$clinvar_status, "no_match", "no-clinvar-match status")
  assert_eq(nrow(r6$clinvar[[1L]]), 0L, "no-clinvar-match 0-row df")

  r7 <- hgvs_annotate("chr7|140753336|A|T", fields = "names", client = cli)
  assert_true(!("clinvar" %in% names(r7)), "names-only omits clinvar column")
  assert_true(!("clinvar_status" %in% names(r7)), "names-only omits clinvar_status column")

  r8 <- hgvs_annotate("chr7|140753336|A|T", fields = "clinvar", client = cli)
  assert_true(!("names" %in% names(r8)), "clinvar-only omits names column")
  assert_true(!("names_available" %in% names(r8)), "clinvar-only omits names_available column")
  assert_true(!("canonical_set" %in% names(r8)), "clinvar-only omits canonical_set column")

  r9 <- hgvs_annotate("chr7|140753336|A|T", fields = c("names.gene", "clinvar.records.classifications.kind"), client = cli)
  assert_true(is.na(r9$names[[1L]]$catalog[1L]), "deep-path catalog is NA")
  assert_true(is.na(r9$names[[1L]]$strand[1L]), "deep-path strand is NA")

  r10 <- hgvs_annotate("NC_000013.11:g.32340301del", client = cli)
  assert_eq(hgvs_canonical(r10)$transcript, "NM_000059.3", "chosen-version transcript")
  assert_eq(hgvs_canonical(r10)$chosen_version, "NM_000059.4", "chosen-version value")

  r11 <- hgvs_annotate("NC_000001.11:g.2577208A>T", transcripts = c("NR_121638.1", "NM_004333.6"), fields = "names", client = cli)
  assert_eq(nrow(r11$names[[1L]]), 2L, "non-overlapping-list row count")
  assert_eq(r11$names_available, 1, "non-overlapping-list names_available < nrow")
  assert_eq(r11$genes_without_canonical[[1L]], "LOC100996583", "non-overlapping-list genes_without_canonical")

  r12 <- hgvs_annotate(c("chr7|140753336|A|T", "NC_000001.11:g.942934A>T"), client = cli)
  assert_eq(nrow(r12), 2L, "mixed-batch nrow")
  assert_true(is.na(r12$error_code[1L]), "mixed-batch row 1 ok")
  assert_types(r12, table_types$annotate, "mixed-batch", missing = unfilled)
  classes <- r12$clinvar[[1L]]$classifications[[1L]]
  assert_eq(classes$kind, c("germline", "somatic_clinical_impact", "oncogenicity"), "mixed-batch classification kinds")
  assert_eq(classes$text, c("Conflicting classifications of pathogenicity", "Tier I - Strong", "Oncogenic"), "mixed-batch classification text")
  assert_eq(r12$error_request_id, c(NA_character_, "req-mixed-2"), "mixed-batch request IDs")
  assert_eq(r12$error_code[2L], "reference_mismatch", "mixed-batch row 2 error")

  partner <- hgvs_annotate("chr7|140753336|A|T", fields = "names.mane_ensembl", client = cli)
  assert_eq(hgvs_canonical(partner)$mane_ensembl, "ENST00000646891.2", "selected MANE partner")
  assert_true(is.na(hgvs_canonical(partner)$label), "partner alone omits label")
  clinical <- hgvs_annotate("NC_000007.14:g.140753336A>T", transcripts = "NM_001374258.1", client = cli)
  assert_eq(clinical$names[[1L]]$label, "mane_plus_clinical", "MANE Plus Clinical label")
  assert_eq(clinical$names[[1L]]$mane_ensembl, "ENST00000644969.2", "MANE Plus Clinical partner")

  # Run the entire shared conformance/annotate/refusals.json table.
  for (entry in enqueue_table("annotate/refusals.json")) {
    err <- tryCatch({
      ask(entry, cli)
      NULL
    }, error = function(e) e)
    assert_true(inherits(err, "hgvs_transport_error"), paste(entry$name, "must throw hgvs_transport_error"))
    assert_eq(err$code, "invalid_response", paste(entry$name, "code"))
  }

  # Unversioned transcript in typed list is refused locally before sending any request.
  before_calls <- control_get_calls(server_url)$count
  unver_err <- tryCatch({
    hgvs_annotate("chr7|140753336|A|T", transcripts = "NM_004333", client = cli)
    NULL
  }, error = function(e) e)
  assert_true(inherits(unver_err, "hgvs_config_error"), "unversioned transcript throws hgvs_config_error")
  assert_eq(unver_err$code, "invalid_config", "unversioned transcript code")
  assert_eq(unver_err$message, "Give each transcript with its version, such as NM_004333.6.", "unversioned transcript message")
  assert_eq(control_get_calls(server_url)$count, before_calls, "unversioned transcript sends no request")
})

# The types of the plain tables, with one row for each variant.
flat_error_types <- function(prefix = "") c(error_types(prefix), error_fact_types(prefix, "character"))
flat_name_types <- c(
  name_types[1:18],
  list(so_terms = "character"),
  flat_error_types("name_"),
  error_fact_types("protein_", "character"),
  list(note_code = "character", note_message = "character", gene_today = "character", from_splice_site = "double")
)
as_text <- function(types) lapply(types, function(type) "character")
flat_annotate_types <- function(names, clinvar = TRUE) {
  c(
    list(row = "integer", input = "character", assembly = "character", hgvs_g = "character", canonical_set = "character"),
    names,
    list(names_available = "integer", genes_without_canonical = "character"),
    if (clinvar) {
      list(
        clinvar_status = "character", clinvar_variant_id = "character",
        clinvar_classifications = "character", clinvar_review_status = "character", clinvar_statements = "character"
      )
    },
    list(releases = "character"),
    flat_error_types(),
    if (clinvar) c(same_number_types, note = "character"),
    list(address = "character"),
    if (clinvar) list(summary = "character", nothing_found = "character", not_held = "character")
  )
}
flat_allele_types <- list(
  allele_key_chrom = "character", allele_key_pos = "integer", allele_key_ref = "character", allele_key_alt = "character"
)
flat_types <- list(
  parse = c(
    list(
      row = "integer", input = "character", syntax = "character", hgvs = "character", accession = "character",
      molecule = "character", location = "character", edit = "character", predicted = "logical"
    ),
    flat_error_types()
  ),
  validate = c(
    list(
      row = "integer", input = "character", assembly = "character", valid = "logical", syntax_ok = "logical",
      reference_ok = "logical", expected_ref = "character", observed_ref = "character",
      issues_code = "character", issues_message = "character"
    ),
    flat_error_types(),
    list(matching_assembly = "character", matching_name = "character", note = "character")
  ),
  normalize = c(
    list(row = "integer", input = "character", assembly = "character", hgvs_g = "character", shift = "character"),
    flat_allele_types,
    list(edit_kind = "character", moved_by = "integer", left_bound = "integer", right_bound = "integer"),
    flat_error_types(),
    list(address = "character", note = "character")
  ),
  transcripts = flat_annotate_types(as_text(flat_name_types), clinvar = FALSE),
  g_to_c = c(
    list(
      row = "integer", input = "character", assembly = "character", canonical_set = "character", releases = "character",
      hgvs_g = "character", transcript = "character", catalog = "character", gene = "character",
      strand = "character", canonical = "logical", label = "character", mane_ensembl = "character",
      chosen_version = "character", hgvs_c = "character"
    ),
    location_types,
    flat_error_types(),
    list(address = "character", from_splice_site = "double", gene_today = "character", note = "character")
  ),
  c_to_g = c(
    list(row = "integer", input = "character", assembly = "character", releases = "character", hgvs_g = "character"),
    flat_allele_types,
    flat_error_types(),
    list(address = "character", note = "character")
  ),
  c_to_p = c(
    list(
      row = "integer", input = "character", assembly = "character", releases = "character", transcript = "character",
      protein_prediction = "character", hgvs_p = "character", consequence = "character",
      so_terms = "character", codon = "integer"
    ),
    location_types,
    flat_error_types(),
    list(note = "character")
  ),
  annotate = flat_annotate_types(as_text(flat_name_types))
)

# Each operation with a good row, a refused row and a row without a value.
mixed_calls <- list(
  parse = list("parse/mixed-batch.json", "NC_000001.11:g.942934A>T", "NC_000001.11:g.942934A>"),
  validate = list("validate/mixed-batch.json", "NC_000001.11:g.942934A>T", "NC_000001.11:g.1_200000del"),
  normalize = list(
    "normalize/mixed-batch.json", "NC_000001.11:g.12722688_12722689delTT", "NC_000001.11:g.12722683_12722684delAA"
  ),
  transcripts = list("transcripts/mixed-batch.json", "NC_000001.11:g.2000000C>T", "NC_000001.11:g.942934A>T"),
  g_to_c = list("map/to-transcript-batch.json", "NC_000007.14:g.140753336A>T", "NC_000001.11:g.942934A>T"),
  c_to_g = list("map/to-genome-batch.json", "NM_004333.6:c.1799T>A", "NM_000000.1:c.1A>T"),
  c_to_p = list("map/protein-batch.json", "NM_004333.6:c.1799T>A", "NM_004333.6:c.1799A>T"),
  annotate = list("annotate/mixed-batch.json", "chr7|140753336|A|T", "NC_000001.11:g.942934A>T")
)
operation <- function(name) getExportedValue("hgvssh", paste0("hgvs_", name))
mixed_results <- function(client) {
  enqueue_fixtures(vapply(mixed_calls, `[[`, "", 1L))
  sapply(names(mixed_calls), function(name) {
    call <- mixed_calls[[name]]
    operation(name)(c(call[[2L]], call[[3L]], NA), client = client)
  }, simplify = FALSE)
}

# Saves a table the way a user would, and reads it back.
# As the help says: every column comes back as text, and as.integer() and so on turn it back.
save_and_read <- function(table) {
  path <- tempfile(fileext = ".csv")
  on.exit(unlink(path))
  write.csv(table, path, row.names = FALSE)
  saved <- read.csv(path, colClasses = "character")
  for (name in names(table)) {
    saved[[name]] <- as.vector(saved[[name]], typeof(table[[name]]))
  }
  saved
}

run_test("saved_alleles_of_only_T_stay_text_when_read_as_the_docs_say", function() {
  path <- tempfile(fileext = ".csv")
  on.exit(unlink(path))
  write.csv(data.frame(allele_key_alt = c("T", "T")), path, row.names = FALSE)
  for (doc in c("docs/r.md", "sdk/r/man/hgvs_flatten.Rd")) {
    text <- paste(readLines(file.path(repo_root, doc)), collapse = "\n")
    calls <- regmatches(text, gregexpr("read[.]csv[(]path[^)]*[)]", text))[[1L]]
    assert_true(length(calls) > 0L, paste(doc, "shows how to read a saved table"))
    for (call in calls) {
      saved <- eval(parse(text = call), list(path = path))
      assert_eq(saved$allele_key_alt, c("T", "T"), paste(doc, call))
    }
  }
})

run_test("flatten_saves_all_eight_operations", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  results <- mixed_results(cli)
  flat <- lapply(results, hgvs_flatten)
  for (name in names(results)) {
    assert_eq(class(flat[[name]]), "data.frame", paste(name, "class"))
    assert_types(flat[[name]], flat_types[[name]], paste("flat", name))
    assert_eq(flat[[name]]$input, results[[name]]$input, paste(name, "one row per input"))
    assert_eq(flat[[name]]$error_code, results[[name]]$error_code, paste(name, "error codes"))
    assert_eq(is.na(flat[[name]]$error_code), c(TRUE, FALSE, FALSE), paste(name, "good, refused and missing rows"))
    assert_eq(save_and_read(flat[[name]]), flat[[name]], paste(name, "saved and read back"))

    empty <- hgvs_flatten(operation(name)(character(0), client = cli))
    assert_types(empty, flat_types[[name]], paste("empty flat", name))
    assert_eq(rbind(empty, flat[[name]]), flat[[name]], paste(name, "rbind with an empty table"))
  }

  # The expected cells come from the replies in conformance/.
  assert_eq(flat$parse$location, c('{"point":{"anchor":{"number":942934}}}', NA, NA), "parse location")
  assert_eq(flat$parse$edit, c('{"substitution":{"from":"A","to":"T"}}', NA, NA), "parse edit")
  assert_eq(flat$validate$issues_code, c("reference_mismatch", NA, NA), "issue code")
  assert_eq(
    flat$validate$issues_message,
    c(paste(
      "You wrote A. The reference here is G. On GRCh37, position 942934 has the base you wrote, perhaps by chance.",
      "If you mean GRCh37, send `NC_000001.10:g.942934A>T` with assembly GRCh37."
    ), NA, NA),
    "issue message"
  )
  assert_eq(flat$validate$matching_assembly, c("GRCh37", NA, NA), "the other build")
  assert_eq(flat$validate$matching_name, c("NC_000001.10:g.942934A>T", NA, NA), "the name there")
  assert_eq(flat$normalize$allele_key_chrom, c("1", NA, NA), "allele chromosome")
  assert_eq(flat$normalize$allele_key_pos, c(12722695L, NA, NA), "allele position")
  assert_eq(flat$normalize$allele_key_ref, c("TT", NA, NA), "allele ref")
  assert_eq(flat$normalize$allele_key_alt, c("", NA, NA), "an empty alt is not a missing one")
  assert_eq(flat$normalize$moved_by, c(7L, NA, NA), "moved_by")
  assert_eq(flat$normalize$error_details, c(NA, '{"expected_ref":"AA","observed_ref":"TT"}', NA), "error details")
  assert_eq(flat$c_to_p$so_terms, c("SO:0001583", NA, NA), "so_terms")
  assert_eq(flat$g_to_c$releases, c("names=2026-12-23", NA, NA), "one release")
  assert_eq(flat$annotate$releases, c("clinvar=2026_May|names=2026-12-23", NA, NA), "two releases")
  assert_eq(flat$annotate$hgvs_p, c("NP_004324.2:p.(Val600Glu)", NA, NA), "annotate protein")
  assert_eq(flat$annotate$clinvar_variant_id, c("13961", NA, NA), "ClinVar ID")
  assert_eq(
    flat$annotate$clinvar_classifications[[1L]],
    paste0(
      "germline:Conflicting classifications of pathogenicity&",
      "somatic_clinical_impact:Tier I - Strong&oncogenicity:Oncogenic"
    ),
    "ClinVar classifications"
  )
  assert_eq(
    flat$annotate$error_docs_url,
    c(NA, "https://hgvs.sh/docs/errors#reference_mismatch", NA),
    "error docs_url"
  )
  # Two transcripts of one variant share its row, with an empty slot for a missing value.
  assert_eq(flat$transcripts$transcript, c("NM_001304360.2|NM_001304360.1", NA, NA), "joined transcripts")
  assert_eq(flat$transcripts$label, c("mane_select|", NA, NA), "joined labels")
  assert_eq(flat$transcripts$canonical, c("TRUE|FALSE", NA, NA), "joined defaults")
})

run_test("flatten_gives_one_row_per_transcript", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  results <- mixed_results(cli)
  raw <- results$transcripts$names[[1L]]
  flat <- hgvs_flatten(results$transcripts, rows = "transcript")
  assert_types(flat, flat_annotate_types(flat_name_types, clinvar = FALSE), "transcript rows")
  assert_eq(flat$input, results$transcripts$input[c(1L, 1L, 2L, 3L)], "a refused variant keeps one row")
  assert_eq(flat$error_code, c(NA, NA, "reference_mismatch", "invalid_input"), "transcript rows error codes")
  for (name in names(flat_name_types)[1:18]) {
    assert_eq(flat[[name]], c(raw[[name]], NA, NA), paste("transcript rows", name))
  }
  assert_eq(save_and_read(flat), flat, "transcript rows saved and read back")
  all_refused <- hgvs_flatten(results$transcripts[2:3, ], rows = "transcript")
  assert_eq(vapply(all_refused, typeof, ""), vapply(flat, typeof, ""), "same types without any transcript")

  # A variant outside every transcript, a transcript without a name and a protein that was refused.
  enqueue_fixtures(paste0("annotate/", c("all-transcripts", "unplaced-row", "protein-refused", "consequence-batch"), ".json"))
  control_enqueue(server_url, paste0(
    '[{"status":200,"body":{"status":"ok","input":"NC_000001.11:g.1A>T","assembly":"GRCh38",',
    '"hgvs_g":"NC_000001.11:g.1A>T","releases":{"names":"2026-12-23"},"names_available":0,"names":[]}}]'
  ))
  brca2 <- hgvs_annotate("NC_000013.11:g.32340301del", transcripts = "all", client = cli)
  braf <- hgvs_annotate("chr7|140753336|A|T", transcripts = c("NM_004333.6", "NM_900000003.1"), client = cli)
  both <- rbind(brca2, braf)
  both$sample <- c("S1", "S2")
  wide <- hgvs_flatten(both)
  long <- hgvs_flatten(both, rows = "transcript")
  assert_eq(wide$hgvs_c[[2L]], "NM_004333.6:c.1799T>A|", "an unplaced transcript leaves an empty slot")
  assert_eq(wide$name_error_code, c(NA, "|placement_failed"), "joined name errors")
  assert_eq(wide$clinvar_status, c(NA, "no_match"), "ClinVar status")
  assert_eq(wide$clinvar_variant_id, c("9325", ""), "no ClinVar record is not a missing answer")
  assert_eq(long$sample, c("S1", "S1", "S2", "S2"), "a user's own column follows its variant")
  assert_eq(long$name_error_code, c(NA, NA, NA, "placement_failed"), "name errors")
  assert_true(all(is.na(long$error_code)), "a name error is not a refused variant")
  abo <- hgvs_flatten(hgvs_annotate("NC_000009.12:g.133257521T>C", fields = "names", client = cli))
  assert_eq(abo$protein_error_code, "other_bases", "protein error")
  terms <- hgvs_flatten(hgvs_annotate(
    c("chr7|140753336|A|T", "NM_004333.6:c.1860+1G>A", "NM_004333.6:c.1A>G"), fields = "names", client = cli
  ))
  assert_eq(terms$consequence, c("missense", "splice_donor", "start_codon"), "consequences")
  assert_eq(terms$so_terms[c(1L, 3L)], c("SO:0001583", ""), "no matching term is not a missing answer")
  none <- hgvs_transcripts("NC_000001.11:g.1A>T", client = cli)
  assert_eq(hgvs_flatten(none, rows = "transcript")$transcript, NA_character_, "no transcript keeps the variant")
  assert_eq(hgvs_flatten(none)$names_available, 0L, "no transcript, one row")

  # The complete variant table when empty, multiple and single transcripts alternate with errors.
  mixed <- rbind(none, results$transcripts[c(2L, 1L, 3L, 1L), ])[c("error_code", "names")]
  mixed$names[[5L]] <- raw[1L, ]
  mixed$names[[5L]]$from_splice_site <- 100000000
  expected <- data.frame(error_code = c(NA, "reference_mismatch", NA, "invalid_input", NA))
  for (name in names(flat_name_types)) expected[[name]] <- NA_character_
  expected$transcript[c(3L, 5L)] <- c("NM_001304360.2|NM_001304360.1", "NM_001304360.2")
  expected$catalog[c(3L, 5L)] <- c("refseq|refseq", "refseq")
  expected$gene[c(3L, 5L)] <- c("CFAP74|CFAP74", "CFAP74")
  expected$strand[c(3L, 5L)] <- c("-|-", "-")
  expected$canonical[c(3L, 5L)] <- c("TRUE|FALSE", "TRUE")
  expected$label[c(3L, 5L)] <- c("mane_select|", "mane_select")
  expected$hgvs_c[c(3L, 5L)] <- c("NM_001304360.2:c.-20+3701G>A|NM_001304360.1:c.-20+3701G>A", "NM_001304360.2:c.-20+3701G>A")
  expected$location_region[c(3L, 5L)] <- c("intron|intron", "intron")
  expected$location_number[c(3L, 5L)] <- c("1|1", "1")
  expected$location_total[c(3L, 5L)] <- c("38|38", "38")
  expected$mane_ensembl[c(3L, 5L)] <- c("ENST00000682832.2|", "ENST00000682832.2")
  expected$from_splice_site[5L] <- "100000000"
  assert_eq(hgvs_flatten(mixed), expected, "mixed transcript counts preserve every cell")

  # One names table, and the builds that hgvs_info() lists, are results too.
  assert_eq(hgvs_flatten(raw)$transcript, raw$transcript, "one names table")
  builds <- hgvs_flatten(hgvs_info(client = cli)$assemblies)
  assert_eq(save_and_read(builds), builds, "builds saved and read back")
})

run_test("flat_tables_join_and_filter", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  result <- mixed_results(cli)$annotate
  samples <- data.frame(input = result$input[1:2], sample = c("S1", "S2"))
  joined <- merge(samples, hgvs_flatten(result), by = "input")
  assert_eq(nrow(joined), 2L, "merge")
  assert_eq(joined$gene[joined$sample == "S1"], "BRAF", "merge keeps the match")
  if (!requireNamespace("dplyr", quietly = TRUE)) {
    cat("(dplyr is not installed, so its verbs were not tried) ")
    return()
  }
  long <- hgvs_flatten(dplyr::as_tibble(result), rows = "transcript")
  assert_eq(long, hgvs_flatten(result, rows = "transcript"), "a tibble gives the same table")
  assert_eq(dplyr::filter(long, canonical)$transcript, "NM_004333.6", "dplyr filter")
  assert_eq(dplyr::left_join(samples, long, by = "input")$gene, c("BRAF", NA), "dplyr left_join")
  assert_eq(nrow(dplyr::bind_rows(long, long)), 6L, "dplyr bind_rows")
})

run_test("flatten_writes_plain_numbers_and_refuses_what_it_cannot_save", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  g <- "NC_000001.11:g.100000000A>T"
  control_enqueue(server_url, sprintf(paste0(
    '[{"status":200,"body":{"status":"ok","input":"%s","assembly":"GRCh38","hgvs_g":"%s","shift":"3prime",',
    '"allele_key":{"chrom":"1","pos":100000000,"ref":"A","alt":"T"},"edit_kind":"sub","moved_by":0,',
    '"left_bound":100000000,"right_bound":100000000}},',
    '{"status":200,"body":{"status":"ok","input":"%s","assembly":"GRCh38","hgvs_g":"%s",',
    '"releases":{"clinvar":"synthetic"},"clinvar":{"records":[{"variant_id":2},{"variant_id":100000}]}}},',
    '{"status":422,"body":{"status":"error","error":{"code":"limit_exceeded","message":"Too long",',
    '"details":{"limit":100000,"share":0.1,"names":["a\\"b","c\\\\d\\n"],"more":null,"ok":true,"none":{},"empty":[]}}}}]'
  ), g, g, g, g))
  position <- hgvs_flatten(hgvs_normalize(g, client = cli))
  saved <- capture.output(write.csv(position, row.names = FALSE))
  assert_eq(lengths(regmatches(saved[[2L]], gregexpr("100000000", saved[[2L]]))), 5L, "positions are written in full")
  records <- hgvs_flatten(hgvs_annotate(g, fields = "clinvar.records.variant_id", client = cli))
  assert_eq(records$clinvar_variant_id, "2|100000", "record IDs are written in full")
  assert_eq(records$clinvar_classifications, NA_character_, "classifications nobody asked for")
  # The client sorts the keys of an object.
  refused <- hgvs_flatten(hgvs_parse(g, client = cli))
  assert_eq(
    refused$error_details,
    '{"empty":[],"limit":100000,"more":null,"names":["a\\"b","c\\\\d\\u000a"],"none":{},"ok":true,"share":0.1}',
    "details stay valid JSON"
  )

  parsed <- hgvs_parse("NC_000001.11:g.942934A>T", client = cli)
  refusal <- function(expr) tryCatch({ expr; NULL }, error = identity)
  mine <- parsed
  mine$mine <- list(1)
  twice <- hgvs_annotate("chr7|140753336|A|T", client = cli)
  twice$gene <- "BRAF"
  for (case in list(
    list(refusal(hgvs_flatten(hgvs_info(client = cli))), "data frame"),
    list(refusal(hgvs_flatten(parsed, rows = "transcript")), "names column"),
    list(refusal(hgvs_flatten(mine)), "Column mine"),
    list(refusal(hgvs_flatten(twice)), "two columns named gene")
  )) {
    assert_true(inherits(case[[1L]], "hgvs_invalid_input_error"), paste(case[[2L]], "refusal class"))
    assert_true(grepl(case[[2L]], conditionMessage(case[[1L]]), fixed = TRUE), paste(case[[2L]], "refusal message"))
  }
})

run_test("error_rows_keep_every_field_the_service_sent", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  url <- "https://hgvs.sh/docs/errors#reference_mismatch"
  problem <- sprintf(paste0(
    '{"code":"reference_mismatch","message":"The stated bases differ from the reference sequence.",',
    '"details":{"expected_ref":"G","observed_ref":"T"},"request_id":"req-1","docs_url":"%s"}'
  ), url)
  details <- list(expected_ref = "G", observed_ref = "T")
  text <- '{"expected_ref":"G","observed_ref":"T"}'
  for (name in names(mixed_calls)) {
    control_enqueue(server_url, sprintf('[{"status":422,"body":{"status":"error","error":%s}}]', problem))
    row <- operation(name)("NM_004333.6:c.1799G>A", client = cli)
    assert_eq(row$error_request_id, "req-1", paste(name, "request ID"))
    assert_eq(row$error_details, list(details), paste(name, "details"))
    assert_eq(row$error_docs_url, url, paste(name, "docs_url"))
    assert_eq(hgvs_flatten(row)$error_details, text, paste(name, "flat details"))
  }

  # A transcript and a protein hold the same error record inside a names table.
  control_enqueue(server_url, sprintf(paste0(
    '[{"status":200,"body":{"status":"ok","input":"chr7|1|A|T","assembly":"GRCh38","hgvs_g":"NC_000007.14:g.1A>T",',
    '"releases":{"names":"2026-12-23"},"names_available":2,"names":[',
    '{"transcript":"NM_001.1","gene":"G1","canonical":true,"hgvs_c":"NM_001.1:c.1A>T",',
    '"protein":{"prediction":"refused","error":%s}},',
    '{"transcript":"NM_002.1","gene":"G2","canonical":false,"error":%s}]}}]'
  ), problem, problem))
  row <- hgvs_annotate("chr7|1|A|T", fields = "names.protein", client = cli)
  inner <- row$names[[1L]]
  assert_eq(inner$error_details, list(NULL, details), "name error details")
  assert_eq(inner$error_docs_url, c(NA, url), "name error docs_url")
  assert_eq(inner$protein_error_details, list(details, NULL), "protein error details")
  assert_eq(inner$protein_error_docs_url, c(url, NA), "protein error docs_url")
  flat <- hgvs_flatten(row, rows = "transcript")
  assert_eq(flat$name_error_details, c(NA, text), "flat name error details")
  assert_eq(flat$protein_error_details, c(text, NA), "flat protein error details")
})

run_test("a_refusal_names_the_other_build_that_fits", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  said <- "You wrote A. The reference here is T."
  control_enqueue(server_url, sprintf(paste0(
    '[{"status":422,"body":{"status":"error","error":{"code":"reference_mismatch","message":"%s",',
    '"details":{"expected_ref":"A","observed_ref":"T","matching_assembly":"GRCh37"}}}}]'
  ), said))
  row <- hgvs_annotate("chr7|140453136|A|T", client = cli)
  wanted <- paste(said, "It fits GRCh37. If you mean GRCh37, ask for that build.")
  assert_eq(row$error_message, wanted, "message")
})

# existing_results.R holds what the package returned for these replies before error_details and
# error_docs_url were added. When a reply in conformance/ changes, change its values there by hand.
run_test("columns_from_before_keep_name_type_position_and_value", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  before <- dget(file.path(repo_root, "sdk/r/tests/existing_results.R"))
  now <- mixed_results(cli)
  enqueue_fixtures(c("annotate/unplaced-row.json", "annotate/protein-refused.json"))
  now$unplaced <- hgvs_annotate("chr7|140753336|A|T", transcripts = c("NM_004333.6", "NM_900000003.1"), client = cli)
  now$protein_refused <- hgvs_annotate("NC_000009.12:g.133257521T>C", fields = "names", client = cli)
  assert_eq(names(now), names(before), "results compared")
  facts <- c("error_details", "error_docs_url")
  for (name in names(before)) {
    old <- before[[name]]
    added <- c(facts, if (name != "transcripts" && "names" %in% names(old)) c(names(same_number_types), "note"))
    if (name == "validate") added <- c(added, "matching_assembly", "matching_name")
    if ("hgvs_g" %in% names(old)) added <- c(added, "address")
    if ("note" %in% added) added <- c(added, "summary", "nothing_found", "not_held")
    if (name == "g_to_c") added <- c(added, "from_splice_site", "gene_today")
    if (name %in% c("validate", "normalize", "g_to_c", "c_to_g", "c_to_p")) added <- c(added, "note")
    assert_eq(names(now[[name]]), c("row", names(old), added), paste(name, "columns"))
    for (i in which(!vapply(old$names, is.null, TRUE))) {
      inner <- old$names[[i]]
      assert_eq(
        names(now[[name]]$names[[i]]), c(names(inner), facts, paste0("protein_", facts), "note_code", "note_message", "gene_today", "from_splice_site"),
        paste(name, "names columns")
      )
      now[[name]]$names[[i]] <- now[[name]]$names[[i]][names(inner)]
    }
    for (i in which(!vapply(old$clinvar, is.null, TRUE))) {
      was <- old$clinvar[[i]]$classifications
      is <- now[[name]]$clinvar[[i]]$classifications
      about <- c("assertion_type", "clinical_significance", "statements", "about")
      for (j in seq_along(was)) {
        assert_eq(names(is[[j]]), c(names(was[[j]]), about), paste(name, "classification columns"))
        now[[name]]$clinvar[[i]]$classifications[[j]] <- is[[j]][names(was[[j]])]
      }
    }
    assert_eq(now[[name]][names(old)], old, paste(name, "values"))
  }
})

# The help pages read these files, because their examples must run without a network.
run_test("saved_example_results_are_what_the_functions_return", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  enqueue_fixtures(c("annotate/mixed-batch.json", "transcripts/overlap.json"))
  saved <- function(name) dget(system.file("extdata", name, package = "hgvssh", mustWork = TRUE))
  assert_eq(
    hgvs_annotate(c("chr7|140753336|A|T", "NC_000001.11:g.942934A>T"), client = cli),
    saved("annotate.R"),
    "saved annotate result"
  )
  assert_eq(hgvs_transcripts("NC_000001.11:g.2000000C>T", client = cli), saved("transcripts.R"), "saved transcripts result")
})

cat("ALL R SDK TESTS PASSED\n")

# Rules 1, 3 and 4 of `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.
# The loopback echoes these synthetic labels
# after different delays. Its HTTP/1.1 connections serve one request at a time.
run_test("parallel_order", function() {
  cli <- hgvs_client(url = server_url, batch_size = 1L, parallel = 2L)
  on.exit(close(cli), add = TRUE)
  inputs <- c("slow", "fast", "fast", "slow")
  assert_eq(hgvs_parse(inputs, client = cli)$input, inputs, "ordered rows")
  calls <- control_get_calls(server_url)
  ports <- vapply(strsplit(calls$lines, " "), function(x) x[[3L]], character(1L))
  assert_eq(length(unique(ports)), 2L, "two concurrent connections")
  # A finished call gives its connections back, although R hasn't cleaned up its memory yet.
  for (again in 1:5) hgvs_parse(inputs, client = cli)
  calls <- control_get_calls(server_url)
  ports <- vapply(strsplit(calls$lines, " "), function(x) x[[3L]], character(1L))
  # On a busy computer a call can start before the last one's threads have ended, and then it opens two
  # of its own. Six calls that give nothing back need twelve.
  opened <- length(unique(ports))
  assert_true(opened <= 6L, sprintf("connections are used again, %d opened", opened))
})

# The same decision. One request at a time keeps the replies queued here in order.
run_test("long_batches_fill_requests_up_to_the_service_limit", function() {
  inputs <- sprintf("v%d", 1:600)
  refused <- '{"input":"%s","status":"error","error":{"code":"invalid_input","message":"Bad"}}'
  first <- paste(sprintf(refused, inputs[1:25]), collapse = ",")
  control_enqueue(server_url, sprintf(
    '[{"body":{"results":[%s]}},{"body":{"limits":{"max_batch_size":500}}}]', first
  ))
  cli <- hgvs_client(url = server_url, parallel = 1L)
  on.exit(close(cli), add = TRUE)
  assert_eq(hgvs_parse(inputs, client = cli)$input, inputs, "ordered rows")
  calls <- control_get_calls(server_url)$lines
  sent <- lengths(regmatches(calls, gregexpr('"v[0-9]+"', calls)))
  assert_eq(sent, c(25L, 0L, 500L, 75L), "one lookup, the question, then full requests")
})

# The same decision. The second row had no room beside the first.
run_test("rows_that_had_no_room_are_sent_again", function() {
  row <- '{"input":"%s","status":"error","error":{"code":"%s","message":"%s","details":%s}}'
  no_room <- '{"dimension":"max_reply_bytes","limit":8000000}'
  first <- sprintf(row, "a", "invalid_input", "Bad", "{}")
  control_enqueue(server_url, sprintf(
    '[{"body":{"results":[%s,%s]}},{"body":{"results":[%s]}}]',
    first, sprintf(row, "b", "limit_exceeded", "No room", no_room),
    sprintf(row, "b", "invalid_input", "Bad", "{}")
  ))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  rows <- hgvs_parse(c("a", "b"), client = cli)
  assert_eq(rows$input, c("a", "b"), "ordered rows")
  assert_eq(rows$error_code, rep("invalid_input", 2L), "the second try's answer")
  assert_eq(length(control_get_calls(server_url)$lines), 2L, "one more request")
})

# The replies that a real service gave, as the candidates they hold.
recorded_candidates <- function(build, part) {
  code <- paste(
    "import json, os, sys",
    "root = json.load(open(os.path.join(sys.argv[1], 'conformance/search/replies.json')))[sys.argv[2]]",
    "rows = root['paper']['reply']['results'] if sys.argv[3] == 'paper' else [",
    "    dict(one['reply'], input=name.strip()) for name, one in root['single'].items() if name and name == name.strip()]",
    "def show(row, kind, means, one):",
    "    error = row.get('error', {}).get('code')",
    "    cells = [row['input'], kind, means, one.get('hgvs_c'), one.get('hgvs_g'), error]",
    "    print('\\t'.join(cell or 'NA' for cell in cells))",
    "for row in rows:",
    "    if 'error' in row: show(row, None, None, {})",
    "    elif 'readings' in row:",
    "        for r in row['readings']:",
    "            for one in r['changes']: show(row, 'readings', r['means'], one)",
    "    elif 'changes' in row:",
    "        for one in row['changes']: show(row, 'changes', None, one)",
    "    else:",
    "        name = (row['names'] or [{}])[0]",
    "        show(row, 'variant', None, {'hgvs_c': name.get('hgvs_c'), 'hgvs_g': row['hgvs_g']})",
    sep = "\n"
  )
  lines <- python_lines(code, repo_root, build, part)
  cells <- do.call(rbind, strsplit(lines, "\t", fixed = TRUE))
  cells[cells == "NA"] <- NA_character_
  out <- as.data.frame(cells)
  names(out) <- c("input", "kind", "means", "hgvs_c", "hgvs_g", "error_code")
  out
}

run_test("a_change_shared_by_x_and_y_has_both_paths", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  found <- hgvs_search("SHOX R168W", assembly = "GRCh38", client = cli)
  assert_eq(found$address[[1L]], "/variant/GRCh38-X-640836-C-T?transcripts=NM_000451.3")
  assert_eq(found$address_on_y[[1L]], "/variant/GRCh38-Y-640836-C-T?transcripts=NM_000451.3")
  assert_eq(hgvs_flatten(found)$address_on_y, found$address_on_y)
  assert_true(is.null(attr(found, "address_on_y")))
  assert_true(!any(grepl('"address', attr(found, "more"), fixed = TRUE)))
})

run_test("a_search_has_a_row_for_each_candidate", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  for (build in c("GRCh38", "GRCh37")) {
    for (part in c("single", "paper")) {
      expected <- recorded_candidates(build, part)
      asked <- unique(expected$input)
      found <- if (part == "paper") {
        # One name stands in the list twice, at its start and its end. It has two candidates.
        expected$input[tail(seq_len(nrow(expected)), 2L)] <- paste0(" ", asked[[1L]], " ")
        hgvs_search(c(asked, paste0(" ", asked[[1L]], " ")), assembly = build, client = cli)
      } else {
        do.call(rbind, lapply(asked, hgvs_search, assembly = build, client = cli))
      }
      assert_no_factors(found, "search")
      assert_types(found, table_types$search, "search", missing = "error_details")
      assert_true(!any(grepl("`/", found$error_message, fixed = TRUE)), "own names in messages")
      assert_eq(found$assembly, ifelse(is.na(found$error_code), build, NA_character_), "search assembly")
      assert_eq(found[names(expected)], expected, paste("candidates", build, part))
    }
  }
  alone <- hgvs_search("BRAF", client = cli)$error_message
  assert_true(endsWith(alone, 'ask `hgvs_gene_variants("BRAF")`.'), "a gene alone")
  one <- hgvs_search("KCND3:c.1798G>A (p.Gly600Arg)", client = cli)
  assert_eq(one$read_as_name, "NM_001378969.1:c.1798G>A", "read as")
  assert_eq(c(one$read_as_chose_default_transcript, one$read_as_protein_agrees), c(TRUE, TRUE), "what agrees")
  braf <- hgvs_search("BRAF V600E", client = cli)
  answer <- list(address = "/variant/GRCh38-7-140753336-A-T",
                 because = "the only change of a single base, and ClinVar has a record of it")
  assert_eq(braf$answer, list(answer, answer), "the same answer beside both candidates")
  flat <- hgvs_flatten(braf)
  assert_eq(flat$answer_address, rep(answer$address, 2L), "flattened answer")
  assert_eq(flat$answer_because, rep(answer$because, 2L), "flattened reason")
  pten <- hgvs_search("PTEN K183*", client = cli)
  assert_eq(pten$answer, vector("list", 6L), "no answer among six changes")
  mecp2 <- hgvs_search("MECP2 Arg306Cys", client = cli)
  assert_eq(unique(mecp2$means), c("clinvar", "today"), "two readings")
  assert_eq(mecp2$answer, vector("list", nrow(mecp2)), "neither stands out")
  assert_eq(braf$clinvar_variant_id, c("13961", NA), "ClinVar ids")
  assert_eq(braf$clinvar_submission_count, c("45", NA), "submissions")
  assert_eq(braf$clinvar_status, c(NA, "no_match"), "ClinVar no match")
  assert_eq(braf$bases_changed, 1:2, "bases changed")
  assert_eq(braf$also_listed_variant, c(NA_character_, NA_character_), "no other variant")
  f7 <- hgvs_search("F7 R304Q", client = cli)
  assert_eq(f7$also_listed_variant, rep("NM_019616.4:c.1025G>A", 2L), "ClinVar's other variant")
  assert_eq(f7$also_listed_clinvar_variant_id, rep("420159", 2L), "its ClinVar id")
  either <- hgvs_search("SERPINA1 K217X", client = cli)
  listed <- ifelse(either$means == "stop", "NM_000295.4:c.721A>T", NA_character_)
  assert_eq(either$also_listed_variant, listed, "the other variant of one meaning")
  older <- hgvs_search("HBB E6V", client = cli)
  assert_eq(older$answer[[1L]]$address, older$address[[1L]], "answer beside readings")
  assert_eq(unique(older[c("means", "read_as_name")]), data.frame(means = "another_count", read_as_name = "HBB E7V"), "an older count")
  assert_true(all(startsWith(older$note, "This number isn't today's.")), "each row says so")
  assert_eq(unique(older$read_as_old_name), "E6V", "the name as ClinVar lists it")
  unlisted <- hgvs_search("SOD1 V148I", client = cli)
  assert_true(all(is.na(unlisted$read_as_old_name)), "ClinVar doesn't list this one")
  assert_true(all(startsWith(unlisted$note, "ClinVar doesn't list that name, so check the number in your source.")), "a name to check")
  dna <- hgvs_search("BRCA2 c.6174delT", client = cli)
  assert_eq(dna$also_listed_variant, "NM_000059.4:c.5946del", "the other variant of a DNA change")
  old <- hgvs_search("BRCA2 6174delT", client = cli)
  assert_eq(c(old$read_as_old_name, old$read_as_by_todays_numbers), c("6174delT", "NM_000059.4:c.6174delT"), "an old name")
})

run_test("the_services_sentences_about_the_reading_stand_in_the_note", function() {
  # A recorded reply. The sentences were added by hand, because no service sends them yet.
  enqueue_fixtures("additions/read-as.json")
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  row <- hgvs_search("BRCA2 6174delT", client = cli)
  note <- paste(
    "ClinVar lists 6174delT as another name for this variant.",
    "By today's numbers 6174delT would be another variant."
  )
  assert_eq(row$note, note, "each sentence once")
  expected_more <- paste0(
    '{"read_as":{"said":[',
    '"ClinVar lists 6174delT as another name for this variant.",',
    '"By today\'s numbers 6174delT would be another variant.",',
    '"ClinVar lists 6174delT as another name for this variant."',
    ']}}'
  )
  assert_eq(attr(row, "more"), expected_more, "the service's raw list of sentences is kept")
  empty_said <- sub(
    '"said": \\[[^]]*\\]', '"said": []', read_fixture("additions/read-as.json")
  )
  control_enqueue(server_url, sprintf('[{"status":200,"body":%s}]', empty_said))
  quiet <- hgvs_search("BRCA2 6174delT", client = cli)
  assert_eq(quiet$note, NA_character_, "empty said clears the note")
  assert_eq(attr(quiet, "more"), '{"read_as":{"said":[]}}', "empty said list is kept")
})

run_test("where_else_a_name_fits_has_columns", function() {
  enqueue_fixtures("additions/other-places.json")
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  found <- hgvs_search(c("BRCA1 c.1573G>A p.(Val525Ile)", "KRAS c.34G>A p.Gly12Ser", "NM_004985.5:c.34G>A"), client = cli)
  assert_eq(found$read_as_other_places_count, c(2L, 0L, NA), "the last one states its transcript, so nobody compared")
  assert_eq(found$read_as_other_places_first_name, c("NM_001408508.1:c.1573G>A", NA, NA), "the first other name")
  assert_eq(found$read_as_other_places_first_hgvs_g, c("NC_000017.11:g.43057108C>T", NA, NA), "its place")
  assert_eq(
    found$read_as_other_places_first_classification,
    c("Conflicting classifications of pathogenicity", NA, NA), "its classification"
  )
})

run_test("a_new_source_keeps_its_own_field_names", function() {
  for (info in c('{}', '{"fields":{"hgvs_g":"Place"}}', '{"fields":{"newsource":"Evidence"}}')) {
    has <- grepl("newsource", info, fixed = TRUE)
    control_enqueue(server_url, paste0(
      '[{"body":', info, '}',
      if (has) paste0(',{"body":{"status":"ok","input":"NC_000007.14:g.140753336A>T","assembly":"GRCh38",',
                      '"hgvs_g":"NC_000007.14:g.140753336A>T","releases":{"newsource":"May"},"newsource":{"first_seen":7}}}'),
      ']'
    ))
    cli <- hgvs_client(url = server_url)
    result <- tryCatch(hgvs_annotate("NC_000007.14:g.140753336A>T", fields = "newsource", client = cli), error = identity)
    close(cli)
    if (has) {
      assert_eq(attr(result, "more"), '{"newsource":{"first_seen":7}}', "the new source")
    } else {
      assert_true(inherits(result, "error") && grepl("newsource", conditionMessage(result)), "an unknown field")
    }
  }
})

run_test("a_released_source_can_be_silent_beside_a_precise_score", function() {
  control_enqueue(server_url, paste0(
    '[{"body":{"fields":{"constraint":"Scores","gnomad_mt":"Counts"}}},',
    '{"body":{"status":"ok","input":"NC_000007.14:g.140753336A>T","assembly":"GRCh38",',
    '"hgvs_g":"NC_000007.14:g.140753336A>T","releases":{"constraint":"May","gnomad_mt":"3.1"},',
    '"constraint":{"score":6.6432e-21}}}]'
  ))
  cli <- hgvs_client(url = server_url)
  result <- hgvs_annotate("NC_000007.14:g.140753336A>T", fields = c("constraint", "gnomad_mt"), client = cli)
  close(cli)
  assert_eq(attr(result, "more"), paste0('{"constraint":{"score":6.6432e-21},',
            '"gnomad_mt":"The service sent nothing from this source."}'), "score and absent value")
})

run_test("a_search_keeps_an_answer_of_an_unknown_kind", function() {
  control_enqueue(server_url, paste0(
    '[{"body":{"status":"ok","input":"BRAF V600E","assembly":"GRCh38","releases":{"names":"1"},',
    '"gene":"BRAF","hgvs_g":12345,"fusions":[{"with":"KIAA1549"}]}}]'
  ))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  row <- hgvs_search("BRAF V600E", client = cli)
  more <- '{"fusions":[{"with":"KIAA1549"}],"gene":"BRAF","hgvs_g":12345}'
  assert_eq(c(row$kind, row$gene, row$more), c("unknown", NA, more), "unknown kind")
  assert_eq(attr(row, "more"), more, "also beside the table")
})

# A person joins the answer to a table of people. Nobody may get lost, or get another's answer.
run_test("a_search_goes_back_to_the_table_it_came_from", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  mine <- data.frame(
    patient = c("P1", "P2", "P3", "P4", "P5"),
    variant = c(" CFTR F508del", "BRAF V600E", NA, "rs113488022", "BRAF V600E")
  )
  found <- hgvs_search(mine$variant, client = cli)
  assert_eq(found$input, mine$variant[found$row], "as typed")
  assert_eq(unique(found$row), 1:5, "everybody is there")
  joined <- cbind(mine[found$row, ], found)
  assert_eq(joined$variant, joined$input, "each with their own")
  gene <- c(P1 = "CFTR", P2 = "BRAF", P5 = "BRAF")
  seen <- joined[!is.na(joined$gene), ]
  assert_eq(seen$gene, unname(gene[seen$patient]), "each with their own gene")
  assert_eq(sum(found$row == 2L), 2L, "BRAF's two changes")
  assert_eq(sum(found$row == 5L), 2L, "the same name again")
  merged <- merge(mine, found, by.x = "variant", by.y = "input")
  assert_eq(sort(unique(merged$patient)), mine$patient, "merge() loses nobody either")
})

run_test("messages_name_functions_and_an_empty_name_is_called_empty", function() {
  refusal <- '{"code":"unsupported_syntax","message":"Send this to `/search` to list them.","details":{"send_to":"/search"}}'
  control_enqueue(server_url, sprintf(
    '[{"status":422,"body":{"error":%s}},{"status":404,"body":{"error":{"code":"not_found_route","message":"Nothing."}}}]', refusal
  ))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  assert_eq(hgvs_annotate("BRAF V600E", client = cli)$error_message, "Send this to `hgvs_search` to list them.", "own name")
  old <- tryCatch(hgvs_search("BRAF V600E", client = cli), error = conditionMessage)
  assert_true(grepl("This service has no search yet.*`hgvs_annotate`", old), "a service without a search")
  empty <- hgvs_annotate("  ", client = cli)
  assert_eq(c(empty$error_code, empty$error_message), c("invalid_input", "The name is empty."), "empty name")
})

# A person joins the answer to a table of people. Nobody may get lost, or get another's answer.
run_test("every_function_goes_back_to_the_table_it_came_from", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  name <- "NM_004333.6:c.1799T>A"
  mine <- data.frame(patient = paste0("P", 1:6), variant = c(paste0(" ", name), name, name, NA, "  ", "NM_004333.6:c.1A>G"))
  functions <- list(
    parse = hgvs_parse, validate = hgvs_validate, normalize = hgvs_normalize, transcripts = hgvs_transcripts,
    g_to_c = hgvs_g_to_c, c_to_g = hgvs_c_to_g, c_to_p = hgvs_c_to_p, annotate = hgvs_annotate
  )
  for (case in names(functions)) {
    found <- functions[[case]](mine$variant, client = cli)
    assert_eq(found$input, mine$variant, paste(case, "as typed"))
    assert_eq(found$row, 1:6, paste(case, "row"))
    joined <- cbind(mine[found$row, ], found)
    assert_eq(joined$variant, joined$input, paste(case, "each with their own"))
    merged <- merge(mine, found, by.x = "variant", by.y = "input")
    assert_eq(sort(unique(merged$patient)), mine$patient, paste(case, "merge() loses nobody"))
    alone <- functions[[case]](mine$variant[[1L]], client = cli)
    assert_eq(list(alone$row, alone$input), list(1L, mine$variant[[1L]]), paste(case, "one name"))
    none <- functions[[case]](NA_character_, client = cli)
    assert_eq(list(none$row, none$input), list(1L, NA_character_), paste(case, "only an NA"))
    assert_eq(functions[[case]](character(0), client = cli)$row, integer(0), paste(case, "no names"))
  }
  refused <- hgvs_parse(c(name, " not-hgvs"), client = cli)
  assert_eq(refused$input, c(name, " not-hgvs"), "refused as typed")
  assert_eq(is.na(refused$error_code), c(TRUE, FALSE), "refused")
  sent <- control_get_calls(server_url)$lines
  assert_true(!any(grepl('" +N', sent)), "sent without the spaces")
  overlap <- hgvs_transcripts(c(NA, name), client = cli)
  flat <- hgvs_flatten(overlap, rows = "transcript")
  assert_eq(flat$row, rep(1:2, c(1L, nrow(overlap$names[[2L]]))), "row beside each transcript")
})

run_test("a_change_without_a_record_of_its_own_says_where_clinvar_has_it", function() {
  code <- paste(
    "import json, os, sys",
    "root = json.load(open(os.path.join(sys.argv[1], 'conformance/elsewhere/replies.json')))",
    "for reply in root['annotate'], root['search']['GRCh38']:",
    "    print(json.dumps([{'body': reply}]))",
    "    print('\\n'.join(row['input'] for row in reply['results']), end='\\n\\n')",
    sep = "\n"
  )
  lines <- python_lines(code, repo_root)
  ends <- which(lines == "")
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  control_enqueue(server_url, lines[[1L]])
  rows <- hgvs_annotate(lines[2L:(ends[[1L]] - 1L)], client = cli)
  assert_types(rows, table_types$annotate, "annotate", missing = c(
    "error_details", "protein_error_details", names(clinvar_types)
  ))
  of <- function(name) rows$clinvar[[match(name, rows$input)]]
  status <- rows$clinvar_status[match(c(
    "NM_020919.4:c.3529G>T", "NM_020919.4:c.3529G>C", "NM_000769.4:c.680C>T", "chr7|140753336|A|T"
  ), rows$input)]
  assert_eq(
    status, c("Only together with others", "no_match", "As the haplotype CYP2C19*10", NA), "ClinVar status"
  )
  together <- attr(of("NM_020919.4:c.3529G>T"), "only_together")
  assert_eq(together$variant_id, 208553, "the change's own record")
  assert_eq(together$combinations$variant_id, 42138, "the combination's record")
  assert_eq(together$combinations$with[[1L]], data.frame(
    variant_id = 242672, name = "NM_020919.4(ALS2):c.1821_1825dup (p.Glu609fs)", variant = "NM_020919.4:c.1821_1825dup",
    address = NA_character_
  ), "the other change")
  assert_eq(attr(of("NM_000769.4:c.680C>T"), "as_haplotype"), list(
    variant_id = 39353, name = "CYP2C19*10", classified_for = "drug_response"
  ), "the haplotype")
  assert_true(is.null(attr(of("NM_020919.4:c.3529G>C"), "only_together")), "nothing to say")
  assert_eq(nrow(of("NM_020919.4:c.3529G>T")), 0L, "no record of its own")
  assert_eq(hgvs_flatten(rows)$clinvar_status, rows$clinvar_status, "the plain table")
  control_enqueue(server_url, lines[[ends[[1L]] + 1L]])
  found <- hgvs_search(lines[(ends[[1L]] + 2L):(ends[[2L]] - 1L)], client = cli)
  read <- found[match(c("chr7:g.140753336A>T p.V640E", "chr7:g.140753336A>T p.V600E"), found$input), ]
  assert_eq(read$read_as_protein_agrees, c(TRUE, TRUE), "the protein change agrees")
  assert_eq(read$read_as_protein_agrees_on, c("NM_001374244.1", NA), "on another transcript")
  assert_eq(found$clinvar_status[[match("NM_000769.4:c.680C>T", found$input)]], "As the haplotype CYP2C19*10", "search")
})

run_test("what_clinvar_has_elsewhere_comes_through_beside_a_record", function() {
  # The recorded replies have these fields only beside `no_match`, so they are put together by hand.
  code <- paste(
    "import json, os, sys",
    "reply = json.load(open(os.path.join(sys.argv[1], 'conformance/elsewhere/replies.json')))['annotate']",
    "of = {row['input']: row for row in reply['results']}",
    "row = of['chr7|140753336|A|T']",
    "row['clinvar']['only_together'] = of['NM_020919.4:c.3529G>T']['clinvar']['only_together']",
    "row['clinvar']['as_haplotype'] = of['NM_000769.4:c.680C>T']['clinvar']['as_haplotype']",
    "del reply['results']",
    "print(json.dumps([{'body': {'status': 'ok', **reply, **row}}]))",
    sep = "\n"
  )
  control_enqueue(server_url, python_lines(code, repo_root))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  row <- hgvs_annotate("chr7|140753336|A|T", client = cli)
  records <- row$clinvar[[1L]]
  assert_true(nrow(records) > 0L, "its own record")
  assert_eq(attr(records, "only_together")$variant_id, 208553, "only together")
  assert_eq(attr(records, "as_haplotype"), list(
    variant_id = 39353, name = "CYP2C19*10", classified_for = "drug_response"
  ), "the haplotype")
  assert_eq(c(row$clinvar_status, attr(row, "more")), NA_character_, "nothing else changes")
})

run_test("a_variant_says_at_a_glance_what_it_is", function() {
  code <- paste(
    "import json, os, sys",
    "root = json.load(open(os.path.join(sys.argv[1], 'conformance/summary/replies.json')))",
    "braf = root['answers'][sys.argv[2]]['reply']",
    "older = {k: v for k, v in braf.items() if k not in ('summary', 'nothing_found', 'not_held')}",
    "newer = json.loads(json.dumps(braf))",
    "newer['summary'][0].update(about='moonlight', status='half_seen')",
    "opened = root['opened']",
    "for body in braf, opened['frequency'], opened['gene'], root['list'], older, newer:",
    "    print(json.dumps([{'body': body}]))",
    sep = "\n"
  )
  typed <- "NM_004333.6:c.1799T>A"
  replies <- python_lines(code, repo_root, typed)
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  for (reply in replies) control_enqueue(server_url, reply)
  before <- control_get_calls(server_url)$count

  found <- hgvs_annotate(typed, client = cli)
  lines <- found$summary[[1L]]
  assert_eq(names(lines), c(
    "about", "finding", "warnings", "rest", "source", "status", "open", "other_genes", "other_build"
  ), "a column for each part of a line")
  assert_eq(lines$about[[1L]], "frequency", "the first line")
  assert_eq(lines$finding[[1L]], "2 of 730,309 people in gnomAD have it", "its finding")
  assert_eq(lines$status[[1L]], "seen", "gnomAD's word")
  assert_eq(lines$open[[1L]], list(fields = "gnomad"), "what to ask for")
  assert_true(startsWith(lines$rest[[1L]], "Seen in 1 South Asian"), "the rest")
  assert_eq(nrow(found$nothing_found[[1L]]), 0L, "nothing without a finding")
  assert_true("drug_statements" %in% found$not_held[[1L]]$about, "what the service doesn't have")
  flat <- hgvs_flatten(found)
  assert_true(startsWith(flat$summary, "frequency: 2 of 730,309 people in gnomAD have it; Seen in"), "one text")
  assert_true(grepl("|names: ", flat$summary, fixed = TRUE), "every line")

  counts <- hgvs_open_line(found, 1, client = cli)
  assert_eq(counts$gnomad_status, "seen", "the first line opens gnomAD's counts")
  gene <- hgvs_open_line(found, which(lines$about == "gene"), client = cli)
  assert_eq(gene$gene, "BRAF", "the line about the gene opens it")
  sent <- control_get_calls(server_url)$lines[before + 1:3]
  assert_true(!grepl("fields", sent[[1L]], fixed = TRUE), "one variant leaves the choice to the service")
  assert_true(grepl('"fields"[ ]*:[ ]*\\[ *"gnomad" *\\]', sent[[2L]]), "the line's field")
  assert_true(grepl("/gene/BRAF?assembly=GRCh38", sent[[3L]], fixed = TRUE), "the line's address")
  wrong <- tryCatch(hgvs_open_line(found, 99, client = cli), error = identity)
  assert_true(inherits(wrong, "hgvs_error"), "no such line")

  names <- c(
    typed, "NM_000492.4:c.1652G>A", "NC_000001.11:g.60000000A>G", "NC_000001.11:g.96500000G>T",
    "NC_012920.1:m.3243A>G", "NM_000448.3:c.987del", "no name"
  )
  rows <- hgvs_annotate(names, fields = "summary", client = cli)
  assert_eq(rows$summary[[1L]]$finding, lines$finding, "a list has the same lines")
  assert_true(is.null(rows$summary[[7L]]), "a refused name has none")
  assert_eq(is.na(hgvs_flatten(rows)$summary), c(rep(FALSE, 6L), TRUE), "one text for each")

  older <- hgvs_annotate(typed, client = cli)
  assert_eq(names(older), names(found), "the same columns from an older service")
  for (key in c("summary", "nothing_found", "not_held")) {
    assert_eq(older[[key]], list(NULL), key)
  }
  newer <- hgvs_annotate(typed, client = cli)$summary[[1L]]
  assert_eq(c(newer$about[[1L]], newer$status[[1L]]), c("moonlight", "half_seen"), "new words pass")
})

run_test("at_place_belongs_to_the_miss", function() {
  code <- paste(
    "import json, sys",
    "reply = json.load(open(sys.argv[1] + '/conformance/at-place.json'))['clinvar']['GRCh37']",
    "print(json.dumps([{'body': reply}]))",
    sep = "\n"
  )
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  control_enqueue(server_url, python_lines(code, repo_root)[[1L]])
  typed <- c("NM_000130.5:c.1600_1601delinsTA", "NM_000130.5:c.1600C>T")
  rows <- hgvs_annotate(typed, assembly = "GRCh37", fields = "clinvar", client = cli)
  place <- attr(rows$clinvar[[1L]], "at_place")
  assert_eq(place$hgvs_c, typed[[2L]], "the other change")
  assert_eq(place$address, "/variant/GRCh37-1-169519050-G-A", "the place")
  assert_eq(place$message, "ClinVar has a record at this place for NM_000130.5:c.1600C>T, a different change.", "why")
  assert_true(is.null(attr(rows$clinvar[[2L]], "at_place")), "the hit")
})

run_test("a_name_that_clinvar_lists_in_another_record_says_so", function() {
  code <- paste(
    "import json, os, sys",
    "root = json.load(open(os.path.join(sys.argv[1], 'conformance/listed/replies.json')))",
    "names = sys.argv[2:]",
    "for path in 'annotate', 'search':",
    "    reply = root[path]['GRCh38']",
    "    rows = {row['input']: row for row in reply['results']}",
    "    print(json.dumps([{'body': {**reply, 'results': [rows[name] for name in names]}}]))",
    sep = "\n"
  )
  typed <- c("NM_001379500.1:c.2832A>C", "NM_005045.4:c.6523+43_6523+44insTACATTG", "NM_004333.6:c.1799T>A",
             "NM_000208.3:c.2683-542_2842+544del")
  replies <- python_lines(code, repo_root, typed)
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  control_enqueue(server_url, replies[[1L]])
  rows <- hgvs_annotate(typed, client = cli)
  listed <- lapply(rows$clinvar, attr, "listed_by_name")
  assert_eq(names(listed[[1L]]), c("variant_id", "name", "change", "place", "bases"), "columns")
  assert_eq(listed[[1L]]$variant_id, 340260, "the other record")
  assert_eq(listed[[1L]]$name, typed[[1L]], "ClinVar's name")
  assert_eq(listed[[1L]]$change, "NC_000021.9:g.45504529A>C", "ClinVar's change")
  assert_eq(listed[[1L]]$place, NA_character_, "it is another change")
  assert_eq(rows$clinvar[[1L]]$variant_id, 3340102, "beside the change's own record")
  assert_eq(nrow(rows$clinvar[[2L]]), 0L, "no record of its own")
  assert_eq(rows$clinvar_status, c(
    NA, "Name listed for another change", NA, "Listed without an exact place"
  ), "ClinVar status")
  assert_true(is.null(listed[[3L]]), "nothing to say")
  assert_eq(listed[[4L]]$place, "not_exact", "a place that nobody can compare")
  assert_true(listed[[4L]]$bases > 0, "with its size")
  in_words <- function(name, what, id) {
    sprintf("ClinVar lists %s%s. ClinVar record %d for that name: https://www.ncbi.nlm.nih.gov/clinvar/variation/%d/",
            name, what, id, id)
  }
  assert_eq(hgvs_flatten(rows)$note, c(
    in_words(typed[[1L]], " for another change: NC_000021.9:g.45504529A>C", 340260L),
    in_words(typed[[2L]], " for another change: NC_000007.14:g.103545081_103545082insCAATGTA", 259610L),
    NA,
    in_words(typed[[4L]], " for a change of 1,226 bases, without one exact place on a chromosome", 14696L)
  ), "the plain table")
  control_enqueue(server_url, replies[[2L]])
  found <- hgvs_search(typed, client = cli)
  said <- "ClinVar record 340260 for that name: https://www.ncbi.nlm.nih.gov/clinvar/variation/340260/"
  assert_true(endsWith(found$note[[1L]], said), "the note of a search")
})

run_test("the_notes_of_the_service_have_columns_and_a_named_build_leaves_one_out", function() {
  code <- paste(
    "import json, os, sys",
    "root = json.load(open(os.path.join(sys.argv[1], 'conformance/notes/replies.json')))",
    "for path, build, name in [line.split(' ', 2) for line in sys.argv[2:]]:",
    "    reply = root[path][build]",
    "    row = next(row for row in reply['results'] if row['input'] == name)",
    "    row.pop('gnomad', None), reply['releases'].pop('gnomad', None)",
    "    print(json.dumps([{'body': {**{key: value for key, value in reply.items() if key != 'results'}, **row}}]))",
    sep = "\n"
  )
  asked <- c(
    "annotate GRCh38 17|7577538|C|T", "search GRCh38 17:7577538 C>T",
    "annotate GRCh37 chr8|145738769|GC|G", "search GRCh37 chr8:g.145738770del p.Leu765fs"
  )
  replies <- python_lines(code, repo_root, asked)
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  functions <- list(hgvs_annotate, hgvs_search)
  typed <- c("17|7577538|C|T", "17:7577538 C>T")
  message <- "Read on GRCh38. On GRCh37 the same number is TP53 c.743G>A."
  check_same_number <- function(df, present, label) {
    want <- if (present) {
      list(
        same_number_assembly = "GRCh37",
        same_number_hgvs_g = "NC_000017.10:g.7577538C>T",
        same_number_gene = "TP53",
        same_number_hgvs_c = "NM_000546.6:c.743G>A",
        same_number_message = message
      )
    } else {
      setNames(as.list(rep(NA_character_, 5L)), names(same_number_types))
    }
    for (col in names(want)) {
      assert_eq(unique(df[[col]]), want[[col]], paste(label, col))
    }
  }
  for (at in 1:2) {
    look_up <- functions[[at]]
    control_enqueue(server_url, replies[[at]])
    found <- look_up(typed[[at]], client = cli)
    check_same_number(found, TRUE, "default")
    assert_eq(unique(found$address), "/variant/GRCh38-17-7577538-C-T", "printed path")
    assert_true(is.null(attr(found, "address")), "no duplicate attribute")
    assert_true(!any(grepl('"address"', attr(found, "more"), fixed = TRUE)), "address only once")
    control_enqueue(server_url, replies[[at]])
    named <- look_up(typed[[at]], assembly = "GRCh38", client = cli)
    check_same_number(named, FALSE, "call assembly")
    assert_eq(named[setdiff(names(found), names(same_number_types))], found[setdiff(names(found), names(same_number_types))], "the rest stays")
    # Explicit client assembly drops all five columns; env, config file and profile keep all five.
    cli_named <- hgvs_client(url = server_url, assembly = "GRCh38")
    control_enqueue(server_url, replies[[at]])
    check_same_number(look_up(typed[[at]], client = cli_named), FALSE, "client assembly")
    close(cli_named)
    prev_asm <- Sys.getenv("HGVS_ASSEMBLY", unset = NA_character_)
    Sys.setenv(HGVS_ASSEMBLY = "GRCh38")
    cli_env <- hgvs_client(url = server_url)
    if (is.na(prev_asm)) Sys.unsetenv("HGVS_ASSEMBLY") else Sys.setenv(HGVS_ASSEMBLY = prev_asm)
    control_enqueue(server_url, replies[[at]])
    check_same_number(look_up(typed[[at]], client = cli_env), TRUE, "HGVS_ASSEMBLY")
    close(cli_env)
    file_cfg <- tempfile(fileext = ".toml")
    prof_cfg <- tempfile(fileext = ".toml")
    writeLines('assembly = "GRCh38"', file_cfg)
    # Base file uses GRCh37 so the profile's GRCh38 cannot be masked by the base file.
    writeLines(c('assembly = "GRCh37"', "[profiles.lab]", 'assembly = "GRCh38"'), prof_cfg)
    for (spec in list(list(cfg = file_cfg, prof = NULL, tag = "config file"), list(cfg = prof_cfg, prof = "lab", tag = "profile"))) {
      cli_cfg <- hgvs_client(url = server_url, config = spec$cfg, profile = spec$prof)
      control_enqueue(server_url, replies[[at]])
      check_same_number(look_up(typed[[at]], client = cli_cfg), TRUE, spec$tag)
      close(cli_cfg)
    }
    unlink(c(file_cfg, prof_cfg))
  }
  other <- "On GRCh37 the genome has other bases here than NM_004260.4, so a paper can have another name for this change."
  control_enqueue(server_url, replies[[3L]])
  found <- hgvs_annotate("chr8|145738769|GC|G", assembly = "GRCh37", client = cli)
  assert_eq(found$names[[1L]]$note_code[[1L]], "other_bases", "the note's kind")
  assert_eq(found$names[[1L]]$note_message[[1L]], other, "the note about a name")
  assert_true(startsWith(hgvs_flatten(found)$note, other), "the note in the plain table")
  control_enqueue(server_url, replies[[4L]])
  found <- hgvs_search("chr8:g.145738770del p.Leu765fs", assembly = "GRCh37", client = cli)
  # The table has no column for why there is no protein name, so the note says that too.
  no_protein <- "On GRCh37 the genome has more or fewer bases here than NM_004260.4. They can shift the reading frame or undo a shift, so our protein name could be wrong."
  assert_eq(unique(found$note), paste(other, no_protein), "the note in a search")
})

run_test("a_note_says_what_the_service_puts_beside_an_answer", function() {
  code <- paste(
    "import json, os, sys",
    "root = json.load(open(os.path.join(sys.argv[1], 'conformance/additions/beside.json')))",
    "for typed in sys.argv[2:]:",
    "    one = next(one for one in root['answers'] if f\"{one['operation']} {one['request']['variant']}\" == typed)",
    "    print(json.dumps([{'body': one['reply']}]))",
    sep = "\n"
  )
  mapped <- c(
    "g-to-c NC_000022.10:g.51113008C>A", "c-to-p NM_000157.4:c.1226A>G",
    "normalize NC_012920.1(MT-ND5):m.12706T>C (p.Phe124Leu)", "annotate NC_000009.12:g.133257521T>C"
  )
  numbers <- c("BRAF V600E rs121913529", "HBB c.20A>T p.E6V", "TMEM230 L88fs", "RAG1 c.987del", "rs121913529")
  replies <- python_lines(code, repo_root, c(paste("search", numbers), "annotate NM_000448.3:c.987del", mapped))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  look_up <- function(at, typed) {
    control_enqueue(server_url, replies[[at]])
    hgvs_search(typed, client = cli)$note
  }
  assert_true(all(startsWith(look_up(1L, numbers[[1L]]), "ClinVar lists rs121913529 for NM_004985.5:c.35G>A, ")), "another change's number")
  assert_eq(unique(look_up(2L, numbers[[2L]])), "A protein name in the text counts without the first amino acid. Today it's p.(Glu7Val).", "an older count")
  assert_true(all(grepl("but a report may mean another one.", look_up(3L, numbers[[3L]]), fixed = TRUE)), "a frameshift")
  filed <- "ClinVar 624577: classified as a haplotype of this change alone"
  assert_eq(unique(look_up(4L, numbers[[4L]])), filed, "a haplotype")
  shared <- look_up(5L, numbers[[5L]])
  assert_true(length(unique(shared)) > 1L && any(grepl("submissions: somatic, not inherited", shared, fixed = TRUE)), "each change has its own")
  control_enqueue(server_url, replies[[6L]])
  assert_eq(hgvs_annotate("NM_000448.3:c.987del", client = cli)$note, filed, "an annotation")
  control_enqueue(server_url, replies[[7L]])
  placed <- hgvs_g_to_c("NC_000022.10:g.51113008C>A", assembly = "GRCh37", client = cli)
  other <- "On GRCh37 the genome has other bases here than NM_001372044.2, so a paper can have another name for this change."
  assert_eq(placed$note, other, "a name that leads elsewhere")
  assert_eq(hgvs_flatten(placed)$note, other, "flattened")
  control_enqueue(server_url, replies[[8L]])
  assert_eq(hgvs_c_to_p("NM_000157.4:c.1226A>G", client = cli)$note, "2 bases from a splice site, so it may affect splicing.", "a protein")
  control_enqueue(server_url, replies[[9L]])
  assert_eq(hgvs_normalize("NC_012920.1(MT-ND5):m.12706T>C (p.Phe124Leu)", client = cli)$note, "p.Phe124Leu and MT-ND5 weren't compared.", "a normalized name")
  control_enqueue(server_url, replies[[10L]])
  both <- hgvs_annotate("NC_000009.12:g.133257521T>C", transcripts = "all", fields = "names", client = cli)
  about <- "On GRCh38 the genome has other bases here than NM_020469.2"
  per_transcript <- hgvs_flatten(both, rows = "transcript")$note
  assert_eq(grepl(about, per_transcript, fixed = TRUE), c(TRUE, FALSE), "a note in the row of its transcript")
  assert_true(startsWith(hgvs_flatten(both)$note, about), "a note on the variant")
})

run_test("warnings_stay_with_the_record_or_transcript", function() {
  code <- "import json,sys; print(json.dumps([{'body':json.load(open(sys.argv[1]))['annotate']['GRCh37']}]))"
  file <- file.path(repo_root, "conformance/warnings.json")
  control_enqueue(server_url, python_lines(code, file))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  names <- c("NM_006218.4:c.3140A>G", "NM_000157.4:c.1226A>G", "NM_000116.5:c.590G>T",
             "NM_012203.2:c.866_867del", "chr3|178952085|A|G|GRCh37", "chr3|178952085|A|C|GRCh37",
             "chr1|155205634|T|C|GRCh37", "chr9|37436656|AGT|A|GRCh37", "chrX|153648377|G|T|GRCh37")
  rows <- hgvs_annotate(names, assembly = "GRCh37", client = cli)
  note <- "28 of 44 submissions: somatic, not inherited"
  assert_eq(rows$clinvar[[1L]]$somatic_only[[1L]], list(count = 28, total = 44, message = note), "record")
  assert_eq(rows$names[[2L]]$from_splice_site, 2, "distance")
  assert_eq(rows$names[[3L]]$gene_today, "TAFAZZIN", "symbol")
  assert_true(endsWith(hgvs_flatten(rows)$note[[1L]], note), "flattened note")
})

run_test("a_tumor_tier_says_what_it_is_about", function() {
  root <- file.path(repo_root, "conformance/annotate/tumor-tiers.json")
  control_enqueue(server_url, sprintf('[{"body":%s}]', paste(readLines(root), collapse = "")))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  asked <- c(
    "chr12|25245350|C|T", "chr7|140753336|A|T", "chr11|32392019|C|A", "chr7|55191822|T|G",
    "chr9|130872201|G|C", "chr14|95094125|A|T", "chr5|112838399|C|A"
  )
  rows <- hgvs_annotate(asked, fields = "clinvar", client = cli)
  assert_types(rows$clinvar[[1L]], clinvar_types, "tiers")
  first <- lapply(rows$clinvar, function(records) records$classifications[[1L]][1L, ])
  about <- c(
    "for diagnosis (7), a better outlook (1); also Tier II - Potential, for diagnosis (3)",
    "for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)",
    "for a poorer outlook (1)", "for response to a drug (3)", "for resistance to a drug (1)",
    "for diagnosis (2); also Tier III - Unknown, no use given (1)", NA
  )
  assert_eq(vapply(first, `[[`, "", "about"), about, "what each tier is about")
  assert_eq(first[[5L]]$statements[[1L]], data.frame(
    text = "Tier I - Strong", assertion_type = "therapeutic", clinical_significance = "resistance", submissions = 1
  ), "a statement in ClinVar's words")
  flat <- hgvs_flatten(rows)
  assert_eq(flat$clinvar_statements[c(1L, 5L, 7L)], c(paste0(about[[1L]], "&"), about[[5L]], NA), "one cell each")
})

# Cells of the recorded pages of a gene, or the replies for a list whose second page comes from new data.
recorded_gene <- function(gene, build, what) {
  code <- paste(
    "import json, os, sys",
    "root = json.load(open(os.path.join(sys.argv[1], 'conformance/gene/replies.json')))['replies']",
    "gene, build, what = sys.argv[2:]",
    "said = root[f'/gene/{gene}?assembly={build}']['reply']",
    "pages = [root[f'/gene/{gene}/variants/{page}?assembly={build}']['reply'] for page in range(1, said['pages'] + 1)]",
    "if what == 'new release':",
    "    pages[1]['releases']['clinvar'] = '2026_June'",
    "    print(json.dumps([{'body': body} for body in [said, *pages]]))",
    "elif what == 'new field':",
    "    said['new_field'] = said['tumor']['new_field'] = pages[0]['rows'][0]['clinvar']['new_field'] = 1",
    "    said['releases']['future.source'] = 'new'",
    "    said['releases']['__proto__'] = '2026'",
    "    for page in pages:",
    "        page['releases']['future.source'] = 'new'",
    "        page['releases']['__proto__'] = '2026'",
    "    print(json.dumps([{'body': body} for body in [said, said, *pages]]))",
    "else:",
    "    for row in (row for page in pages for row in page['rows']):",
    "        name = row.get('name', {})",
    "        cells = [row['hgvs_g'], row.get('hgvs_g_on_y'), name.get('hgvs_c'), str(row['clinvar']['variant_id'])]",
    "        print('\\t'.join(cell or 'NA' for cell in cells))",
    sep = "\n"
  )
  python_lines(code, repo_root, gene, build, what)
}

gene_variant_types <- list(
  row = "integer", input = "character", gene = "character", assembly = "character",
  canonical_set = "character", hgvs_g = "character", hgvs_g_on_y = "character", position = "integer",
  transcript = "character", canonical = "logical", hgvs_c = "character", protein_prediction = "character",
  hgvs_p = "character", consequence = "character", so_terms = "character", location_region = "character",
  location_number = "integer", location_total = "integer", gene_from = "character", lies_in = "character",
  clinvar_variant_id = "character", clinvar_classifications = "character", clinvar_review_status = "character",
  clinvar_statements = "character", clinvar_classifications_submissions = "character",
  clinvar_submissions = "integer", releases = "character", more = "character", address = "character"
)

run_test("a_genes_variants_are_a_data_frame_in_the_services_order", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  for (asked in list(c("ASMT", "GRCh38"), c("CRLF2", "GRCh37"), c("H4-16", "GRCh38"))) {
    found <- hgvs_gene_variants(asked[[1L]], assembly = asked[[2L]], client = cli)
    assert_types(found, gene_variant_types, "gene variants")
    lines <- recorded_gene(asked[[1L]], asked[[2L]], "rows")
    expected <- do.call(rbind, strsplit(lines, "\t", fixed = TRUE))
    expected[expected == "NA"] <- NA_character_
    shown <- as.matrix(found[c("hgvs_g", "hgvs_g_on_y", "hgvs_c", "clinvar_variant_id")])
    assert_eq(unname(shown), expected, paste("variants of", asked[[1L]]))
    assert_eq(found$row, seq_len(nrow(found)), "their places")
    assert_true(all(is.na(found$more)), "no field is unknown")
    assert_eq(unique(found$input), asked[[1L]], "as typed")
  }
  assert_eq(unique(found$gene), "H4C16", "the service's name")
  none <- hgvs_gene_variants("OR4F29", client = cli)
  assert_types(none, gene_variant_types, "no variants")
  assert_eq(nrow(none), 0L, "a gene without variants")
})

run_test("a_genes_totals_are_a_list", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  gene <- hgvs_gene("H3-3A", client = cli)
  assert_eq(c(gene$input, gene$gene, gene$assembly), c("H3-3A", "H3-3A", "GRCh38"), "the gene")
  assert_eq(gene$variants, 62L, "variants")
  assert_eq(gene$tumor$counts$summary, c("Tier I - Strong, for diagnosis (4)", "Likely oncogenic"), "tumor counts")
  assert_eq(gene$inherited$counts$variants[[1L]], 5L, "pathogenic")
  assert_eq(c(nrow(gene$inherited$top), nrow(gene$tumor$top)), c(10L, 4L), "to read first")
  assert_eq(gene$not_listed, data.frame(reason = "no_exact_place", variants = 37L), "not listed")
  assert_eq(gene$transcripts$canonical, c(TRUE, rep(FALSE, 5L)), "transcripts")
  assert_eq(gene$more, NA_character_, "no field is unknown")
  other <- hgvs_gene("SMN2", assembly = "GRCh37", client = cli)$in_other_genes
  assert_eq(other, list(variants = 1L, pathogenic = 0L, genes = "SMN1"), "in another gene")
  assert_eq(hgvs_gene("SURMIR", client = cli)$clinvar_names, "LOC131768270", "ClinVar's name")
  missing <- tryCatch(hgvs_gene("NOTAGENE", client = cli), hgvs_not_found_error = function(e) e$code)
  assert_eq(missing, "gene_not_found", "no such gene")
  two <- tryCatch(hgvs_gene(c("A", "B"), client = cli), hgvs_invalid_input_error = conditionMessage)
  assert_true(grepl("one symbol", two), "one gene at a time")
})

run_test("a_genes_list_that_breaks_off_says_how_far_it_got", function() {
  # One request at a time, so that the replies come in this order.
  cli <- hgvs_client(url = server_url, parallel = 1L)
  on.exit(close(cli), add = TRUE)
  control_enqueue(server_url, recorded_gene("ASMT", "GRCh38", "new release"))
  broken <- tryCatch(hgvs_gene_variants("ASMT", client = cli), hgvs_transport_error = identity)
  assert_eq(broken$code, "list_changed", "code")
  assert_true(grepl("Stopped after 100 of 109 variants of ASMT.", conditionMessage(broken), fixed = TRUE), "how far")
  assert_eq(broken$first_unfinished, 101L, "first unfinished")
  assert_types(broken$completed, gene_variant_types, "what came")
  assert_eq(nrow(broken$completed), 100L, "what came")
})

run_test("an_unknown_gene_reports_no_partial_list_in_gene_variants", function() {
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  missing <- tryCatch(hgvs_gene_variants("NOTAGENE", client = cli), hgvs_not_found_error = identity)
  assert_eq(missing$code, "gene_not_found", "code")
  assert_true(is.null(missing$completed), "no completed rows for an unknown gene")
  assert_true(is.null(missing$first_unfinished), "no first_unfinished for an unknown gene")
  assert_true(!("more" %in% names(missing)), "clean error has no more slot")
  assert_true(is.null(missing$more), "clean error more is NULL")
  parsed <- hgvs_parse("NC_000001.11:g.942934A>T", client = cli)
  assert_true(.row_names_info(parsed) < 0L, "clean data frame keeps compact automatic row names")
})

run_test("a_field_about_a_gene_that_is_new_is_kept", function() {
  cli <- hgvs_client(url = server_url, parallel = 1L)
  on.exit(close(cli), add = TRUE)
  control_enqueue(server_url, recorded_gene("CRLF2", "GRCh38", "new field"))
  gene <- hgvs_gene("CRLF2", client = cli)
  assert_eq(gene$more, '{"new_field":1,"tumor":{"new_field":1}}', "of the gene")
  assert_eq(unname(gene$releases[["future.source"]]), "new", "new release on gene")
  assert_eq(unname(gene$releases[["__proto__"]]), "2026", "__proto__ release on gene")
  variants <- hgvs_gene_variants("CRLF2", client = cli)
  assert_eq(variants$more, c('{"clinvar":{"new_field":1}}', rep(NA, 5L)), "of a variant")
  assert_true(all(grepl("future.source=new", variants$releases, fixed = TRUE)), "new release on gene variants")
  assert_true(all(grepl("__proto__=2026", variants$releases, fixed = TRUE)), "__proto__ release on gene variants")
})

run_test("invalid_hgvs_format_env_is_ignored", function() {
  prev <- Sys.getenv("HGVS_FORMAT", unset = NA_character_)
  Sys.setenv(HGVS_FORMAT = "xml")
  on.exit({
    if (is.na(prev)) Sys.unsetenv("HGVS_FORMAT") else Sys.setenv(HGVS_FORMAT = prev)
  }, add = TRUE)
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  res <- hgvs_parse("NC_000001.11:g.942934A>T", client = cli)
  assert_eq(res$input, "NC_000001.11:g.942934A>T", "HGVS_FORMAT ignored by R package")
})

run_test("oversized_batch_reply_advises_batch_size_not_cli_flag", function() {
  cli <- hgvs_client(url = server_url, batch_size = 2L, max_retries = 0L)
  on.exit(close(cli), add = TRUE)
  control_enqueue(server_url, '[{"status":200,"body":"{\\"results\\":[]}","pad_bytes":8389632}]')
  err <- tryCatch(hgvs_parse(c("one", "two"), client = cli), hgvs_limit_error = identity)
  assert_eq(err$code, "response_too_large", "code")
  msg <- conditionMessage(err)
  assert_true(grepl("Send fewer variants at once", msg, fixed = TRUE), paste("missing advice:", msg))
  assert_true(grepl("batch_size", msg, fixed = TRUE), paste("missing batch_size:", msg))
  assert_true(!grepl("--batch-size", msg, fixed = TRUE), paste("leaked --batch-size:", msg))
})

run_test("transport_cases_from_shared_table", function() {
  py_load <- paste(
    "import json, pathlib, sys, urllib.request",
    "root = pathlib.Path(sys.argv[1]) / 'conformance'",
    "table = json.loads((root / 'transport/cases.json').read_text())",
    "dead = json.loads(urllib.request.urlopen(sys.argv[2] + '/_control/dead_url').read())['url']",
    "print(table['input'] + '\\t' + dead)",
    "for c in table['cases']:",
    "    kind = c['kind']",
    "    spec = None",
    "    if kind == 'timeout': spec = {'status': 200, 'body': {}, 'stall': True}",
    "    elif kind == 'too_large': spec = {'status': 200, 'body': '{\"status\":\"ok\"}', 'pad_bytes': c['pad_bytes'], 'headers': {'X-Request-Id': c['request_id_sent']}}",
    "    elif kind == 'raw_http': spec = {'raw_http': c['raw_http']}",
    "    elif kind == 'redirect': spec = {'status': c['status_sent'], 'body': '', 'location_path': '/other', 'headers': {'X-Request-Id': c['request_id_sent']}}",
    "    elif kind == 'gzip': spec = {'status': 200, 'body': (root / c['fixture']).read_text(), 'gzip': True}",
    "    elif kind == 'gzip_too_large': spec = {'status': 200, 'body': '{\"status\":\"ok\"}', 'pad_bytes': c['pad_bytes'], 'gzip': True, 'headers': {'X-Request-Id': c['request_id_sent']}}",
    "    cols = [c['name'], kind, str(c.get('timeout_ms', 5000)), c.get('error') or '', c.get('code') or '', '' if c.get('status') is None else str(c['status']), c.get('request_id') or '', c.get('hgvs') or '', '' if spec is None else json.dumps([spec])]",
    "    print('\\t'.join(cols))",
    sep = "\n"
  )
  lines <- python_lines(py_load, repo_root, server_url)
  assert_true(is.null(attr(lines, "status")) && length(lines) >= 8L, "transport/cases.json must load all cases")
  head <- strsplit(lines[1L], "\t", fixed = TRUE)[[1L]]
  variant <- head[1L]
  dead_url <- head[2L]
  classes <- list(transport = "hgvs_transport_error", limit = "hgvs_limit_error")

  for (line in lines[-1L]) {
    f <- strsplit(line, "\t", fixed = TRUE)[[1L]]
    if (length(f) < 9L) f <- c(f, rep("", 9L - length(f)))
    name <- f[1L]; kind <- f[2L]; timeout_ms <- as.integer(f[3L])
    err_kind <- f[4L]; exp_code <- f[5L]
    exp_status <- if (nzchar(f[6L])) as.integer(f[6L]) else NULL
    exp_rid <- if (nzchar(f[7L])) f[7L] else NULL
    exp_hgvs <- f[8L]; enq <- f[9L]

    control_reset(server_url)
    if (nzchar(enq)) control_enqueue(server_url, enq)
    target <- if (kind == "no_connection") dead_url else server_url
    cli <- hgvs_client(url = target, max_retries = 0L, timeout_ms = timeout_ms)
    if (nzchar(exp_hgvs)) {
      res <- hgvs_parse(variant, client = cli)
      close(cli)
      assert_eq(nrow(res), 1L, paste(name, "nrow"))
      assert_eq(res$input, "NC_000001.11:g.942934A>T", paste(name, "input"))
      assert_eq(res$syntax, "hgvs.g", paste(name, "syntax"))
      assert_eq(res$hgvs, exp_hgvs, paste(name, "hgvs"))
      assert_eq(res$accession, "NC_000001.11", paste(name, "accession"))
      assert_eq(res$molecule, "genomic", paste(name, "molecule"))
      assert_eq(res$predicted, FALSE, paste(name, "predicted"))
      assert_eq(res$location[[1L]]$point$anchor$number, 942934, paste(name, "location"))
      assert_eq(res$edit[[1L]]$substitution, list(from = "A", to = "T"), paste(name, "edit"))
      assert_eq(res$error_code, NA_character_, paste(name, "error_code"))
    } else {
      err <- tryCatch({ hgvs_parse(variant, client = cli); NULL }, error = identity)
      close(cli)
      assert_eq(class(err)[1L:3L], c(classes[[err_kind]], "hgvs_error", "error"), paste(name, "class"))
      assert_eq(err$code, exp_code, paste(name, "code"))
      assert_eq(err$status, exp_status, paste(name, "status"))
      assert_eq(err$request_id, exp_rid, paste(name, "request_id"))
      if (kind %in% c("raw_http", "redirect")) {
        assert_eq(control_get_calls(server_url)$count, 1L, paste(name, "must not retry or follow"))
      }
    }
  }
})

run_test("print_format_str_and_errors_never_leak_key", function() {
  key <- "invented-key-for-this-test"
  pw <- "SecretPass7c3d"
  half_a <- "SecretP"
  half_b <- "Pass7c3d"
  cred_url <- sprintf("https://user:%s@example.com/api?token=%s#frag=%s", key, key, key)
  hostile_urls <- c(
    cred_url,
    sprintf("https://user:%s?rest@host", pw),
    sprintf("https://user:%s#rest@host", pw),
    sprintf("https://user:%s/%s@host", half_a, half_b),
    sprintf("https://user:%s", pw),
    sprintf("user:%s@host", pw),
    sprintf("https://example.com/%s@host", pw)
  )
  secrets <- c(key, pw, half_a, half_b, "user:")
  key_err <- tryCatch({ hgvs_client(api_key = key); NULL }, error = identity)
  assert_true(inherits(key_err, "hgvs_config_error"), "api_key error class")
  for (shown in c(
    conditionMessage(key_err),
    paste(capture.output(print(key_err)), collapse = "\n"),
    paste(capture.output(str(key_err)), collapse = "\n")
  )) {
    assert_true(!grepl(key, shown, fixed = TRUE), paste("key leaked:", shown))
  }
  for (bad_url in hostile_urls) {
    cfg <- tempfile(fileext = ".toml")
    writeLines(sprintf('url = "%s"', bad_url), cfg)
    on.exit(unlink(cfg), add = TRUE)
    for (err in list(
      tryCatch({ hgvs_client(url = bad_url); NULL }, error = identity),
      tryCatch({ hgvs_client(config = cfg); NULL }, error = identity)
    )) {
      assert_true(inherits(err, "hgvs_config_error"), paste("url error class:", bad_url))
      assert_eq(err$code, "invalid_url", paste("url error code:", bad_url))
      texts <- c(
        conditionMessage(err),
        paste(capture.output(print(err)), collapse = "\n"),
        paste(capture.output(str(err)), collapse = "\n")
      )
      for (shown in texts) {
        assert_true(!grepl(bad_url, shown, fixed = TRUE), paste("url echoed:", shown))
        for (secret in secrets) {
          assert_true(!grepl(secret, shown, fixed = TRUE), paste(secret, "leaked:", shown))
        }
      }
    }
  }
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  for (shown in c(
    paste(capture.output(print(cli)), collapse = "\n"),
    paste(capture.output(str(cli)), collapse = "\n")
  )) {
    for (secret in secrets) {
      assert_true(!grepl(secret, shown, fixed = TRUE), paste(secret, "leaked:", shown))
    }
  }
})

run_test("annotation_keeps_the_protein_reading_and_prints_its_note", function() {
  sample <- file.path(repo_root, "conformance/annotate/no-clinvar-match.json")
  reply <- paste(readLines(sample), collapse = "")
  name <- "NM_004333.6:c.1860+1G>A"
  input <- paste(name, "(p.?)")
  note <- "p.? wasn't compared."
  read <- sprintf(paste0('{"assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false,',
                         '"name":"%s","not_compared":["p.?"],"said":["%s"]}'), name, note)
  reply <- sub(name, input, reply, fixed = TRUE)
  reply <- sub("{", paste0('{"read_as":', read, ','), reply, fixed = TRUE)
  control_enqueue(server_url, sprintf('[{"body":%s}]', reply))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  found <- hgvs_annotate(input, client = cli)
  assert_eq(found$note, note, "the note")
  assert_eq(attr(found, "more"), paste0('{"read_as":', read, '}'), "the reading")
})

run_test("a_variant_address_ignores_saved_fields", function() {
  code <- paste(
    "import json, sys",
    "root = json.load(open(sys.argv[1] + '/conformance/summary/replies.json'))['answers']",
    "there = root[sys.argv[3]]['reply']",
    "there['input'] = 'GRCh38-7-140753336-A-T'",
    "for body in root[sys.argv[2]]['reply'], there:",
    "    print(json.dumps([{'body': body}]))",
    sep = "\n"
  )
  typed <- "NC_000007.13:g.140453136A>T"
  for (reply in python_lines(code, repo_root, typed, "NM_004333.6:c.1799T>A")) control_enqueue(server_url, reply)
  cli <- hgvs_client(url = server_url, fields = "clinvar")
  on.exit(close(cli), add = TRUE)
  from <- hgvs_annotate(typed, fields = c("summary", "names", "clinvar"), client = cli)
  there <- hgvs_open_line(from, 1, client = cli)
  assert_eq(there$summary[[1]]$about[1], "frequency", "opens frequency")
  assert_eq(there$names[[1]]$transcript, "NM_004333.6", "keeps names despite saved fields")
  assert_eq(there$clinvar[[1]]$variant_id, 13961, "keeps ClinVar")
})

run_test("combine_single_batch_and_refused_annotations", function() {
  code <- paste(
    "import json, sys",
    "root = json.load(open(sys.argv[1] + '/conformance/summary/replies.json'))",
    "one = root['answers'][sys.argv[2]]['reply']",
    "row = {k:v for k,v in one.items() if k not in ('assembly','releases','summary','nothing_found','not_held','canonical_set')}",
    "batch = {k:one[k] for k in ('assembly','canonical_set','releases')}",
    "bad = root['list']['results'][-1]",
    "for body in one, dict(batch, results=[row,row]), root['list'], dict(assembly='GRCh38', releases={}, results=[bad,bad]):",
    "    print(json.dumps([{'body': body}]))",
    sep = "\n"
  )
  typed <- "NM_004333.6:c.1799T>A"
  for (reply in python_lines(code, repo_root, typed)) control_enqueue(server_url, reply)
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  one <- hgvs_annotate(typed, client = cli)
  batch <- hgvs_annotate(rep(typed, 2), client = cli)
  combined <- rbind(one, batch, hgvs_annotate(NA_character_, client = cli))
  for (key in c("summary", "nothing_found", "not_held")) {
    assert_eq(combined[[key]], c(one[[key]], list(NULL, NULL, NULL)), key)
  }
  inputs <- c(typed, "NM_000492.4:c.1652G>A", "NC_000001.11:g.60000000A>G",
              "NC_000001.11:g.96500000G>T", "NC_012920.1:m.3243A>G", "NM_000448.3:c.987del", "no name")
  mixed <- hgvs_annotate(inputs, fields = "summary", client = cli)
  bad <- hgvs_annotate(rep("no name", 2), fields = "summary", client = cli)
  together <- rbind(mixed[1, ], bad)
  assert_eq(together$summary, c(one$summary, list(NULL, NULL)), "refusals have no findings")
  assert_eq(together$error_code, c(NA_character_, rep("unsupported_syntax", 2)), "keep refusals")
})

run_test("a_source_that_nobody_asked_for_adds_no_column", function() {
  code <- paste(
    "import json, sys",
    "root = json.load(open(sys.argv[1] + '/conformance/summary/replies.json'))",
    "one = root['answers'][sys.argv[2]]['reply']",
    "counts = root['opened']['frequency']",
    "one['gnomad'] = counts['gnomad']",
    "one['releases'].update(counts['releases'])",
    "print(json.dumps([{'body': one}]))",
    sep = "\n"
  )
  typed <- "NM_004333.6:c.1799T>A"
  control_enqueue(server_url, python_lines(code, repo_root, typed))
  cli <- hgvs_client(url = server_url)
  on.exit(close(cli), add = TRUE)
  one <- hgvs_annotate(typed, client = cli)
  assert_eq(one$summary[[1L]]$about[[1L]], "frequency", "the answer is read")
  assert_true(!any(startsWith(names(one), "gnomad_")), "no column for counts")
  refused <- hgvs_annotate(NA_character_, client = cli)
  assert_eq(names(one), names(refused), "the same columns as a refusal")
})

if (length(failures)) stop("Failed tests: ", paste(failures, collapse = ", "))
