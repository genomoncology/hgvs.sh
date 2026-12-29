//! Thin registered C binding delegating HTTP, settings, retries, and validation to `hgvs-sh`.

mod client;
mod convert;
mod errors;
/// File operations registered with R.
pub mod files;
mod frames;

use client::{
    CallOutcome, ClientInner, INITIAL_WAIT, PendingInner, PollResult, RowOutcome, VectorOutcome,
    collect_batch, collect_gene, empty_or_na_outcome, execute_vector,
};
use convert::call_outcome_to_owned;
use errors::{error_envelope, local_error_envelope, ok_extptr_envelope, pending_extptr_envelope};
use hgvs_sh::{
    AnnotationRequest, BatchRequest, CToGBatchRequest, CToGRequest, CToPBatchRequest, CToPRequest,
    Client, ClientOptions, Failure, GToCBatchRequest, GToCRequest, GeneRequest,
    NormalizeBatchRequest, NormalizeRequest, OpenWith, Opened, ParChromosome, SearchBatchRequest,
    SearchRequest, Shift, Transcripts, TranscriptsBatchRequest, TranscriptsRequest,
    ValidationBatchRequest, ValidationRequest,
};
use savvy::{
    IntegerSexp, ListSexp, LogicalSexp, NotAvailableValue, OwnedListSexp, OwnedStringSexp,
    RealSexp, Result, Sexp, StringSexp, savvy,
};
use std::{
    fmt,
    num::{NonZeroU32, NonZeroUsize},
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::Duration,
};

fn config_failure(message: &str) -> Failure {
    Failure {
        status: None,
        body: Box::new(hgvs_sh::ErrorEnvelope::new("invalid_config", message)),
    }
}

fn opt_string(opts: &ListSexp, key: &str) -> std::result::Result<Option<String>, Failure> {
    let Some(sexp) = opts.get(key) else {
        return Ok(None);
    };
    if sexp.is_null() {
        return Ok(None);
    }
    let vec = StringSexp::try_from(sexp)
        .map_err(|_| config_failure(&format!("{key} must be a character scalar.")))?;
    if vec.len() != 1 {
        return Err(config_failure(&format!(
            "{key} must be a single character string."
        )));
    }
    let Some(first) = vec.iter().next() else {
        return Ok(None);
    };
    if first.is_na() {
        return Err(config_failure(&format!("{key} must not be NA.")));
    }
    Ok(Some(first.to_owned()))
}

fn opt_string_vec(opts: &ListSexp, key: &str) -> std::result::Result<Option<Vec<String>>, Failure> {
    let Some(sexp) = opts.get(key) else {
        return Ok(None);
    };
    if sexp.is_null() {
        return Ok(None);
    }
    let vec = StringSexp::try_from(sexp)
        .map_err(|_| config_failure(&format!("{key} must be a character vector.")))?;
    let mut items = Vec::with_capacity(vec.len());
    for entry in vec.iter() {
        if entry.is_na() {
            return Err(config_failure(&format!("{key} entries must not be NA.")));
        }
        items.push(entry.to_owned());
    }
    Ok(Some(items))
}

fn opt_transcripts(opts: &ListSexp) -> std::result::Result<Transcripts, Failure> {
    let Some(sexp) = opts.get("transcripts") else {
        return Ok(Transcripts::Canonical);
    };
    if sexp.is_null() {
        return Ok(Transcripts::Canonical);
    }
    let vec = StringSexp::try_from(sexp)
        .map_err(|_| config_failure("transcripts must be a character vector."))?;
    let mut items = Vec::with_capacity(vec.len());
    for entry in vec.iter() {
        if entry.is_na() {
            return Err(config_failure("transcripts entries must not be NA."));
        }
        items.push(entry.to_owned());
    }
    if items.len() == 1 {
        match items.first().map(String::as_str) {
            Some("canonical") => return Ok(Transcripts::Canonical),
            Some("all") => return Ok(Transcripts::All),
            _ => {}
        }
    }
    Ok(Transcripts::List(items))
}

fn opt_bool(opts: &ListSexp, key: &str) -> std::result::Result<Option<bool>, Failure> {
    let Some(sexp) = opts.get(key) else {
        return Ok(None);
    };
    if sexp.is_null() {
        return Ok(None);
    }
    let vec = LogicalSexp::try_from(sexp)
        .map_err(|_| config_failure(&format!("{key} must be a logical scalar.")))?;
    if vec.len() != 1 {
        return Err(config_failure(&format!("{key} must be a logical scalar.")));
    }
    let Some(raw) = vec.as_slice_raw().first().copied() else {
        return Ok(None);
    };
    if raw.is_na() {
        return Err(config_failure(&format!("{key} must not be NA.")));
    }
    Ok(Some(raw != 0))
}

fn opt_i64(opts: &ListSexp, key: &str) -> std::result::Result<Option<i64>, Failure> {
    let Some(sexp) = opts.get(key) else {
        return Ok(None);
    };
    if sexp.is_null() {
        return Ok(None);
    }
    if sexp.get_class().is_some() || sexp.get_dim().is_some() {
        return Err(config_failure(&format!("{key} must be a plain number.")));
    }
    if let Ok(ints) = IntegerSexp::try_from(sexp) {
        if ints.len() != 1 {
            return Err(config_failure(&format!("{key} must be a single integer.")));
        }
        let Some(val) = ints.as_slice().first().copied() else {
            return Ok(None);
        };
        if val.is_na() {
            return Err(config_failure(&format!("{key} must not be NA.")));
        }
        return Ok(Some(i64::from(val)));
    }
    let Some(sexp2) = opts.get(key) else {
        return Ok(None);
    };
    if let Ok(reals) = RealSexp::try_from(sexp2) {
        if reals.len() != 1 {
            return Err(config_failure(&format!("{key} must be a single integer.")));
        }
        let Some(val) = reals.as_slice().first().copied() else {
            return Ok(None);
        };
        if val.is_na() || !val.is_finite() || val.fract() != 0.0 {
            return Err(config_failure(&format!("{key} must be a whole number.")));
        }
        if val < (i64::MIN as f64) || val >= (i64::MAX as f64) {
            return Err(config_failure(&format!("{key} is out of range.")));
        }
        return Ok(Some(val as i64));
    }
    Err(config_failure(&format!("{key} must be a numeric scalar.")))
}

fn parse_nonzero_usize(
    value: Option<i64>,
    name: &str,
) -> std::result::Result<Option<NonZeroUsize>, Failure> {
    let Some(raw) = value else {
        return Ok(None);
    };
    usize::try_from(raw)
        .ok()
        .and_then(NonZeroUsize::new)
        .map(Some)
        .ok_or_else(|| {
            config_failure(&format!(
                "{name} must be a positive whole number (1 or greater)."
            ))
        })
}

fn parse_nonzero_u32(
    value: Option<i64>,
    name: &str,
) -> std::result::Result<Option<NonZeroU32>, Failure> {
    let Some(raw) = value else {
        return Ok(None);
    };
    u32::try_from(raw)
        .ok()
        .and_then(NonZeroU32::new)
        .map(Some)
        .ok_or_else(|| {
            config_failure(&format!(
                "{name} must be a whole number of milliseconds from 1 to 4294967295."
            ))
        })
}

fn parse_u32(value: Option<i64>, name: &str) -> std::result::Result<Option<u32>, Failure> {
    let Some(raw) = value else {
        return Ok(None);
    };
    u32::try_from(raw).map(Some).map_err(|_| {
        config_failure(&format!(
            "{name} must be a whole number from 0 to 4294967295."
        ))
    })
}

fn parse_enum<T: std::str::FromStr>(raw: &str, message: &str) -> std::result::Result<T, Failure> {
    raw.parse().map_err(|_| config_failure(message))
}

fn read_variants(variants: StringSexp) -> Vec<Option<String>> {
    let mut out = Vec::with_capacity(variants.len());
    for item in variants.iter() {
        if item.is_na() {
            out.push(None);
        } else {
            out.push(Some(item.to_owned()));
        }
    }
    out
}

fn has_any_non_na(inputs: &[Option<String>]) -> bool {
    inputs.iter().any(Option::is_some)
}

fn build_client_options(opts: &ListSexp) -> std::result::Result<ClientOptions, Failure> {
    Ok(ClientOptions {
        url: opt_string(opts, "url")?,
        allow_insecure_http: opt_bool(opts, "allow_insecure_http")?,
        config: opt_string(opts, "config")?.map(PathBuf::from),
        profile: opt_string(opts, "profile")?,
        assembly: opt_string(opts, "assembly")?,
        fields: opt_string_vec(opts, "fields")?,
        batch_size: parse_nonzero_usize(opt_i64(opts, "batch_size")?, "batch_size")?,
        parallel: parse_nonzero_usize(opt_i64(opts, "parallel")?, "parallel")?,
        max_retries: parse_u32(opt_i64(opts, "max_retries")?, "max_retries")?,
        timeout_ms: parse_nonzero_u32(opt_i64(opts, "timeout_ms")?, "timeout_ms")?,
        api_key: opt_string(opts, "api_key")?,
    })
}

fn start_or_finish(
    client: Client,
    work: impl FnOnce(Client) -> CallOutcome + Send + 'static,
) -> Result<OwnedListSexp> {
    let mut pending = match PendingInner::start(client, work) {
        Ok(p) => p,
        Err(failure) => return error_envelope(failure, None, None),
    };
    match pending.poll(INITIAL_WAIT) {
        PollResult::Done(outcome) => call_outcome_to_owned(*outcome),
        PollResult::Panicked => {
            local_error_envelope("connection_error", "Request worker failed unexpectedly.")
        }
        PollResult::Running => pending_extptr_envelope(ffi::PendingCall {
            inner: Mutex::new(pending),
        }),
    }
}

fn resolve_assembly(client: &ClientInner, opts: &ListSexp) -> std::result::Result<String, Failure> {
    let requested = opt_string(opts, "assembly")?;
    client
        .settings()
        .assembly_or_default(requested.as_deref())
        .map(str::to_owned)
}

/// The build that this call names, if any.
fn named_assembly(
    client: &ClientInner,
    opts: &ListSexp,
) -> std::result::Result<Option<String>, Failure> {
    let is_named = opt_string(opts, "assembly")?.is_some();
    Ok(Some(resolve_assembly(client, opts)?).filter(|_| is_named))
}

fn gene_request(
    client: &ClientInner,
    gene: StringSexp,
    opts: &ListSexp,
) -> std::result::Result<(Client, GeneRequest), Failure> {
    let assembly = resolve_assembly(client, opts)?;
    let gene = gene.iter().next().unwrap_or_default();
    let request = GeneRequest::new(gene).assembly(assembly);
    Ok((client.current_client()?, request))
}

/// The answer's variant and build, and what the line says to ask for.
fn open_request(
    client: &ClientInner,
    opts: &ListSexp,
) -> std::result::Result<(Client, String, String, OpenWith), Failure> {
    let open = OpenWith {
        fields: opt_string_vec(opts, "fields")?,
        transcripts: opt_string(opts, "transcripts")?,
        address: opt_string(opts, "address")?,
        ..OpenWith::default()
    };
    let variant = opt_string(opts, "variant")?.unwrap_or_default();
    let assembly = opt_string(opts, "assembly")?.unwrap_or_default();
    Ok((client.current_client()?, variant, assembly, open))
}

/// Registered FFI entry points generated by `savvy` procedural macros.
pub mod ffi {
    use super::{
        AnnotationRequest, BatchRequest, CToGBatchRequest, CToGRequest, CToPBatchRequest,
        CToPRequest, CallOutcome, ClientInner, Duration, GToCBatchRequest, GToCRequest, ListSexp,
        Mutex, NormalizeBatchRequest, NormalizeRequest, Opened, OwnedListSexp, OwnedStringSexp,
        ParChromosome, PendingInner, PoisonError, PollResult, Result, RowOutcome,
        SearchBatchRequest, SearchRequest, Sexp, Shift, StringSexp, TranscriptsBatchRequest,
        TranscriptsRequest, ValidationBatchRequest, ValidationRequest, VectorOutcome,
        build_client_options, call_outcome_to_owned, collect_batch, collect_gene,
        empty_or_na_outcome, error_envelope, execute_vector, fmt, gene_request, has_any_non_na,
        local_error_envelope, named_assembly, ok_extptr_envelope, open_request, opt_bool,
        opt_string, opt_string_vec, opt_transcripts, parse_enum, read_variants, savvy,
        start_or_finish,
    };

    /// Opaque R external pointer wrapping a configured `hgvs-sh` client pool.
    #[savvy]
    pub struct NativeClient {
        pub(super) inner: ClientInner,
    }

    impl fmt::Debug for NativeClient {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("NativeClient")
                .field("inner", &self.inner)
                .finish()
        }
    }

    /// Opaque R external pointer wrapping an in-flight background HTTP request.
    #[savvy]
    pub struct PendingCall {
        pub(super) inner: Mutex<PendingInner>,
    }

    impl fmt::Debug for PendingCall {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("PendingCall").finish_non_exhaustive()
        }
    }

    /// Create a configured client, returning an ok/error envelope without raising via longjmp.
    #[savvy]
    pub fn hgvs_native_client_new(opts: ListSexp) -> Result<Sexp> {
        let options = match build_client_options(&opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let settings = match options.resolve_with_env() {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inner = match ClientInner::new(settings) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let client = NativeClient { inner };
        ok_extptr_envelope(client)?.into()
    }

    /// Close a client's connection pool.
    #[savvy]
    pub fn hgvs_native_client_close(client: &NativeClient) -> Result<()> {
        client.inner.close();
        Ok(())
    }

    /// Fetch `/info` service capabilities on demand.
    #[savvy]
    pub fn hgvs_native_info(client: &NativeClient) -> Result<Sexp> {
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, |c| CallOutcome::Info(c.info()))?.into()
    }

    /// Vectorized `POST /parse`.
    #[savvy]
    pub fn hgvs_native_parse(client: &NativeClient, variants: StringSexp) -> Result<Sexp> {
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::Parse(empty_or_na_outcome(inputs.len())))?
                .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| c.parse(variant).map(|r| r.result),
                |batch| collect_batch(c.parse_batch(batch)),
            );
            CallOutcome::Parse(outcome)
        })?
        .into()
    }

    /// Vectorized `POST /validate`.
    #[savvy]
    pub fn hgvs_native_validate(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let check_ref = match opt_bool(&opts, "check_ref") {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::Validate(empty_or_na_outcome(
                inputs.len(),
            )))?
            .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    let mut req =
                        ValidationRequest::new(variant).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = check_ref {
                        req = req.check_ref(flag);
                    }
                    c.validate(req).map(|r| r.result)
                },
                |batch| {
                    let mut req =
                        ValidationBatchRequest::new(batch).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = check_ref {
                        req = req.check_ref(flag);
                    }
                    collect_batch(c.validate_batch(req))
                },
            );
            CallOutcome::Validate(outcome)
        })?
        .into()
    }

    /// Vectorized `POST /normalize`.
    #[savvy]
    pub fn hgvs_native_normalize(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let shift: Option<Shift> = match opt_string(&opts, "shift") {
            Ok(Some(raw)) => match parse_enum(&raw, "Invalid shift. Choose 3prime or 5prime.") {
                Ok(val) => Some(val),
                Err(failure) => return error_envelope(failure, None, None)?.into(),
            },
            Ok(None) => None,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::Normalize(empty_or_na_outcome(
                inputs.len(),
            )))?
            .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    let mut req =
                        NormalizeRequest::new(variant).assembly_if_named(assembly.as_deref());
                    if let Some(direction) = shift {
                        req = req.shift(direction);
                    }
                    c.normalize(req).map(|r| r.result)
                },
                |batch| {
                    let mut req =
                        NormalizeBatchRequest::new(batch).assembly_if_named(assembly.as_deref());
                    if let Some(direction) = shift {
                        req = req.shift(direction);
                    }
                    collect_batch(c.normalize_batch(req))
                },
            );
            CallOutcome::Normalize(outcome)
        })?
        .into()
    }

    /// Vectorized `POST /search`.
    #[savvy]
    pub fn hgvs_native_search(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::Search(empty_or_na_outcome(inputs.len())))?
                .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    c.search(SearchRequest::new(variant).assembly_if_named(assembly.as_deref()))
                        .map(|r| r.result)
                },
                |batch| {
                    collect_batch(c.search_batch(
                        SearchBatchRequest::new(batch).assembly_if_named(assembly.as_deref()),
                    ))
                },
            );
            CallOutcome::Search(outcome)
        })?
        .into()
    }

    /// A gene's totals, `GET /gene/{gene}`.
    #[savvy]
    pub fn hgvs_native_gene(
        client: &NativeClient,
        gene: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let (http, request) = match gene_request(&client.inner, gene, &opts) {
            Ok(both) => both,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, |c| {
            CallOutcome::Gene(c.gene(request).map(|answer| Box::new(answer.result)))
        })?
        .into()
    }

    /// All listed variants of a gene, from as many pages as it has.
    #[savvy]
    pub fn hgvs_native_gene_variants(
        client: &NativeClient,
        gene: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let (http, request) = match gene_request(&client.inner, gene, &opts) {
            Ok(both) => both,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| collect_gene(&c, request))?.into()
    }

    /// Vectorized `POST /transcripts`.
    #[savvy]
    pub fn hgvs_native_transcripts(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::Transcripts(empty_or_na_outcome(
                inputs.len(),
            )))?
            .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    c.transcripts(
                        TranscriptsRequest::new(variant).assembly_if_named(assembly.as_deref()),
                    )
                    .map(|r| r.result)
                },
                |batch| {
                    collect_batch(c.transcripts_batch(
                        TranscriptsBatchRequest::new(batch).assembly_if_named(assembly.as_deref()),
                    ))
                },
            );
            CallOutcome::Transcripts(outcome)
        })?
        .into()
    }

    /// Vectorized `POST /map/g-to-c`.
    #[savvy]
    pub fn hgvs_native_g_to_c(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let transcript = match opt_string(&opts, "transcript") {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let normalize = match opt_bool(&opts, "normalize") {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::GToC(empty_or_na_outcome(inputs.len())))?
                .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    let mut req = GToCRequest::new(variant).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = normalize {
                        req = req.normalize(flag);
                    }
                    if let Some(transcript) = &transcript {
                        req = req.transcript(transcript);
                    }
                    c.g_to_c(req).map(|r| r.result)
                },
                |batch| {
                    let mut req =
                        GToCBatchRequest::new(batch).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = normalize {
                        req = req.normalize(flag);
                    }
                    if let Some(transcript) = &transcript {
                        req = req.transcript(transcript);
                    }
                    collect_batch(c.g_to_c_batch(req))
                },
            );
            CallOutcome::GToC(outcome)
        })?
        .into()
    }

    /// Vectorized `POST /map/c-to-g`.
    #[savvy]
    pub fn hgvs_native_c_to_g(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let in_par: Option<ParChromosome> = match opt_string(&opts, "in_par") {
            Ok(Some(raw)) => match parse_enum(&raw, "Invalid in_par. Choose X or Y.") {
                Ok(val) => Some(val),
                Err(failure) => return error_envelope(failure, None, None)?.into(),
            },
            Ok(None) => None,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let normalize = match opt_bool(&opts, "normalize") {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::CToG(empty_or_na_outcome(inputs.len())))?
                .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    let mut req = CToGRequest::new(variant).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = normalize {
                        req = req.normalize(flag);
                    }
                    if let Some(par) = in_par {
                        req = req.in_par(par);
                    }
                    c.c_to_g(req).map(|r| r.result)
                },
                |batch| {
                    let mut req =
                        CToGBatchRequest::new(batch).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = normalize {
                        req = req.normalize(flag);
                    }
                    if let Some(par) = in_par {
                        req = req.in_par(par);
                    }
                    collect_batch(c.c_to_g_batch(req))
                },
            );
            CallOutcome::CToG(outcome)
        })?
        .into()
    }

    /// Vectorized `POST /map/c-to-p`.
    #[savvy]
    pub fn hgvs_native_c_to_p(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let three_letter = match opt_bool(&opts, "three_letter") {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let predicted = match opt_bool(&opts, "predicted") {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::CToP(empty_or_na_outcome(inputs.len())))?
                .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    let mut req = CToPRequest::new(variant).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = three_letter {
                        req = req.three_letter(flag);
                    }
                    if let Some(flag) = predicted {
                        req = req.predicted(flag);
                    }
                    c.c_to_p(req).map(|r| r.result)
                },
                |batch| {
                    let mut req =
                        CToPBatchRequest::new(batch).assembly_if_named(assembly.as_deref());
                    if let Some(flag) = three_letter {
                        req = req.three_letter(flag);
                    }
                    if let Some(flag) = predicted {
                        req = req.predicted(flag);
                    }
                    collect_batch(c.c_to_p_batch(req))
                },
            );
            CallOutcome::CToP(outcome)
        })?
        .into()
    }

    /// Vectorized `POST /annotate`.
    #[savvy]
    pub fn hgvs_native_annotate(
        client: &NativeClient,
        variants: StringSexp,
        opts: ListSexp,
    ) -> Result<Sexp> {
        let assembly = match named_assembly(&client.inner, &opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let transcripts_raw = match opt_transcripts(&opts) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let transcripts = match client.inner.settings().check_transcripts(transcripts_raw) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let req_fields = match opt_string_vec(&opts, "fields") {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let asked = match client.inner.settings().check_fields(req_fields) {
            Ok(val) => val,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let fields = asked
            .clone()
            .or_else(|| client.inner.settings().chosen_fields().cloned());
        let inputs = read_variants(variants);
        if !has_any_non_na(&inputs) {
            return call_outcome_to_owned(CallOutcome::Annotate {
                fields,
                outcome: empty_or_na_outcome(inputs.len()),
            })?
            .into();
        }
        let http = match client.inner.current_client() {
            Ok(c) => c,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        start_or_finish(http, move |c| {
            let outcome = execute_vector(
                inputs,
                |variant| {
                    c.annotate(
                        AnnotationRequest::new(variant)
                            .assembly_if_named(assembly.as_deref())
                            .transcripts(transcripts.clone())
                            .fields_if_named(asked.clone()),
                    )
                    .map(|r| r.result)
                },
                |batch| {
                    collect_batch(
                        c.annotate_batch(
                            BatchRequest::new(batch)
                                .assembly_if_named(assembly.as_deref())
                                .transcripts(transcripts.clone())
                                .fields_if_named(asked.clone()),
                        ),
                    )
                },
            );
            CallOutcome::Annotate { fields, outcome }
        })?
        .into()
    }

    /// What stands behind a line of a summary: a variant or a gene.
    #[savvy]
    pub fn hgvs_native_open_line(client: &NativeClient, opts: ListSexp) -> Result<Sexp> {
        let (http, variant, assembly, open) = match open_request(&client.inner, &opts) {
            Ok(all) => all,
            Err(failure) => return error_envelope(failure, None, None)?.into(),
        };
        let fields = open
            .fields
            .clone()
            .unwrap_or_else(hgvs_sh::OpenWith::address_fields);
        start_or_finish(http, move |c| {
            match c.open_with(&variant, &assembly, &open) {
                Ok(Opened::Variant(answer)) => CallOutcome::Annotate {
                    fields: Some(fields),
                    outcome: VectorOutcome::Done(vec![RowOutcome::Ok(*answer)]),
                },
                Ok(Opened::Gene(gene)) => CallOutcome::Gene(Ok(gene)),
                Err(failure) => CallOutcome::Gene(Err(failure)),
            }
        })?
        .into()
    }

    /// Poll a pending background call for up to `timeout_ms` milliseconds.
    #[savvy]
    pub fn hgvs_native_pending_poll(pending: &PendingCall, timeout_ms: i32) -> Result<Sexp> {
        let ms = u64::try_from(timeout_ms).unwrap_or(50).clamp(1, 250);
        let step = {
            let mut guard = pending.inner.lock().unwrap_or_else(PoisonError::into_inner);
            guard.poll(Duration::from_millis(ms))
        };
        match step {
            PollResult::Running => {
                let mut env = OwnedListSexp::new(1, true)?;
                env.set_name_and_value(0, "state", OwnedStringSexp::try_from_scalar("pending")?)?;
                env.into()
            }
            PollResult::Done(outcome) => call_outcome_to_owned(*outcome)?.into(),
            PollResult::Panicked => {
                local_error_envelope("connection_error", "Request worker failed unexpectedly.")?
                    .into()
            }
        }
    }

    /// Cancel a pending background call and join its worker thread.
    #[savvy]
    pub fn hgvs_native_pending_cancel(pending: &PendingCall) -> Result<()> {
        let mut guard = pending.inner.lock().unwrap_or_else(PoisonError::into_inner);
        guard.cancel();
        Ok(())
    }
}
