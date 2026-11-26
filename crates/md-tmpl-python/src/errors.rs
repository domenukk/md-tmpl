//! Map Rust [`TemplateError`] variants to the Python exception hierarchy.
//!
//! The Python exceptions live in `md_tmpl._exceptions` and now map 1:1
//! onto the Rust enum, so each variant surfaces as its own Python type
//! carrying a stable `kind` attribute and structured fields:
//!
//! - `TemplateSyntaxError`       ← `Syntax` (with `line`, `snippet`)
//! - `UndefinedVariableError`    ← `UndefinedVariable` (with `variable`)
//! - `MissingParamsError`        ← `MissingParams` (with `missing`)
//! - `TypeMismatchError`         ← `TypeMismatch` (with `path`, `expected`, `actual`)
//! - `UnknownFilterError`        ← `UnknownFilter` (with `filter`)
//! - `IncludeNotFoundError`      ← `IncludeNotFound` (with `include`)
//! - `DeclarationsMutatedError`  ← `DeclarationsMutated` (with `details`)
//! - `ExtraParamsError`          ← `ExtraParams` (with `extra`)
//! - `TemplatePanicError`        ← `Panic`
//! - `AssertionFailedError`      ← `AssertionFailed` (with `condition`, `assertion_message`)
//! - `ArithmeticError`           ← `ArithmeticError` (with `details`)
//! - `TemplateError`             ← `Io` (constructed with `kind="io"`)

use md_tmpl::TemplateError;
use pyo3::{prelude::*, types::PyDict};

/// Convert a [`TemplateError`] into the matching Python exception.
///
/// Each variant is mapped to its own Python exception class, passing the
/// human-readable message (`err.to_string()`) as the first positional
/// argument and the variant's structured payload as keyword arguments.
///
/// Falls back to a bare `ValueError` (still a superclass of every
/// `TemplateError`) if the `_exceptions` module can't be imported, or if
/// looking up / constructing the specific exception type fails — this keeps
/// the bindings usable even if `_exceptions.py` is missing or out of sync.
fn py_single_kwarg<'py, V: IntoPyObject<'py>>(
    py: Python<'py>,
    key: &str,
    val: V,
) -> PyResult<Bound<'py, PyDict>> {
    let kwargs = PyDict::new(py);
    kwargs.set_item(key, val)?;
    Ok(kwargs)
}

fn error_class_and_kwargs<'py>(
    py: Python<'py>,
    err: &TemplateError,
) -> PyResult<(&'static str, Option<Bound<'py, PyDict>>)> {
    match err {
        TemplateError::Syntax(syntax) => {
            let kwargs = PyDict::new(py);
            let line = syntax.line.map(|l| l as u64);
            kwargs.set_item("line", line)?;
            kwargs.set_item("snippet", syntax.snippet.clone())?;
            Ok(("TemplateSyntaxError", Some(kwargs)))
        }
        TemplateError::UndefinedVariable(name) => Ok((
            "UndefinedVariableError",
            Some(py_single_kwarg(py, "variable", name.clone())?),
        )),
        TemplateError::MissingParams(names) => Ok((
            "MissingParamsError",
            Some(py_single_kwarg(py, "missing", names.clone())?),
        )),
        TemplateError::TypeMismatch {
            name,
            expected,
            actual,
            ..
        } => {
            let kwargs = PyDict::new(py);
            kwargs.set_item("path", name.clone())?;
            kwargs.set_item("expected", expected.clone())?;
            kwargs.set_item("actual", actual.clone())?;
            Ok(("TypeMismatchError", Some(kwargs)))
        }
        TemplateError::UnknownFilter(name) => Ok((
            "UnknownFilterError",
            Some(py_single_kwarg(py, "filter", name.clone())?),
        )),
        TemplateError::IncludeNotFound(path) => Ok((
            "IncludeNotFoundError",
            Some(py_single_kwarg(py, "include", path.clone())?),
        )),
        TemplateError::DeclarationsMutated { details } => Ok((
            "DeclarationsMutatedError",
            Some(py_single_kwarg(py, "details", details.clone())?),
        )),
        TemplateError::ExtraParams(names) => Ok((
            "ExtraParamsError",
            Some(py_single_kwarg(py, "extra", names.clone())?),
        )),
        TemplateError::Panic(_) => Ok(("TemplatePanicError", None)),
        TemplateError::AssertionFailed { condition, message } => {
            let kwargs = PyDict::new(py);
            kwargs.set_item("condition", condition.clone())?;
            kwargs.set_item("assertion_message", message.clone())?;
            Ok(("AssertionFailedError", Some(kwargs)))
        }
        TemplateError::ArithmeticError(details) => Ok((
            "TemplateArithmeticError",
            Some(py_single_kwarg(py, "details", details.clone())?),
        )),
        TemplateError::Io(_) => Ok(("TemplateError", Some(py_single_kwarg(py, "kind", "io")?))),
    }
}

pub(crate) fn template_error_to_py(err: &TemplateError) -> PyErr {
    Python::attach(|py| {
        let msg = err.to_string();
        let Ok(exc_mod) = py.import("md_tmpl._exceptions") else {
            return pyo3::exceptions::PyValueError::new_err(msg);
        };
        let (exc_name, kwargs) = match error_class_and_kwargs(py, err) {
            Ok(pair) => pair,
            Err(py_err) => return py_err,
        };
        let Ok(exc_type) = exc_mod.getattr(exc_name) else {
            return pyo3::exceptions::PyValueError::new_err(msg);
        };
        let constructed = match kwargs {
            Some(kwargs) => exc_type.call((msg.clone(),), Some(&kwargs)),
            None => exc_type.call1((msg.clone(),)),
        };
        match constructed {
            Ok(instance) => PyErr::from_value(instance),
            Err(py_err) => py_err,
        }
    })
}
