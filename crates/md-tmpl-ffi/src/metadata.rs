//! Template metadata and defaults/constants introspection FFI.

use std::{ffi::c_char, ptr};

use md_tmpl::{Context, Value};

use crate::{
    EMPTY_JSON_ARRAY, EMPTY_JSON_OBJECT, EMPTY_STR, JSON_BOOL_FALSE, JSON_BOOL_TRUE, JSON_NULL,
    JSON_TEMPLATE_PLACEHOLDER, PtContext, PtTemplate, catch_ffi_val, into_cstring_raw,
};

/// Return the source hash of a template.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_source_hash(tmpl: *const PtTemplate) -> u64 {
    catch_ffi_val(0, || match unsafe { tmpl.as_ref() } {
        Some(t) => t.inner.source_hash(),
        None => 0,
    })
}

/// Return the number of compile-time verification points declared by `test-matrix:` / `test-defaults:`.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_test_matrix_len(tmpl: *const PtTemplate) -> usize {
    catch_ffi_val(0, || match unsafe { tmpl.as_ref() } {
        Some(t) => t.inner.test_matrix_len(),
        None => 0,
    })
}

/// Render the `index`-th verification point declared by `test-matrix:` / `test-defaults:`.
///
/// On success, returns a newly allocated string (caller must free with `pt_free_string`)
/// and sets `*out_err = NULL`. On failure, returns NULL and sets `*out_err`.
///
/// # Safety
///
/// - `tmpl` must be a valid template handle.
/// - `out_err` must be a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_render_test_point(
    tmpl: *const PtTemplate,
    index: usize,
    out_err: *mut *mut c_char,
) -> *mut c_char {
    unsafe {
        crate::catch_ffi_out_err(out_err, ptr::null_mut(), |out_err| {
            let Some(t) = tmpl.as_ref() else {
                *out_err = crate::err_to_cstring(crate::ERR_NULL_TEMPLATE);
                return ptr::null_mut();
            };
            match t.inner.render_test_point(index) {
                Ok(rendered) => {
                    *out_err = ptr::null_mut();
                    into_cstring_raw(rendered)
                }
                Err(e) => {
                    *out_err = crate::terr_to_cstring(&e);
                    ptr::null_mut()
                }
            }
        })
    }
}

/// Return the template name from frontmatter, or null if none was declared.
///
/// A non-null result must be freed with `pt_free_string`. Null means the
/// template has no `name:` field (distinct from an empty name).
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_name(tmpl: *const PtTemplate) -> *mut c_char {
    catch_ffi_val(ptr::null_mut(), || {
        match unsafe { tmpl.as_ref() }.and_then(|t| t.inner.name()) {
            Some(name) => into_cstring_raw(name),
            None => ptr::null_mut(),
        }
    })
}

/// Return the template description from frontmatter, or null if none was declared.
///
/// A non-null result must be freed with `pt_free_string`. Null means the
/// template has no `description:` field (distinct from an empty description).
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_description(tmpl: *const PtTemplate) -> *mut c_char {
    catch_ffi_val(ptr::null_mut(), || {
        match unsafe { tmpl.as_ref() }.and_then(|t| t.inner.description()) {
            Some(desc) => into_cstring_raw(desc),
            None => ptr::null_mut(),
        }
    })
}

/// Return the template body (after frontmatter stripping).
///
/// The returned string must be freed with `pt_free_string`.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_body(tmpl: *const PtTemplate) -> *mut c_char {
    catch_ffi_val(ptr::null_mut(), || match unsafe { tmpl.as_ref() } {
        Some(t) => into_cstring_raw(t.inner.body()),
        None => into_cstring_raw(EMPTY_STR),
    })
}

/// Return declarations as a JSON array of `[name, type]` pairs.
///
/// The returned string must be freed with `pt_free_string`.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_declarations(tmpl: *const PtTemplate) -> *mut c_char {
    catch_ffi_val(ptr::null_mut(), || {
        let Some(tmpl) = (unsafe { tmpl.as_ref() }) else {
            return into_cstring_raw(EMPTY_JSON_ARRAY);
        };
        let decls: Vec<String> = tmpl
            .inner
            .declaration_pairs()
            .into_iter()
            .map(|(name, ty)| {
                format!(
                    "[\"{}\",\"{}\"]",
                    md_tmpl::escape_json_str(&name),
                    md_tmpl::escape_json_str(&ty)
                )
            })
            .collect();
        into_cstring_raw(format!("[{}]", decls.join(",")))
    })
}

/// Set the maximum include depth.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_set_max_include_depth(tmpl: *mut PtTemplate, depth: usize) {
    catch_ffi_val((), || {
        if let Some(t) = unsafe { tmpl.as_ref() } {
            t.inner.set_max_include_depth_shared(depth);
        }
    });
}

/// Convert a template `Value` to a JSON string.
pub(crate) fn value_to_json(val: &Value) -> String {
    match val {
        Value::Str(s) => format!("\"{}\"", md_tmpl::escape_json_str(s)),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => {
            if !f.is_finite() {
                JSON_NULL.to_string()
            } else if *f == 0.0 {
                "0".to_string()
            } else {
                format!("{f}")
            }
        }
        Value::Bool(b) => if *b { JSON_BOOL_TRUE } else { JSON_BOOL_FALSE }.to_string(),
        Value::List(items) => {
            let inner: Vec<String> = items.iter().map(value_to_json).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Struct(map) => {
            let pairs: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("\"{}\": {}", md_tmpl::escape_json_str(k), value_to_json(v)))
                .collect();
            format!("{{{}}}", pairs.join(", "))
        }
        Value::Tmpl(_) => JSON_TEMPLATE_PLACEHOLDER.to_string(),
        Value::None => JSON_NULL.to_string(),
    }
}

/// Returns the default values as a JSON object string.
///
/// Only parameters with defaults are included. The caller must free
/// the string with `pt_free_string`.
///
/// Returns `"{}"` if no defaults exist.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_defaults_json(tmpl: *const PtTemplate) -> *mut c_char {
    catch_ffi_val(ptr::null_mut(), || {
        let Some(tmpl) = (unsafe { tmpl.as_ref() }) else {
            return into_cstring_raw(EMPTY_JSON_OBJECT);
        };
        let defaults = tmpl.inner.defaults();
        if defaults.is_empty() {
            return into_cstring_raw(EMPTY_JSON_OBJECT);
        }
        let pairs: Vec<String> = defaults
            .iter()
            .map(|(k, v)| format!("\"{}\": {}", md_tmpl::escape_json_str(k), value_to_json(v)))
            .collect();
        into_cstring_raw(format!("{{{}}}", pairs.join(", ")))
    })
}

/// Returns the constants as a JSON object string.
///
/// Only template-level constants are included (not imported ones).
/// The caller must free the string with `pt_free_string`.
///
/// Returns `"{}"` if no constants exist.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_consts_json(tmpl: *const PtTemplate) -> *mut c_char {
    catch_ffi_val(ptr::null_mut(), || {
        let Some(tmpl) = (unsafe { tmpl.as_ref() }) else {
            return into_cstring_raw(EMPTY_JSON_OBJECT);
        };
        let consts = tmpl.inner.consts();
        if consts.is_empty() {
            return into_cstring_raw(EMPTY_JSON_OBJECT);
        }
        let pairs: Vec<String> = consts
            .iter()
            .map(|(k, v)| format!("\"{}\": {}", md_tmpl::escape_json_str(k), value_to_json(v)))
            .collect();
        into_cstring_raw(format!("{{{}}}", pairs.join(", ")))
    })
}

/// Create a context pre-filled with all default parameter values.
///
/// Returns a new context handle that the caller must free with
/// `pt_context_free`. If no defaults exist, returns an empty context.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_defaults_context(tmpl: *const PtTemplate) -> *mut PtContext {
    catch_ffi_val(ptr::null_mut(), || {
        let Some(tmpl) = (unsafe { tmpl.as_ref() }) else {
            return Box::into_raw(Box::new(PtContext {
                inner: Context::new(),
            }));
        };
        Box::into_raw(Box::new(PtContext {
            inner: tmpl.inner.defaults_context(),
        }))
    })
}

/// Returns the imported constants as a JSON object string.
///
/// These are constants imported from other templates via `imports:` directives,
/// keyed by `stem.NAME` (e.g. `other.MAX_RETRIES`).
///
/// The caller must free the string with `pt_free_string`.
/// Returns `"{}"` if no imported constants exist.
///
/// # Safety
///
/// `tmpl` must be a valid template handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pt_template_imported_consts_json(tmpl: *const PtTemplate) -> *mut c_char {
    catch_ffi_val(ptr::null_mut(), || {
        let Some(tmpl) = (unsafe { tmpl.as_ref() }) else {
            return into_cstring_raw(EMPTY_JSON_OBJECT);
        };
        let imported = tmpl.inner.imported_consts();
        if imported.is_empty() {
            return into_cstring_raw(EMPTY_JSON_OBJECT);
        }
        let pairs: Vec<String> = imported
            .iter()
            .map(|(k, v)| format!("\"{}\": {}", md_tmpl::escape_json_str(k), value_to_json(v)))
            .collect();
        into_cstring_raw(format!("{{{}}}", pairs.join(", ")))
    })
}
