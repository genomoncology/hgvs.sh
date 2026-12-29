\name{hgvs_gene}
\alias{hgvs_gene}
\alias{hgvs_gene_variants}
\title{List the Variants of a Gene in ClinVar}
\description{
\code{hgvs_gene()} says what ClinVar holds for a gene: how many variants, how they
are classified for inherited disease and for tumors, which to read first, and what
isn't listed and why. \code{hgvs_gene_variants()} returns the variants the service can list.
}
\usage{
hgvs_gene(gene, assembly = NULL, client = NULL)

hgvs_gene_variants(gene, assembly = NULL, client = NULL)
}
\arguments{
\item{gene}{One gene symbol, such as \code{"BRCA1"}. Upper and lower case are the same.}
\item{assembly}{Reference assembly override (\code{"GRCh38"} or \code{"GRCh37"}).}
\item{client}{Optional \code{\link{hgvs_client}} instance; defaults to the session client.}
}
\value{
\code{hgvs_gene()} returns a list. \code{input} is the gene as typed, and
\code{gene} the service's own symbol. \code{variants} is how many the list has.
\code{inherited} and \code{tumor} each hold two tables: \code{counts}, with the
\code{summary} of a tumor tier saying what it is about, and \code{top}, up to ten
variants to read first. \code{not_listed} counts the gene's records that the list
can't have, by \code{reason}, and \code{without_gene} those of the whole release that
name no gene. \code{in_other_genes} counts the variants that lie in another gene.
\code{transcripts} has the default transcript first. A gene without a record in
ClinVar is an answer with zero \code{variants}.

\code{hgvs_gene_variants()} returns a \code{data.frame} with one row per variant, in
the service's order: along the gene's default transcript, from its first exon to its
last, or by position if it has none. Variants without a name on the gene come last.
This package never sorts it. \code{row} is the place in that order.
\code{lies_in} names the genes that hold a variant when this one doesn't. In the
columns about ClinVar's classifications, \code{&} separates those of one variant.

A field that is newer than this package is kept as JSON in \code{more}, and
\code{more} is \code{NA} when there is none.
}
\section{Whole lists}{
The table is whole, or there is an error. If a page fails, or the service gets new
data in the middle, the condition has the rows that came in \code{completed}, and its
message says how many there should be. Code \code{list_changed} means new data: ask
again. An \code{hgvs_not_found_error} means that we have nothing under this name.
}
\seealso{\code{\link{hgvs_search}} for one variant by its protein change}
\examples{
\dontrun{
# These calls need the service.
gene <- hgvs_gene("BRCA1")
gene$variants
gene$inherited$counts[c("summary", "variants")]

variants <- hgvs_gene_variants("BRCA1")
write.csv(variants, "brca1.csv", row.names = FALSE)
}
}
