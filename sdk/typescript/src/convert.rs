//! Convert validated Rust SDK results into camelCase JavaScript objects.

use hgvs_sh::{BatchItem, ClinVar, ReferenceCheck, TranscriptName, ValidationIssue};
use neon::{
    context::Cx,
    prelude::{
        Context, Handle, JsArray, JsFunction, JsObject, JsResult, JsValue, NeonResult, Object,
        Value,
    },
};
use serde::Serialize;

fn set_ok_status<'a, C: Context<'a>>(cx: &mut C, obj: &Handle<'a, JsObject>) -> NeonResult<()> {
    let ok = cx.boolean(true);
    let status = cx.string("ok");
    obj.set(cx, "ok", ok)?;
    obj.set(cx, "status", status)?;
    Ok(())
}

fn string_vec_to_js<'a, C: Context<'a>>(cx: &mut C, items: Vec<String>) -> JsResult<'a, JsArray> {
    let arr = cx.empty_array();
    for (idx, item) in items.into_iter().enumerate() {
        let js_item = cx.string(item);
        arr.set(cx, idx as u32, js_item)?;
    }
    Ok(arr)
}

/// JSON as Node itself reads it. So every name becomes a field of the object's own, `__proto__` too.
pub(crate) fn json_to_js<'a, C: Context<'a>, T: Value>(
    cx: &mut C,
    json: impl Serialize,
) -> JsResult<'a, T> {
    let text = serde_json::to_string(&json).or_else(|error| cx.throw_error(error.to_string()))?;
    let text = cx.string(text);
    let reader: Handle<JsObject> = cx.global("JSON")?;
    let read: Handle<JsFunction> = reader.get(cx, "parse")?;
    read.call_with(cx).arg(text).apply(cx)
}

/// An object for a part of an answer, with the fields that this version doesn't know.
pub(crate) fn part<'a, C: Context<'a>>(
    cx: &mut C,
    more: serde_json::Map<String, serde_json::Value>,
) -> JsResult<'a, JsObject> {
    let obj = cx.empty_object();
    if !more.is_empty() {
        let more: Handle<JsObject> = json_to_js(cx, more)?;
        obj.set(cx, "more", more)?;
    }
    Ok(obj)
}

pub(crate) fn batch_list_to_js<'a, T>(
    cx: &mut Cx<'a>,
    items: Vec<BatchItem<T>>,
    convert: impl Fn(&mut Cx<'a>, T) -> JsResult<'a, JsObject>,
) -> JsResult<'a, JsArray> {
    let arr = cx.empty_array();
    for (idx, item) in items.into_iter().enumerate() {
        let entry = match item {
            BatchItem::Ok { result } => convert(cx, result)?,
            BatchItem::Error { input, error, more } => {
                let obj = part(cx, more)?;
                let input = cx.string(input);
                let ok = cx.boolean(false);
                let status = cx.string("error");
                let error = problem_to_js(cx, error)?;
                obj.set(cx, "ok", ok)?;
                obj.set(cx, "status", status)?;
                obj.set(cx, "input", input)?;
                obj.set(cx, "error", error)?;
                obj
            }
        };
        arr.set(cx, idx as u32, entry)?;
    }
    Ok(arr)
}

fn list_to_js<'a, C: Context<'a>, T>(
    cx: &mut C,
    entries: Vec<T>,
    convert: impl Fn(&mut C, T) -> JsResult<'a, JsObject>,
) -> JsResult<'a, JsArray> {
    let list = cx.empty_array();
    for (idx, entry) in entries.into_iter().enumerate() {
        let item = convert(cx, entry)?;
        list.set(cx, idx as u32, item)?;
    }
    Ok(list)
}

include!("convert_gen.rs");

fn validation_issue_to_js<'a>(cx: &mut Cx<'a>, issue: ValidationIssue) -> JsResult<'a, JsObject> {
    let (code, message, more) = match issue {
        ValidationIssue::InvalidInput { message, more } => ("invalid_input", message, more),
        ValidationIssue::ReferenceMismatch { message, more } => {
            ("reference_mismatch", message, more)
        }
    };
    let entry = part(cx, more)?;
    let code = cx.string(code);
    let message = cx.string(message);
    entry.set(cx, "code", code)?;
    entry.set(cx, "message", message)?;
    Ok(entry)
}

fn reference<'a>(cx: &mut Cx<'a>, value: ReferenceCheck) -> Handle<'a, JsValue> {
    match value {
        ReferenceCheck::Checked(flag) => cx.boolean(flag).upcast(),
        ReferenceCheck::Unchecked => cx.null().upcast(),
    }
}

// Keep object identity between the shortcut and the corresponding array item.
fn set_names<'a>(
    cx: &mut Cx<'a>,
    obj: Handle<'a, JsObject>,
    rows: Vec<TranscriptName>,
    canonical_idx: Option<usize>,
) -> NeonResult<()> {
    let arr = cx.empty_array();
    let mut canonical_obj: Option<Handle<'a, JsObject>> = None;
    for (idx, row) in rows.into_iter().enumerate() {
        let entry = transcript_name_to_js(cx, row)?;
        if canonical_idx == Some(idx) {
            canonical_obj = Some(entry);
        }
        arr.set(cx, idx as u32, entry)?;
    }
    obj.set(cx, "names", arr)?;
    if let Some(canon) = canonical_obj {
        obj.set(cx, "canonical", canon)?;
    }

    Ok(())
}

fn clin_var_to_js<'a>(cx: &mut Cx<'a>, clinvar: ClinVar) -> JsResult<'a, JsObject> {
    let obj;
    let (only_together, as_haplotype, listed_by_name) = match clinvar {
        ClinVar::Records {
            records,
            only_together,
            as_haplotype,
            listed_by_name,
            more,
        } => {
            obj = part(cx, more)?;
            let records = list_to_js(cx, records, clin_var_record_to_js)?;
            obj.set(cx, "records", records)?;
            (only_together, as_haplotype, listed_by_name)
        }
        ClinVar::Empty {
            at_place,
            only_together,
            as_haplotype,
            listed_by_name,
            more,
            ..
        } => {
            obj = part(cx, more)?;
            if let Some(found) = at_place {
                let found = at_place_to_js(cx, *found)?;
                obj.set(cx, "atPlace", found)?;
            }
            let status = cx.string("no_match");
            obj.set(cx, "status", status)?;
            (only_together, as_haplotype, listed_by_name)
        }
    };
    if let Some(found) = only_together {
        let found = only_together_to_js(cx, *found)?;
        obj.set(cx, "onlyTogether", found)?;
    }
    if let Some(found) = as_haplotype {
        let found = as_haplotype_to_js(cx, *found)?;
        obj.set(cx, "asHaplotype", found)?;
    }
    if !listed_by_name.is_empty() {
        let listed = list_to_js(cx, listed_by_name, listed_by_name_to_js)?;
        obj.set(cx, "listedByName", listed)?;
    }
    Ok(obj)
}
