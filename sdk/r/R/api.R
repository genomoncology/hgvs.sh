# Public API for the hgvs.sh operations. All but those about a gene and the service take a column.

.hgvs_check_variants <- function(variants) {
  if (is.character(variants)) {
    return(variants)
  }
  if (is.logical(variants) && all(is.na(variants))) {
    # Allow bare NA or c(NA, NA) to be treated as character NA entries.
    return(as.character(variants))
  }
  .hgvs_stop_config("invalid_input", "variants must be a character vector.")
}

# Say which of the variants each row answers, so that a person can put it beside their own table.
# A search says it itself, because one name can have several rows.
.hgvs_number_rows <- function(table) {
  if (!is.data.frame(table) || "row" %in% names(table)) {
    return(table)
  }
  numbered <- .hgvs_table(c(list(row = seq_len(nrow(table))), as.list(table)), nrow(table))
  attr(numbered, "more") <- attr(table, "more", exact = TRUE)
  numbered
}

hgvs_info <- function(client = NULL) {
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  res <- .Call(savvy_hgvs_native_info__impl, ptr)
  .hgvs_await_and_finish(res)
}

hgvs_parse <- function(variants, client = NULL) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  res <- .Call(savvy_hgvs_native_parse__impl, ptr, variants)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_validate <- function(variants, assembly = NULL, check_ref = TRUE, client = NULL) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(assembly = assembly, check_ref = check_ref)
  res <- .Call(savvy_hgvs_native_validate__impl, ptr, variants, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_normalize <- function(variants, assembly = NULL, shift = "3prime", client = NULL) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(assembly = assembly, shift = shift)
  res <- .Call(savvy_hgvs_native_normalize__impl, ptr, variants, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_search <- function(variants, assembly = NULL, client = NULL) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(assembly = assembly)
  res <- .Call(savvy_hgvs_native_search__impl, ptr, variants, opts)
  .hgvs_await_and_finish(res)
}

.hgvs_check_gene <- function(gene) {
  if (is.character(gene) && length(gene) == 1L && !is.na(gene)) {
    return(gene)
  }
  .hgvs_stop_config("invalid_input", "gene must be one symbol, such as \"BRCA1\".")
}

hgvs_gene <- function(gene, assembly = NULL, client = NULL) {
  gene <- .hgvs_check_gene(gene)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  res <- .Call(savvy_hgvs_native_gene__impl, ptr, gene, list(assembly = assembly))
  .hgvs_await_and_finish(res)
}

hgvs_gene_variants <- function(gene, assembly = NULL, client = NULL) {
  gene <- .hgvs_check_gene(gene)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  res <- .Call(savvy_hgvs_native_gene_variants__impl, ptr, gene, list(assembly = assembly))
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_transcripts <- function(variants, assembly = NULL, client = NULL) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(assembly = assembly)
  res <- .Call(savvy_hgvs_native_transcripts__impl, ptr, variants, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_g_to_c <- function(
  variants,
  transcript = NULL,
  assembly = NULL,
  normalize = TRUE,
  client = NULL
) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(
    transcript = transcript,
    assembly = assembly,
    normalize = normalize
  )
  res <- .Call(savvy_hgvs_native_g_to_c__impl, ptr, variants, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_c_to_g <- function(variants, assembly = NULL, in_par = NULL, normalize = TRUE, client = NULL) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(assembly = assembly, in_par = in_par, normalize = normalize)
  res <- .Call(savvy_hgvs_native_c_to_g__impl, ptr, variants, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_c_to_p <- function(
  variants,
  assembly = NULL,
  three_letter = TRUE,
  predicted = TRUE,
  client = NULL
) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(assembly = assembly, three_letter = three_letter, predicted = predicted)
  res <- .Call(savvy_hgvs_native_c_to_p__impl, ptr, variants, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_annotate <- function(
  variants,
  assembly = NULL,
  transcripts = NULL,
  fields = NULL,
  client = NULL
) {
  variants <- .hgvs_check_variants(variants)
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(assembly = assembly, transcripts = transcripts, fields = fields)
  res <- .Call(savvy_hgvs_native_annotate__impl, ptr, variants, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

hgvs_open_line <- function(answer, line, client = NULL) {
  summary <- if (is.data.frame(answer) && nrow(answer) == 1L) answer[["summary"]][[1L]]
  if (is.null(summary)) {
    .hgvs_stop_config("invalid_input", "answer must be one row of hgvs_annotate() with a summary.")
  }
  if (!is.numeric(line) || length(line) != 1L || !(line %in% seq_len(nrow(summary)))) {
    .hgvs_stop_config("invalid_input", "line must be the number of a row in answer$summary[[1]].")
  }
  ptr <- .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- c(list(variant = answer$input, assembly = answer$assembly), summary$open[[line]])
  res <- .Call(savvy_hgvs_native_open_line__impl, ptr, opts)
  .hgvs_number_rows(.hgvs_await_and_finish(res))
}

.hgvs_pick_canonical <- function(tbl) {
  if (!is.data.frame(tbl) || !("canonical" %in% names(tbl))) {
    return(NULL)
  }
  idx <- which(tbl$canonical %in% TRUE)
  if (length(idx) != 1L) {
    return(NULL)
  }
  out <- tbl[idx, , drop = FALSE]
  rownames(out) <- NULL
  out
}

hgvs_canonical <- function(x) {
  if (!is.data.frame(x)) {
    return(NULL)
  }
  if ("canonical" %in% names(x) && !("names" %in% names(x))) {
    return(.hgvs_pick_canonical(x))
  }
  if (!("names" %in% names(x))) {
    return(NULL)
  }
  if (nrow(x) == 1L) {
    return(.hgvs_pick_canonical(x$names[[1L]]))
  }
  lapply(x$names, .hgvs_pick_canonical)
}
