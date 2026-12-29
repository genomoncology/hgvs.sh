//! Thin PyO3 native extension delegating all HTTP, retries, settings and validation to `hgvs-sh`.

mod convert;
mod errors;
mod files;

use convert::{
    annotation_result_to_py, batch_list_to_py, c_to_g_result_to_py, c_to_p_result_to_py,
    g_to_c_result_to_py, normalize_result_to_py, parse_result_to_py, search_result_to_py,
    service_info_to_py, single_to_py, validation_result_to_py,
};
use errors::{config_err, failure_to_py_err, transport_err};
use hgvs_sh::{
    AnnotationRequest, BatchItem, BatchRequest, CToGBatchRequest, CToGRequest, CToPBatchRequest,
    CToPRequest, Client, ClientOptions, Failure, GToCBatchRequest, GToCRequest, GeneRequest,
    GeneVariants, NormalizeBatchRequest, NormalizeRequest, OpenWith, Opened, ParChromosome,
    ResolvedSettings, SearchBatchRequest, SearchRequest, Shift, Transcripts,
    TranscriptsBatchRequest, TranscriptsRequest, ValidationBatchRequest, ValidationRequest,
};
use pyo3::{
    Bound, IntoPyObjectExt, Py, PyAny, PyErr, PyResult, Python,
    exceptions::PyValueError,
    pyclass, pyfunction, pymethods, pymodule,
    sync::PyOnceLock,
    types::{PyAnyMethods, PyList, PyModule, PyModuleMethods},
    wrap_pyfunction,
};
use serde::Serialize;
use std::{
    fmt,
    num::{NonZeroU32, NonZeroUsize},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, PoisonError, atomic::AtomicBool},
    thread::{self, JoinHandle},
    time::Duration,
};

type BatchOutcome<T> = Result<Vec<BatchItem<T>>, (Vec<BatchItem<T>>, Failure)>;
type SharedHelperState<T> = Arc<(Mutex<HelperState<T>>, Condvar)>;

const SIGNAL_POLL_INTERVAL: Duration = Duration::from_millis(50);

static THREADING_FUNCS: PyOnceLock<(Py<PyAny>, Py<PyAny>)> = PyOnceLock::new();

enum HelperState<T> {
    Running,
    Done(T),
    Panicked,
}

struct PanicGuard<T> {
    state: SharedHelperState<T>,
    completed: bool,
}

impl<T> Drop for PanicGuard<T> {
    fn drop(&mut self) {
        if !self.completed {
            let mut slot = self.state.0.lock().unwrap_or_else(PoisonError::into_inner);
            *slot = HelperState::Panicked;
            self.state.1.notify_one();
        }
    }
}

fn is_main_thread(py: Python<'_>) -> PyResult<bool> {
    let (current_thread, main_thread) = THREADING_FUNCS.get_or_try_init(py, || {
        let threading = py.import("threading")?;
        Ok::<_, PyErr>((
            threading.getattr("current_thread")?.unbind(),
            threading.getattr("main_thread")?.unbind(),
        ))
    })?;
    let current = current_thread.bind(py).call0()?;
    let main = main_thread.bind(py).call0()?;
    Ok(current.is(&main))
}

fn wait_helper_step<T>(
    state: &SharedHelperState<T>,
    handle: &mut Option<JoinHandle<()>>,
) -> Option<HelperState<T>> {
    let slot = state.0.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut slot, _) = state
        .1
        .wait_timeout_while(slot, SIGNAL_POLL_INTERVAL, |current| {
            matches!(current, HelperState::Running)
        })
        .unwrap_or_else(PoisonError::into_inner);
    match std::mem::replace(&mut *slot, HelperState::Running) {
        HelperState::Running => None,
        done => {
            drop(slot);
            if let Some(worker) = handle.take() {
                drop(worker.join());
            }
            Some(done)
        }
    }
}

fn parse_nonzero_usize(
    py: Python<'_>,
    value: Option<i64>,
    name: &str,
) -> PyResult<Option<NonZeroUsize>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let parsed = usize::try_from(raw)
        .ok()
        .and_then(NonZeroUsize::new)
        .ok_or_else(|| {
            config_err(
                py,
                &format!("{name} must be a positive whole number (1 or greater)."),
            )
        })?;
    Ok(Some(parsed))
}

fn parse_nonzero_u32(
    py: Python<'_>,
    value: Option<i64>,
    name: &str,
) -> PyResult<Option<NonZeroU32>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let parsed = u32::try_from(raw)
        .ok()
        .and_then(NonZeroU32::new)
        .ok_or_else(|| {
            config_err(
                py,
                &format!("{name} must be a whole number of milliseconds from 1 to 4294967295."),
            )
        })?;
    Ok(Some(parsed))
}

fn parse_u32(py: Python<'_>, value: Option<i64>, name: &str) -> PyResult<Option<u32>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let parsed = u32::try_from(raw).map_err(|_| {
        config_err(
            py,
            &format!("{name} must be a whole number from 0 to 4294967295."),
        )
    })?;
    Ok(Some(parsed))
}

fn parse_enum<T: std::str::FromStr>(py: Python<'_>, value: &str, message: &str) -> PyResult<T> {
    value.parse().map_err(|_| config_err(py, message))
}

fn collect_batch<T>(
    outcomes: impl Iterator<Item = Result<BatchItem<T>, Failure>>,
) -> BatchOutcome<T> {
    let mut completed = Vec::new();
    for outcome in outcomes {
        match outcome {
            Ok(item) => completed.push(item),
            Err(failure) => return Err((completed, failure)),
        }
    }
    Ok(completed)
}

/// Run a request where Ctrl-C can end it. Python looks at signals only on its main thread.
/// `interrupt` is the client that `work` uses.
fn run_interruptible<T: Send + 'static>(
    py: Python<'_>,
    interrupt: &Client,
    work: impl FnOnce() -> T + Send + 'static,
) -> PyResult<T> {
    if !is_main_thread(py)? {
        return Ok(py.detach(work));
    }
    py.check_signals()?;
    let state: SharedHelperState<T> = Arc::new((Mutex::new(HelperState::Running), Condvar::new()));
    let worker_state = Arc::clone(&state);
    let spawned = thread::Builder::new()
        .name("hgvs-http".into())
        .spawn(move || {
            let mut guard = PanicGuard {
                state: Arc::clone(&worker_state),
                completed: false,
            };
            let value = work();
            let mut slot = worker_state
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *slot = HelperState::Done(value);
            guard.completed = true;
            worker_state.1.notify_one();
        })
        .map_err(|err| transport_err(py, &format!("Failed to start request thread: {err}")))?;

    let mut handle = Some(spawned);
    loop {
        if let Some(done) = py.detach(|| wait_helper_step(&state, &mut handle)) {
            py.check_signals()?;
            return match done {
                HelperState::Done(value) => Ok(value),
                HelperState::Panicked | HelperState::Running => {
                    Err(transport_err(py, "Request worker failed unexpectedly"))
                }
            };
        }
        if let Err(err) = py.check_signals() {
            interrupt.cancel();
            return Err(err);
        }
    }
}

/// A gene's variants, page by page.
#[pyclass(frozen)]
struct NativeGeneVariants {
    /// Ends the requests under way.
    interrupt: Client,
    variants: Arc<Mutex<GeneVariants>>,
}

impl fmt::Debug for NativeGeneVariants {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeGeneVariants").finish_non_exhaustive()
    }
}

#[pymethods]
impl NativeGeneVariants {
    /// The next page as a JSON list. None after the last one.
    fn next_page(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let variants = Arc::clone(&self.variants);
        let next = move || {
            let mut variants = variants.lock().unwrap_or_else(PoisonError::into_inner);
            variants.next_page()
        };
        run_interruptible(py, &self.interrupt, next)?
            .transpose()
            .map_err(|err| failure_to_py_err(py, err, None, None))?
            .map(|page| json_text(py, &page))
            .transpose()
    }
}

fn json_text(py: Python<'_>, value: &impl Serialize) -> PyResult<String> {
    serde_json::to_string(value)
        .map_err(|err| transport_err(py, &format!("Failed to pass the answer on: {err}")))
}

#[pyclass(frozen)]
struct NativeClient {
    client: Client,
    settings: ResolvedSettings,
}

impl fmt::Debug for NativeClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeClient")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl NativeClient {
    fn from_settings(py: Python<'_>, settings: ResolvedSettings) -> PyResult<Self> {
        let client = settings
            .build_client()
            .map_err(|err| failure_to_py_err(py, err, None, None))?
            .with_call_names(
                "search",
                "annotate",
                "c_to_p",
                "gene_variants(\"{}\")",
                "batch_size",
            );
        Ok(Self { client, settings })
    }

    fn run_call<T: Send + 'static>(
        &self,
        py: Python<'_>,
        work: impl FnOnce(Client) -> T + Send + 'static,
    ) -> PyResult<T> {
        if !is_main_thread(py)? {
            let client = self.client.clone();
            return Ok(py.detach(move || work(client)));
        }
        let client = self
            .client
            .clone()
            .with_cancel(Arc::new(AtomicBool::new(false)));
        let interrupt = client.clone();
        run_interruptible(py, &interrupt, move || work(client))
    }

    fn chosen(&self, py: Python<'_>, fields: Option<Vec<String>>) -> PyResult<Option<Vec<String>>> {
        let fields = self.settings.check_fields(fields);
        fields.map_err(|err| failure_to_py_err(py, err, None, None))
    }

    fn run_single<T: Send + 'static>(
        &self,
        py: Python<'_>,
        work: impl FnOnce(Client) -> Result<T, Failure> + Send + 'static,
    ) -> PyResult<T> {
        self.run_call(py, work)?
            .map_err(|err| failure_to_py_err(py, err, None, None))
    }

    fn run_batch<'py, T: Send + 'static>(
        &self,
        py: Python<'py>,
        work: impl FnOnce(Client) -> BatchOutcome<T> + Send + 'static,
        convert: impl Fn(Python<'py>, &Bound<'py, PyModule>, T) -> PyResult<Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyList>> {
        match self.run_call(py, work)? {
            Ok(items) => batch_list_to_py(py, items, convert),
            Err((completed, failure)) => {
                let first_unfinished = completed.len().saturating_add(1);
                let py_completed = batch_list_to_py(py, completed, convert)?;
                Err(failure_to_py_err(
                    py,
                    failure,
                    Some(py_completed),
                    Some(first_unfinished),
                ))
            }
        }
    }

    fn assembly<'a>(&'a self, py: Python<'_>, assembly: Option<&'a str>) -> PyResult<&'a str> {
        self.settings
            .assembly_or_default(assembly)
            .map_err(|err| failure_to_py_err(py, err, None, None))
    }

    fn parse_transcripts(
        py: Python<'_>,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Transcripts> {
        let Some(raw) = value else {
            return Ok(Transcripts::Canonical);
        };
        let parsed = if let Ok(text) = raw.extract::<String>() {
            match text.as_str() {
                "canonical" => Transcripts::Canonical,
                "all" => Transcripts::All,
                _ => {
                    return Err(config_err(
                        py,
                        "Invalid transcripts value. Choose 'canonical', 'all', or a list of accessions.",
                    ));
                }
            }
        } else if let Ok(items) = raw.extract::<Vec<String>>() {
            Transcripts::List(items)
        } else {
            return Err(config_err(
                py,
                "transcripts must be 'canonical', 'all', or a sequence of accession strings.",
            ));
        };
        parsed.check().map_err(|message| config_err(py, message))?;
        Ok(parsed)
    }
}

#[pymethods]
impl NativeClient {
    #[new]
    #[pyo3(signature = (
        url=None,
        config=None,
        profile=None,
        assembly=None,
        fields=None,
        batch_size=None,
        parallel=None,
        max_retries=None,
        timeout_ms=None,
        api_key=None,
        allow_insecure_http=None
    ))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python Client constructor exposes all documented client settings as keyword arguments"
    )]
    fn new(
        py: Python<'_>,
        url: Option<String>,
        config: Option<String>,
        profile: Option<String>,
        assembly: Option<String>,
        fields: Option<Vec<String>>,
        batch_size: Option<i64>,
        parallel: Option<i64>,
        max_retries: Option<i64>,
        timeout_ms: Option<i64>,
        api_key: Option<String>,
        allow_insecure_http: Option<bool>,
    ) -> PyResult<Self> {
        let options = ClientOptions {
            url,
            allow_insecure_http,
            config: config.map(PathBuf::from),
            profile,
            assembly,
            fields,
            batch_size: parse_nonzero_usize(py, batch_size, "batch_size")?,
            parallel: parse_nonzero_usize(py, parallel, "parallel")?,
            max_retries: parse_u32(py, max_retries, "max_retries")?,
            timeout_ms: parse_nonzero_u32(py, timeout_ms, "timeout_ms")?,
            api_key,
        };
        let settings = options
            .resolve_with_env()
            .map_err(|err| failure_to_py_err(py, err, None, None))?;
        Self::from_settings(py, settings)
    }

    #[getter]
    fn batch_window(&self) -> usize {
        self.client.batch_window()
    }

    fn fresh(&self, py: Python<'_>) -> PyResult<Self> {
        Self::from_settings(py, self.settings.clone())
    }

    fn close(&self) {
        self.client.close();
    }

    fn info<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let answer = self.run_single(py, |client| client.info())?;
        service_info_to_py(py, answer)
    }

    fn parse<'py>(&self, py: Python<'py>, variant: String) -> PyResult<Bound<'py, PyAny>> {
        let answer = self.run_single(py, move |client| client.parse(variant))?;
        single_to_py(py, answer.result, parse_result_to_py)
    }

    fn parse_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
    ) -> PyResult<Bound<'py, PyList>> {
        self.run_batch(
            py,
            move |client| collect_batch(client.parse_batch(variants)),
            parse_result_to_py,
        )
    }

    fn validate<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: Option<&str>,
        check_ref: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let request = ValidationRequest::new(variant)
            .assembly_if_named(assembly.as_deref())
            .check_ref(check_ref);
        let answer = self.run_single(py, move |client| client.validate(request))?;
        single_to_py(py, answer.result, validation_result_to_py)
    }

    fn validate_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        assembly: Option<&str>,
        check_ref: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        self.run_batch(
            py,
            move |client| {
                collect_batch(
                    client.validate_batch(
                        ValidationBatchRequest::new(variants)
                            .assembly_if_named(assembly.as_deref())
                            .check_ref(check_ref),
                    ),
                )
            },
            validation_result_to_py,
        )
    }

    fn normalize<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: Option<&str>,
        shift: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let shift: Shift = parse_enum(py, shift, "Invalid shift. Choose 3prime or 5prime.")?;
        let request = NormalizeRequest::new(variant)
            .assembly_if_named(assembly.as_deref())
            .shift(shift);
        let answer = self.run_single(py, move |client| client.normalize(request))?;
        single_to_py(py, answer.result, normalize_result_to_py)
    }

    fn normalize_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        assembly: Option<&str>,
        shift: &str,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let shift: Shift = parse_enum(py, shift, "Invalid shift. Choose 3prime or 5prime.")?;
        self.run_batch(
            py,
            move |client| {
                collect_batch(
                    client.normalize_batch(
                        NormalizeBatchRequest::new(variants)
                            .assembly_if_named(assembly.as_deref())
                            .shift(shift),
                    ),
                )
            },
            normalize_result_to_py,
        )
    }

    fn search<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let request = SearchRequest::new(variant).assembly_if_named(assembly);
        let answer = self.run_single(py, move |client| client.search(request))?;
        single_to_py(py, answer.result, search_result_to_py)
    }

    fn search_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        assembly: Option<&str>,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        self.run_batch(
            py,
            move |client| {
                collect_batch(client.search_batch(
                    SearchBatchRequest::new(variants).assembly_if_named(assembly.as_deref()),
                ))
            },
            search_result_to_py,
        )
    }

    /// The totals as JSON.
    fn gene(&self, py: Python<'_>, gene: String, assembly: Option<&str>) -> PyResult<String> {
        let request = GeneRequest::new(gene).assembly(self.assembly(py, assembly)?);
        let answer = self.run_single(py, move |client| client.gene(request))?;
        json_text(py, &answer.result)
    }

    fn gene_variants(
        &self,
        py: Python<'_>,
        gene: String,
        assembly: Option<&str>,
    ) -> PyResult<NativeGeneVariants> {
        let request = GeneRequest::new(gene).assembly(self.assembly(py, assembly)?);
        // One client for all pages, so that Ctrl-C ends them whenever it comes.
        let client = self
            .client
            .clone()
            .with_cancel(Arc::new(AtomicBool::new(false)));
        let interrupt = client.clone();
        let variants = run_interruptible(py, &interrupt, move || client.gene_variants(request))?
            .map_err(|err| failure_to_py_err(py, err, None, None))?;
        Ok(NativeGeneVariants {
            interrupt,
            variants: Arc::new(Mutex::new(variants)),
        })
    }

    fn transcripts<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let request = TranscriptsRequest::new(variant).assembly_if_named(assembly.as_deref());
        let answer = self.run_single(py, move |client| client.transcripts(request))?;
        single_to_py(py, answer.result, annotation_result_to_py)
    }

    fn transcripts_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        assembly: Option<&str>,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        self.run_batch(
            py,
            move |client| {
                collect_batch(client.transcripts_batch(
                    TranscriptsBatchRequest::new(variants).assembly_if_named(assembly.as_deref()),
                ))
            },
            annotation_result_to_py,
        )
    }

    fn g_to_c<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        transcript: Option<String>,
        assembly: Option<&str>,
        normalize: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let mut request = GToCRequest::new(variant)
            .assembly_if_named(assembly.as_deref())
            .normalize(normalize);
        if let Some(transcript) = transcript {
            request = request.transcript(transcript);
        }
        let answer = self.run_single(py, move |client| client.g_to_c(request))?;
        single_to_py(py, answer.result, g_to_c_result_to_py)
    }

    fn g_to_c_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        transcript: Option<String>,
        assembly: Option<&str>,
        normalize: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        self.run_batch(
            py,
            move |client| {
                let mut request = GToCBatchRequest::new(variants)
                    .assembly_if_named(assembly.as_deref())
                    .normalize(normalize);
                if let Some(transcript) = transcript {
                    request = request.transcript(transcript);
                }
                collect_batch(client.g_to_c_batch(request))
            },
            g_to_c_result_to_py,
        )
    }

    fn c_to_g<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: Option<&str>,
        in_par: Option<&str>,
        normalize: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let in_par: Option<ParChromosome> = match in_par {
            Some(raw) => Some(parse_enum(py, raw, "Invalid in_par. Choose X or Y.")?),
            None => None,
        };
        let mut request = CToGRequest::new(variant)
            .assembly_if_named(assembly.as_deref())
            .normalize(normalize);
        if let Some(par) = in_par {
            request = request.in_par(par);
        }
        let answer = self.run_single(py, move |client| client.c_to_g(request))?;
        single_to_py(py, answer.result, c_to_g_result_to_py)
    }

    fn c_to_g_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        assembly: Option<&str>,
        in_par: Option<&str>,
        normalize: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let in_par: Option<ParChromosome> = match in_par {
            Some(raw) => Some(parse_enum(py, raw, "Invalid in_par. Choose X or Y.")?),
            None => None,
        };
        self.run_batch(
            py,
            move |client| {
                let mut request = CToGBatchRequest::new(variants)
                    .assembly_if_named(assembly.as_deref())
                    .normalize(normalize);
                if let Some(par) = in_par {
                    request = request.in_par(par);
                }
                collect_batch(client.c_to_g_batch(request))
            },
            c_to_g_result_to_py,
        )
    }

    fn c_to_p<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: Option<&str>,
        three_letter: bool,
        predicted: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let request = CToPRequest::new(variant)
            .assembly_if_named(assembly.as_deref())
            .three_letter(three_letter)
            .predicted(predicted);
        let answer = self.run_single(py, move |client| client.c_to_p(request))?;
        single_to_py(py, answer.result, c_to_p_result_to_py)
    }

    fn c_to_p_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        assembly: Option<&str>,
        three_letter: bool,
        predicted: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        self.run_batch(
            py,
            move |client| {
                collect_batch(
                    client.c_to_p_batch(
                        CToPBatchRequest::new(variants)
                            .assembly_if_named(assembly.as_deref())
                            .three_letter(three_letter)
                            .predicted(predicted),
                    ),
                )
            },
            c_to_p_result_to_py,
        )
    }

    fn annotate<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: Option<&str>,
        transcripts: Option<&Bound<'py, PyAny>>,
        fields: Option<Vec<String>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.assembly(py, assembly)?;
        let transcripts = Self::parse_transcripts(py, transcripts)?;
        let fields = self.chosen(py, fields)?;
        let request = AnnotationRequest::new(variant)
            .assembly_if_named(assembly)
            .transcripts(transcripts)
            .fields_if_named(fields);
        let answer = self.run_single(py, move |client| client.annotate(request))?;
        single_to_py(py, answer.result, annotation_result_to_py)
    }

    fn annotate_batch<'py>(
        &self,
        py: Python<'py>,
        variants: Vec<String>,
        assembly: Option<&str>,
        transcripts: Option<&Bound<'py, PyAny>>,
        fields: Option<Vec<String>>,
    ) -> PyResult<Bound<'py, PyList>> {
        self.assembly(py, assembly)?;
        let assembly = assembly.map(str::to_owned);
        let transcripts = Self::parse_transcripts(py, transcripts)?;
        let fields = self.chosen(py, fields)?;
        self.run_batch(
            py,
            move |client| {
                collect_batch(
                    client.annotate_batch(
                        BatchRequest::new(variants)
                            .assembly_if_named(assembly.as_deref())
                            .transcripts(transcripts)
                            .fields_if_named(fields),
                    ),
                )
            },
            annotation_result_to_py,
        )
    }

    /// The variant that a line of a summary leads to, or the gene's JSON.
    fn open_line<'py>(
        &self,
        py: Python<'py>,
        variant: String,
        assembly: String,
        fields: Option<Vec<String>>,
        transcripts: Option<String>,
        address: Option<String>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let open = OpenWith {
            fields,
            transcripts,
            address,
            ..OpenWith::default()
        };
        let work = move |client: Client| client.open_with(&variant, &assembly, &open);
        match self.run_single(py, work)? {
            Opened::Variant(answer) => single_to_py(py, *answer, annotation_result_to_py),
            Opened::Gene(gene) => json_text(py, &gene)?.into_bound_py_any(py),
        }
    }
}

/// `ClinVarClassification.summary()`, from the entry's JSON.
#[pyfunction]
fn classification_summary(entry: &str) -> PyResult<String> {
    hgvs_sh::ClinVarClassification::summary_of_json(entry).map_err(PyValueError::new_err)
}

/// `ClinVar.elsewhere()`, from the result's JSON.
#[pyfunction]
fn clinvar_elsewhere(clinvar: &str) -> PyResult<Option<String>> {
    hgvs_sh::ClinVar::elsewhere_of_json(clinvar).map_err(PyValueError::new_err)
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(classification_summary, module)?)?;
    module.add_function(wrap_pyfunction!(clinvar_elsewhere, module)?)?;
    module.add_class::<NativeClient>()?;
    module.add_class::<files::NativeVcf>()?;
    module.add_class::<files::NativeTable>()?;
    module.add_class::<files::NativeStream>()?;
    module.add_class::<NativeGeneVariants>()?;
    Ok(())
}
