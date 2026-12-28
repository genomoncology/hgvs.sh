//! Translate Rust SDK `Failure` values into R error payload lists.

use crate::convert::json_value_to_owned;
use hgvs_sh::{Failure, Problem, cells};
use savvy::{IntoExtPtrSexp, NullSexp, OwnedIntegerSexp, OwnedListSexp, OwnedStringSexp, Result};

pub(crate) fn is_domain_refusal(failure: &Failure) -> bool {
    // The client itself refuses an empty name, without a reply and so without a status.
    failure.status == Some(422) || (failure.status.is_none() && failure.code() == "invalid_input")
}

pub(crate) fn na_input_problem() -> Problem {
    Problem {
        code: "invalid_input".into(),
        message: "Variant input is NA.".into(),
        details: None,
        request_id: None,
        docs_url: None,
        more: serde_json::Map::new(),
    }
}

pub(crate) fn local_error_envelope(code: &str, message: &str) -> Result<OwnedListSexp> {
    let failure = Failure {
        status: None,
        body: Box::new(hgvs_sh::ErrorEnvelope::new(code, message)),
    };
    error_envelope(failure, None, None)
}

pub(crate) fn error_envelope(
    failure: Failure,
    completed: Option<OwnedListSexp>,
    first_unfinished: Option<usize>,
) -> Result<OwnedListSexp> {
    let more = cells::unknown_text(failure.body.unknown());
    let problem = failure.body.error;
    let mut err = OwnedListSexp::new(9, true)?;

    match failure.status {
        Some(code) => err.set_name_and_value(
            0,
            "status",
            OwnedIntegerSexp::try_from_scalar(i32::from(code))?,
        )?,
        None => err.set_name_and_value(0, "status", NullSexp)?,
    }
    err.set_name_and_value(1, "code", OwnedStringSexp::try_from_scalar(&problem.code)?)?;
    err.set_name_and_value(
        2,
        "message",
        OwnedStringSexp::try_from_scalar(&problem.message)?,
    )?;

    match problem.details {
        Some(value) => err.set_name_and_value(3, "details", json_value_to_owned(value)?)?,
        None => err.set_name_and_value(3, "details", NullSexp)?,
    }
    match problem.request_id.as_deref() {
        Some(id) => {
            err.set_name_and_value(4, "request_id", OwnedStringSexp::try_from_scalar(id)?)?
        }
        None => err.set_name_and_value(4, "request_id", NullSexp)?,
    }
    match problem.docs_url.as_deref() {
        Some(url) => {
            err.set_name_and_value(5, "docs_url", OwnedStringSexp::try_from_scalar(url)?)?
        }
        None => err.set_name_and_value(5, "docs_url", NullSexp)?,
    }
    match completed {
        Some(df) => err.set_name_and_value(6, "completed", df)?,
        None => err.set_name_and_value(6, "completed", NullSexp)?,
    }
    err.set_name(7, "first_unfinished")?;
    if let Some(n) = first_unfinished {
        match i32::try_from(n) {
            Ok(i) => err.set_value(7, OwnedIntegerSexp::try_from_scalar(i)?)?,
            Err(_) => err.set_value(
                7,
                savvy::OwnedRealSexp::try_from_scalar(crate::convert::exact_double(n as u64)?)?,
            )?,
        }
    }
    if more.is_empty() {
        err.set_name_and_value(8, "more", NullSexp)?;
    } else {
        err.set_name_and_value(8, "more", OwnedStringSexp::try_from_scalar(&more)?)?;
    }

    let mut env = OwnedListSexp::new(2, true)?;
    env.set_name_and_value(0, "state", OwnedStringSexp::try_from_scalar("error")?)?;
    env.set_name_and_value(1, "error", err)?;
    Ok(env)
}

pub(crate) fn ok_envelope(value: OwnedListSexp) -> Result<OwnedListSexp> {
    let mut env = OwnedListSexp::new(2, true)?;
    env.set_name_and_value(0, "state", OwnedStringSexp::try_from_scalar("ok")?)?;
    env.set_name_and_value(1, "value", value)?;
    Ok(env)
}

pub(crate) fn ok_extptr_envelope<T: IntoExtPtrSexp>(value: T) -> Result<OwnedListSexp> {
    let mut env = OwnedListSexp::new(2, true)?;
    env.set_name_and_value(0, "state", OwnedStringSexp::try_from_scalar("ok")?)?;
    env.set_name(1, "value")?;
    // Allocate the unprotected external pointer only after the list and names are ready,
    // then store it immediately via set_value (which performs no R allocations).
    env.set_value(1, value.into_external_pointer())?;
    Ok(env)
}

pub(crate) fn pending_extptr_envelope<T: IntoExtPtrSexp>(handle: T) -> Result<OwnedListSexp> {
    let mut env = OwnedListSexp::new(2, true)?;
    env.set_name_and_value(0, "state", OwnedStringSexp::try_from_scalar("pending")?)?;
    env.set_name(1, "handle")?;
    env.set_value(1, handle.into_external_pointer())?;
    Ok(env)
}
