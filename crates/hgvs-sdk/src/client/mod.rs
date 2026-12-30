mod atomic;
mod bgzf;
mod chunk;
mod files;
pub use files::{Cancel, VcfError};
#[cfg(windows)]
pub use files::{disk_path, same_file};
#[cfg(feature = "excel")]
#[doc(hidden)]
pub mod file_worker;
#[cfg(feature = "excel")]
mod table;
#[cfg(feature = "excel")]
pub use table::{AboutTable, Asking, Table, TableCommand, TableError, TableOptions, TableView};
mod vcf;
pub use vcf::{
    BeforeSaving, LookUps, LookingUp, PedFile, SaveAs, SaveFormat, SaveWhat, Saved, SavingNow,
    Selection, Vcf, VcfAbout, VcfProgress, VcfRows, VcfView, ViewRow, rough_time,
};
mod gene;
pub use gene::GeneVariants;
mod glance;
pub use glance::Opened;
mod limits;
mod mapping;
mod pipe;
mod queue;
pub use queue::BatchQueue;
mod retry;
mod search;
pub use retry::RetryPolicy;
use search::check_name;
mod selection;
mod sort;
#[doc(hidden)]
pub mod tsv;
mod typed;
#[doc(hidden)]
pub mod vcf_stream;
pub use selection::{ClientOptions, OutputFormat, ResolvedSettings, SettingFailure, SettingOrigin};
use typed::Answer;

use crate::core::{decode, decode_answer};
use crate::{
    Annotation, AnnotationBatchResponse, AnnotationRequest, AnnotationResult, BatchItem,
    BatchRequest, ErrorEnvelope, NormalizeBatchRequest, NormalizeBatchResponse, NormalizeRequest,
    NormalizeResponse, NormalizeResult, ParseBatchRequest, ParseBatchResponse, ParseRequest,
    ParseResponse, ParseResult, ServiceInfo, Transcripts, TranscriptsBatchRequest,
    TranscriptsRequest, ValidationBatchRequest, ValidationBatchResponse, ValidationRequest,
    ValidationResponse, ValidationResult,
    core::{
        annotate::{WireAnnotationRequest, WireBatchRequest, transcripts_fields},
        defaults,
        normalize::{WireNormalizeBatchRequest, WireNormalizeRequest},
        parse::{WireParseBatchRequest, WireParseRequest},
        transcripts::{WireTranscriptsBatchRequest, WireTranscriptsRequest},
        validate::{WireValidationBatchRequest, WireValidationRequest},
    },
};
use flate2::read::MultiGzDecoder;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fmt,
    io::Read,
    num::NonZeroUsize,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use ureq::{
    Agent, Body,
    http::{Response, Uri},
    tls::{RootCerts, TlsConfig},
};

/// Take this out when the public service opens. Until then every request to it fails.
const NOT_LIVE: &str = "https://hgvs.sh isn't live yet. Set the address of a service you can use with the url setting or HGVS_URL.";

// Service metadata is a single small document. A lookup reply can carry 25 large deletions
// or 1,000 answers of 8 KB each. A batch whose reply is larger still is sent again in parts.
const INFO_RESPONSE_LIMIT: u64 = 1024 * 1024;
const LOOKUP_RESPONSE_LIMIT: u64 = 8 * 1024 * 1024;

/// Read a reply, packed or not. The limit counts what it unpacks to, and unpacking stops there.
///
/// The HTTP library can unpack too. Its limit counts the bytes on the line, and it would bring a
/// second unpacker, which would then also read people's files.
fn read_unpacked(reply: &mut Response<Body>, limit: u64) -> Result<Vec<u8>, ureq::Error> {
    let packing = reply.headers().get("Content-Encoding");
    let is_packed = packing.is_some_and(|how| how.as_bytes().eq_ignore_ascii_case(b"gzip"));
    let mut bytes = Vec::new();
    let (reader, most) = (reply.body_mut().as_reader(), limit.saturating_add(1));
    if is_packed {
        MultiGzDecoder::new(reader)
            .take(most)
            .read_to_end(&mut bytes)?;
    } else {
        reader.take(most).read_to_end(&mut bytes)?;
    }
    if u64::try_from(bytes.len()).is_ok_and(|length| length <= limit) {
        return Ok(bytes);
    }
    Err(ureq::Error::BodyExceedsLimit(limit))
}

/// Failed lookup with the HTTP status, if a reply arrived.
#[derive(Debug)]
pub struct Failure {
    /// HTTP status, absent for configuration and transport failures.
    pub status: Option<u16>,
    /// Structured diagnostic.
    pub body: Box<ErrorEnvelope>,
}

pub(super) fn host_and_port(uri: &Uri) -> String {
    let Some(authority) = uri.authority() else {
        return "the service".to_owned();
    };
    let host = authority.host();
    let port = authority.port_u16().or_else(|| match uri.scheme_str() {
        Some("https") => Some(443),
        Some("http") => Some(80),
        _ => None,
    });
    match port {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

fn is_default_service(endpoint: &Uri) -> bool {
    format!("https://{}", endpoint.host().unwrap_or_default()) == selection::DEFAULT_URL
}

impl Failure {
    /// Machine-readable reason code (for example `"invalid_input"` or `"timeout"`).
    pub fn code(&self) -> &str {
        &self.body.error.code
    }

    /// HTTP status code, absent for local configuration and transport failures.
    pub fn status(&self) -> Option<u16> {
        self.status
    }

    /// Human-readable diagnostic message.
    pub fn message(&self) -> &str {
        &self.body.error.message
    }

    /// Correlation identifier supplied by the service, if any.
    pub fn request_id(&self) -> Option<&str> {
        self.body.error.request_id.as_deref()
    }

    /// Structured diagnostic details supplied by the service, if any.
    pub fn details(&self) -> Option<&serde_json::Value> {
        self.body.error.details.as_ref()
    }

    /// Link to the service's error reference, if supplied.
    pub fn docs_url(&self) -> Option<&str> {
        self.body.error.docs_url.as_deref()
    }

    fn local(code: &str, message: &str) -> Self {
        Self {
            status: None,
            body: Box::new(ErrorEnvelope::new(code, message)),
        }
    }

    fn invalid_response(status: u16, request_id: Option<&str>) -> Self {
        let mut failure = Failure::local(
            "invalid_response",
            &format!("Unexpected service response (HTTP {status})"),
        );
        failure.status = Some(status);
        failure.body.error.request_id = request_id.map(str::to_owned);
        failure
    }

    pub(super) fn timeout(endpoint: &Uri) -> Self {
        if is_default_service(endpoint) {
            return Self::local("timeout", NOT_LIVE);
        }
        let target = host_and_port(endpoint);
        Self::local(
            "timeout",
            &format!("Request to {target} timed out. Retry or raise the timeout."),
        )
    }

    pub(super) fn transport(endpoint: &Uri, error: ureq::Error) -> Self {
        let target = host_and_port(endpoint);
        match error {
            ureq::Error::Timeout(_) => Self::timeout(endpoint),
            ureq::Error::RedirectFailed | ureq::Error::TooManyRedirects => Self::redirect(endpoint),
            _ if is_default_service(endpoint) => Self::local("connection_error", NOT_LIVE),
            ureq::Error::Io(ref err) if err.kind() == std::io::ErrorKind::ConnectionRefused => {
                Self::local(
                    "connection_error",
                    &format!(
                        "Could not connect to {target} (connection refused). Check the url setting or HGVS_URL."
                    ),
                )
            }
            ureq::Error::ConnectionFailed => Self::local(
                "connection_error",
                &format!("Could not connect to {target}. Check the url setting or HGVS_URL."),
            ),
            ureq::Error::HostNotFound => Self::local(
                "connection_error",
                &format!("Could not resolve host {target}. Check the url setting or HGVS_URL."),
            ),
            ureq::Error::Tls(_) => Self::local(
                "connection_error",
                &format!("TLS handshake with {target} failed. Check the url setting or HGVS_URL."),
            ),
            _ => Self::local(
                "connection_error",
                &format!(
                    "Request to {target} failed. Check the connection, the url setting or HGVS_URL."
                ),
            ),
        }
    }

    fn redirect(endpoint: &Uri) -> Self {
        let target = host_and_port(endpoint);
        Self::local(
            "redirect",
            &format!(
                "The service at {target} redirected the request. Check the url setting or HGVS_URL."
            ),
        )
    }

    fn body_read(
        endpoint: &Uri,
        err: ureq::Error,
        batch_size_name: Option<&str>,
        status: u16,
        request_id: Option<&str>,
    ) -> Option<Self> {
        let mut failure = match err {
            ureq::Error::Timeout(_) => Self::transport(endpoint, err),
            ureq::Error::BodyExceedsLimit(limit) => {
                let message = match batch_size_name {
                    Some(name) => format!(
                        "Service reply exceeded the {limit}-byte limit. Send fewer variants at once (lower {name})."
                    ),
                    None => format!("Service reply exceeded the {limit}-byte limit."),
                };
                Self::local("response_too_large", &message)
            }
            _ => return None,
        };
        failure.status = Some(status);
        failure.body.error.request_id = request_id.map(str::to_owned);
        Some(failure)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.body.error.code, self.body.error.message)
    }
}
impl std::error::Error for Failure {}

fn build_agent(local: bool) -> Agent {
    let mut config = Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        // A batch would open a new connection for each request that finds no idle one.
        .max_idle_connections(selection::MAX_PARALLEL)
        .max_idle_connections_per_host(selection::MAX_PARALLEL)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        );
    if local {
        config = config.proxy(None);
    }
    Agent::new_with_config(config.build())
}

#[derive(Clone, Debug, Default)]
pub(super) struct ClientDefaults {
    pub(super) assembly: Option<String>,
    /// Whether somebody gave that build as an option.
    pub(super) names_build: bool,
    /// The reply's fields, if somebody chose them.
    pub(super) fields: Option<Vec<String>>,
}

impl ClientDefaults {
    /// The fields of a request that always names them.
    fn named_fields(&self) -> Vec<String> {
        self.fields.clone().unwrap_or_else(defaults::fields)
    }
}

/// Keep GRCh38 accessions in the usual unqualified request, including lists
/// with transcript names. Send GRCh37 even to services that cannot infer it.
fn request_build<'a>(chosen: Option<&'a str>, name: &str) -> (Option<&'a str>, &'a str) {
    let build = chosen.or_else(|| {
        crate::core::table::Address::label(name)
            .filter(|build| *build != defaults::ASSEMBLY || !name.contains(':'))
    });
    (build, build.unwrap_or(defaults::ASSEMBLY))
}

/// A reusable blocking connection pool scoped to one endpoint.
#[derive(Clone)]
pub struct Client {
    info_endpoint: Uri,
    annotate_endpoint: Uri,
    parse_endpoint: Uri,
    validate_endpoint: Uri,
    normalize_endpoint: Uri,
    transcripts_endpoint: Uri,
    g_to_c_endpoint: Uri,
    c_to_g_endpoint: Uri,
    c_to_p_endpoint: Uri,
    search_endpoint: Uri,
    /// Up to the name of the gene.
    gene_endpoint: String,
    agent: Arc<Agent>,
    pools: Arc<Mutex<Vec<Arc<Agent>>>>,
    local: bool,
    call: Option<(Arc<queue::Call>, usize)>,
    closed: Arc<AtomicBool>,
    defaults: ClientDefaults,
    /// The caller's own settings. Without them the service's limits decide.
    batch_size: Option<usize>,
    parallel: Option<usize>,
    limits: Arc<Mutex<Option<limits::Limits>>>,
    reported: Arc<Mutex<Option<Arc<limits::Discovery>>>>,
    /// Longest request body to send, on a request that can still be split.
    max_body: Option<usize>,
    retry: RetryPolicy,
    cancel: Option<Arc<AtomicBool>>,
    clock: queue::Clock,
    call_names: search::CallNames,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let endpoint = self.annotate_endpoint.to_string();
        f.debug_struct("Client")
            .field("annotate_endpoint", &redacted_url(&endpoint))
            .field("assembly", &self.defaults.assembly)
            .field("batch_size", &self.batch_size())
            .field("retry", &self.retry)
            .finish_non_exhaustive()
    }
}

fn has_valid_host_and_port(authority: &ureq::http::uri::Authority) -> bool {
    let auth = authority.as_str();
    if auth.is_empty() || auth.contains('@') {
        return false;
    }
    let (host, port) = if let Some(rest) = auth.strip_prefix('[') {
        let Some((inner, after)) = rest.split_once(']') else {
            return false;
        };
        if inner.is_empty() {
            return false;
        }
        match after {
            "" => (inner, None),
            _ => match after.strip_prefix(':') {
                Some(port) => (inner, Some(port)),
                None => return false,
            },
        }
    } else if let Some((host, port)) = auth.split_once(':') {
        (host, Some(port))
    } else {
        (auth, None)
    };
    if host.is_empty() {
        return false;
    }
    match port {
        None => true,
        Some(port) => {
            !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().is_ok()
                && authority.port_u16().is_some()
        }
    }
}

pub(super) fn parse_base(base: &str) -> Option<(Uri, bool)> {
    if base.contains(['?', '#', '@']) {
        return None;
    }
    let base = base.trim_end_matches('/');
    let endpoint: Uri = format!("{base}/annotate").parse().ok()?;
    if !matches!(endpoint.scheme_str(), Some("https" | "http")) {
        return None;
    }
    let authority = endpoint.authority()?;
    if !has_valid_host_and_port(authority) {
        return None;
    }
    let local = matches!(authority.host(), "127.0.0.1" | "localhost" | "[::1]");
    Some((endpoint, local))
}

pub(super) fn redacted_url(raw: &str) -> &str {
    if parse_base(raw).is_some() {
        raw
    } else {
        "<redacted>"
    }
}

impl Client {
    /// Build a client for an HTTPS base URL, or HTTP on loopback.
    ///
    /// To allow plain HTTP elsewhere, set [`ClientOptions::allow_insecure_http`].
    ///
    /// Reads nothing from the environment or configuration files. Calls that
    /// omit options use the documented defaults (`GRCh38`,
    /// `["names", "clinvar"]`, canonical transcripts, batch size `25` until the
    /// service reports its own limit, `2` retries, and a 30-second timeout). Use [`ClientOptions`] to load
    /// settings from environment variables or a TOML file.
    pub fn new(base: &str) -> Result<Self, Failure> {
        Self::for_base(base, false)
    }

    pub(super) fn for_base(base: &str, allow_insecure_http: bool) -> Result<Self, Failure> {
        let invalid = || {
            Failure::local(
                "invalid_url",
                "Expected an HTTPS base URL or HTTP on loopback, without credentials, query or fragment.",
            )
        };
        let (endpoint, local) = parse_base(base).ok_or_else(invalid)?;
        let base = base.trim_end_matches('/');
        if endpoint.scheme_str() == Some("http") && !local && !allow_insecure_http {
            return Err(Failure::local(
                "invalid_url",
                &format!("The url {}", selection::PLAIN_HTTP),
            ));
        }
        Ok(Self {
            info_endpoint: format!("{base}/info").parse().map_err(|_| invalid())?,
            annotate_endpoint: endpoint,
            parse_endpoint: format!("{base}/parse").parse().map_err(|_| invalid())?,
            validate_endpoint: format!("{base}/validate").parse().map_err(|_| invalid())?,
            normalize_endpoint: format!("{base}/normalize").parse().map_err(|_| invalid())?,
            transcripts_endpoint: format!("{base}/transcripts")
                .parse()
                .map_err(|_| invalid())?,
            g_to_c_endpoint: format!("{base}/map/g-to-c")
                .parse()
                .map_err(|_| invalid())?,
            c_to_g_endpoint: format!("{base}/map/c-to-g")
                .parse()
                .map_err(|_| invalid())?,
            c_to_p_endpoint: format!("{base}/map/c-to-p")
                .parse()
                .map_err(|_| invalid())?,
            search_endpoint: format!("{base}/search").parse().map_err(|_| invalid())?,
            gene_endpoint: format!("{base}/gene/"),
            agent: Arc::new(build_agent(local)),
            pools: Arc::default(),
            local,
            call: None,
            closed: Arc::default(),
            defaults: ClientDefaults::default(),
            parallel: None,
            batch_size: None,
            limits: Arc::default(),
            reported: Arc::default(),
            max_body: None,
            retry: RetryPolicy::default(),
            cancel: None,
            clock: queue::Clock::default(),
            call_names: search::CallNames::default(),
        })
    }

    pub(super) fn with_defaults(mut self, defaults: ClientDefaults) -> Self {
        self.defaults = defaults;
        self
    }

    pub(super) fn resolve_assembly<'a>(
        &'a self,
        assembly: Option<&'a str>,
    ) -> Result<&'a str, Failure> {
        Ok(self
            .requested_assembly(assembly)?
            .unwrap_or(defaults::ASSEMBLY))
    }

    fn requested_assembly<'a>(
        &'a self,
        assembly: Option<&'a str>,
    ) -> Result<Option<&'a str>, Failure> {
        if let Some(value) = assembly {
            selection::check_assembly_arg(value)?;
        }
        Ok(assembly.or(self.defaults.assembly.as_deref()))
    }

    /// Whether the genome build of a request is one that somebody chose for it. Then a position
    /// without a build can only mean that one.
    pub(super) fn names_build(&self, assembly: Option<&str>) -> bool {
        assembly.is_some() || self.defaults.names_build
    }

    /// Attach a cancellation flag checked before starting another request, retry or batch chunk.
    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.isolate();
        self.cancel = Some(cancel);
        self
    }

    // Agent::shutdown interrupts every socket in a pool. Lease one pool per
    // cancellable call, reusing its keep-alive sockets once all clones return.
    fn isolate(&mut self) {
        let mut pools = self.pools.lock().unwrap_or_else(PoisonError::into_inner);
        self.agent = match pools.iter().find(|agent| Arc::strong_count(agent) == 1) {
            Some(agent) => agent.clone(),
            None => {
                let agent = Arc::new(build_agent(self.local));
                pools.push(agent.clone());
                agent
            }
        };
    }

    fn shutdown_pool(&self) {
        self.pools
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|agent| !Arc::ptr_eq(agent, &self.agent));
        self.agent.as_ref().clone().shutdown();
    }

    /// Interrupt the requests of this cancellable clone, leaving sibling calls alone.
    pub fn cancel(&self) {
        if let Some(flag) = &self.cancel {
            flag.store(true, Ordering::Release);
            self.shutdown_pool();
        }
    }

    /// Shut down pooled and active connections owned by this client.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.agent.as_ref().clone().shutdown();
        for pool in self
            .pools
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
        {
            pool.as_ref().clone().shutdown();
        }
    }

    /// Host and port of the configured service, omitting any path, query or credentials.
    pub fn target(&self) -> String {
        host_and_port(&self.info_endpoint)
    }

    pub(super) fn is_cancelled(&self) -> bool {
        self.closed.load(Ordering::Acquire)
            || self.call.as_ref().is_some_and(|(c, index)| {
                c.cancelled.load(Ordering::Acquire) || *index > c.failed_at.load(Ordering::Acquire)
            })
            || self
                .cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Acquire))
    }

    /// Fetch capabilities on demand. Does not change the client's batch size or settings.
    pub fn info(&self) -> Result<ServiceInfo, Failure> {
        let info = self.exchange(
            &self.info_endpoint,
            None,
            INFO_RESPONSE_LIMIT,
            |info: &mut ServiceInfo| info.consistent(),
        )?;
        self.remember_info(&info);
        Ok(info)
    }

    /// Ask for one annotation. Only unfamiliar field paths need discovery.
    ///
    /// A printed address such as `GRCh37-17-7577094-G-A` supplies its own build.
    /// A row without a build such as `7-140753336-A-T` defaults to GRCh38.
    /// When you choose an assembly, the service refuses conflicting addresses.
    ///
    /// If neither the request nor the settings choose `fields`, the answer also has the
    /// [`summary`](AnnotationResult::summary) that the variant's page shows at a glance.
    pub fn annotate(&self, request: impl Into<AnnotationRequest>) -> Result<Annotation, Failure> {
        let mut request = request.into();
        request.fields = selection::chosen_fields(self.defaults.fields.as_ref(), request.fields)?;
        if let Some(fields) = &request.fields {
            self.check_paths(fields, "the fields argument")?;
        }
        self.ask_annotation(request)
    }

    /// Send the request as it is. Without `fields` the service decides whether a summary comes.
    fn ask_annotation(&self, request: AnnotationRequest) -> Result<Annotation, Failure> {
        let name = check_name(&request.variant)?;
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        selection::check_transcripts_arg(&request.transcripts)?;
        let wire = WireAnnotationRequest {
            variant: name,
            assembly,
            transcripts: &request.transcripts,
            fields: request.fields.as_deref(),
        };
        let mut answer = self
            .post(&self.annotate_endpoint, &wire, |answer: &mut Annotation| {
                let fields = request
                    .fields
                    .clone()
                    .unwrap_or_else(|| answer.result.returned_fields());
                answer
                    .result
                    .matches(name, expected, &request.transcripts, &fields)
            })
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        if self.names_build(request.assembly.as_deref()) {
            answer.result.same_number_on_other_build = None;
        }
        if let Some(fields) = &request.fields {
            answer.result.note_absent(fields);
        }
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Parse the expression on the service without checking the reference.
    pub fn parse(&self, request: impl Into<ParseRequest>) -> Result<ParseResponse, Failure> {
        let request = request.into();
        let name = check_name(&request.variant)?;
        let wire = WireParseRequest { variant: name };
        let mut answer = self
            .post(&self.parse_endpoint, &wire, |answer: &mut ParseResponse| {
                answer.result.matches(name)
            })
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Parse ordered chunks, including repeated inputs and individual refusals.
    pub fn parse_batch<I>(
        &self,
        request: impl Into<ParseBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<ParseResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        self.chunks_with(request.variants, false, Ok(()), |client, (), variants| {
            let reply: ParseBatchResponse = client.post(
                &client.parse_endpoint,
                &WireParseBatchRequest { variants },
                |reply: &mut ParseBatchResponse| reply.matches(variants),
            )?;
            Ok(reply.into_items())
        })
    }

    /// Request a syntax and optional reference check. Negative checks are completed results.
    pub fn validate(
        &self,
        request: impl Into<ValidationRequest>,
    ) -> Result<ValidationResponse, Failure> {
        let request = request.into();
        let name = request.variant.trim();
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        let wire = WireValidationRequest {
            variant: name,
            assembly,
            check_ref: request.check_ref,
        };
        let mut answer = self
            .post(
                &self.validate_endpoint,
                &wire,
                |answer: &mut ValidationResponse| {
                    answer.result.matches(name, expected, request.check_ref)
                },
            )
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        self.reword_issues(&mut answer.result);
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Validate in order. Check each chunk before exposing any of its rows.
    pub fn validate_batch<I>(
        &self,
        request: impl Into<ValidationBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<ValidationResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let assembly = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned));
        let check_ref = request.check_ref;
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            assembly,
            move |client, assembly, variants| {
                let (assembly, expected) = request_build(
                    assembly.as_deref(),
                    variants.first().map_or("", String::as_str),
                );
                let chunk = WireValidationBatchRequest {
                    variants,
                    assembly,
                    check_ref,
                };
                let reply: ValidationBatchResponse = client.post(
                    &client.validate_endpoint,
                    &chunk,
                    |reply: &mut ValidationBatchResponse| {
                        reply.matches(variants, expected, check_ref)
                    },
                )?;
                let mut items = reply.into_items();
                for item in &mut items {
                    if let BatchItem::Ok { result } = item {
                        client.reword_issues(result);
                    }
                }
                Ok(items)
            },
        )
    }

    /// Ask the service for the requested genomic placement and its canonical key.
    pub fn normalize(
        &self,
        request: impl Into<NormalizeRequest>,
    ) -> Result<NormalizeResponse, Failure> {
        let request = request.into();
        let name = check_name(&request.variant)?;
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        let wire = WireNormalizeRequest {
            variant: name,
            assembly,
            shift: request.shift,
        };
        let mut answer = self
            .post(
                &self.normalize_endpoint,
                &wire,
                |answer: &mut NormalizeResponse| {
                    answer.result.matches(name, expected, request.shift)
                },
            )
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Normalize in order, verifying all returned identities before releasing a chunk.
    pub fn normalize_batch<I>(
        &self,
        request: impl Into<NormalizeBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<NormalizeResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let assembly = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned));
        let shift = request.shift;
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            assembly,
            move |client, assembly, variants| {
                let (assembly, expected) = request_build(
                    assembly.as_deref(),
                    variants.first().map_or("", String::as_str),
                );
                let chunk = WireNormalizeBatchRequest {
                    variants,
                    assembly,
                    shift,
                };
                let reply: NormalizeBatchResponse = client.post(
                    &client.normalize_endpoint,
                    &chunk,
                    |reply: &mut NormalizeBatchResponse| reply.matches(variants, expected, shift),
                )?;
                Ok(reply.into_items())
            },
        )
    }

    /// Fetch overlapping transcript versions and their placements in catalog order.
    pub fn transcripts(
        &self,
        request: impl Into<TranscriptsRequest>,
    ) -> Result<Annotation, Failure> {
        let request = request.into();
        let name = check_name(&request.variant)?;
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        let fields = transcripts_fields();
        let wire = WireTranscriptsRequest {
            variant: name,
            assembly,
        };
        let mut answer = self
            .post(
                &self.transcripts_endpoint,
                &wire,
                |answer: &mut Annotation| {
                    answer
                        .result
                        .matches(name, expected, &Transcripts::All, &fields)
                },
            )
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Return ordered catalog results, verifying each chunk before exposing any of its rows.
    pub fn transcripts_batch<I>(
        &self,
        request: impl Into<TranscriptsBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<AnnotationResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let assembly = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned));
        let fields = transcripts_fields();
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            assembly,
            move |client, assembly, variants| {
                let (assembly, expected) = request_build(
                    assembly.as_deref(),
                    variants.first().map_or("", String::as_str),
                );
                let chunk = WireTranscriptsBatchRequest { variants, assembly };
                let reply: AnnotationBatchResponse = client.post(
                    &client.transcripts_endpoint,
                    &chunk,
                    |reply: &mut AnnotationBatchResponse| {
                        reply.matches(variants, expected, &Transcripts::All, &fields)
                    },
                )?;
                Ok(reply.into_items())
            },
        )
    }

    /// Set concurrent requests per batch call (1 to 64). By default up to 4, and 2 when
    /// the service takes 500 or more variants in one.
    pub fn with_parallel(mut self, parallel: NonZeroUsize) -> Result<Self, Failure> {
        selection::check_parallel(parallel, SettingOrigin::Flag).map_err(|err| err.failure)?;
        self.parallel = Some(parallel.get());
        Ok(self)
    }

    /// Time how long inputs wait for a fuller request by a test's own clock.
    #[doc(hidden)]
    pub fn with_batch_clock(mut self, now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        self.clock = queue::Clock::set(now);
        self
    }

    /// Maximum concurrent requests per batch call.
    pub fn parallel(&self) -> usize {
        self.parallel.unwrap_or(selection::DEFAULT_PARALLEL)
    }

    /// Maximum input rows for one window of full batch requests. It grows once a long
    /// batch has learned how many variants the service takes in one request.
    pub fn batch_window(&self) -> usize {
        self.request_size().saturating_mul(self.open_requests())
    }

    /// Set the maximum inputs per batch request. By default the client starts at 25 and,
    /// in a longer batch, fills each request up to the service's own limit.
    pub fn with_batch_size(mut self, size: NonZeroUsize) -> Self {
        self.batch_size = Some(size.get());
        self
    }

    /// The configured inputs per batch request, or the 25 that a batch starts with.
    pub fn batch_size(&self) -> usize {
        self.batch_size.unwrap_or(limits::FIRST_BATCH)
    }

    /// Return ordered outcomes, keeping at most the configured number of chunks outstanding.
    /// A refused item is a normal outcome. A failed request ends the iterator.
    pub fn annotate_batch<I>(
        &self,
        request: impl Into<BatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<AnnotationResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let transcripts = request.transcripts;
        let names_build = self.names_build(request.assembly.as_deref());
        let config = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned))
            .and_then(|assembly| {
                selection::check_transcripts_arg(&transcripts)?;
                selection::chosen_fields(None, request.fields).and_then(|fields| {
                    let fields = fields.unwrap_or_else(|| self.defaults.named_fields());
                    self.check_paths(&fields, "the fields argument")?;
                    Ok((assembly, transcripts, fields))
                })
            });
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            config,
            move |client, (assembly, transcripts, fields), variants| {
                let mut items =
                    client.annotate_chunk(variants, assembly.as_deref(), transcripts, fields)?;
                if names_build {
                    for item in &mut items {
                        if let BatchItem::Ok { result } = item {
                            result.same_number_on_other_build = None;
                        }
                    }
                }
                Ok(items)
            },
        )
    }

    /// `fetch` gets the names as they are sent. Each outcome has its name as it was typed.
    fn chunks_with<T: Answer + Send + 'static, I, C: Send + Sync + 'static>(
        &self,
        variants: I,
        infer_build: bool,
        config: Result<C, Failure>,
        fetch: impl Fn(&Client, &C, &[String]) -> Result<Vec<BatchItem<T>>, Failure>
        + Send
        + Sync
        + 'static,
    ) -> impl Iterator<Item = Result<BatchItem<T>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let fetch = move |client: &Client, config: &C, typed: &[String]| {
            let names: Vec<_> = typed.iter().map(|name| name.trim().to_owned()).collect();
            // A service can infer one build per request. Group only inside this bounded
            // chunk and restore input order, including duplicate and refused rows.
            let build = |name: &String| request_build(None, name).0;
            let mixed = || {
                let mut builds = names.iter().map(build);
                let first = builds.next();
                builds.any(|build| Some(build) != first)
            };
            let mut items = if infer_build && mixed() {
                let mut groups = std::collections::BTreeMap::new();
                for (at, name) in names.into_iter().enumerate() {
                    let (places, part) = groups
                        .entry(build(&name))
                        .or_insert_with(|| (Vec::new(), Vec::new()));
                    places.push(at);
                    part.push(name);
                }
                let mut ordered = Vec::new();
                for (places, part) in groups.into_values() {
                    ordered.extend(places.into_iter().zip(fetch(client, config, &part)?));
                }
                ordered.sort_unstable_by_key(|(at, _)| *at);
                ordered.into_iter().map(|(_, item)| item).collect()
            } else {
                fetch(client, config, &names)?
            };
            for (item, typed) in items.iter_mut().zip(typed) {
                typed::give_back(item, typed);
            }
            Ok(items)
        };
        let mut input = variants.into_iter().fuse();
        let is_worker = self.call.is_some();
        let mut queue = Some(config.map(|cfg| {
            let mut queue = self.batch_queue(move |client, chunk| fetch(client, &cfg, chunk));
            queue.inline = self.open_requests() == 1;
            queue
        }));
        let mut pending = Vec::new().into_iter();
        std::iter::from_fn(move || {
            if let Some(item) = pending.next() {
                return Some(Ok(item));
            }
            let mut batches = match queue.take()? {
                Ok(q) => q,
                Err(err) => return Some(Err(err)),
            };
            loop {
                while batches.has_capacity() {
                    let Some(variant) = input.next() else {
                        batches.finish();
                        break;
                    };
                    batches.add(variant.as_ref().to_owned());
                    // A worker's own chunk is all here already. Any other input may be slow.
                    if !is_worker && batches.check_time() {
                        break;
                    }
                }
                match batches.pop(|| {})? {
                    Ok(items) => pending = items.into_iter(),
                    Err(err) => return Some(Err(err)),
                }
                if let Some(item) = pending.next() {
                    queue = Some(Ok(batches));
                    return Some(Ok(item));
                }
            }
        })
    }

    pub(super) fn post<T: DeserializeOwned>(
        &self,
        endpoint: &Uri,
        request: &impl Serialize,
        valid: impl FnOnce(&mut T) -> bool,
    ) -> Result<T, Failure> {
        let payload = serde_json::to_vec(request)
            .map_err(|_| Failure::local("invalid_input", "Cannot encode request"))?;
        if let Some(most) = self.max_body.filter(|most| payload.len() > *most) {
            let mut failure = Failure::local(
                "limit_exceeded",
                &format!("Request exceeds the service's {most}-byte limit."),
            );
            failure.body.error.details =
                Some(serde_json::json!({"dimension": "max_body_bytes", "limit": most}));
            return Err(failure);
        }
        self.exchange(endpoint, Some(payload), LOOKUP_RESPONSE_LIMIT, valid)
    }

    fn annotate_chunk(
        &self,
        variants: &[String],
        assembly: Option<&str>,
        transcripts: &Transcripts,
        fields: &[String],
    ) -> queue::Answer<AnnotationResult> {
        let (assembly, expected) =
            request_build(assembly, variants.first().map_or("", String::as_str));
        let chunk = WireBatchRequest {
            variants,
            assembly,
            transcripts,
            fields,
        };
        let reply: AnnotationBatchResponse = self.post(
            &self.annotate_endpoint,
            &chunk,
            |reply: &mut AnnotationBatchResponse| {
                reply.matches(variants, expected, transcripts, fields)
            },
        )?;
        let mut items = reply.into_items();
        for item in &mut items {
            if let BatchItem::Ok { result } = item {
                result.note_absent(fields);
            }
        }
        Ok(items)
    }

    fn exchange<T: DeserializeOwned>(
        &self,
        endpoint: &Uri,
        payload: Option<Vec<u8>>,
        limit: u64,
        valid: impl FnOnce(&mut T) -> bool,
    ) -> Result<T, Failure> {
        let deadline = Instant::now()
            .checked_add(self.retry.timeout)
            .ok_or_else(|| Failure::local("invalid_config", "Timeout is too large."))?;
        // A Winsock shutdown need not wake a receive already in progress.
        // Batch workers already have a cancellable queue. Keep inline requests
        // interruptible too, including discovery and serial table lookups.
        let (bytes, request_id) = if cfg!(windows) && self.cancel.is_some() && self.call.is_none() {
            let client = self.clone();
            let endpoint = endpoint.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("hgvs-request".into())
                .spawn(move || {
                    let _ = tx.send(client.receive(&endpoint, payload.as_deref(), limit, deadline));
                })
                .map_err(|_| Failure::local("connection_error", "Could not start request."))?;
            loop {
                if self.is_cancelled() {
                    return Err(Failure::local("cancelled", "Request cancelled"));
                }
                match rx.recv_timeout(std::time::Duration::from_millis(5)) {
                    Ok(reply) => break reply?,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => {
                        return Err(Failure::local(
                            "connection_error",
                            "Request worker stopped.",
                        ));
                    }
                }
            }
        } else {
            self.receive(endpoint, payload.as_deref(), limit, deadline)?
        };
        let invalid = || Failure::invalid_response(200, request_id.as_deref());
        let mut answer = decode_answer(&bytes).map_err(|err| {
            let mut failure = invalid();
            if let Some(message) = crate::core::unfamiliar_message(&err) {
                failure.body.error.message = message;
            }
            failure
        })?;
        if !valid(&mut answer) {
            return Err(invalid());
        }
        Ok(answer)
    }

    fn receive(
        &self,
        endpoint: &Uri,
        payload: Option<&[u8]>,
        limit: u64,
        deadline: Instant,
    ) -> Result<(Vec<u8>, Option<String>), Failure> {
        let mut reply = self.send(endpoint, payload, deadline)?;
        let status = reply.status().as_u16();
        let request_id = reply
            .headers()
            .get("X-Request-Id")
            .and_then(|id| id.to_str().ok())
            .map(str::to_owned);
        if reply.status().is_redirection() {
            let mut failure = Failure::redirect(endpoint);
            failure.status = Some(status);
            failure.body.error.request_id = request_id;
            return Err(failure);
        }
        let invalid = || Failure::invalid_response(status, request_id.as_deref());
        let delay = retry::retry_after(&reply);
        let mut read = || read_unpacked(&mut reply, limit);
        if status != 200 {
            // The headers alone settle a rate limit that cannot fit. Waiting for
            // the error body here could spend the entire remaining budget.
            let body = if status == 429
                && delay
                    .is_some_and(|wait| wait >= deadline.saturating_duration_since(Instant::now()))
            {
                None
            } else {
                read().ok().and_then(|b| decode(&b).ok())
            };
            let mut failure = match body {
                Some(body) => Failure {
                    status: Some(status),
                    body,
                },
                None if status == 429 => Failure {
                    status: Some(status),
                    ..Failure::local("rate_limited", "The service rate limit was reached.")
                },
                None => invalid(),
            };
            let error = &mut failure.body.error;
            self.call_names.put_into(&mut error.message);
            if request_id.is_some() {
                error.request_id = request_id;
            }
            if let Some(delay) = delay {
                let seconds = delay
                    .as_secs()
                    .saturating_add(u64::from(delay.subsec_nanos() != 0));
                if let Some(serde_json::Value::Object(fields)) = &mut error.details {
                    fields.insert("retry_after_seconds".into(), seconds.into());
                } else {
                    error.details = Some(serde_json::json!({"retry_after_seconds":seconds}));
                }
            }
            return Err(failure);
        }
        let bytes = read().map_err(|err| {
            Failure::body_read(
                endpoint,
                err,
                (payload.is_some() && self.batch_size.is_some_and(|count| count > 1))
                    .then_some(self.call_names.batch_size),
                status,
                request_id.as_deref(),
            )
            .unwrap_or_else(&invalid)
        })?;
        Ok((bytes, request_id))
    }
}

#[cfg(test)]
#[test]
fn host_and_port_strips_credentials_path_and_query() {
    let uri: Uri = "https://alice:secret-pass@hgvs.example:8443/private/path?token=secret#frag"
        .parse()
        .expect("valid test URI");
    let rendered = host_and_port(&uri);
    assert_eq!(
        rendered, "hgvs.example:8443",
        "must render host and port only"
    );
    for forbidden in [
        "alice",
        "secret-pass",
        "private",
        "path",
        "token",
        "secret",
        "frag",
    ] {
        assert!(
            !rendered.contains(forbidden),
            "host_and_port leaked {forbidden:?}: {rendered:?}"
        );
    }
    let default_https: Uri = "https://hgvs.sh/annotate".parse().expect("valid https URI");
    assert_eq!(
        host_and_port(&default_https),
        "hgvs.sh:443",
        "default https port must be 443"
    );
}

#[cfg(test)]
#[test]
fn client_debug_redacts_hostile_endpoints_and_for_base_refuses_them() {
    let pw = "SecretPass7c3d";
    let half_a = "SecretP";
    let half_b = "Pass7c3d";
    let bad_urls = [
        format!("https://user:{pw}?rest@host"),
        format!("https://user:{pw}#rest@host"),
        format!("https://user:{half_a}/{half_b}@host"),
        format!("https://user:{pw}"),
        format!("user:{pw}@host"),
        format!("https://example.com/{pw}@host"),
        "https://example.com:".to_owned(),
        "https://example.com:abc".to_owned(),
        "https://example.com:99999".to_owned(),
        "https://[::1]:abc".to_owned(),
    ];
    let secrets = [pw, half_a, half_b, "user:"];
    for bad in &bad_urls {
        let err =
            Client::for_base(bad, false).expect_err(&format!("for_base(false) must refuse {bad}"));
        assert_eq!(err.code(), "invalid_url", "{bad}: {err}");
        let err_insecure =
            Client::for_base(bad, true).expect_err(&format!("for_base(true) must refuse {bad}"));
        assert_eq!(err_insecure.code(), "invalid_url", "{bad}: {err_insecure}");
        for text in [format!("{err:?}"), format!("{err}")] {
            assert!(!text.contains(bad), "error echoed {bad}: {text}");
            for secret in secrets {
                assert!(!text.contains(secret), "error leaked {secret:?}: {text}");
            }
        }
    }

    // Even if a Client's annotate_endpoint holds a hostile URI directly, Debug replaces the whole address.
    let mut client = Client::new("http://127.0.0.1:1").expect("valid loopback client");
    for raw in [
        format!("https://user:{pw}?rest@host/annotate"),
        format!("https://user:{pw}#rest@host/annotate"),
        format!("https://user:{half_a}/{half_b}@host/annotate"),
        format!("https://user:{pw}/annotate"),
        format!("https://user:{pw}@host/annotate"),
    ] {
        if let Ok(uri) = raw.parse::<Uri>() {
            client.annotate_endpoint = uri;
            let dbg = format!("{client:?}");
            assert!(
                dbg.contains("annotate_endpoint: \"<redacted>\""),
                "Client Debug must replace whole hostile endpoint ({raw}): {dbg}"
            );
            for secret in secrets {
                assert!(
                    !dbg.contains(secret),
                    "Client Debug leaked {secret:?} for {raw}: {dbg}"
                );
            }
        }
    }
}
