\name{hgvs_flatten}
\alias{hgvs_flatten}
\title{Turn a Result into a Plain Table}
\description{
Some columns of a result are lists, such as \code{names} or \code{allele_key},
and \code{write.csv()} cannot save a list. \code{hgvs_flatten()} returns the
same rows as a plain \code{data.frame} that can be saved, joined and filtered.
}
\usage{
hgvs_flatten(x, rows = c("variant", "transcript"))
}
\arguments{
\item{x}{The \code{data.frame} that a variant function returned, such as
\code{\link{hgvs_annotate}()}. Columns that you added are kept.}
\item{rows}{\code{"variant"} keeps each result row, including each search candidate. Join by \code{row}.
\code{"transcript"} gives one row for each transcript, and needs a result with
a \code{names} column. A variant that was refused, or that has no transcript,
keeps one row.}
}
\value{
A \code{data.frame} without list columns. Its columns and their types depend
only on the function, the fields you asked it for and \code{rows}, so tables
from separate calls combine with \code{rbind()}.

The other columns stay as they are. Read \code{note} before ClinVar's classification:
it says if ClinVar lists the name that you gave for another change.

Each list column becomes plain columns in the same place:
\itemize{
\item \code{names} becomes one column for each of its columns, such as
\code{transcript} and \code{hgvs_c}. The error of a single transcript is in
\code{name_error_code}, \code{name_error_message},
\code{name_error_request_id}, \code{name_error_details} and
\code{name_error_docs_url}.
\item \code{allele_key} becomes \code{allele_key_chrom}, \code{allele_key_pos},
\code{allele_key_ref} and \code{allele_key_alt}.
\item \code{issues} becomes \code{issues_code} and \code{issues_message}.
\item \code{clinvar} becomes \code{clinvar_variant_id},
\code{clinvar_classifications} (such as \code{somatic_clinical_impact:Tier I - Strong}),
\code{clinvar_review_status} and \code{clinvar_statements}, which says what a
tumor tier is about (such as \code{for resistance to a drug (1)}). Its \code{conditions} and \code{submissions}
are left out, because one cell can't hold them.
\item \code{gnomad_groups} and \code{gnomad_highest} become text such as
\code{afr:0.00230236|amr:0.00334}, with the frequency of each group.
\item \code{releases} becomes text such as
\code{clinvar=2026_May|names=2026-12-23}.
\item \code{so_terms}, \code{gnomad_warnings} and
\code{genes_without_canonical} become text.
\item \code{location} and \code{edit} from \code{\link{hgvs_parse}()}, and every
\code{error_details} column, become JSON text.
}

When a cell holds several values, \code{|} separates them, and a missing one
leaves an empty slot. \code{&} separates the entries of one ClinVar record.
With one row for each variant, all the columns that come from \code{names} are
text, because the transcripts of a variant share a cell, and \code{&} separates
the \code{so_terms} of one transcript. With one row for each transcript they
keep their types.

\code{NA} means that the service sent no value. An empty text means that it
answered and there was nothing, such as no matching term or an empty
\code{alt}.
}
\seealso{\code{\link{hgvs_annotate}}, \code{\link{hgvs_transcripts}}}
\examples{
# This is a saved result, so the example runs without a network. It came from
# hgvs_annotate(c("chr7|140753336|A|T", "NC_000001.11:g.942934A>T"))
result <- dget(system.file("extdata", "annotate.R", package = "hgvssh"))

table <- hgvs_flatten(result)
table[c("input", "gene", "hgvs_p", "clinvar_variant_id", "error_code")]

path <- tempfile(fileext = ".csv")
write.csv(table, path, row.names = FALSE)

# Read every column as text. Otherwise R turns a column of only T alleles into TRUE.
saved <- read.csv(path, colClasses = "character")
saved$hgvs_p

# Also a saved result, from hgvs_transcripts("NC_000001.11:g.2000000C>T")
result <- dget(system.file("extdata", "transcripts.R", package = "hgvssh"))
table <- hgvs_flatten(result, rows = "transcript")
table[c("input", "transcript", "canonical", "hgvs_c")]
}
