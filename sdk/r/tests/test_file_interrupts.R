# The parent sends SIGINT independently of this R process and its worker.
library(hgvssh, lib.loc = Sys.getenv("HGVS_INSTALL_LIB"))
source("questions.R")
Sys.setenv(HGVS_URL = Sys.getenv("HGVS_TEST_URL"), HGVS_MAX_RETRIES = "0")
interrupt <- function(when, expr) {
  cat(when, Sys.getpid(), "\n")
  flush(stdout())
  # A calling handler runs before on.exit cancels the file operation.
  noticed <- NA_real_
  caught <- tryCatch(
    withCallingHandlers({ force(expr); FALSE },
                        interrupt = function(e) noticed <<- as.numeric(Sys.time())),
    interrupt = function(e) {
      finished <- as.numeric(Sys.time())
      cat("caught", sprintf("%.6f", c(noticed, finished)), "\n")
      flush(stdout())
      TRUE
    }
  )
  stopifnot(caught)
}

x <- q$interrupt
lines <- readLines(file.path(Sys.getenv("HGVS_REPO_ROOT"), "conformance/files", x$file))
writeLines(c(lines[startsWith(lines, "#")], rep(lines[!startsWith(lines, "#")][1], x$repeatFirst)), "big.vcf")
for (indexed in c(FALSE, TRUE)) {
  writeLines(x$destination, "out.vcf")
  f <- if (indexed) hgvs_open_vcf("big.vcf", lookup = FALSE) else hgvs_stream_vcf("big.vcf", lookup = FALSE)
  if (indexed) hgvs_vcf_set_note(f, x$row, x$alt, x$note)
  interrupt("staged", hgvs_vcf_save(f, "out.vcf"))
  stopifnot(identical(readLines("out.vcf"), x$destination), !length(list.files(pattern = "[.]tmp$", all.files = TRUE)))
  if (indexed) {
    stopifnot(hgvs_vcf_note_counts(f)$unsaved == x$unsaved, hgvs_vcf_count(f) == x$repeatFirst)
    hgvs_vcf_save(f, "out.vcf")
    saved <- hgvs_open_vcf("out.vcf", lookup = FALSE)
    stopifnot(hgvs_vcf_notes(saved)[[1]]$note == x$note)
    close(saved)
  }
  close(f)
}

x <- q$tableInterrupt
t <- hgvs_open_table(file.path(Sys.getenv("HGVS_REPO_ROOT"), "conformance/files", x$file))
interrupt("search", hgvs_table_annotate(t))
stopifnot(identical(hgvs_table_plan(t)$toSend$names, q$tables$names))
hgvs_table_annotate(t)
hgvs_table_save(t, "retry.csv")
stopifnot(identical(read.csv("retry.csv")$hgvs_status, q$tables$status))
close(t)
writeLines(c("Gene,cDNA", rep("KRAS,c.34G>A", x$saveRows)), "many.csv")
t <- hgvs_open_table("many.csv")
hgvs_table_annotate(t)
unlink("checked-many.csv")
interrupt("saving", hgvs_table_save(t, "checked-many.csv"))
stopifnot(!file.exists("checked-many.csv"))
hgvs_table_save(t, "checked-many.csv")
stopifnot(identical(read.csv("checked-many.csv")$hgvs_status, rep(q$tables$status, x$saveRows)))
close(t)
writeLines(c("Gene,cDNA,Note", rep("KRAS,c.34G>A,note", x$readRows)), "large.csv")
t <- hgvs_open_table("large.csv", lookup = FALSE)
interrupt("reading", hgvs_table_rows(t))
stopifnot(identical(hgvs_table_plan(t)$toSend$names, q$tables$names))
close(t)

# Signal during conversion of toSend$names, after the worker has finished.
n <- 500000L
writeLines(c("Gene,cDNA", paste0("KRAS,c.", seq_len(n), "G>A")), "plan.csv")
t <- hgvs_open_table("plan.csv", lookup = FALSE)
if (capabilities("profmem")) {
  bytes <- as.numeric(object.size(vector("list", n)))
  for (trial in seq_len(3L)) {
    Rprofmem("allocations")
    interrupt(paste0("names-", bytes), hgvs_table_plan(t))
    Rprofmem(NULL)
  }
} else cat("names-skip 0\n")
names_sent <- hgvs_table_plan(t)$toSend$names
stopifnot(identical(unlist(names_sent), paste0("KRAS c.", seq_len(n), "G>A")))
close(t)
