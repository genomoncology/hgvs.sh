# Session configuration, isolated clients, and interrupt-safe call completion.

.hgvs_env_keys <- c(
  "HGVS_URL", "HGVS_ALLOW_INSECURE_HTTP", "HGVS_CONFIG", "HGVS_PROFILE", "HGVS_ASSEMBLY",
  "HGVS_FIELDS",
  "HGVS_BATCH_SIZE", "HGVS_PARALLEL", "HGVS_MAX_RETRIES", "HGVS_TIMEOUT_MS",
  "HGVS_API_KEY", "XDG_CONFIG_HOME", "HOME", if (.Platform$OS.type == "windows") "APPDATA"
)

.hgvs_session <- new.env(parent = emptyenv())
.hgvs_session$client <- NULL
.hgvs_session$explicit <- FALSE
.hgvs_session$env_snapshot <- NULL

.hgvs_env_snapshot <- function() {
  Sys.getenv(.hgvs_env_keys, unset = NA_character_)
}

.hgvs_check_client_ptr <- function(client) {
  if (!inherits(client, "hgvs_client")) {
    .hgvs_stop_config("invalid_client", "client must be created with hgvs_client().")
  }
  ptr <- client$ptr
  if (.Call(hgvssh_is_null_extptr, ptr)) {
    .hgvs_stop_config(
      "invalid_client",
      paste(
        "This hgvs client was restored from a serialized object (such as saveRDS/readRDS)",
        "and can no longer be used. Create a new client with hgvs_client()."
      )
    )
  }
  ptr
}

.hgvs_await_and_finish <- function(res) {
  if (identical(res$state, "pending")) {
    handle <- res$handle
    on.exit(.Call(savvy_hgvs_native_pending_cancel__impl, handle), add = TRUE)
    repeat {
      # Zero Rust frames are on the stack here, so R_CheckUserInterrupt() can
      # unwind safely through R's on.exit() cancel handler.
      .Call(hgvssh_check_interrupt)
      res <- .Call(savvy_hgvs_native_pending_poll__impl, handle, 50L)
      if (!identical(res$state, "pending")) {
        on.exit()
        break
      }
    }
  }
  if (identical(res$state, "ok")) {
    return(res$value)
  }
  stop(.hgvs_make_condition(res$error))
}

.hgvs_get_session_client <- function() {
  if (isTRUE(.hgvs_session$explicit) && !is.null(.hgvs_session$client)) {
    return(.hgvs_session$client)
  }
  snap <- .hgvs_env_snapshot()
  if (!is.null(.hgvs_session$client) && identical(.hgvs_session$env_snapshot, snap)) {
    return(.hgvs_session$client)
  }
  cli <- hgvs_client()
  .hgvs_session$client <- cli
  .hgvs_session$env_snapshot <- snap
  cli
}

.hgvs_resolve_client <- function(client) {
  if (is.null(client)) {
    return(.hgvs_get_session_client())
  }
  client
}

hgvs_client <- function(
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
) {
  opts <- list(
    url = url,
    config = config,
    profile = profile,
    assembly = assembly,
    fields = fields,
    batch_size = batch_size,
    parallel = parallel,
    max_retries = max_retries,
    timeout_ms = timeout_ms,
    api_key = api_key,
    allow_insecure_http = allow_insecure_http
  )
  res <- .Call(savvy_hgvs_native_client_new__impl, opts)
  ptr <- .hgvs_await_and_finish(res)
  structure(list(ptr = ptr), class = "hgvs_client")
}

hgvs_configure <- function(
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
) {
  has_explicit <- any(
    !vapply(
      list(
        url, config, profile, assembly,
        fields, batch_size, parallel, max_retries, timeout_ms, api_key,
        allow_insecure_http
      ),
      is.null,
      logical(1L)
    )
  )
  if (!has_explicit) {
    .hgvs_session$client <- NULL
    .hgvs_session$explicit <- FALSE
    .hgvs_session$env_snapshot <- NULL
    return(invisible(NULL))
  }
  cli <- hgvs_client(
    url = url,
    config = config,
    profile = profile,
    assembly = assembly,
    fields = fields,
    batch_size = batch_size,
    parallel = parallel,
    max_retries = max_retries,
    timeout_ms = timeout_ms,
    api_key = api_key,
    allow_insecure_http = allow_insecure_http
  )
  .hgvs_session$client <- cli
  .hgvs_session$explicit <- TRUE
  .hgvs_session$env_snapshot <- NULL
  invisible(cli)
}

close.hgvs_client <- function(con, ...) {
  if (!inherits(con, "hgvs_client")) {
    return(invisible(NULL))
  }
  if (!.Call(hgvssh_is_null_extptr, con$ptr)) {
    .Call(savvy_hgvs_native_client_close__impl, con$ptr)
  }
  invisible(NULL)
}

print.hgvs_client <- function(x, ...) {
  valid <- !.Call(hgvssh_is_null_extptr, x$ptr)
  status <- if (valid) "active" else "serialized/invalid"
  cat(sprintf("<hgvs_client (%s)>\n", status))
  invisible(x)
}
