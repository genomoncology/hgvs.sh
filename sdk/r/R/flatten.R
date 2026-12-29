# Turns a result with nested columns into a plain table that can be saved, joined and filtered.

# The columns of a `names` table. A result whose rows were all refused holds no table to copy them from.
.hgvs_name_columns <- c(
  transcript = "character", catalog = "character", gene = "character", strand = "character",
  canonical = "logical", label = "character", chosen_version = "character", hgvs_c = "character",
  protein_prediction = "character", hgvs_p = "character", protein_error_code = "character",
  protein_error_message = "character", protein_error_request_id = "character",
  location_region = "character", location_number = "integer", location_total = "integer",
  mane_ensembl = "character", consequence = "character", so_terms = "list",
  error_code = "character", error_message = "character", error_request_id = "character",
  error_details = "list", error_docs_url = "character",
  protein_error_details = "list", protein_error_docs_url = "character",
  note_code = "character", note_message = "character", gene_today = "character", from_splice_site = "double"
)

# Whole numbers arrive as doubles, and write.csv() would save 100000000 as 1e+08.
.hgvs_whole_columns <- c(
  "moved_by", "left_bound", "right_bound", "names_available",
  "gnomad_allele_count", "gnomad_allele_number", "gnomad_homozygotes", "gnomad_hemizygotes"
)

hgvs_flatten <- function(x, rows = c("variant", "transcript")) {
  rows <- match.arg(rows)
  if (!is.data.frame(x)) {
    .hgvs_stop_config(
      "invalid_input",
      "x must be the data frame that a function such as hgvs_annotate() returned."
    )
  }
  x <- as.data.frame(x)
  tables <- x[["names"]]
  if (rows == "transcript" && !is.list(tables)) {
    .hgvs_stop_config(
      "invalid_input",
      "rows = \"transcript\" needs a names column, from hgvs_transcripts() or from hgvs_annotate() with names."
    )
  }
  variant <- seq_len(nrow(x))
  if (rows == "transcript") {
    variant <- rep(variant, .hgvs_row_counts(tables))
  }
  columns <- list()
  for (i in seq_along(x)) {
    name <- names(x)[[i]]
    added <- if (name == "names" && is.list(x[[i]])) {
      .hgvs_flatten_names(x[[i]], rows)
    } else if (name == "note" && rows == "transcript") {
      list(note = .hgvs_flatten_notes(x[[i]], tables))
    } else {
      lapply(.hgvs_flatten_column(name, x[[i]]), `[`, variant)
    }
    columns <- c(columns, added)
  }
  clash <- names(columns)[duplicated(names(columns))]
  if (length(clash) > 0L) {
    .hgvs_stop_config(
      "invalid_input",
      sprintf("The table would have two columns named %s. Rename the one you added to x.", clash[[1L]])
    )
  }
  .hgvs_table(columns, length(variant))
}

.hgvs_table <- function(columns, n) {
  structure(columns, class = "data.frame", row.names = .set_row_names(n))
}

# A variant without transcripts still gets one row.
.hgvs_row_counts <- function(tables) {
  pmax(vapply(tables, NROW, 1L), 1L)
}

# Returns the plain columns that replace one column, as a named list.
.hgvs_flatten_column <- function(name, value, separator = "|") {
  one <- function(column) structure(list(column), names = name)
  if (!is.list(value)) {
    return(one(if (name %in% .hgvs_whole_columns) .hgvs_whole(value) else value))
  }
  switch(name,
    location = ,
    edit = ,
    error_details = ,
    protein_error_details = one(.hgvs_text(value, .hgvs_json)),
    releases = one(.hgvs_text(value, function(cell) .hgvs_join(paste0(names(cell), "=", cell)))),
    sources = ,
    fields = ,
    catalogs = ,
    genes_without_canonical = ,
    gnomad_warnings = ,
    so_terms = one(.hgvs_text(value, .hgvs_join, separator)),
    answer = list(
      answer_address = .hgvs_text(value, `[[`, "address"),
      answer_because = .hgvs_text(value, `[[`, "because")
    ),
    allele_key = list(
      allele_key_chrom = .hgvs_text(value, `[[`, "chrom"),
      allele_key_pos = .hgvs_whole(
        vapply(value, function(cell) if (is.null(cell)) NA_real_ else cell$pos, 1)
      ),
      allele_key_ref = .hgvs_text(value, `[[`, "ref"),
      allele_key_alt = .hgvs_text(value, `[[`, "alt")
    ),
    issues = list(
      issues_code = .hgvs_text(value, function(cell) .hgvs_join(cell$code)),
      issues_message = .hgvs_text(value, function(cell) .hgvs_join(cell$message))
    ),
    summary = ,
    nothing_found = ,
    not_held = one(.hgvs_text(value, function(cell) {
      lines <- vapply(seq_len(nrow(cell)), function(i) {
        said <- c(cell$finding[[i]], cell$warnings[[i]], cell$rest[i], cell$source[i])
        paste0(cell$about[[i]], ": ", paste(said[!is.na(said)], collapse = "; "))
      }, "")
      paste(lines, collapse = "|")
    })),
    clinvar = list(
      clinvar_variant_id = .hgvs_text(value, function(cell) .hgvs_join(cell$variant_id)),
      clinvar_classifications = .hgvs_text(value, .hgvs_join_entries, function(entry) {
        paste0(entry$kind, ":", .hgvs_blank(entry$text))
      }),
      clinvar_review_status = .hgvs_text(value, .hgvs_join_entries, function(entry) {
        entry$review_status
      }),
      clinvar_statements = .hgvs_text(value, .hgvs_join_entries, function(entry) {
        # A result that an older version of this package saved has no such column.
        if (is.null(entry$about)) rep(NA_character_, NROW(entry)) else entry$about
      })
    ),
    gnomad_highest = ,
    gnomad_groups = one(.hgvs_text(value, function(cell) {
      share <- vapply(cell$frequency, function(share) if (is.na(share)) "" else .hgvs_json(share), "")
      paste(paste0(cell$group, ":", share, recycle0 = TRUE), collapse = "|")
    })),
    .hgvs_stop_config(
      "invalid_input",
      sprintf("Column %s is a list that this package did not make. Remove it from x first.", name)
    )
  )
}

# The note of each transcript, where the package wrote one, or that of the variant.
.hgvs_flatten_notes <- function(notes, tables) {
  counts <- .hgvs_row_counts(tables)
  own <- lapply(seq_along(tables), function(i) {
    of_rows <- attr(tables[[i]], "notes")
    if (length(of_rows) == counts[[i]]) of_rows else rep(notes[[i]], counts[[i]])
  })
  c(character(0), unlist(own, use.names = FALSE))
}

.hgvs_flatten_names <- function(tables, rows) {
  counts <- .hgvs_row_counts(tables)
  stacked <- lapply(names(.hgvs_name_columns), function(name) {
    type <- .hgvs_name_columns[[name]]
    none <- vector(type, 1L)
    if (type != "list") {
      is.na(none) <- 1L
    }
    cells <- lapply(tables, function(table) {
      cell <- .subset2(table, name)
      if (length(cell) == 0L) rep(none, max(NROW(table), 1L)) else cell
    })
    c(vector(type, 0L), unlist(cells, recursive = FALSE, use.names = FALSE))
  })
  names(stacked) <- names(.hgvs_name_columns)
  # `|` separates the transcripts of one variant, so `&` separates the terms of one transcript.
  separator <- if (rows == "variant") "&" else "|"
  flat <- list()
  for (name in names(stacked)) {
    flat <- c(flat, .hgvs_flatten_column(name, stacked[[name]], separator))
  }
  # The result has its own error columns, for a variant that was refused.
  own <- startsWith(names(flat), "error_")
  names(flat)[own] <- paste0("name_", names(flat)[own])
  if (rows == "transcript") {
    return(flat)
  }
  # Start with one cell per variant. Only split and join rows that share a variant.
  first <- cumsum(counts) - counts + 1L
  several <- counts > 1L
  joined <- rep(several, counts)
  variant <- factor(rep(which(several), counts[several]))
  lapply(flat, function(column) {
    out <- column[first]
    if (is.double(out)) out <- ifelse(is.na(out), NA_character_, sprintf("%.0f", out))
    out <- as.character(out)
    if (length(variant)) {
      out[several] <- vapply(split(column[joined], variant), .hgvs_join, "", USE.NAMES = FALSE)
    }
    out
  })
}

# One text for each cell. A cell that the service left out stays NA.
.hgvs_text <- function(cells, write, ...) {
  vapply(cells, function(cell) {
    if (is.null(cell)) NA_character_ else write(cell, ...)
  }, "", USE.NAMES = FALSE)
}

.hgvs_blank <- function(value) {
  ifelse(is.na(value), "", as.character(value))
}

# Joins several values into one text, with an empty slot for a missing one. All missing is NA.
.hgvs_join <- function(value, separator = "|") {
  if (length(value) > 0L && all(is.na(value))) {
    return(NA_character_)
  }
  if (is.double(value)) {
    value <- ifelse(is.na(value), NA, sprintf("%.0f", value))
  }
  paste(.hgvs_blank(value), collapse = separator)
}

# One slot for each ClinVar record, with `&` between the entries of one record.
.hgvs_join_entries <- function(records, write) {
  .hgvs_join(.hgvs_text(records$classifications, function(entry) .hgvs_join(write(entry), "&")))
}

.hgvs_whole <- function(value) {
  if (all(is.na(value) | abs(value) <= .Machine$integer.max)) as.integer(value) else value
}

.hgvs_json <- function(value) {
  if (is.null(value)) {
    return("null")
  }
  if (is.list(value)) {
    parts <- vapply(value, .hgvs_json, "", USE.NAMES = FALSE)
    if (is.null(names(value))) {
      return(paste0("[", paste(parts, collapse = ","), "]"))
    }
    keys <- vapply(names(value), .hgvs_json, "", USE.NAMES = FALSE)
    return(paste0("{", paste(paste0(keys, ":", parts, recycle0 = TRUE), collapse = ","), "}"))
  }
  if (is.logical(value)) {
    return(if (value) "true" else "false")
  }
  if (is.numeric(value)) {
    if (value == round(value) && abs(value) < 2^53) {
      return(sprintf("%.0f", value))
    }
    short <- sprintf("%.15g", value)
    return(if (as.numeric(short) == value) short else sprintf("%.17g", value))
  }
  .hgvs_json_string(value)
}

.hgvs_json_string <- function(value) {
  value <- gsub("\\", "\\\\", value, fixed = TRUE)
  value <- gsub("\"", "\\\"", value, fixed = TRUE)
  if (grepl("[[:cntrl:]]", value)) {
    for (code in 1:31) {
      value <- gsub(intToUtf8(code), sprintf("\\u%04x", code), value, fixed = TRUE)
    }
  }
  paste0("\"", value, "\"")
}
