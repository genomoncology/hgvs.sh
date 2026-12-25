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
    match build_raw_exception(py, None, "invalid_config", message, None, None, None) {
        Ok(exc) => PyErr::from_value(exc),
        Err(err) => err,
    }
}

pub(crate) fn transport_err(py: Python<'_>, message: &str) -> PyErr {
    match build_raw_exception(py, None, "connection_error", message, None, None, None) {
        Ok(exc) => PyErr::from_value(exc),
        Err(err) => err,
    }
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

fn build_raw_exception<'py>(
    py: Python<'py>,
    status: Option<u16>,
    code: &str,
    message: &str,
    details: Option<Bound<'py, PyAny>>,
    request_id: Option<&str>,
    docs_url: Option<&str>,
) -> PyResult<Bound<'py, PyAny>> {
    let module = PyModule::import(py, "hgvs_sh._errors")?;
    let factory = module.getattr("_make_error")?;
    factory.call1((
        status,
        code,
        message,
        details,
        request_id,
        docs_url,
        Option::<Bound<'py, PyList>>::None,
        Option::<usize>::None,
    ))
}
