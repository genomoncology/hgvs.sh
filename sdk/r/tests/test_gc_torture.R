# GC-safety tests: exercise hgvs_client() and all operations under gctorture(TRUE)
# and compare every result with identical() against a normal run.

server_url <- Sys.getenv("HGVS_TEST_URL", unset = "")
install_lib <- Sys.getenv("HGVS_INSTALL_LIB", unset = "")
python_bin <- Sys.getenv("HGVS_PYTHON", unset = "python3")

if (!nzchar(server_url)) {
  stop("HGVS_TEST_URL must be set by run_tests.py")
}

.libPaths(c(install_lib, .libPaths()))
suppressPackageStartupMessages(library(hgvssh, lib.loc = install_lib))

control_post <- function(base_url, path, json_body = "{}") {
  url <- paste0(base_url, path)
  py_code <- paste(
    "import sys, urllib.request;",
    "req = urllib.request.Request(sys.argv[1], data=sys.argv[2].encode(), method='POST', headers={'Content-Type': 'application/json'});",
    "print(urllib.request.urlopen(req).read().decode())"
  )
  out <- system2(
    python_bin,
    c("-c", shQuote(py_code), shQuote(url), shQuote(json_body)),
    stdout = TRUE
  )
  paste(out, collapse = "\n")
}

control_reset <- function(base_url) {
  invisible(control_post(base_url, "/_control/reset"))
}

control_enqueue <- function(base_url, json_body) {
  invisible(control_post(base_url, "/_control/enqueue", json_body))
}

with_gctorture <- function(fn) {
  gctorture(TRUE)
  on.exit(gctorture(FALSE), add = TRUE)
  fn()
}

assert_identical <- function(actual, expected, label) {
  if (!identical(actual, expected)) {
    stop(
      sprintf(
        "FAIL (%s): gctorture(TRUE) result differed from baseline\n  actual:   %s\n  expected: %s",
        label,
        paste(deparse(actual), collapse = " "),
        paste(deparse(expected), collapse = " ")
      ),
      call. = FALSE
    )
  }
}

t0 <- proc.time()[["elapsed"]]
control_reset(server_url)

# Create one client normally and one under gctorture(TRUE); verify the GC-created client works.
cli_base <- hgvs_client(url = server_url, assembly = "GRCh38", batch_size = 25L, max_retries = 0L)
cli_gc <- with_gctorture(function() {
  hgvs_client(url = server_url, assembly = "GRCh38", batch_size = 25L, max_retries = 0L)
})
assert_identical(class(cli_gc), class(cli_base), "hgvs_client")
cli_chunk <- hgvs_client(url = server_url, assembly = "GRCh38", batch_size = 2L, parallel = 1L, max_retries = 0L)
on.exit({
  close(cli_base)
  close(cli_gc)
  close(cli_chunk)
}, add = TRUE)

enqueue_failed_chunk <- function() {
  chunk1 <- paste0(
    '{"assembly":"GRCh38","releases":{"clinvar":"synthetic"},"results":[',
    '{"status":"ok","input":"v1","hgvs_g":"NC_000001.11:g.1A>G","clinvar":{"records":[{"variant_id":101}]}},',
    '{"status":"error","input":"v2","error":{"code":"invalid_input","message":"Bad input v2"}}',
    ']}'
  )
  chunk2 <- '{"error":{"code":"service_unavailable","message":"Backend down","details":{"retry":true}}}'
  control_enqueue(
    server_url,
    sprintf(
      '[{"status":200,"body":%s},{"status":503,"headers":{"X-Request-Id":"req-gc-chunk2"},"body":%s}]',
      chunk1,
      chunk2
    )
  )
}

enqueue_slow_parse <- function() {
  body <- paste0(
    '{"status":"ok","input":"NC_000001.11:g.942934A>T","syntax":"hgvs.g",',
    '"hgvs":"NC_000001.11:g.942934A>T","accession":"NC_000001.11","molecule":"g",',
    '"location":{"kind":"point","pos":942934},"edit":{"kind":"sub","ref":"A","alt":"T"},"predicted":false}'
  )
  control_enqueue(server_url, sprintf('[{"status":200,"delay_ms":80,"body":%s}]', body))
}

cases <- list(
  hgvs_info = list(
    setup = NULL,
    run = function(c) hgvs_info(client = c)
  ),
  hgvs_parse_single = list(
    setup = NULL,
    run = function(c) hgvs_parse("NC_000001.11:g.942934A>T", client = c)
  ),
  hgvs_validate_single = list(
    setup = NULL,
    run = function(c) hgvs_validate("NC_000001.11:g.942934A>T", check_ref = TRUE, client = c)
  ),
  hgvs_normalize_single = list(
    setup = NULL,
    run = function(c) hgvs_normalize("NC_000001.11:g.12722688_12722689delTT", shift = "3prime", client = c)
  ),
  hgvs_search_candidates = list(
    setup = NULL,
    run = function(c) hgvs_search("KRAS G12X", client = c)
  ),
  hgvs_gene_totals = list(
    setup = NULL,
    run = function(c) hgvs_gene("H3-3A", client = c)
  ),
  hgvs_gene_variants_small = list(
    setup = NULL,
    run = function(c) hgvs_gene_variants("CRLF2", client = c)
  ),
  hgvs_transcripts_nested = list(
    setup = NULL,
    run = function(c) hgvs_transcripts("NC_000001.11:g.2000000C>T", client = c)
  ),
  hgvs_g_to_c_single = list(
    setup = NULL,
    run = function(c) hgvs_g_to_c("NC_000007.14:g.140753336A>T", transcript = "NM_004333.6", client = c)
  ),
  hgvs_c_to_g_single = list(
    setup = NULL,
    run = function(c) hgvs_c_to_g("NM_004333.6:c.1799T>A", client = c)
  ),
  hgvs_c_to_p_single = list(
    setup = NULL,
    run = function(c) hgvs_c_to_p("NM_004333.6:c.1799T>A", client = c)
  ),
  hgvs_annotate_clinvar_records = list(
    setup = NULL,
    run = function(c) {
      hgvs_annotate(
        "NM_999999999.1:c.4G>A",
        transcripts = "canonical",
        fields = c("names", "clinvar"),
        client = c
      )
    }
  ),
  batch_refused_and_na = list(
    setup = NULL,
    run = function(c) {
      hgvs_parse(c("NC_000001.11:g.942934A>T", NA_character_, "not-hgvs"), client = c)
    }
  ),
  failed_later_chunk_completed = list(
    setup = function() {
      control_reset(server_url)
      enqueue_failed_chunk()
    },
    run = function(c) {
      tryCatch(
        hgvs_annotate(c("v1", "v2", "v3"), fields = "clinvar.records.variant_id", client = cli_chunk),
        error = function(e) e
      )
    }
  ),
  file_frames = list(
    setup = NULL,
    run = function(c) {
      path <- file.path(Sys.getenv("HGVS_REPO_ROOT"), "conformance/files/states.vcf")
      v <- hgvs_open_vcf(path, lookup = FALSE)
      s <- hgvs_stream_vcf(path, lookup = FALSE)
      on.exit({close(s); close(v)})
      list(hgvs_vcf_rows(v, columns = c("position", "chromosome", "pass", "quality")),
           hgvs_next_batch(s), hgvs_vcf_unreadable(v))
    }
  ),
  slow_lookup_over_50ms = list(
    setup = function() {
      control_reset(server_url)
      enqueue_slow_parse()
    },
    run = function(c) hgvs_parse("NC_000001.11:g.942934A>T", client = c)
  )
)

args <- commandArgs(trailingOnly = TRUE)
selected <- if (length(args) > 0L) args else names(cases)
unknown <- setdiff(selected, names(cases))
if (length(unknown) > 0L) {
  stop(paste("Unknown GC torture case(s):", paste(unknown, collapse = ", ")))
}

for (nm in selected) {
  spec <- cases[[nm]]
  tc <- proc.time()[["elapsed"]]
  cat(sprintf("GC_TEST %s ... ", nm))
  if (!is.null(spec$setup)) spec$setup()
  expected <- spec$run(cli_base)
  if (!is.null(spec$setup)) spec$setup()
  actual <- with_gctorture(function() spec$run(cli_gc))
  assert_identical(actual, expected, nm)
  cat(sprintf("ok (%.2f s)\n", proc.time()[["elapsed"]] - tc))
}
elapsed <- proc.time()[["elapsed"]] - t0
cat(sprintf("ALL GC TORTURE TESTS PASSED (%.2f s)\n", elapsed))
