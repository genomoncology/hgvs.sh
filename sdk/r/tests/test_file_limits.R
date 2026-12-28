library(hgvssh, lib.loc = Sys.getenv("HGVS_INSTALL_LIB"))
files <- file.path(Sys.getenv("HGVS_REPO_ROOT"), "conformance/files")
vcf <- function(pos, reads = 1) {
  path <- tempfile(fileext = ".vcf")
  writeLines(c("##fileformat=VCFv4.2", "##reference=GRCh38",
               "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1",
               paste0("7\t", pos, "\t.\tA\tT\t.\t.\t.\tGT:AD\t0/1:10,", reads)), path)
  path
}
refuse <- function(expr, value, row = NULL) {
  e <- tryCatch(expr, hgvs_error = identity)
  code <- if (value %in% c("row", "header_row")) "invalid_config" else "limit_exceeded"
  stopifnot(inherits(e, "hgvs_error"), identical(e$code, code),
            grepl(value, conditionMessage(e), fixed = TRUE),
            identical(e$first_unfinished, row))
}

# Even integers just above 2^53 are exact. Adjacent odd integers round in either direction.
for (pos in c("9007199254740993", "9007199254740995", "18446744073709551615", "9007199254740994")) {
  v <- hgvs_open_vcf(vcf(pos), lookup = FALSE)
  hgvs_vcf_set_note(v, 1, "T", "Check")
  out <- tempfile(fileext = ".vcf")
  hgvs_vcf_save(v, out)
  close(v)
  v <- hgvs_open_vcf(out, lookup = FALSE)
  if (pos == "9007199254740994") {
    stopifnot(identical(sprintf("%.0f", hgvs_vcf_notes(v)[[1]]$position), pos))
  } else refuse(hgvs_vcf_notes(v), pos)
  close(v)
}

# Finish the readable prefix, even when the offending record is the first one.
large <- "2147483648"
for (prefix in list("91", NULL, c("91", "2147483647"))) {
  s <- hgvs_stream_vcf(vcf(c(prefix, large, "92")), lookup = FALSE)
  if (length(prefix)) stopifnot(identical(hgvs_next_batch(s)$pos, as.integer(prefix)))
  refuse(hgvs_next_batch(s), large, length(prefix) + 1L)
  stopifnot(is.null(hgvs_next_batch(s)))
  close(s)
}

v <- hgvs_open_vcf(vcf(large, large), lookup = FALSE)
for (field in c("position", "alt_reads")) refuse(hgvs_vcf_rows(v, columns = field), large)
stopifnot(identical(hgvs_vcf_rows(v, columns = "alt")$alt, "T"))
close(v)

# Dates, factors and matrices have numeric storage, but are not row numbers.
v <- hgvs_open_vcf(vcf(91), lookup = FALSE)
path <- file.path(files, "variants.csv")
t <- hgvs_open_table(path, lookup = FALSE)
for (bad in list(as.Date("1970-01-02"), factor("first"), matrix(1), TRUE, "1", 1.5)) {
  refuse(hgvs_vcf_set_note(v, bad, "T", "wrong"), "row")
  refuse(hgvs_open_table(path, header_row = bad, lookup = FALSE), "header_row")
  refuse(hgvs_table_correct(t, bad, "KRAS c.35G>A"), "row")
  refuse(hgvs_table_restore(t, bad), "row")
}
stopifnot(!length(hgvs_vcf_notes(v)), identical(hgvs_table_plan(t)$toSend$names, list("KRAS c.34G>A")))
close(t)

df <- hgvs_vcf_rows(v, columns = c("pass", "filter"))
stopifnot(identical(df$pass, NA), identical(df$filter, NA_character_),
          identical(df$pass_state, "missing"), identical(df$filter_state, "missing"))
close(v)
help <- paste(as.character(tools::Rd_db("hgvssh", lib.loc = Sys.getenv("HGVS_INSTALL_LIB"))[["hgvs_vcf_columns.Rd"]]), collapse = "")
stopifnot(grepl("FILTER is PASS. Missing when it is a dot", help, fixed = TRUE),
          grepl("such as PASS. Missing when it is a dot", help, fixed = TRUE))
