\name{hgvs_open_vcf}
\alias{hgvs_open_vcf}
\alias{hgvs_vcf_count}
\alias{hgvs_vcf_rows}
\alias{hgvs_stream_vcf}
\alias{hgvs_next_batch}
\alias{hgvs_vcf_save}
\alias{hgvs_vcf_choices}
\alias{hgvs_vcf_progress}
\alias{hgvs_vcf_unreadable}
\alias{hgvs_vcf_notes}
\alias{hgvs_vcf_note_counts}
\alias{hgvs_vcf_set_note}
\alias{hgvs_family_counts}
\alias{hgvs_tumor_normal_counts}
\alias{hgvs_share_bars}
\alias{hgvs_effect_bars}
\alias{hgvs_open_table}
\alias{hgvs_table_plan}
\alias{hgvs_table_annotate}
\alias{hgvs_table_save}
\alias{hgvs_table_correct}
\alias{hgvs_table_restore}
\alias{hgvs_table_reasons}
\alias{hgvs_table_differences}
\alias{hgvs_table_summary}
\alias{hgvs_table_rows}
\title{Open, filter, annotate and save VCFs and tables}
\description{Work with local files. With lookups enabled, only variant coordinates or change names go to the configured service. The file, headers, samples, genotypes and notes stay local.}
\usage{
hgvs_open_vcf(path, client = NULL, lookup = TRUE, ped = NULL, sample = NULL,
                          assembly = NULL, transcripts = NULL, child = NULL, father = NULL,
                          mother = NULL, sex = NULL, tumor = NULL, normal = NULL)
hgvs_vcf_count(vcf, filter = NULL)
hgvs_vcf_rows(vcf, filter = NULL, columns = NULL, order = NULL)
hgvs_stream_vcf(path, client = NULL, lookup = TRUE, filter = NULL, assembly = NULL)
hgvs_next_batch(stream)
hgvs_vcf_save(vcf, path)
hgvs_vcf_choices(vcf, field)
hgvs_vcf_progress(vcf)
hgvs_vcf_unreadable(vcf)
hgvs_vcf_notes(vcf)
hgvs_vcf_note_counts(vcf)
hgvs_vcf_set_note(vcf, row, alt, note)
hgvs_family_counts(vcf, within = NULL)
hgvs_tumor_normal_counts(vcf, within = NULL)
hgvs_share_bars(vcf, within = NULL, who = NULL)
hgvs_effect_bars(vcf, within = NULL, who = NULL)
hgvs_open_table(path, client = NULL, lookup = TRUE, sheet = NULL, assembly = NULL,
                            on = NULL, header_row = NULL, gene_column = NULL,
                            transcript_column = NULL, dna_column = NULL, protein_column = NULL,
                            class_column = NULL)
hgvs_table_plan(table)
hgvs_table_annotate(table)
hgvs_table_save(table, path)
hgvs_table_correct(table, row, text)
hgvs_table_restore(table, row)
hgvs_table_reasons(table)
hgvs_table_differences(table)
hgvs_table_summary(table)
hgvs_table_rows(table)
}
\arguments{
\item{path}{Input or new output path. A stream accepts \code{"-"} for standard input. Use a \code{.vcf.gz} suffix for block gzip output.}
\item{client}{An optional \code{hgvs_client}. Otherwise the session configuration or environment applies at open.}
\item{lookup}{Set to \code{FALSE} to work offline. Questions requiring the service then fail.}
\item{ped}{Path to a PED pedigree file.}
\item{sample}{Sample to use for unqualified fields.}
\item{assembly}{Optional genome build, GRCh37 or GRCh38.}
\item{transcripts}{\code{"canonical"}, \code{"all"} or a character vector of transcript accessions.}
\item{child,father,mother,tumor,normal}{Sample names for the corresponding roles.}
\item{sex}{Child's sex, \code{"male"} or \code{"female"}.}
\item{vcf}{Indexed VCF handle. A save also accepts a fresh stream.}
\item{stream}{One-pass VCF stream handle.}
\item{filter,within}{Filter expression. For example, \code{"pass and quality >= 30"}. Use \code{within} to restrict a diagram.}
\item{columns}{Character vector of field names in output order. See \code{\link{hgvs_vcf_columns}}.}
\item{order}{Optional sort expression, for example \code{"position desc"}.}
\item{field}{Name of the field whose choices to count.}
\item{who}{Focal role for a bar chart, \code{"child"} or \code{"tumor"}.}
\item{row}{One-based data row in the VCF or one-based file row in a table, including its header. Supply a plain whole number.}
\item{alt}{Alternate allele on that row.}
\item{note}{Local note text. An empty string clears the note.}
\item{table}{Handle for a CSV, TSV, JSON Lines or Excel table.}
\item{sheet}{Worksheet name or one-based number.}
\item{on}{Default gene or transcript.}
\item{header_row}{One-based row of headings.}
\item{gene_column,transcript_column,dna_column,protein_column,class_column}{Headings of the columns to use.}
\item{text}{Corrected change to read. The original cells stay intact.}
}
\details{
Opening an indexed VCF is local. Looking up fields such as gene or rare, asking for effects or saving with lookup enabled sends coordinates. Inspect skipped records with \code{hgvs_vcf_unreadable} and pending lookups with \code{hgvs_vcf_progress}. A stream sends coordinates as it reads unless offline. Read batches or save the stream once.

Check \code{hgvs_table_plan(table)$toSend$names} locally before calling \code{hgvs_table_annotate}. Correct or restore individual readings and annotate again before saving.

Use \code{close} when finished. Assignment shares one handle. A copied or restored handle and a forked process cannot reuse it. Closing or collecting a VCF with unsaved notes warns. After an interrupt, retry on the indexed VCF or table and reopen a stream. Catch \code{hgvs_error} for the code and, where known, \code{first_unfinished}.
}
\value{
Openers return handles. Counts are numbers. Indexed rows are a data frame with one column per field, integer positions, character chromosomes and a companion column ending in \code{_state} for each column with gaps. It distinguishes missing, unknown and refused values. A stream yields up to 65,536 original records per data frame and then \code{NULL}. Its \code{alts} and \code{matched} are list columns. Each alternate carries its own outcome.

With the \code{two_hits} filter, indexed rows gain a \code{partners} list column. Each partner has a one-based data \code{row} and a \code{change}. If either change overlaps several genes, \code{gene} names one they share. Each partner appears once. A stream carries the same list on each alternate allele. The filter needs gene names from the service. Use \code{within = "two_hits"} for family counts. The fourth question counts matching alleles in \code{count} and undecided alleles in \code{unknown}. Only \code{whole} and \code{total} keep their filters because another condition would retest both partners.

Diagrams, choices, progress, unreadable records, notes, plans, rows, corrections, reasons, differences and summaries return lists with the reader's field names. Annotation and note edits return invisible \code{NULL}. Saves invisibly return a summary for streams and tables or \code{NULL} for an indexed VCF.
}
\examples{
path <- tempfile(fileext = ".vcf")
writeLines(c("##fileformat=VCFv4.2", "##reference=GRCh38",
             "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO",
             "7\t140753336\t.\tA\tT\t.\tPASS\t."), path)
v <- hgvs_open_vcf(path, lookup = FALSE)
hgvs_vcf_rows(v, filter = "pass", columns = c("chromosome", "position", "alt"))
close(v)
}
