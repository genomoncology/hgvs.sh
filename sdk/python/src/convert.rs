//! Convert validated Rust SDK results directly into Python frozen dataclasses.

use hgvs_sh::{BatchItem, ClinVar, ReferenceCheck, ServiceInfo, ValidationIssue};
use pyo3::{
    Bound, IntoPyObject, IntoPyObjectExt, PyAny, PyResult, Python,
    call::PyCallArgs,
    intern,
    types::{PyAnyMethods, PyDict, PyDictMethods, PyList, PyListMethods, PyModule, PyString},
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

fn types_mod(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    PyModule::import(py, "hgvs_sh._types")
}

pub(crate) fn json_value_to_py(py: Python<'_>, value: Value) -> PyResult<Bound<'_, PyAny>> {
    match value {
        Value::Null => py.None().into_bound_py_any(py),
        Value::Bool(flag) => flag.into_bound_py_any(py),
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                i.into_bound_py_any(py)
            } else if let Some(u) = num.as_u64() {
                u.into_bound_py_any(py)
            } else if let Some(f) = num.as_f64() {
                f.into_bound_py_any(py)
            } else {
                num.to_string().into_bound_py_any(py)
            }
        }
        Value::String(text) => text.into_bound_py_any(py),
        Value::Array(items) => {
            let list = PyList::empty(py);
            for item in items {
                py.check_signals()?;
                list.append(json_value_to_py(py, item)?)?;
            }
            Ok(list.into_any())
        }
        Value::Object(entries) => {
            let dict = PyDict::new(py);
            for (k, v) in entries {
                py.check_signals()?;
                dict.set_item(k, json_value_to_py(py, v)?)?;
            }
            Ok(dict.into_any())
        }
    }
}

fn json_map_to_py(py: Python<'_>, map: BTreeMap<String, Value>) -> PyResult<Bound<'_, PyDict>> {
    let dict = PyDict::new(py);
    for (k, v) in map {
        dict.set_item(k, json_value_to_py(py, v)?)?;
    }
    Ok(dict)
}

fn string_map_to_py(py: Python<'_>, map: BTreeMap<String, String>) -> PyResult<Bound<'_, PyDict>> {
    let dict = PyDict::new(py);
    for (k, v) in map {
        dict.set_item(k, v)?;
    }
    Ok(dict)
}

/// The class of a part of an answer, with the fields that this version doesn't know.
struct Part<'py>(Bound<'py, PyAny>, Map<String, Value>);

fn part<'py>(
    module: &Bound<'py, PyModule>,
    name: impl IntoPyObject<'py, Target = PyString>,
    more: Map<String, Value>,
) -> PyResult<Part<'py>> {
    Ok(Part(module.getattr(name)?, more))
}

impl<'py> Part<'py> {
    fn call1(self, values: impl PyCallArgs<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.call(values, None)
    }

    fn call(
        self,
        values: impl PyCallArgs<'py>,
        named: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if self.1.is_empty() {
            return self.0.call(values, named);
        }
        let more = json_value_to_py(self.0.py(), Value::Object(self.1))?;
        match named {
            Some(dict) => {
                dict.set_item("more", more)?;
                self.0.call(values, Some(dict))
            }
            None => {
                let dict = PyDict::new(self.0.py());
                dict.set_item("more", more)?;
                self.0.call(values, Some(&dict))
            }
        }
    }
}

pub(crate) fn batch_list_to_py<'py, T>(
    py: Python<'py>,
    items: Vec<BatchItem<T>>,
    convert: impl Fn(Python<'py>, &Bound<'py, PyModule>, T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let module = types_mod(py)?;
    let list = PyList::empty(py);
    for item in items {
        let entry = match item {
            BatchItem::Ok { result } => convert(py, &module, result)?,
            BatchItem::Error { input, error, more } => {
                let error = problem_to_py(py, &module, error)?;
                part(&module, "ItemError", more)?.call1((input, error))?
            }
        };
        list.append(entry)?;
    }
    Ok(list)
}

fn list_to_py<'py, T>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    entries: Vec<T>,
    convert: impl Fn(Python<'py>, &Bound<'py, PyModule>, T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let list = PyList::empty(py);
    for entry in entries {
        list.append(convert(py, module, entry)?)?;
    }
    Ok(list)
}

pub(crate) fn single_to_py<'py, T>(
    py: Python<'py>,
    value: T,
    convert: impl FnOnce(Python<'py>, &Bound<'py, PyModule>, T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let module = types_mod(py)?;
    convert(py, &module, value)
}

// PyO3 takes up to twelve positional arguments. Longer records pass the rest by name.
macro_rules! record {
    ($convert:ident, $class:ident, $py:ident, $module:ident, $v:ident,
     $($value:expr,)* $(; $($key:literal => $extra:expr,)*)?) => {
        pub(crate) fn $convert<'py>(
            $py: Python<'py>,
            $module: &Bound<'py, PyModule>,
            $v: hgvs_sh::$class,
        ) -> PyResult<Bound<'py, PyAny>> {
            let class = part($module, intern!($py, stringify!($class)), $v.more)?;
            let values = ($($value,)*);
            let named = record!(@named $py $(, $($key => $extra,)*)?);
            class.call(values, named.as_ref())
        }
    };
    (@named $py:ident) => { None::<Bound<'_, PyDict>> };
    (@named $py:ident, $($key:literal => $extra:expr,)*) => {{
        let kwargs = PyDict::new($py);
        $(kwargs.set_item(intern!($py, $key), $extra)?;)*
        Some(kwargs)
    }};
}

include!("convert_gen.rs");

pub(crate) fn service_info_to_py(py: Python<'_>, info: ServiceInfo) -> PyResult<Bound<'_, PyAny>> {
    single_to_py(py, info, service_info_record_to_py)
}

fn reference(value: ReferenceCheck) -> Option<bool> {
    match value {
        ReferenceCheck::Checked(flag) => Some(flag),
        ReferenceCheck::Unchecked => None,
    }
}

fn validation_issue_to_py<'py>(
    _py: Python<'py>,
    module: &Bound<'py, PyModule>,
    issue: ValidationIssue,
) -> PyResult<Bound<'py, PyAny>> {
    let (code, message, more) = match issue {
        ValidationIssue::InvalidInput { message, more } => ("invalid_input", message, more),
        ValidationIssue::ReferenceMismatch { message, more } => {
            ("reference_mismatch", message, more)
        }
    };
    part(module, "ValidationIssue", more)?.call1((code, message))
}

fn clin_var_to_py<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyModule>,
    value: ClinVar,
) -> PyResult<Bound<'py, PyAny>> {
    let (records, status, together, haplotype, listed, place, more) = match value {
        ClinVar::Records {
            records,
            only_together,
            as_haplotype,
            listed_by_name,
            more,
        } => (
            Some(list_to_py(py, module, records, clin_var_record_to_py)?),
            None,
            only_together,
            as_haplotype,
            listed_by_name,
            None,
            more,
        ),
        ClinVar::Empty {
            at_place,
            only_together,
            as_haplotype,
            listed_by_name,
            more,
            ..
        } => (
            None,
            Some("no_match"),
            only_together,
            as_haplotype,
            listed_by_name,
            at_place,
            more,
        ),
    };
    let place = place.map(|v| at_place_to_py(py, module, *v)).transpose()?;
    let together = together
        .map(|v| only_together_to_py(py, module, *v))
        .transpose()?;
    let haplotype = haplotype
        .map(|v| as_haplotype_to_py(py, module, *v))
        .transpose()?;
    let listed = if listed.is_empty() {
        None
    } else {
        Some(list_to_py(py, module, listed, listed_by_name_to_py)?)
    };
    part(module, "ClinVar", more)?.call1((records, status, together, haplotype, listed, place))
}
