# The installed package and base R only. The runner translates JSON to R lists.
library(hgvssh, lib.loc = Sys.getenv("HGVS_INSTALL_LIB"))
source("questions.R")
files <- file.path(Sys.getenv("HGVS_REPO_ROOT"), "conformance/files")
Sys.setenv(HGVS_URL = Sys.getenv("HGVS_TEST_URL"), HGVS_MAX_RETRIES = "0")
error <- function(expr, code) {
  e <- tryCatch(expr, hgvs_error = identity)
  stopifnot(inherits(e, "hgvs_error"), identical(e$code, code))
  invisible(e)
}

gzip_file <- function(lines) {
  path <- tempfile(fileext = ".vcf.gz")
  con <- gzfile(path, "wt")
  on.exit(close(con))
  writeLines(lines, con)
  path
}

server <- Sys.getenv("HGVS_TEST_URL")
control <- function(name, host = server) readLines(paste0(host, "/_control/files/", name))
service <- function(name, transcripts = NULL) {
  if (!is.null(transcripts)) name <- paste0(name, "?", transcripts)
  stopifnot(control(name) == "ready")
}
calls <- function(host = server) as.integer(control("count", host))
share <- Sys.getenv("HGVS_TEST_SHARE")
if (nzchar(share)) {
  input <- file.path(share, "variants.vcf")
  output <- file.path(share, "saved.vcf")
  stopifnot(file.copy(file.path(files, "states.vcf"), input))
  hgvs_vcf_save(hgvs_stream_vcf(input, lookup = FALSE), output)
  saved <- hgvs_open_vcf(output, lookup = FALSE)
  stopifnot(hgvs_vcf_count(saved) == 3)
  close(saved)
}
service("damaged")
v <- hgvs_open_vcf(file.path(files, "states.vcf"))
stopifnot(hgvs_vcf_count(v, "gene = TP53") == 1, isTRUE(hgvs_vcf_progress(v)$failed == 1))
menu <- hgvs_vcf_choices(v, "gene")
stopifnot(isTRUE(menu$failed == 1), menu$values[[1]]$value == "TP53", menu$values[[1]]$count == 1,
          is.null(hgvs_vcf_choices(v, "position")$failed))
bars <- hgvs_effect_bars(v)
stopifnot(isTRUE(bars$failed == 1), isTRUE(bars$bars[[1]]$id == "missense"),
          isTRUE(bars$bars[[1]]$count == 1))
close(v)

service("states.json")
v <- hgvs_open_vcf(gzip_file(readLines(file.path(files, q$counts$file))))
for (x in q$counts$questions) stopifnot(hgvs_vcf_count(v, x$filter) == x$count)
close(v)
error(hgvs_vcf_count(v), "file_closed")

stopifnot(calls() == 0L)
plain <- gzip_file(c("##fileformat=VCFv4.2", "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO",
                     "7\t100000000\t.\tA\tT\t.\tPASS\t."))
v <- hgvs_open_vcf(plain, lookup = FALSE)
df <- hgvs_vcf_rows(v, columns = c("chromosome", "position"))
stopifnot(identical(df$chromosome, "7"), identical(df$position, 100000000L),
          any(grepl("100000000", capture.output(print(df)), fixed = TRUE)))
close(v)

same <- function(a, b) {
  if (!isTRUE(all.equal(a, b, check.attributes = FALSE, tolerance = 0)))
    stop(paste("Got", deparse(a), "expected", deparse(b)))
}
check_rows <- function(df, rows) {
  stopifnot(is.data.frame(df), nrow(df) == length(rows))
  for (i in seq_along(rows)) same(unname(as.list(df[i, ])), rows[[i]])
}
for (x in list(q$frame, q$frequency, q$refusals)) {
  service(x$replies, x$transcripts)
  v <- hgvs_open_vcf(file.path(files, x$file), transcripts = x$transcripts)
  if (!is.null(x$positions)) {
    same(hgvs_vcf_rows(v, x$filter)$position, unlist(x$positions))
    cols <- c("position", "chromosome", "quality", "pass", "id")
    for (filter in list(NULL, q$empty$filter)) {
      df <- hgvs_vcf_rows(v, filter, cols)
      stopifnot(is.integer(df$position), is.character(df$chromosome),
                is.double(df$quality), is.logical(df$pass), is.character(df$id))
      if (is.null(filter)) {
        stopifnot(identical(df$chromosome, rep("chr7", 3)),
                  any(grepl("100000001", capture.output(print(df)))))
      } else stopifnot(nrow(df) == 0L)
    }
  }
  for (extra in list(NULL, unlist(x$causes))) {
    df <- hgvs_vcf_rows(v, if (!is.null(x$causes)) x$filter, c(names(x$values), extra))
    for (key in names(x$values)) {
      stopifnot(typeof(df[[key]]) == hgvs_vcf_columns[[key]])
      for (i in seq_along(x$values[[key]])) {
        for (states in c(FALSE, TRUE)) {
          if (states && is.null(x$states[[key]])) {
            stopifnot(is.null(df[[paste0(key, "_state")]]))
            next
          }
          value <- if (states) x$states[[key]][[i]] else x$values[[key]][[i]]
          got <- df[[if (states) paste0(key, "_state") else key]][i]
          if (is.null(value)) stopifnot(isTRUE(is.na(got))) else same(got, value)
        }
      }
    }
  }
  close(v)
}
for (x in list(q$ordered, q$ordered$again, q$ordered)) {
  v <- hgvs_open_vcf(file.path(files, q$ordered$folder, "variants.vcf"), sample = x[["sample"]], lookup = FALSE)
  for (i in 1:2) {
    df <- hgvs_vcf_rows(v, x$filter, unlist(x$columns), x$order)
    stopifnot(identical(names(df), unlist(x$columns)))
    check_rows(df, x$rows)
  }
  close(v)
}

x <- q$stream
path <- gzip_file(readLines(file.path(files, x$file)))
service("states.json")
s <- hgvs_stream_vcf(path, lookup = FALSE)
batch <- hgvs_next_batch(s)
stopifnot(is.character(batch$chrom), is.integer(batch$pos), is.null(hgvs_next_batch(s)), calls() == 0)
batch$alt <- vapply(batch$alts, function(z) z[[1]]$alt, "")
check_rows(batch[unlist(x$columns)], x$rows)
error(hgvs_vcf_save(s, tempfile()), "usage")
close(s)
out <- tempfile(fileext = ".vcf.gz")
invisible(hgvs_vcf_save(hgvs_stream_vcf(path, filter = x$filter), out))
read_gzip <- function(path) {
  con <- gzfile(path, "rt")
  on.exit(close(con))
  readLines(con)
}
lines <- grep("^#", read_gzip(out), invert = TRUE, value = TRUE)
stopifnot(length(lines) == 1L, grepl(x$gene, lines, fixed = TRUE))
same(strsplit(lines, "\t")[[1]][1:7], unlist(x$saved))

chart <- list(family = hgvs_family_counts, tumor_normal = hgvs_tumor_normal_counts,
              shares = hgvs_share_bars, effects = hgvs_effect_bars)
# A JSON object has no key order. Preserve array order and all names and types.
canonical <- function(x) {
  if (!is.list(x)) return(x)
  if (!length(x)) return(list())
  if (!is.null(names(x))) x <- x[order(names(x))]
  lapply(x, canonical)
}
service("pc.json")
v <- hgvs_open_vcf(file.path(files, "pc.vcf"))
same(lapply(hgvs_vcf_rows(v, "two_hits", "row")$partners, function(z) z[[1]]$gene), list("PC", "PC"))
close(v)

hits <- q$twoHits
service(hits$replies)
path <- file.path(files, hits$file)
v <- hgvs_open_vcf(path)
same(hgvs_vcf_choices(v, "two_hits")$omitted, hits$omitted)
same(hgvs_family_counts(v)$twoHitsOmitted, hits$omitted)
same(canonical(hgvs_vcf_rows(v, "two_hits", "row")$partners), canonical(hits$partners))
menu <- hgvs_vcf_choices(v, "two_hits")
same(menu$missing, hits$unknown)
same(sort(vapply(menu$values, function(item) item$value, "")), c("no", "yes"))
for (item in menu$values) same(item$count, hits[[item$value]])
counts <- hgvs_family_counts(v, within = "pass and two_hits")
stopifnot(nzchar(counts$whole$filter))
for (part in c(counts$parts, counts$questions)) same(part$filter, "")
ask <- counts$questions[[4]]
same(list(ask$id, ask$count, ask$unknown), list("two_hits", hits$yes, hits$unknown))
close(v)
s <- hgvs_stream_vcf(path, filter = "pass and two_hits")
partners <- lapply(hgvs_next_batch(s)$alts, function(z) z[[1]]$partners)
same(canonical(partners), canonical(hits$partners))
close(s)

for (dir in names(diagrams)) {
  suite <- diagrams[[dir]]
  if (!is.null(suite$replies)) service(file.path(dir, suite$replies))
  for (case in suite$cases) {
    x <- utils::modifyList(suite, case)
    folder <- file.path(files, dir)
    v <- do.call(hgvs_open_vcf, c(list(file.path(folder, x$file), sample = x[["sample"]],
         assembly = x$assembly, transcripts = x$transcripts,
         ped = if (!is.null(x$ped)) file.path(folder, x$ped)), x$roles))
    ask <- function() do.call(chart[[x$kind]], c(list(v, within = case$within), case[intersect("who", names(case))]))
    if (!is.null(x$expectedError)) error(ask(), x$expectedError$code)
    else if (!identical(canonical(ask()), canonical(x$expected))) stop(x$name)
    close(v)
  }
}

open_case <- function(x) {
  folder <- file.path(files, x$folder)
  if (isTRUE(x$lookup)) service(file.path(x$folder, "replies.json"), x$requestTranscripts)
  hgvs_open_vcf(file.path(folder, "variants.vcf"), lookup = isTRUE(x$lookup),
                sample = x[["sample"]], ped = if (isTRUE(x$ped)) file.path(folder, "family.ped"))
}
for (x in q$charts) {
  x$lookup <- TRUE
  x$ped <- file.exists(file.path(files, x$folder, "family.ped"))
  v <- open_case(x)
  for (within in q$within) for (kind in c("shares", "effects", x$circle)) {
    d <- chart[[kind]](v, within$filter)
    if (!is.null(within$positions)) {
      total <- if (is.null(d$whole)) d$total else d$whole
      same(hgvs_vcf_rows(v, total$filter, "position")$position, unlist(within$positions))
    }
    for (bar in c(list(d$whole,d$total,d$none,d$unsettled,d$passedTumorOnly,d$unknown,d$notCounted),d$parts,d$bars))
      if (!is.null(bar)) stopifnot(hgvs_vcf_count(v, bar$filter) == bar$count)
  }
  close(v)
}
check_filter <- function(v, x) check_rows(hgvs_vcf_rows(v, x$filter, c("row", "alt")), x$expected)
for (x in c(q$filters, list(q$empty))) {
  v <- open_case(x)
  check_filter(v, x)
  close(v)
  if (x$folder == "tumor-normal") {
    v <- hgvs_open_vcf(file.path(files, x$folder, "variants.vcf"), tumor = "T1", normal = "N1")
    check_filter(v, x)
    close(v)
  }
}
# The child alone carries these well-read alleles, including the second ALT of v11.
v <- open_case(list(folder = "family-boy", ped = TRUE))
de_novo <- hgvs_vcf_rows(v, "new_in_child and well_read", c("row", "alt"))
stopifnot(identical(de_novo$row, c(1L, 11L, 12L, 14L, 17L, 18L)),
          identical(de_novo$alt, c("A", "G", "C", "A", "A", "G")))
close(v)
values <- function(z) {
  if (!is.null(z$range)) return(list(z$range$from, z$range$to))
  counts <- lapply(z$values, function(x) x$count)
  names(counts) <- vapply(z$values, function(x) x$value, "")
  counts
}
v <- open_case(q$people)
for (x in q$people$questions) check_filter(v, x)
for (x in q$people$choices) {
  got <- hgvs_vcf_choices(v, x$field)
  if (!is.null(x$missing)) stopifnot(got$missing == x$missing)
  else stopifnot(identical(canonical(values(got)), canonical(if (is.null(x$range)) x$counts else x$range)))
}
close(v)
for (x in q$menus) {
  v <- open_case(x)
  for (group in setdiff(names(q$fields), "lookup")) for (field in q$fields[[group]]) {
    code <- x[[paste0(group, "Error")]]
    if (!is.null(code)) {
      error(hgvs_vcf_choices(v, field), code)
      next
    }
    got <- hgvs_vcf_choices(v, field)
    stopifnot(got$more == 0, hgvs_vcf_count(v, paste(field, "= missing")) == got$missing)
    for (item in got$values) {
      line <- switch(item$value, yes = field, no = paste("not", field), paste(field, "=", encodeString(item$value, quote = '"')))
      stopifnot(hgvs_vcf_count(v, line) == item$count)
    }
  }
  close(v)
}
for (x in q$menuAnswers) {
  if (!is.null(x$replies)) service(x$replies)
  v <- hgvs_open_vcf(file.path(files, if (is.null(x$folder)) "" else x$folder, x$file),
                     sample = x[["sample"]], lookup = !is.null(x$replies))
  for (key in names(x$expected)) {
    got <- hgvs_vcf_choices(v, key)
    missing <- x$missing[[key]]
    stopifnot(got$more == 0, got$missing == if (is.null(missing)) 0 else missing)
    if (!identical(canonical(values(got)), canonical(x$expected[[key]]))) stop(key)
  }
  close(v)
}
v <- open_case(q$empty)
for (x in q$errors) error(hgvs_vcf_count(v, x$filter), x$code)
for (x in q$invalid) error(switch(x$operation,
  rows = hgvs_vcf_rows(v, columns = unlist(x$columns), order = x$order),
  choices = hgvs_vcf_choices(v, x$field),
  note = hgvs_vcf_set_note(v, x$row, x$alt, "Review")), x$code)
close(v)

repeat_first <- function(x) {
  lines <- readLines(file.path(files, x$file))
  data <- lines[!startsWith(lines, "#")]
  gzip_file(c(lines[startsWith(lines, "#")], rep(data[1], x$repeatFirst), x$insert,
              if (isTRUE(x$appendLast)) tail(data, 1L)))
}
for (x in list(q$note, q$annotatedNote)) {
  service("states.json")
  v <- if (is.null(x$file)) open_case(x) else hgvs_open_vcf(repeat_first(x))
  hgvs_vcf_set_note(v, x$row, x$alt, x$text)
  stopifnot(hgvs_vcf_note_counts(v)$unsaved == 1)
  f <- q$failedSave
  error(hgvs_vcf_save(v, file.path(f$directory, "out.vcf")), f$code)
  stopifnot(hgvs_vcf_note_counts(v)$unsaved == f$unsaved)
  out <- tempfile(fileext = ".vcf.gz")
  hgvs_vcf_save(v, out)
  stopifnot(hgvs_vcf_note_counts(v)$unsaved == f$afterRetry)
  close(v)
  again <- hgvs_open_vcf(out)
  notes <- hgvs_vcf_notes(again)
  n <- notes[[1]]
  stopifnot(length(notes) == 1L, n$row == x$row, n$alt == x$alt, n$note == x$text, n$saved)
  if (is.null(x$gene)) stopifnot(calls() == 0)
  else stopifnot(calls() > 0, any(grepl(x$gene, read_gzip(out))))
  close(again)
}

x <- q$tables
for (ext in x$formats) {
  service("table")
  path <- file.path(files, paste0("variants.", ext))
  tbl <- hgvs_open_table(path)
  same(hgvs_table_plan(tbl)$toSend$names, x$names)
  stopifnot(calls() == 0L)
  hgvs_table_annotate(tbl)
  stopifnot(hgvs_table_summary(tbl)$check == 1, hgvs_table_rows(tbl)[[1]]$status == x$status)
  hgvs_table_save(tbl, paste0("checked.", ext))
  close(tbl)
  before <- calls()
  tbl <- hgvs_open_table(path, lookup = FALSE)
  same(hgvs_table_plan(tbl)$toSend$names, x$names)
  error(hgvs_table_annotate(tbl), x$disabled)
  stopifnot(calls() == before)
  close(tbl)
}
x <- q$tableChoices
service("choices")
writeLines(x$csv, "choice.csv", sep = "")
tbl <- hgvs_open_table("choice.csv", assembly = x$assembly, header_row = x$headerRow,
                       gene_column = x$gene, dna_column = x$dna, class_column = x$class)
same(hgvs_table_plan(tbl)$toSend$names, x$names)
same(hgvs_table_correct(tbl, x$row, x$correction)$names, list(x$correction))
same(hgvs_table_restore(tbl, x$row)$names, x$names)
stopifnot(calls() == 0)
hgvs_table_annotate(tbl)
same(hgvs_table_rows(tbl)[[1]]$own, x$original)
reasons <- hgvs_table_reasons(tbl)
stopifnot(identical(vapply(reasons, function(r) r$reason, ""), names(x$reasons)))
same(lapply(reasons, function(r) r$count), unname(x$reasons))
same(lapply(hgvs_table_differences(tbl), function(d) list(d$row, d$own, d$clinvar)), x$differences)
close(tbl)
tbl <- hgvs_open_table(file.path(files,"variants.xlsx"), sheet = x$sheet, lookup = FALSE)
same(hgvs_table_plan(tbl)$toSend$names, x$names)
close(tbl)

x <- q$broken
path <- repeat_first(x)
out <- tempfile(fileext = ".vcf")
writeLines(x$destination, out)
before <- list.files(dirname(out), all.files = TRUE)
e <- error(hgvs_vcf_save(hgvs_stream_vcf(path, lookup = FALSE), out), x$code)
stopifnot(e$first_unfinished == x$firstUnfinished, readLines(out) == x$destination,
          identical(before, list.files(dirname(out), all.files = TRUE)))
s <- hgvs_stream_vcf(path, lookup = FALSE)
a <- hgvs_next_batch(s)
b <- hgvs_next_batch(s)
stopifnot(nrow(a) == 65536L, identical(c(a$row, b$row), seq_len(x$repeatFirst)),
          error(hgvs_next_batch(s), x$code)$first_unfinished == x$firstUnfinished)
close(s)
v <- hgvs_open_vcf(path, lookup = FALSE)
stopifnot(hgvs_vcf_unreadable(v)$count == x$unreadable, hgvs_vcf_count(v, x$after) == x$count)
close(v)
for (name in q$changed$files) {
  file.copy(file.path(files, name), name, overwrite = TRUE)
  is_vcf <- endsWith(name, ".vcf")
  file <- if (is_vcf) hgvs_open_vcf(name, lookup = FALSE) else hgvs_open_table(name, lookup = FALSE)
  ask <- if (is_vcf) hgvs_vcf_count else hgvs_table_plan
  ask(file)
  cat(q$changed$append, "\n", file = name, append = TRUE)
  error(ask(file), q$changed$code)
  close(file)
}

x <- q$noGnomad
service("noGnomad")
v <- hgvs_open_vcf(file.path(files, x$file))
e <- error(hgvs_vcf_count(v, x$filter), "connection_error")
stopifnot(grepl(x$reply$error$code, conditionMessage(e), fixed = TRUE))
close(v)

x <- q$outage
service("outage")
cli <- hgvs_client(url = server, batch_size = x$batchSize, parallel = x$parallel, max_retries = x$retries)
path <- file.path(files, x$file)
v <- hgvs_open_vcf(path, client = cli)
outage <- function(expr) {
  e <- tryCatch(expr, hgvs_transport_error = identity)
  stopifnot(inherits(e, "hgvs_error"), e$first_unfinished == x$firstUnfinished)
}
outage(hgvs_vcf_count(v, x$filter))
stopifnot(!is.null(hgvs_vcf_progress(v)$held) == x$held)
out <- tempfile(fileext = ".vcf")
outage(hgvs_vcf_save(hgvs_stream_vcf(path, client = cli), out))
stopifnot(!file.exists(out))
s <- hgvs_stream_vcf(path, client = cli)
stopifnot(identical(hgvs_next_batch(s)$pos, as.integer(x$firstPosition)))
outage(hgvs_next_batch(s))
close(s)
service("states.json")
stopifnot(hgvs_vcf_count(v, x$filter) == x$retryCount, !is.null(hgvs_vcf_progress(v)$held) == x$retryHeld)
close(v)

other <- Sys.getenv("HGVS_TEST_URL_B")
for (kind in c("index", "stream", "table")) {
  opener <- switch(kind, index = hgvs_open_vcf, stream = hgvs_stream_vcf, table = hgvs_open_table)
  path <- file.path(files, if (kind == "table") "variants.csv" else "states.vcf")
  for (origin in c("environment", "configured", "client", "offline")) {
    service(if (kind == "table") "table" else "states.json")
    invisible(control("states.json", other))
    Sys.setenv(HGVS_URL = if (origin == "environment") server else other)
    hgvs_configure()
    if (origin != "environment") hgvs_configure(url = if (origin == "configured") server else other)
    client <- if (origin %in% c("client","offline")) hgvs_client(url = server, batch_size = 1L, parallel = 1L)
    off <- origin == "offline"
    f <- opener(path, client = client, lookup = !off)
    hgvs_configure(url = other)
    Sys.setenv(HGVS_URL = other)
    if (kind == "stream") {
      batch <- hgvs_next_batch(f)
      same(batch$pos, unlist(q$frame$values$position))
      if (!off) {
        stopifnot(identical(batch$alts[[1]][[1]]$result$names[[1]]$gene, "TP53"),
                  identical(lapply(batch$alts, function(a) a[[1]]$warnings), q$frame$values$warnings))
      }
    } else if (kind == "index") {
      if (off) error(hgvs_vcf_count(f, "gene = TP53"), "usage")
      else stopifnot(hgvs_vcf_count(f, "gene = TP53") == 1)
    } else if (off) error(hgvs_table_annotate(f), "usage")
    else hgvs_table_annotate(f)
    stopifnot(calls(other) == 0, (calls() == 0) == off)
    close(f)
  }
  f <- opener(path, lookup = FALSE)
  ask <- switch(kind, index = hgvs_vcf_count, stream = hgvs_next_batch, table = hgvs_table_plan)
  copy <- list2env(as.list.environment(f), parent = emptyenv())
  class(copy) <- class(f)
  error(ask(copy), "invalid_file")
  saved <- tempfile()
  save(f, file = saved)
  restored <- new.env()
  load(saved, envir = restored)
  error(ask(restored$f), "invalid_file")
  error(close(unserialize(serialize(f, NULL))), "invalid_file")
  if (.Platform$OS.type == "windows") {
    pool <- parallel::makePSOCKcluster(2L)
    children <- tryCatch(parallel::clusterCall(pool, function(f, kind, path, error) {
      library(hgvssh, lib.loc = Sys.getenv("HGVS_INSTALL_LIB"))
      ask <- switch(kind, index = hgvs_vcf_count, stream = hgvs_next_batch, table = hgvs_table_plan)
      error(ask(f), "invalid_file")
      error(close(f), "invalid_file")
      opener <- switch(kind, index = hgvs_open_vcf, stream = hgvs_stream_vcf, table = hgvs_open_table)
      fresh <- opener(path, lookup = FALSE)
      ask(fresh)
      close(fresh)
      TRUE
    }, f, kind, path, error), finally = parallel::stopCluster(pool))
  } else {
    children <- parallel::mclapply(1:2, function(i) {
      error(ask(f), "invalid_file")
      error(close(f), "invalid_file")
      error(opener(path, lookup = FALSE), "invalid_file")
      TRUE
    }, mc.cores = 2L)
  }
  stopifnot(identical(children, list(TRUE, TRUE)))
  ask(f)
  alias <- f
  close(alias)
  close(f)
  error(ask(f), "file_closed")
}
hgvs_configure()
Sys.setenv(HGVS_URL = server)
service("states.json")
error(hgvs_open_vcf(path, client = hgvs_client(api_key = "example")), "unsupported_config")
stopifnot(calls() == 0L)

unsaved <- function(fail = FALSE) {
  f <- hgvs_open_vcf(file.path(files, q$interrupt$file), lookup = FALSE)
  hgvs_vcf_set_note(f, 1L, "T", "Unpublished text")
  if (fail) {
    on.exit(close(f))
    stop("original")
  }
  invisible(NULL)
}
old <- options(warn = 2)
stopifnot(identical(tryCatch(unsaved(TRUE), error = conditionMessage), "original"))
options(old)
unsaved()
invisible(gc())
invisible(gc())

exports <- getNamespaceExports("hgvssh")
for (opener in names(methods)) {
  args <- names(formals(getExportedValue("hgvssh", opener)))
  stopifnot(all(c("client", "lookup", "path") %in% args))
  for (method in names(methods[[opener]])) {
    name <- methods[[opener]][[method]]
    if (method == "with_client") method <- "client"
    stopifnot(method %in% args || (name %in% exports && is.function(getExportedValue("hgvssh", name))))
  }
}
stopifnot(all(c("child", "father", "mother", "sex", "tumor", "normal") %in% names(formals(hgvs_open_vcf))),
          all(c("on", "sheet", "assembly", "header_row", "gene_column", "dna_column",
                "class_column", "protein_column", "transcript_column") %in% names(formals(hgvs_open_table))),
          all(c("filter", "columns", "order") %in% names(formals(hgvs_vcf_rows))))
stopifnot(all(c("hgvs_next_batch","hgvs_family_counts","hgvs_tumor_normal_counts",
                "hgvs_share_bars","hgvs_effect_bars") %in% exports))

writeLines(c("DNA\trs_id\tChr\tPos\tRef\tAlt", "NM_004333.6:c.1799T>A\t\t\t\t\t",
             "\trs6025\t1\t169549811\tC\tG"), "numbers.tsv")
tbl <- hgvs_open_table("numbers.tsv", lookup = FALSE)
plan <- hgvs_table_plan(tbl)
close(tbl)
same(vapply(plan$tables[[1]]$columns, function(x) x$use, ""),
     c("dna", "rs", rep("place", 4)))
same(unlist(plan$toSend$names), c("NM_004333.6:c.1799T>A", "1-169549811-C-G rs6025"))

writeLines(c("Gene\tAllele", "CYP2C9\t*3", "CYP2C9\t*1/*3"), "stars.tsv")
tbl <- hgvs_open_table("stars.tsv", lookup = FALSE)
same(hgvs_table_plan(tbl)$toSend$starNames, 0)
close(tbl)
tbl <- hgvs_open_table("stars.tsv", lookup = FALSE, dna_column = "Allele")
plan <- hgvs_table_plan(tbl)
close(tbl)
same(vapply(plan$tables[[1]]$columns, function(x) x$use, ""), c("gene", "star"))
same(plan$toSend$starNames, 1)
same(unlist(plan$toSend$names), "CYP2C9*3")
