# Typed R condition hierarchy mirroring the hgvs.sh client and service contract.

.hgvs_transport_codes <- c(
  "connection_error", "timeout", "tls_error", "invalid_response",
  "redirect", "internal_error", "service_unavailable", "list_changed"
)
.hgvs_config_codes <- c(
  "invalid_config", "invalid_url", "unsupported_config",
  "client_closed", "invalid_client"
)
.hgvs_limit_codes <- c("limit_exceeded", "limit.indel_span", "response_too_large")
.hgvs_input_codes <- c("invalid_input", "unsupported_syntax")
.hgvs_auth_codes <- c("auth_required", "invalid_api_key", "forbidden")
.hgvs_rate_limit_codes <- c("rate_limited", "concurrency_limited")

.hgvs_error_subclass <- function(status, code) {
  if (!is.null(status) && status %in% c(401L, 403L)) {
    return("hgvs_auth_error")
  }
  if (!is.null(status) && identical(status, 429L)) {
    return("hgvs_rate_limit_error")
  }
  if ((!is.null(status) && identical(status, 413L)) || code %in% .hgvs_limit_codes) {
    return("hgvs_limit_error")
  }
  if (code %in% .hgvs_config_codes) {
    return("hgvs_config_error")
  }
  if (code %in% .hgvs_input_codes) {
    return("hgvs_invalid_input_error")
  }
  if (identical(code, "reference_mismatch")) {
    return("hgvs_reference_mismatch_error")
  }
  if (code %in% c("not_found", "gene_not_found")) {
    return("hgvs_not_found_error")
  }
  if ((!is.null(status) && status >= 500L && status <= 599L) || code %in% .hgvs_transport_codes) {
    return("hgvs_transport_error")
  }
  if (code %in% .hgvs_auth_codes) {
    return("hgvs_auth_error")
  }
  if (code %in% .hgvs_rate_limit_codes) {
    return("hgvs_rate_limit_error")
  }
  NULL
}

.hgvs_make_condition <- function(err, call = NULL) {
  status <- err$status
  code <- if (is.null(err$code)) "hgvs_error" else as.character(err$code)[[1L]]
  msg <- if (is.null(err$message)) code else as.character(err$message)[[1L]]
  subcls <- .hgvs_error_subclass(status, code)
  classes <- c(subcls, "hgvs_error", "error", "condition")
  fields <- list(
    message = msg,
    call = call,
    code = code,
    details = err$details,
    request_id = err$request_id,
    status = status,
    docs_url = err$docs_url,
    completed = .hgvs_number_rows(err$completed),
    first_unfinished = err$first_unfinished
  )
  if (!is.null(err$more)) {
    fields$more <- err$more
  }
  structure(fields, class = classes)
}

.hgvs_stop_config <- function(code, message, call = NULL) {
  stop(
    .hgvs_make_condition(
      list(
        status = NULL,
        code = code,
        message = message,
        details = NULL,
        request_id = NULL,
        docs_url = NULL,
        completed = NULL,
        first_unfinished = NULL
      ),
      call = call
    )
  )
}
