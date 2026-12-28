# Keep the worker private and give aliases a single lifetime.
.hgvs_process <- function() {
  pid <- Sys.getpid()
  if (is.null(.hgvs_session$file_pid)) .hgvs_session$file_pid <- pid
  if (pid != .hgvs_session$file_pid)
    .hgvs_stop_config("invalid_file", "Cannot use file workers after fork. Use a fresh R process.")
  pid
}

.hgvs_pointer <- function(file) {
  if (!inherits(file, "hgvs_file") || !is.environment(file) || !identical(file$self, file))
    .hgvs_stop_config("invalid_file", "Cannot copy a file handle. Open a separate reader.")
  if (.Call(hgvssh_is_null_extptr, file$ptr))
    .hgvs_stop_config("invalid_file", "The file was restored from a saved workspace. Reopen it.")
  if (file$pid != .hgvs_process())
    .hgvs_stop_config("invalid_file", "Reopen the file in this process.")
  file$ptr
}

.hgvs_file <- function(file, op = NULL, ...) {
  ptr <- .hgvs_pointer(file)
  on.exit(.Call(hgvssh_file_call, ptr, "cancel", list()))
  if (!is.null(op)) {
    res <- .Call(hgvssh_file_call, ptr, op, list(...))
    if (!is.null(res)) stop(.hgvs_make_condition(res$error))
  }
  repeat {
    # R may unwind only between native calls, with no live Rust frames.
    .Call(hgvssh_check_interrupt)
    res <- .Call(hgvssh_file_call, ptr, "poll", list())
    if (!is.null(res)) break
  }
  on.exit()
  .hgvs_await_and_finish(res)
}

.hgvs_open <- function(kind, path, client, lookup, ...) {
  file <- new.env(parent = emptyenv())
  file$pid <- .hgvs_process()
  if (!identical(lookup, TRUE) && !identical(lookup, FALSE))
    .hgvs_stop_config("invalid_config", "lookup must be TRUE or FALSE.")
  ptr <- if (lookup) .hgvs_check_client_ptr(.hgvs_resolve_client(client))
  opts <- list(kind = kind, path = path, ...)
  file$ptr <- .hgvs_await_and_finish(.Call(hgvssh_file_open, opts, ptr))
  file$self <- file
  class(file) <- c(kind, "hgvs_file")
  lockEnvironment(file, bindings = TRUE)
  .hgvs_file(file)
  reg.finalizer(file, .hgvs_finalize, onexit = TRUE)
  file
}

.hgvs_finalize <- function(file) {
  if (file$pid == Sys.getpid() && !.Call(hgvssh_is_null_extptr, file$ptr))
    close.hgvs_file(file)
}

close.hgvs_file <- function(con, ...) {
  unsaved <- .Call(hgvssh_file_call, .hgvs_pointer(con), "close", list())
  if (isTRUE(unsaved)) {
    # A warning promoted to an error must never replace an error being unwound.
    tryCatch(warning("Closing a VCF with unsaved notes.", call. = FALSE),
             error = function(e) message(conditionMessage(e)))
  }
  invisible(NULL)
}

print.hgvs_file <- function(x, ...) {
  cat("<", class(x)[1L], ">\n", sep = "")
  invisible(x)
}

hgvs_open_vcf <- function(path, client = NULL, lookup = TRUE, ped = NULL, sample = NULL,
                          assembly = NULL, transcripts = NULL, child = NULL, father = NULL,
                          mother = NULL, sex = NULL, tumor = NULL, normal = NULL) {
  .hgvs_open("hgvs_vcf", path, client, lookup, ped = ped, sample = sample,
             assembly = assembly, transcripts = transcripts, child = child, father = father,
             mother = mother, sex = sex, tumor = tumor, normal = normal)
}

hgvs_vcf_count <- function(vcf, filter = NULL) .hgvs_file(vcf, "count", filter = filter)

hgvs_vcf_rows <- function(vcf, filter = NULL, columns = NULL, order = NULL) {
  .hgvs_file(vcf, "rows", filter = filter, columns = columns, order = order)
}

hgvs_stream_vcf <- function(path, client = NULL, lookup = TRUE, filter = NULL, assembly = NULL) {
  .hgvs_open("hgvs_stream", path, client, lookup, filter = filter, assembly = assembly)
}

hgvs_next_batch <- function(stream) .hgvs_file(stream, "next")
hgvs_vcf_save <- function(vcf, path) invisible(.hgvs_file(vcf, "save", path = path))
hgvs_vcf_choices <- function(vcf, field) .hgvs_file(vcf, "choices", field = field)
hgvs_vcf_progress <- function(vcf) .hgvs_file(vcf, "progress")
hgvs_vcf_unreadable <- function(vcf) .hgvs_file(vcf, "unreadable")
hgvs_vcf_notes <- function(vcf) .hgvs_file(vcf, "notes")
hgvs_vcf_note_counts <- function(vcf) .hgvs_file(vcf, "note_counts")
hgvs_vcf_set_note <- function(vcf, row, alt, note) {
  invisible(.hgvs_file(vcf, "set_note", row = row, alt = alt, note = note))
}
hgvs_family_counts <- function(vcf, within = NULL) {
  .hgvs_file(vcf, "diagram", kind = "family", within = within)
}
hgvs_tumor_normal_counts <- function(vcf, within = NULL) {
  .hgvs_file(vcf, "diagram", kind = "tumor_normal", within = within)
}
hgvs_share_bars <- function(vcf, within = NULL, who = NULL) {
  .hgvs_file(vcf, "diagram", kind = "shares", within = within, who = who)
}
hgvs_effect_bars <- function(vcf, within = NULL, who = NULL) {
  .hgvs_file(vcf, "diagram", kind = "effects", within = within, who = who)
}

hgvs_open_table <- function(path, client = NULL, lookup = TRUE, sheet = NULL, assembly = NULL,
                            on = NULL, header_row = NULL, gene_column = NULL,
                            transcript_column = NULL, dna_column = NULL, protein_column = NULL,
                            class_column = NULL) {
  if (is.numeric(sheet)) sheet <- as.character(sheet)
  .hgvs_open("hgvs_table", path, client, lookup, sheet = sheet, assembly = assembly, on = on,
             header_row = header_row, gene = gene_column, transcript = transcript_column,
             dna = dna_column, protein = protein_column, class = class_column)
}

hgvs_table_plan <- function(table) .hgvs_file(table, "plan")
hgvs_table_annotate <- function(table) invisible(.hgvs_file(table, "annotate"))
hgvs_table_save <- function(table, path) invisible(.hgvs_file(table, "table_save", path = path))
hgvs_table_correct <- function(table, row, text) .hgvs_file(table, "correct", row = row, text = text)
hgvs_table_restore <- function(table, row) .hgvs_file(table, "restore", row = row)
hgvs_table_reasons <- function(table) .hgvs_file(table, "reasons")
hgvs_table_differences <- function(table) .hgvs_file(table, "differences")
hgvs_table_summary <- function(table) .hgvs_file(table, "summary")
hgvs_table_rows <- function(table) {
  pages <- list()
  from <- 0
  repeat {
    page <- .hgvs_file(table, "page", from = from)
    if (!length(page)) break
    pages[[length(pages) + 1L]] <- page
    from <- from + length(page)
  }
  if (length(pages)) do.call(c, pages) else list()
}
