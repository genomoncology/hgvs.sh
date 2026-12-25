\name{hgvssh-package}
\alias{hgvssh}
\alias{hgvssh-package}
\docType{package}
\title{Vectorized Client for the hgvs.sh Variant API}
\description{
Vectorized R client for the hgvs.sh HTTP API built over the shared Rust SDK
through a registered C interface.
}
\seealso{
\code{\link{hgvs_configure}}, \code{\link{hgvs_client}},
\code{\link{hgvs_parse}}, \code{\link{hgvs_validate}},
\code{\link{hgvs_normalize}}, \code{\link{hgvs_search}}, \code{\link{hgvs_transcripts}},
\code{\link{hgvs_g_to_c}}, \code{\link{hgvs_c_to_g}},
\code{\link{hgvs_c_to_p}}, \code{\link{hgvs_annotate}},
\code{\link{hgvs_info}}, \code{\link{hgvs_flatten}}
}
\examples{
# This is a saved result, so the example runs without a network. It came from
# hgvs_annotate(c("chr7|140753336|A|T", "NC_000001.11:g.942934A>T"))
result <- dget(system.file("extdata", "annotate.R", package = "hgvssh"))
hgvs_flatten(result)[c("input", "gene", "hgvs_c", "error_code")]
}
\keyword{package}
