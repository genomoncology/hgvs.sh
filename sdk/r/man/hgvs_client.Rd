\name{hgvs_client}
\alias{hgvs_client}
\alias{hgvs_configure}
\alias{close.hgvs_client}
\alias{print.hgvs_client}
\title{Configure Session Defaults or Create an Isolated hgvs.sh Client}
\description{
\code{hgvs_client()} creates an isolated client with its own settings and
reusable HTTP connection pool. \code{hgvs_configure()} updates the session
default client used when \code{client = NULL}, or resets to environment and
config-file defaults when called with no arguments.
}
\usage{
hgvs_client(
  url = NULL,
  config = NULL,
  profile = NULL,
  assembly = NULL,
  fields = NULL,
  batch_size = NULL,
  max_retries = NULL,
  timeout_ms = NULL,
  api_key = NULL,
  parallel = NULL,
  allow_insecure_http = NULL
)

hgvs_configure(
  url = NULL,
  config = NULL,
  profile = NULL,
  assembly = NULL,
  fields = NULL,
  batch_size = NULL,
  max_retries = NULL,
  timeout_ms = NULL,
  api_key = NULL,
  parallel = NULL,
  allow_insecure_http = NULL
)

\method{close}{hgvs_client}(con, ...)

\method{print}{hgvs_client}(x, ...)
}
\arguments{
\item{url}{Service base URL (\code{https://} or loopback \code{http://}).}
\item{config}{Path to a TOML configuration file.}
\item{profile}{Named profile in the configuration file.}
\item{assembly}{Default reference assembly (\code{"GRCh38"} or \code{"GRCh37"}).}
\item{fields}{Character vector of default annotation field paths.}
\item{parallel}{Concurrent batch requests per call (1 to 64, default up to 4).}
\item{batch_size}{Positive integer maximum inputs per batch request. By default, up to the service's own limit.}
\item{max_retries}{Non-negative integer maximum retries for transient failures.}
\item{timeout_ms}{Positive integer request timeout in milliseconds.}
\item{api_key}{Optional bearer token (currently refused locally when non-empty).}
\item{allow_insecure_http}{\code{TRUE} allows a plain \code{http://} address that is not on
this computer. Others on the network can read what is sent. Off by default.}
\item{con}{An \code{hgvs_client} object to close.}
\item{x}{An \code{hgvs_client} object to print.}
\item{...}{Unused.}
}
\value{
\code{hgvs_client()} returns an object of class \code{"hgvs_client"}.
\code{hgvs_configure()} invisibly returns the configured \code{"hgvs_client"}
or \code{NULL} when reset. \code{close()} invisibly returns \code{NULL}.
\code{print()} invisibly returns \code{x}.
}
\examples{
# Creating a client sends nothing, so this example runs without a network. The
# address is a stand-in for a service on this computer.
client <- hgvs_client(url = "http://127.0.0.1:8080", assembly = "GRCh38")
client
close(client)

# Change the client that every call uses, then go back to the defaults.
hgvs_configure(url = "http://127.0.0.1:8080", batch_size = 100L)
hgvs_configure()
}
