//! Translate Rust SDK `Failure` values into structured JS error descriptors.

use crate::convert::{json_to_js, part};
use hgvs_sh::Failure;
use neon::prelude::{Context, Handle, JsArray, JsObject, JsResult, JsValue, Object};

pub(crate) fn failure_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    failure: Failure,
    completed: Option<Handle<'a, JsArray>>,
    first_unfinished: Option<usize>,
) -> JsResult<'a, JsObject> {
    let obj = part(cx, failure.body.unknown())?;
    let problem = failure.body.error;
    let code = cx.string(problem.code);
    let message = cx.string(problem.message);
    obj.set(cx, "code", code)?;
    obj.set(cx, "message", message)?;
    if let Some(status) = failure.status {
        let val = cx.number(f64::from(status));
        obj.set(cx, "status", val)?;
    }
    if let Some(details) = problem.details {
        let val: Handle<JsValue> = json_to_js(cx, details)?;
        obj.set(cx, "details", val)?;
    }
    if let Some(request_id) = problem.request_id {
        let val = cx.string(request_id);
        obj.set(cx, "requestId", val)?;
    }
    if let Some(docs_url) = problem.docs_url {
        let val = cx.string(docs_url);
        obj.set(cx, "docsUrl", val)?;
    }
    if let Some(done) = completed {
        obj.set(cx, "completed", done)?;
    }
    if let Some(first) = first_unfinished {
        let val = cx.number(first as f64);
        obj.set(cx, "firstUnfinished", val)?;
    }
    Ok(obj)
}

pub(crate) fn local_error_to_js<'a, C: Context<'a>>(
    cx: &mut C,
    code: &str,
    message: &str,
) -> JsResult<'a, JsObject> {
    let obj = cx.empty_object();
    let js_code = cx.string(code);
    let js_message = cx.string(message);
    obj.set(cx, "code", js_code)?;
    obj.set(cx, "message", js_message)?;
    Ok(obj)
}

pub(crate) fn ok_envelope<'a, C: Context<'a>, V: neon::prelude::Value>(
    cx: &mut C,
    value: Handle<'a, V>,
) -> JsResult<'a, JsObject> {
    let env = cx.empty_object();
    let ok = cx.boolean(true);
    env.set(cx, "ok", ok)?;
    env.set(cx, "value", value)?;
    Ok(env)
}

pub(crate) fn err_envelope<'a, C: Context<'a>>(
    cx: &mut C,
    error: Handle<'a, JsObject>,
) -> JsResult<'a, JsObject> {
    let env = cx.empty_object();
    let ok = cx.boolean(false);
    env.set(cx, "ok", ok)?;
    env.set(cx, "error", error)?;
    Ok(env)
}
