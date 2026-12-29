\name{hgvs_info}
\alias{hgvs_info}
\alias{hgvs_parse}
\alias{hgvs_validate}
\alias{hgvs_normalize}
\alias{hgvs_search}
\alias{hgvs_transcripts}
\alias{hgvs_g_to_c}
\alias{hgvs_c_to_g}
\alias{hgvs_c_to_p}
\alias{hgvs_annotate}
\alias{hgvs_open_line}
\alias{hgvs_canonical}
\title{Query the hgvs.sh Service for Variant Operations}
\description{
Vectorized functions for parsing, validating, normalizing, projecting, and
annotating variants, plus \code{hgvs_info()} for inspecting service
capabilities. Each vectorized function returns a \code{data.frame} with one
row per input in order, and \code{hgvs_search()} one with a row per candidate. A variant that was refused keeps its row, and the
\code{error_code}, \code{error_message}, \code{error_request_id},
\code{error_details} and \code{error_docs_url} columns say why. Use
\code{\link{hgvs_flatten}()} to save a result.
}
\usage{
hgvs_info(client = NULL)

hgvs_parse(variants, client = NULL)

hgvs_validate(variants, assembly = NULL, check_ref = TRUE, client = NULL)

hgvs_normalize(variants, assembly = NULL, shift = "3prime", client = NULL)

hgvs_search(variants, assembly = NULL, client = NULL)

hgvs_transcripts(variants, assembly = NULL, client = NULL)

hgvs_g_to_c(
  variants,
  transcript = NULL,
  assembly = NULL,
  normalize = TRUE,
  client = NULL
)

hgvs_c_to_g(variants, assembly = NULL, in_par = NULL, normalize = TRUE, client = NULL)

hgvs_c_to_p(
  variants,
  assembly = NULL,
  three_letter = TRUE,
  predicted = TRUE,
  client = NULL
)

hgvs_annotate(
  variants,
  assembly = NULL,
  transcripts = NULL,
  fields = NULL,
  client = NULL
)

hgvs_open_line(answer, line, client = NULL)

hgvs_canonical(x)
}
\arguments{
\item{variants}{Character vector of variant descriptions.
\code{hgvs_annotate()} and \code{hgvs_transcripts()} take genomic or transcript
HGVS, or VCF rows such as \code{chr7|140753336|A|T}. \code{hgvs_validate()} takes
the same, and protein HGVS with \code{check_ref = FALSE}. \code{hgvs_normalize()}
and \code{hgvs_g_to_c()} take genomic HGVS or VCF rows. \code{hgvs_c_to_g()} takes
\code{c.} or \code{n.} names and \code{hgvs_c_to_p()} takes \code{c.} names.
\code{hgvs_parse()} takes HGVS only. \code{hgvs_search()} takes a gene and a
protein change such as \code{BRAF V600E}, or the name that a paper gives a variant.}
\item{assembly}{Reference assembly override (\code{"GRCh38"} or \code{"GRCh37"}). A printed address such as \code{GRCh37-17-7577094-G-A} supplies its own build. A conflicting override is refused.}
\item{check_ref}{Logical; whether to verify stated reference bases.}
\item{shift}{Normalization shift direction (\code{"3prime"} or \code{"5prime"}).}
\item{transcript}{Optional exact versioned transcript accession.}
\item{normalize}{Logical; whether to request normalization during projection.}
\item{in_par}{Optional pseudoautosomal chromosome disambiguation (\code{"X"} or \code{"Y"}).}
\item{three_letter}{Logical; whether to format amino acids with three-letter names.}
\item{predicted}{Logical; whether to enclose known protein predictions in parentheses.}
\item{transcripts}{Optional transcript scope: \code{"canonical"} (default), \code{"all"}, or a character vector of transcript accessions.}
\item{fields}{Optional character vector of reply field paths (default \code{c("names", "clinvar")}). One variant without them has its \code{summary} too. Name \code{"summary"} to get it for several. Name \code{"clinvar.records.conditions"} or \code{"clinvar.records.submissions"} to add that list column to each \code{clinvar} table, and \code{"gnomad"} for how common a variant is.}
\item{answer}{One row of an \code{hgvs_annotate()} result with a \code{summary}.}
\item{line}{The number of the line to open: a row of \code{answer$summary[[1]]}.}
\item{client}{Optional \code{\link{hgvs_client}} instance; defaults to the session client.}
\item{x}{An \code{hgvs_annotate()} or \code{hgvs_transcripts()} result \code{data.frame} or a single \code{names} \code{data.frame}.}
}
\value{
The \code{address} column holds the service path for each row. For search candidates shared by X and Y, \code{address_on_y} holds the path on Y. A missing path is \code{NA}. Both columns survive \code{hgvs_flatten()}.

\code{hgvs_info()} returns a named list with \code{version}, \code{assemblies}
(a \code{data.frame} with one row per reference build, default first),
\code{transports}, \code{limits}, and \code{fields} with the meaning of each
reply path, if the service says it. \code{hgvs_canonical()} returns the single
canonical transcript row as a 1-row \code{data.frame}, or \code{NULL} when
there is none or more than one (for multi-row results,
a list of per-row results). Variant calls return a \code{data.frame} with fixed columns and types for
\code{rbind()}. Each input gives one row except that \code{hgvs_search()} can give
several candidates. Join by \code{row}, as in \code{cbind(mine[found$row, ], found)}.

The column \code{summary} of \code{hgvs_annotate()} says at a glance what a variant
is. It holds a table for each variant, with a row for each kind of evidence.
\code{about} says in one word what the row is about, and a new source brings a new
word. \code{finding}, \code{warnings} and \code{rest} are for people, and
\code{source} says who found it, and as of when. \code{status} is the word of
\code{gnomad_status}, on the row about \code{frequency}. \code{open} has what to
ask for the rest, and \code{hgvs_open_line()} asks for it. It returns a gene as
\code{\link{hgvs_gene}()} does, and a variant as \code{hgvs_annotate()} does.
\code{nothing_found} has the sources that were searched without a finding, and
\code{not_held} what the service doesn't have. All three columns have a slot for
each input, with \code{NULL} for a refusal or a list the service did not send.

\code{row} is the position in \code{variants}, and \code{input} the name as
typed. With your own table \code{mine}, \code{cbind(mine[found$row, ], found)}
puts each answer beside its own row. \code{merge()} by name would repeat a name
that is there twice.

\code{error_details} is a list column. Each entry is a named list of the facts
that the service sent with the error, such as \code{expected_ref} and
\code{observed_ref}, or \code{NULL}. \code{error_docs_url} links to the
explanation of the error. A \code{names} table has the same two columns for a
transcript, and \code{protein_error_details} and
\code{protein_error_docs_url} for its protein.

A field that is newer than this package adds no column. \code{attr(result, "more")}
has it as JSON text, one for each input and \code{NA} where there is none. A
protein beside a DNA name can also have a \code{read_as} object there.
It holds the service's sentences in \code{said} and any protein names it
couldn't check in \code{not_compared}. Annotation also shows the sentences
in \code{note}. For \code{hgvs_search()},
\code{attr(result, "more")} also holds the service's \code{read_as.said} list
when present.

If the bases in a name differ from the reference, \code{hgvs_validate()} names the
other genome build in \code{matching_assembly} where they fit there at the same
number, and the name to send with it in \code{matching_name}. They can fit by
chance.

\code{hgvs_search()} has a row for each DNA change that we found for a name, so it can
have more rows than \code{variants}. Each candidate carries the same \code{answer} for that input, a list with \code{address} and \code{because} or \code{NULL} when the service singles out no change. Read the reason before deciding. \code{hgvs_flatten()} gives \code{answer_address} and \code{answer_because}.
\code{fits_canonical} is \code{FALSE} if the name doesn't fit on the gene's
default transcript, and \code{older_count} has the name in today's count if the
number may come from an older one. The \code{also_listed_} columns hold other
variants that ClinVar lists under the same name. \code{kind} is \code{"changes"}, \code{"readings"}
(for an \code{X} that can mean a stop or any change, with \code{means}, or for a
number that isn't today's, where \code{means} is \code{"another_count"},
\code{read_as_name} holds today's name and \code{note} says how it counts),
\code{"number"} for several changes under one number, each with its own ClinVar record, \code{"variant"} for one variant, or \code{"unknown"} for an answer that is newer
than this package, with its fields as JSON in \code{more}. The \code{read_as_}
columns say how a name was read. \code{read_as_protein_agrees_on} names a
transcript on which the protein change agrees, if the gene's default one has
another there. Others can agree too. \code{hgvs_g_error_code} says why a change has no
single place on the genome.

An annotation's transcript table has \code{gene_today} and
\code{from_splice_site} (bases). When the service reports findings from
tumors filed as inherited disease, the ClinVar table has a list column
\code{somatic_only} with the count, total and message for each such record.
Read the message in \code{note} with the inherited classification.

The \code{same_number_} columns of \code{hgvs_annotate()} and \code{hgvs_search()}
are filled if a position came without its genome build and fits the other build
too. They have that other place, and \code{same_number_message} says so in a
sentence. They are \code{NA} if you gave \code{assembly}. In a \code{names} table
\code{note_code} is \code{"other_bases"}, with the sentence in \code{note_message},
where the genome has other bases than the transcript.

The column \code{note} of \code{hgvs_annotate()} and \code{hgvs_search()} has that
sentence too, and the one about a name that ClinVar lists for another change. It
is \code{NA} if there is nothing to say.
\code{hgvs_validate()}, \code{hgvs_normalize()}, \code{hgvs_g_to_c()},
\code{hgvs_c_to_g()} and \code{hgvs_c_to_p()} have such a \code{note} as their
last column.

\code{clinvar_status} is \code{NA} beside records and \code{"no_match"} if ClinVar
has nothing on the change. ClinVar has some changes only in another record, which
it classifies in place of the change. Then the status is \code{"Only together with others"}
or as in \code{"As the haplotype CYP2C19*10"}. The table in \code{clinvar} has no
row, and its attribute \code{only_together} or \code{as_haplotype} has the numbers of
ClinVar's records and the other changes, as in
\code{attr(result$clinvar[[1L]], "only_together")$combinations}.

On a miss, \code{attr(result$clinvar[[1L]], "at_place")} can explain why a record at the same genomic place may describe another change. Its \code{message} explains, \code{address} opens the place and \code{hgvs_c} names the change there when known.

ClinVar lists some names for another change than the one that the name means. Then
\code{note} begins with a sentence that has the record's number and address, and the
table in \code{clinvar}, with or without rows, has the attribute \code{listed_by_name}: a
table with the \code{variant_id} of each such record, the \code{name} and the \code{change}
that ClinVar gives it. A \code{place} says why nobody can tell whether it is another change.

\code{hgvs_transcripts()} returns the same \code{names} table as
\code{hgvs_annotate()} without protein predictions or consequences. \code{hgvs_g_to_c()}
returns one placement per input. \code{hgvs_c} holds coding \code{c.} and
noncoding \code{n.} names. \code{hgvs_g} holds genomic \code{g.} and
mitochondrial \code{m.} names. With \code{shift = "5prime"}, normalization
returns a left-shifted spelling, which is not the HGVS name. HGVS shifts
to the 3' end. Each \code{releases} entry is a named character
vector.

\code{canonical} identifies the default transcript. The service assigns the
first applicable \code{label} in order, from \code{mane_select} (MANE Select),
\code{mane_plus_clinical} (MANE Plus Clinical), \code{refseq_select} (NCBI
RefSeq Select outside MANE) and \code{listed} (a private operator's list).
Other text is preserved. Request \code{names} or \code{names.mane_ensembl}
for the paired Ensembl accession, when available.

\code{hgvs_c_to_p()} returns \code{protein_prediction} (known, unknown or
absent) and \code{hgvs_p}. The columns \code{location_region},
\code{location_number} and \code{location_total} describe an exon or intron
when assigned.

In a \code{names} table, \code{consequence} is \code{NA} and the
\code{so_terms} entry is \code{NULL} when the service does not send them.
An entry of \code{character(0)} means no term matches.
}
\seealso{\code{\link{hgvs_flatten}} for a plain table to save, join or filter}
\examples{
\dontrun{
# These calls need the service.
result <- hgvs_annotate(c("chr7|140753336|A|T", "NC_000001.11:g.942934A>T"))
one <- hgvs_annotate("NM_004333.6:c.1799T>A")
one$summary[[1L]][c("about", "finding")]
hgvs_open_line(one, 1)$gnomad_frequency
hgvs_normalize("NC_000001.11:g.12722688_12722689delTT")
hgvs_c_to_g("NM_004333.6:c.1799T>A")
mine <- data.frame(patient = c("P1", "P2"), variant = c("BRAF V600E", "CFTR F508del"))
found <- hgvs_search(mine$variant)
cbind(mine[found$row, ], found)
hgvs_c_to_p("NM_004333.6:c.1799T>A")
hgvs_info()$limits$max_batch_size
}
# This is the saved result of that hgvs_annotate() call, so the rest of the
# example runs without a network.
result <- dget(system.file("extdata", "annotate.R", package = "hgvssh"))
result[c("input", "hgvs_g", "error_code")]

result$names[[1L]][c("transcript", "gene", "hgvs_c", "hgvs_p")]
hgvs_canonical(result$names[[1L]])$label
result$clinvar[[1L]]$variant_id

# The second variant states the wrong reference base.
result$error_message[[2L]]
result$error_details[[2L]]$observed_ref

# One plain row for each variant, ready for write.csv()
hgvs_flatten(result)[c("input", "gene", "hgvs_p", "error_code")]
}
