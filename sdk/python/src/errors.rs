//! Translate Rust SDK `Failure` values into typed Python `HgvsError` exceptions.

use crate::convert::json_value_to_py;
use hgvs_sh::Failure;
use pyo3::{
    Bound, PyAny, PyErr, PyResult, Python,
    types::{PyAnyMethods, PyList, PyModule},
};

pub(crate) fn failure_to_py_err<'py>(
    py: Python<'py>,
    failure: Failure,
    completed: Option<Bound<'py, PyList>>,
    first_unfinished: Option<usize>,
) -> PyErr {
    match build_exception(py, failure, completed, first_unfinished) {
        Ok(exc) => PyErr::from_value(exc),
        Err(err) => err,
    }
}

pub(crate) fn config_err(py: Python<'_>, message: &str) -> PyErr {
    raw_error(py, "invalid_config", message, None)
}

pub(crate) fn transport_err(py: Python<'_>, message: &str) -> PyErr {
    raw_error(py, "connection_error", message, None)
}

fn build_exception<'py>(
    py: Python<'py>,
    failure: Failure,
    completed: Option<Bound<'py, PyList>>,
    first_unfinished: Option<usize>,
) -> PyResult<Bound<'py, PyAny>> {
    let more = json_value_to_py(py, failure.body.unknown().into())?;
    let problem = failure.body.error;
    let details = match problem.details {
        Some(value) => Some(json_value_to_py(py, value)?),
        None => None,
    };
    let module = PyModule::import(py, "hgvs_sh._errors")?;
    let factory = module.getattr("_make_error")?;
    factory.call1((
        failure.status,
        problem.code,
        problem.message,
        details,
        problem.request_id,
        problem.docs_url,
        completed,
        first_unfinished,
        more,
    ))
}

pub(crate) fn raw_error(
    py: Python<'_>,
    code: &str,
    message: &str,
    first_unfinished: Option<usize>,
) -> PyErr {
    let build = || {
        py.import("hgvs_sh._errors")?
            .getattr("_make_error")?
            .call1((
                py.None(),
                code,
                message,
                py.None(),
                py.None(),
                py.None(),
                py.None(),
                first_unfinished,
            ))
    };
    build().map_or_else(|e| e, PyErr::from_value)
}
