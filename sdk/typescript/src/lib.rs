//! Thin Node-API binding delegating all HTTP, retries, settings and validation to `hgvs-sh`.

mod convert;
mod errors;
mod files;
mod pool;

use convert::{
    annotation_result_to_js, batch_list_to_js, c_to_g_result_to_js, c_to_p_result_to_js,
    g_to_c_result_to_js, normalize_result_to_js, parse_result_to_js, search_result_to_js,
    service_info_to_js, validation_result_to_js,
};
use errors::{err_envelope, failure_to_js, local_error_to_js, ok_envelope};
use hgvs_sh::{
    AnnotationRequest, BatchItem, BatchRequest, CToGBatchRequest, CToGRequest, CToPBatchRequest,
    CToPRequest, Client, ClientOptions, ErrorEnvelope, Failure, GToCBatchRequest, GToCRequest,
    Gene, GeneRequest, GeneVariant, GeneVariants, NormalizeBatchRequest, NormalizeRequest,
    OpenWith, Opened, ParChromosome, ResolvedSettings, SearchBatchRequest, SearchRequest, Shift,
    Transcripts, TranscriptsBatchRequest, TranscriptsRequest, ValidationBatchRequest,
    ValidationRequest,
};
use neon::{
    context::Cx,
    prelude::{
        Channel, Context, Finalize, FunctionContext, Handle, JsArray, JsBoolean, JsBox, JsNumber,
        JsObject, JsPromise, JsResult, JsString, JsUndefined, JsValue, ModuleContext, NeonResult,
        Object,
    },
};
use pool::QueuedJob;
use serde::Serialize;
use std::{
    cell::RefCell,
    num::{NonZeroU32, NonZeroUsize},
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

type BatchOutcome<T> = Result<Vec<BatchItem<T>>, (Vec<BatchItem<T>>, Failure)>;
type ConvertFn<T> = for<'a> fn(&mut Cx<'a>, T) -> JsResult<'a, JsObject>;

struct NativeClient {
    client: Client,
    settings: ResolvedSettings,
    channel: Channel,
}

impl Finalize for NativeClient {}

/// What one running call owns. JavaScript may collect the client at any time,
/// so the call keeps Node alive by itself until `finish_call`.
struct CallControl {
    interrupt: RefCell<Option<Client>>,
    keepalive: RefCell<Option<Channel>>,
}

impl Finalize for CallControl {}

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

fn get_opt_string<'a, C: Context<'a>>(
    cx: &mut C,
    obj: &Handle<'a, JsObject>,
    key: &str,
) -> NeonResult<Option<String>> {
    Ok(obj.get_opt::<JsString, _, _>(cx, key)?.map(|s| s.value(cx)))
}

fn get_opt_string_vec<'a, C: Context<'a>>(
    cx: &mut C,
    obj: &Handle<'a, JsObject>,
    key: &str,
) -> NeonResult<Option<Vec<String>>> {
    let Some(arr) = obj.get_opt::<JsArray, _, _>(cx, key)? else {
        return Ok(None);
    };
    let elements = arr.to_vec(cx)?;
    let mut out = Vec::with_capacity(elements.len());
    for elem in elements {
        out.push(elem.downcast_or_throw::<JsString, _>(cx)?.value(cx));
    }
    Ok(Some(out))
}

fn arg_opt_string(cx: &mut FunctionContext, index: usize) -> NeonResult<Option<String>> {
    let Some(val) = cx.argument_opt(index) else {
        return Ok(None);
    };
    if val.is_a::<JsUndefined, _>(cx) || val.is_a::<neon::prelude::JsNull, _>(cx) {
        return Ok(None);
    }
    Ok(Some(val.downcast_or_throw::<JsString, _>(cx)?.value(cx)))
}

fn arg_string_vec(cx: &mut FunctionContext, index: usize) -> NeonResult<Vec<String>> {
    let arr = cx.argument::<JsArray>(index)?;
    let elements = arr.to_vec(cx)?;
    let mut out = Vec::with_capacity(elements.len());
    for elem in elements {
        out.push(elem.downcast_or_throw::<JsString, _>(cx)?.value(cx));
    }
    Ok(out)
}

fn arg_opt_string_vec(cx: &mut FunctionContext, index: usize) -> NeonResult<Option<Vec<String>>> {
    let Some(val) = cx.argument_opt(index) else {
        return Ok(None);
    };
    if val.is_a::<JsUndefined, _>(cx) || val.is_a::<neon::prelude::JsNull, _>(cx) {
        return Ok(None);
    }
    let arr = val.downcast_or_throw::<JsArray, _>(cx)?;
    let elements = arr.to_vec(cx)?;
    let mut out = Vec::with_capacity(elements.len());
    for elem in elements {
        out.push(elem.downcast_or_throw::<JsString, _>(cx)?.value(cx));
    }
    Ok(Some(out))
}

fn arg_opt_transcripts(
    cx: &mut FunctionContext,
    index: usize,
) -> NeonResult<Result<Transcripts, String>> {
    let Some(val) = cx.argument_opt(index) else {
        return Ok(Ok(Transcripts::Canonical));
    };
    if val.is_a::<JsUndefined, _>(cx) || val.is_a::<neon::prelude::JsNull, _>(cx) {
        return Ok(Ok(Transcripts::Canonical));
    }
    if let Ok(text) = val.downcast::<JsString, _>(cx) {
        return Ok(match text.value(cx).as_str() {
            "canonical" => Ok(Transcripts::Canonical),
            "all" => Ok(Transcripts::All),
            _ => Err(
                "Invalid transcripts value. Choose 'canonical', 'all', or an array of accessions."
                    .into(),
            ),
        });
    }
    if let Ok(arr) = val.downcast::<JsArray, _>(cx) {
        let elements = arr.to_vec(cx)?;
        let mut out = Vec::with_capacity(elements.len());
        for elem in elements {
            out.push(elem.downcast_or_throw::<JsString, _>(cx)?.value(cx));
        }
        return Ok(Ok(Transcripts::List(out)));
    }
    Ok(Err(
        "transcripts must be 'canonical', 'all', or an iterable of strings.".into(),
    ))
}

fn parse_positive_usize(raw: f64, name: &str) -> Result<NonZeroUsize, String> {
    if !raw.is_finite() || raw.trunc() != raw || raw < 1.0 || raw > (usize::MAX as f64) {
        return Err(format!(
            "{name} must be a positive whole number (1 or greater)."
        ));
    }
    NonZeroUsize::new(raw as usize)
        .ok_or_else(|| format!("{name} must be a positive whole number (1 or greater)."))
}

fn parse_positive_u32(raw: f64, name: &str) -> Result<NonZeroU32, String> {
    if !raw.is_finite() || raw.trunc() != raw || raw < 1.0 || raw > f64::from(u32::MAX) {
        return Err(format!(
            "{name} must be a whole number of milliseconds from 1 to 4294967295."
        ));
    }
    NonZeroU32::new(raw as u32).ok_or_else(|| {
        format!("{name} must be a whole number of milliseconds from 1 to 4294967295.")
    })
}

fn parse_non_negative_u32(raw: f64, name: &str) -> Result<u32, String> {
    if !raw.is_finite() || raw.trunc() != raw || raw < 0.0 || raw > f64::from(u32::MAX) {
        return Err(format!(
            "{name} must be a whole number from 0 to 4294967295."
        ));
    }
    Ok(raw as u32)
}

fn config_err_response<'a>(cx: &mut FunctionContext<'a>, message: &str) -> JsResult<'a, JsObject> {
    let err = local_error_to_js(cx, "invalid_config", message)?;
    err_envelope(cx, err)
}

fn failure_err_response<'a>(
    cx: &mut FunctionContext<'a>,
    failure: Failure,
) -> JsResult<'a, JsObject> {
    let err = failure_to_js(cx, failure, None, None)?;
    err_envelope(cx, err)
}

fn parse_client_options<'a>(
    cx: &mut FunctionContext<'a>,
    opts: &Handle<'a, JsObject>,
) -> NeonResult<Result<ClientOptions, String>> {
    let url = get_opt_string(cx, opts, "url")?;
    let config = get_opt_string(cx, opts, "config")?.map(PathBuf::from);
    let profile = get_opt_string(cx, opts, "profile")?;
    let assembly = get_opt_string(cx, opts, "assembly")?;
    let fields = get_opt_string_vec(cx, opts, "fields")?;
    let batch_size = match opts.get_opt::<JsNumber, _, _>(cx, "batchSize")? {
        Some(num) => match parse_positive_usize(num.value(cx), "batchSize") {
            Ok(v) => Some(v),
            Err(msg) => return Ok(Err(msg)),
        },
        None => None,
    };
    let parallel = match opts.get_opt::<JsNumber, _, _>(cx, "parallel")? {
        Some(num) => match parse_positive_usize(num.value(cx), "parallel") {
            Ok(v) => Some(v),
            Err(msg) => return Ok(Err(msg)),
        },
        None => None,
    };
    let max_retries = match opts.get_opt::<JsNumber, _, _>(cx, "maxRetries")? {
        Some(num) => match parse_non_negative_u32(num.value(cx), "maxRetries") {
            Ok(v) => Some(v),
            Err(msg) => return Ok(Err(msg)),
        },
        None => None,
    };
    let timeout_ms = match opts.get_opt::<JsNumber, _, _>(cx, "timeoutMs")? {
        Some(num) => match parse_positive_u32(num.value(cx), "timeoutMs") {
            Ok(v) => Some(v),
            Err(msg) => return Ok(Err(msg)),
        },
        None => None,
    };
    let api_key = get_opt_string(cx, opts, "apiKey")?;
    let allow_insecure_http = opts
        .get_opt::<JsBoolean, _, _>(cx, "allowInsecureHttp")?
        .map(|value| value.value(cx));
    Ok(Ok(ClientOptions {
        url,
        allow_insecure_http,
        config,
        profile,
        assembly,
        fields,
        batch_size,
        parallel,
        max_retries,
        timeout_ms,
        api_key,
    }))
}

fn create_client(mut cx: FunctionContext) -> JsResult<JsObject> {
    let opts = cx.argument::<JsObject>(0)?;
    let options = match parse_client_options(&mut cx, &opts)? {
        Ok(val) => val,
        Err(msg) => return config_err_response(&mut cx, &msg),
    };
    let settings = match options.resolve_with_env() {
        Ok(val) => val,
        Err(mut err) => {
            let problem = &mut err.body.error;
            if problem.code == "invalid_url" {
                let message = &mut problem.message;
                // The command's flag is no use here.
                *message = message
                    .replace("--allow-insecure-http or ", "")
                    .replace("allow_insecure_http", "allowInsecureHttp");
            }
            return failure_err_response(&mut cx, err);
        }
    };
    let client = match settings.build_client() {
        Ok(val) => val.with_call_names(
            "search",
            "annotate",
            "cToP",
            "geneVariants(\"{}\")",
            "batchSize",
        ),
        Err(err) => return failure_err_response(&mut cx, err),
    };
    let mut channel = cx.channel();
    channel.unref(&mut cx);
    let native = NativeClient {
        client,
        settings,
        channel,
    };
    let payload = cx.empty_object();
    let boxed = cx.boxed(native);
    payload.set(&mut cx, "client", boxed)?;
    ok_envelope(&mut cx, payload)
}

fn batch_window(mut cx: FunctionContext) -> JsResult<JsNumber> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    Ok(cx.number(client.client.batch_window() as f64))
}

fn close_client(mut cx: FunctionContext) -> JsResult<JsUndefined> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    client.client.close();
    Ok(cx.undefined())
}

fn finish_call(mut cx: FunctionContext) -> JsResult<JsUndefined> {
    let control = cx.argument::<JsBox<CallControl>>(0)?;
    control.interrupt.take();
    if let Some(mut channel) = control.keepalive.take() {
        channel.unref(&mut cx);
    }
    Ok(cx.undefined())
}

fn cancel_call(mut cx: FunctionContext) -> JsResult<JsUndefined> {
    let control = cx.argument::<JsBox<CallControl>>(0)?;
    if let Some(client) = control.interrupt.take() {
        client.cancel();
    }
    Ok(cx.undefined())
}

fn submit_call<'a>(
    cx: &mut FunctionContext<'a>,
    channel: &Channel,
    job: QueuedJob,
    interrupt: Client,
    promise: Handle<'a, JsPromise>,
) -> JsResult<'a, JsObject> {
    if let Err(msg) = pool::submit(job) {
        let err = local_error_to_js(cx, "connection_error", &msg)?;
        return err_envelope(cx, err);
    }

    let mut keepalive = channel.clone();
    keepalive.reference(cx);
    let control = cx.boxed(CallControl {
        interrupt: RefCell::new(Some(interrupt)),
        keepalive: RefCell::new(Some(keepalive)),
    });
    let payload = cx.empty_object();
    payload.set(cx, "promise", promise)?;
    payload.set(cx, "control", control)?;
    ok_envelope(cx, payload)
}

fn start_single<'a, T: Send + 'static>(
    cx: &mut FunctionContext<'a>,
    native: &NativeClient,
    work: impl FnOnce(Client) -> Result<T, Failure> + Send + 'static,
    convert: ConvertFn<T>,
) -> JsResult<'a, JsObject> {
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let http_client = native.client.clone().with_cancel(Arc::clone(&cancel_flag));
    let interrupt = http_client.clone();
    let work = move || work(http_client);
    start_call(cx, &native.channel, cancel_flag, interrupt, work, convert)
}

/// Run `work` on the pool. `interrupt` is the client that it uses, with the flag that cancels it.
fn start_call<'a, T: Send + 'static>(
    cx: &mut FunctionContext<'a>,
    channel: &Channel,
    cancel_flag: Arc<AtomicBool>,
    interrupt: Client,
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
    convert: ConvertFn<T>,
) -> JsResult<'a, JsObject> {
    let (deferred, promise) = cx.promise();
    let worker_cancel = Arc::clone(&cancel_flag);
    let delivery = channel.clone();

    let job = QueuedJob {
        cancel: cancel_flag,
        run: Box::new(move |skipped| {
            if skipped {
                drop(deferred.try_settle_with(&delivery, |mut cx| Ok(cx.undefined())));
                return;
            }
            let outcome = work();
            if worker_cancel.load(Ordering::Acquire) {
                drop(deferred.try_settle_with(&delivery, |mut cx| Ok(cx.undefined())));
                return;
            }
            drop(deferred.try_settle_with(&delivery, move |mut cx| {
                let js_val: Handle<'_, JsValue> = match outcome {
                    Ok(value) => {
                        let converted = convert(&mut cx, value)?;
                        ok_envelope(&mut cx, converted)?.upcast()
                    }
                    Err(failure) => {
                        let err_obj = failure_to_js(&mut cx, failure, None, None)?;
                        err_envelope(&mut cx, err_obj)?.upcast()
                    }
                };
                Ok(js_val)
            }));
        }),
    };

    submit_call(cx, channel, job, interrupt, promise)
}

fn start_batch<'a, T: Send + 'static>(
    cx: &mut FunctionContext<'a>,
    native: &NativeClient,
    work: impl FnOnce(Client) -> BatchOutcome<T> + Send + 'static,
    convert: ConvertFn<T>,
) -> JsResult<'a, JsObject> {
    let (deferred, promise) = cx.promise();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel_flag);
    let delivery = native.channel.clone();
    let http_client = native.client.clone().with_cancel(cancel_flag);
    let interrupt = http_client.clone();

    let job = QueuedJob {
        cancel: Arc::clone(&worker_cancel),
        run: Box::new(move |skipped| {
            if skipped {
                drop(deferred.try_settle_with(&delivery, |mut cx| Ok(cx.undefined())));
                return;
            }
            let outcome = work(http_client);
            if worker_cancel.load(Ordering::Acquire) {
                drop(deferred.try_settle_with(&delivery, |mut cx| Ok(cx.undefined())));
                return;
            }
            drop(deferred.try_settle_with(&delivery, move |mut cx| {
                let js_val: Handle<'_, JsValue> = match outcome {
                    Ok(items) => {
                        let list = batch_list_to_js(&mut cx, items, convert)?;
                        ok_envelope(&mut cx, list)?.upcast()
                    }
                    Err((completed, failure)) => {
                        let first_unfinished = completed.len().saturating_add(1);
                        let done = batch_list_to_js(&mut cx, completed, convert)?;
                        let err_obj =
                            failure_to_js(&mut cx, failure, Some(done), Some(first_unfinished))?;
                        err_envelope(&mut cx, err_obj)?.upcast()
                    }
                };
                Ok(js_val)
            }));
        }),
    };

    submit_call(cx, &native.channel, job, interrupt, promise)
}

/// A gene's variants, page by page. JavaScript lets go of them when its loop ends.
struct NativeGeneVariants {
    variants: Arc<Mutex<Option<GeneVariants>>>,
    cancel: Arc<AtomicBool>,
    client: Client,
    channel: Channel,
}

impl Finalize for NativeGeneVariants {}

/// The JSON of an answer, and any fields that this version doesn't know, for `gene.ts` to give it
/// this package's names.
fn json_to_js<'a>(
    cx: &mut Cx<'a>,
    text: Option<(String, Option<String>)>,
) -> JsResult<'a, JsObject> {
    let answer = cx.empty_object();
    if let Some((json, unknown)) = text {
        let json = cx.string(json);
        answer.set(cx, "json", json)?;
        if let Some(unknown) = unknown {
            let unknown = cx.string(unknown);
            answer.set(cx, "unknown", unknown)?;
        }
    }
    Ok(answer)
}

fn json_text(value: &impl Serialize) -> Result<String, Failure> {
    serde_json::to_string(value).map_err(|err| Failure {
        status: None,
        body: Box::new(ErrorEnvelope::new("invalid_response", &err.to_string())),
    })
}

fn gene_request(cx: &mut FunctionContext) -> NeonResult<GeneRequest> {
    let mut request = GeneRequest::new(cx.argument::<JsString>(1)?.value(cx));
    request.assembly = arg_opt_string(cx, 2)?;
    Ok(request)
}

/// A gene as JSON, and the fields that this version doesn't know.
fn gene_texts(mut gene: Gene) -> Result<(String, Option<String>), Failure> {
    let unknown = gene.take_unknown();
    let unknown = (!unknown.is_empty())
        .then(|| json_text(&unknown))
        .transpose()?;
    Ok((json_text(&gene)?, unknown))
}

fn start_gene(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let request = gene_request(&mut cx)?;
    start_single(
        &mut cx,
        &client,
        move |c| gene_texts(c.gene(request)?.result).map(Some),
        json_to_js,
    )
}

fn start_gene_variants(mut cx: FunctionContext) -> JsResult<JsObject> {
    let native = cx.argument::<JsBox<NativeClient>>(0)?;
    let request = gene_request(&mut cx)?;
    // One client for all pages, so that a signal ends them whenever it comes.
    let cancel = Arc::new(AtomicBool::new(false));
    let client = native.client.clone().with_cancel(Arc::clone(&cancel));
    let pages = NativeGeneVariants {
        variants: Arc::default(),
        cancel: Arc::clone(&cancel),
        client: client.clone(),
        channel: native.channel.clone(),
    };
    let (place, interrupt) = (Arc::clone(&pages.variants), client.clone());
    let work = move || {
        let variants = client.gene_variants(request)?;
        *place.lock().unwrap_or_else(PoisonError::into_inner) = Some(variants);
        Ok(None)
    };
    let started = start_call(
        &mut cx,
        &native.channel,
        cancel,
        interrupt,
        work,
        json_to_js,
    )?;
    let pages = cx.boxed(pages);
    started.set(&mut cx, "pages", pages)?;
    Ok(started)
}

fn start_gene_page(mut cx: FunctionContext) -> JsResult<JsObject> {
    let pages = cx.argument::<JsBox<NativeGeneVariants>>(0)?;
    let variants = Arc::clone(&pages.variants);
    let work = move || {
        let mut variants = variants.lock().unwrap_or_else(PoisonError::into_inner);
        let page = variants.as_mut().and_then(GeneVariants::next_page);
        page.transpose()?
            .map(|mut rows| {
                let unknown: Vec<_> = rows.iter_mut().map(GeneVariant::take_unknown).collect();
                let unknown = unknown
                    .iter()
                    .any(|one| !one.is_empty())
                    .then(|| json_text(&unknown))
                    .transpose()?;
                Ok((json_text(&rows)?, unknown))
            })
            .transpose()
    };
    start_call(
        &mut cx,
        &pages.channel,
        Arc::clone(&pages.cancel),
        pages.client.clone(),
        work,
        json_to_js,
    )
}

/// The loop is over, so the pages that it didn't read needn't come.
fn close_gene_variants(mut cx: FunctionContext) -> JsResult<JsUndefined> {
    let pages = cx.argument::<JsBox<NativeGeneVariants>>(0)?;
    pages.client.cancel();
    if let Ok(mut variants) = pages.variants.try_lock() {
        variants.take();
    }
    Ok(cx.undefined())
}

fn resolve_assembly(native: &NativeClient, assembly: Option<&str>) -> Result<String, Failure> {
    native
        .settings
        .assembly_or_default(assembly)
        .map(str::to_owned)
}

fn start_info(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    start_single(&mut cx, &client, |c| c.info(), service_info_to_js)
}

fn start_parse(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    start_single(
        &mut cx,
        &client,
        move |c| c.parse(variant).map(|r| r.result),
        parse_result_to_js,
    )
}

fn start_parse_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    start_batch(
        &mut cx,
        &client,
        move |c| collect_batch(c.parse_batch(variants)),
        parse_result_to_js,
    )
}

fn start_validate(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let check_ref = cx.argument::<JsBoolean>(3)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_single(
        &mut cx,
        &client,
        move |c| {
            c.validate(
                ValidationRequest::new(variant)
                    .assembly_if_named(assembly_arg.as_deref())
                    .check_ref(check_ref),
            )
            .map(|r| r.result)
        },
        validation_result_to_js,
    )
}

fn start_validate_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let check_ref = cx.argument::<JsBoolean>(3)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_batch(
        &mut cx,
        &client,
        move |c| {
            collect_batch(
                c.validate_batch(
                    ValidationBatchRequest::new(variants)
                        .assembly_if_named(assembly_arg.as_deref())
                        .check_ref(check_ref),
                ),
            )
        },
        validation_result_to_js,
    )
}

fn start_normalize(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let shift_raw = cx.argument::<JsString>(3)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    let Ok(shift) = shift_raw.parse::<Shift>() else {
        return config_err_response(&mut cx, "Invalid shift. Choose 3prime or 5prime.");
    };
    start_single(
        &mut cx,
        &client,
        move |c| {
            c.normalize(
                NormalizeRequest::new(variant)
                    .assembly_if_named(assembly_arg.as_deref())
                    .shift(shift),
            )
            .map(|r| r.result)
        },
        normalize_result_to_js,
    )
}

fn start_normalize_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let shift_raw = cx.argument::<JsString>(3)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    let Ok(shift) = shift_raw.parse::<Shift>() else {
        return config_err_response(&mut cx, "Invalid shift. Choose 3prime or 5prime.");
    };
    start_batch(
        &mut cx,
        &client,
        move |c| {
            collect_batch(
                c.normalize_batch(
                    NormalizeBatchRequest::new(variants)
                        .assembly_if_named(assembly_arg.as_deref())
                        .shift(shift),
                ),
            )
        },
        normalize_result_to_js,
    )
}

fn start_search(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_single(
        &mut cx,
        &client,
        move |c| {
            c.search(SearchRequest::new(variant).assembly_if_named(assembly_arg.as_deref()))
                .map(|r| r.result)
        },
        search_result_to_js,
    )
}

fn start_search_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_batch(
        &mut cx,
        &client,
        move |c| {
            let request =
                SearchBatchRequest::new(variants).assembly_if_named(assembly_arg.as_deref());
            collect_batch(c.search_batch(request))
        },
        search_result_to_js,
    )
}

fn start_transcripts(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_single(
        &mut cx,
        &client,
        move |c| {
            c.transcripts(
                TranscriptsRequest::new(variant).assembly_if_named(assembly_arg.as_deref()),
            )
            .map(|r| r.result)
        },
        annotation_result_to_js,
    )
}

fn start_transcripts_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_batch(
        &mut cx,
        &client,
        move |c| {
            let request =
                TranscriptsBatchRequest::new(variants).assembly_if_named(assembly_arg.as_deref());
            collect_batch(c.transcripts_batch(request))
        },
        annotation_result_to_js,
    )
}

fn start_g_to_c(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let transcript = arg_opt_string(&mut cx, 2)?;
    let assembly_arg = arg_opt_string(&mut cx, 3)?;
    let normalize = cx.argument::<JsBoolean>(4)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_single(
        &mut cx,
        &client,
        move |c| {
            let mut req = GToCRequest::new(variant)
                .assembly_if_named(assembly_arg.as_deref())
                .normalize(normalize);
            if let Some(transcript) = transcript {
                req = req.transcript(transcript);
            }
            c.g_to_c(req).map(|r| r.result)
        },
        g_to_c_result_to_js,
    )
}

fn start_g_to_c_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let transcript = arg_opt_string(&mut cx, 2)?;
    let assembly_arg = arg_opt_string(&mut cx, 3)?;
    let normalize = cx.argument::<JsBoolean>(4)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_batch(
        &mut cx,
        &client,
        move |c| {
            let mut req = GToCBatchRequest::new(variants)
                .assembly_if_named(assembly_arg.as_deref())
                .normalize(normalize);
            if let Some(transcript) = transcript {
                req = req.transcript(transcript);
            }
            collect_batch(c.g_to_c_batch(req))
        },
        g_to_c_result_to_js,
    )
}

fn start_c_to_g(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let in_par_arg = arg_opt_string(&mut cx, 3)?;
    let normalize = cx.argument::<JsBoolean>(4)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    let in_par = match in_par_arg.as_deref() {
        Some(raw) => match raw.parse::<ParChromosome>() {
            Ok(v) => Some(v),
            Err(_) => return config_err_response(&mut cx, "Invalid inPar. Choose X or Y."),
        },
        None => None,
    };
    start_single(
        &mut cx,
        &client,
        move |c| {
            let mut req = CToGRequest::new(variant)
                .assembly_if_named(assembly_arg.as_deref())
                .normalize(normalize);
            if let Some(par) = in_par {
                req = req.in_par(par);
            }
            c.c_to_g(req).map(|r| r.result)
        },
        c_to_g_result_to_js,
    )
}

fn start_c_to_g_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let in_par_arg = arg_opt_string(&mut cx, 3)?;
    let normalize = cx.argument::<JsBoolean>(4)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    let in_par = match in_par_arg.as_deref() {
        Some(raw) => match raw.parse::<ParChromosome>() {
            Ok(v) => Some(v),
            Err(_) => return config_err_response(&mut cx, "Invalid inPar. Choose X or Y."),
        },
        None => None,
    };
    start_batch(
        &mut cx,
        &client,
        move |c| {
            let mut req = CToGBatchRequest::new(variants)
                .assembly_if_named(assembly_arg.as_deref())
                .normalize(normalize);
            if let Some(par) = in_par {
                req = req.in_par(par);
            }
            collect_batch(c.c_to_g_batch(req))
        },
        c_to_g_result_to_js,
    )
}

fn start_c_to_p(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let three_letter = cx.argument::<JsBoolean>(3)?.value(&mut cx);
    let predicted = cx.argument::<JsBoolean>(4)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_single(
        &mut cx,
        &client,
        move |c| {
            c.c_to_p(
                CToPRequest::new(variant)
                    .assembly_if_named(assembly_arg.as_deref())
                    .three_letter(three_letter)
                    .predicted(predicted),
            )
            .map(|r| r.result)
        },
        c_to_p_result_to_js,
    )
}

fn start_c_to_p_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let three_letter = cx.argument::<JsBoolean>(3)?.value(&mut cx);
    let predicted = cx.argument::<JsBoolean>(4)?.value(&mut cx);
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    start_batch(
        &mut cx,
        &client,
        move |c| {
            collect_batch(
                c.c_to_p_batch(
                    CToPBatchRequest::new(variants)
                        .assembly_if_named(assembly_arg.as_deref())
                        .three_letter(three_letter)
                        .predicted(predicted),
                ),
            )
        },
        c_to_p_result_to_js,
    )
}

fn start_annotate(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let transcripts_raw = match arg_opt_transcripts(&mut cx, 3)? {
        Ok(val) => val,
        Err(msg) => return config_err_response(&mut cx, &msg),
    };
    let fields_arg = arg_opt_string_vec(&mut cx, 4)?;
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    let transcripts = match client.settings.check_transcripts(transcripts_raw) {
        Ok(val) => val,
        Err(err) => return failure_err_response(&mut cx, err),
    };
    let fields = match client.settings.check_fields(fields_arg) {
        Ok(list) => list,
        Err(err) => return failure_err_response(&mut cx, err),
    };
    start_single(
        &mut cx,
        &client,
        move |c| {
            c.annotate(
                AnnotationRequest::new(variant)
                    .assembly_if_named(assembly_arg.as_deref())
                    .transcripts(transcripts)
                    .fields_if_named(fields),
            )
            .map(|r| r.result)
        },
        annotation_result_to_js,
    )
}

fn start_open_line(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variant = cx.argument::<JsString>(1)?.value(&mut cx);
    let assembly = cx.argument::<JsString>(2)?.value(&mut cx);
    let open = OpenWith {
        fields: arg_opt_string_vec(&mut cx, 3)?,
        transcripts: arg_opt_string(&mut cx, 4)?,
        address: arg_opt_string(&mut cx, 5)?,
        ..OpenWith::default()
    };
    start_single(
        &mut cx,
        &client,
        move |c| match c.open_with(&variant, &assembly, &open)? {
            Opened::Variant(answer) => Ok((Some(answer), None)),
            Opened::Gene(gene) => Ok((None, Some(gene_texts(*gene)?))),
        },
        |cx, (variant, gene)| {
            let obj = json_to_js(cx, gene)?;
            if let Some(variant) = variant {
                let variant = annotation_result_to_js(cx, *variant)?;
                obj.set(cx, "variant", variant)?;
            }
            Ok(obj)
        },
    )
}

fn start_annotate_batch(mut cx: FunctionContext) -> JsResult<JsObject> {
    let client = cx.argument::<JsBox<NativeClient>>(0)?;
    let variants = arg_string_vec(&mut cx, 1)?;
    let assembly_arg = arg_opt_string(&mut cx, 2)?;
    let transcripts_raw = match arg_opt_transcripts(&mut cx, 3)? {
        Ok(val) => val,
        Err(msg) => return config_err_response(&mut cx, &msg),
    };
    let fields_arg = arg_opt_string_vec(&mut cx, 4)?;
    if let Err(err) = resolve_assembly(&client, assembly_arg.as_deref()) {
        return failure_err_response(&mut cx, err);
    }
    let transcripts = match client.settings.check_transcripts(transcripts_raw) {
        Ok(val) => val,
        Err(err) => return failure_err_response(&mut cx, err),
    };
    let fields = match client.settings.check_fields(fields_arg) {
        Ok(list) => list,
        Err(err) => return failure_err_response(&mut cx, err),
    };
    start_batch(
        &mut cx,
        &client,
        move |c| {
            collect_batch(
                c.annotate_batch(
                    BatchRequest::new(variants)
                        .assembly_if_named(assembly_arg.as_deref())
                        .transcripts(transcripts)
                        .fields_if_named(fields),
                ),
            )
        },
        annotation_result_to_js,
    )
}

/// `classificationSummary`, from the entry's JSON.
fn classification_summary(mut cx: FunctionContext) -> JsResult<JsString> {
    let entry = cx.argument::<JsString>(0)?.value(&mut cx);
    match hgvs_sh::ClinVarClassification::summary_of_json(&entry) {
        Ok(summary) => Ok(cx.string(summary)),
        Err(message) => cx.throw_type_error(message),
    }
}

/// `clinvarElsewhere`, from the result's JSON.
fn clinvar_elsewhere(mut cx: FunctionContext) -> JsResult<JsValue> {
    let clinvar = cx.argument::<JsString>(0)?.value(&mut cx);
    match hgvs_sh::ClinVar::elsewhere_of_json(&clinvar) {
        Ok(Some(said)) => Ok(cx.string(said).upcast()),
        Ok(None) => Ok(cx.undefined().upcast()),
        Err(message) => cx.throw_type_error(message),
    }
}

#[neon::main]
fn main(mut cx: ModuleContext) -> NeonResult<()> {
    cx.export_function("fileHandle", files::handle)?;
    cx.export_function("classificationSummary", classification_summary)?;
    cx.export_function("clinvarElsewhere", clinvar_elsewhere)?;
    cx.export_function("createClient", create_client)?;
    cx.export_function("batchWindow", batch_window)?;
    cx.export_function("closeClient", close_client)?;
    cx.export_function("finishCall", finish_call)?;
    cx.export_function("cancelCall", cancel_call)?;
    cx.export_function("startInfo", start_info)?;
    cx.export_function("startParse", start_parse)?;
    cx.export_function("startParseBatch", start_parse_batch)?;
    cx.export_function("startValidate", start_validate)?;
    cx.export_function("startValidateBatch", start_validate_batch)?;
    cx.export_function("startNormalize", start_normalize)?;
    cx.export_function("startNormalizeBatch", start_normalize_batch)?;
    cx.export_function("startSearch", start_search)?;
    cx.export_function("startSearchBatch", start_search_batch)?;
    cx.export_function("startGene", start_gene)?;
    cx.export_function("startOpenLine", start_open_line)?;
    cx.export_function("startGeneVariants", start_gene_variants)?;
    cx.export_function("startGenePage", start_gene_page)?;
    cx.export_function("closeGeneVariants", close_gene_variants)?;
    cx.export_function("startTranscripts", start_transcripts)?;
    cx.export_function("startTranscriptsBatch", start_transcripts_batch)?;
    cx.export_function("startGToC", start_g_to_c)?;
    cx.export_function("startGToCBatch", start_g_to_c_batch)?;
    cx.export_function("startCToG", start_c_to_g)?;
    cx.export_function("startCToGBatch", start_c_to_g_batch)?;
    cx.export_function("startCToP", start_c_to_p)?;
    cx.export_function("startCToPBatch", start_c_to_p_batch)?;
    cx.export_function("startAnnotate", start_annotate)?;
    cx.export_function("startAnnotateBatch", start_annotate_batch)?;
    Ok(())
}
