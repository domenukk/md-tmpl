//! Frontmatter `test-defaults:` and `test-matrix:` parsing and validation.
//!
//! Enables authors to declare representative parameter combinations directly in
//! frontmatter so `Template::compile` (and the `template!` / `include_template!`
//! proc-macros) verify every matrix point against `{% assert %}`, `{% panic %}`,
//! arithmetic invariants, and type/range constraints at compile time.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    ImportedNamespace,
    params::{
        eval_const_default_expr, find_char_at_depth_zero, parse_default_value_full,
        qualified_variant_default_error, split_at_depth_zero,
    },
};
use crate::{
    compat::{HashMap, HashSet},
    error::TemplateError,
    types::{VarDecl, VarType},
    value::Value,
};

/// Parse `test-defaults:` entries (`- name = value` or `[name = value, ...]`).
pub(crate) fn parse_test_defaults(
    raw: &str,
    declarations: &[VarDecl],
    available_consts: &HashMap<String, Value>,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<Vec<(String, Value)>, TemplateError> {
    let entries = split_section_entries(raw);
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let (key, val) = parse_param_assignment(
            "test-defaults",
            &entry,
            declarations,
            available_consts,
            type_aliases,
            resolved_imports,
        )?;
        if !seen.insert(key.clone()) {
            return Err(TemplateError::syntax(format!(
                "test-defaults: duplicate parameter '{key}'"
            )));
        }
        out.push((key, val));
    }
    Ok(out)
}

/// Parse `test-matrix:` entries (`- {k = v, ...}` or `[{k = v, ...}, ...]`).
pub(crate) fn parse_test_matrix(
    raw: &str,
    declarations: &[VarDecl],
    available_consts: &HashMap<String, Value>,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<Vec<Vec<(String, Value)>>, TemplateError> {
    let entries = split_section_entries(raw);
    let mut rows = Vec::with_capacity(entries.len());
    for (row_idx, entry) in entries.iter().enumerate() {
        let trimmed = entry.trim();
        let Some(inner) = trimmed
            .strip_prefix(crate::consts::BRACE_OPEN)
            .and_then(|s| s.strip_suffix(crate::consts::BRACE_CLOSE))
        else {
            return Err(TemplateError::syntax(format!(
                "test-matrix[{row_idx}]: expected '{{key = value, ...}}', got '{trimmed}'"
            )));
        };
        let label = format!("test-matrix[{row_idx}]");
        let mut seen = HashSet::new();
        let mut row = Vec::new();
        for pair in split_at_depth_zero(inner) {
            let pair = pair.trim();
            if pair.is_empty() {
                continue;
            }
            let (key, val) = parse_param_assignment(
                &label,
                pair,
                declarations,
                available_consts,
                type_aliases,
                resolved_imports,
            )?;
            if !seen.insert(key.clone()) {
                return Err(TemplateError::syntax(format!(
                    "{label}: duplicate parameter '{key}'"
                )));
            }
            row.push((key, val));
        }
        rows.push(row);
    }
    Ok(rows)
}

fn split_section_entries(raw: &str) -> Vec<String> {
    super::params::split_section_items(raw)
}

fn parse_param_assignment(
    section: &str,
    entry: &str,
    declarations: &[VarDecl],
    available_consts: &HashMap<String, Value>,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<(String, Value), TemplateError> {
    let Some(eq_pos) = find_char_at_depth_zero(entry, crate::consts::EQUALS) else {
        return Err(TemplateError::syntax(format!(
            "{section}: expected 'param = value', got '{entry}'"
        )));
    };
    let name = entry[..eq_pos].trim();
    let raw_val = entry[eq_pos + 1..].trim();
    if name.is_empty() || raw_val.is_empty() {
        return Err(TemplateError::syntax(format!(
            "{section}: expected 'param = value', got '{entry}'"
        )));
    }
    let Some(decl) = declarations.iter().find(|d| d.name == name) else {
        let hint =
            tmpl_core::suggest::closest_match(name, declarations.iter().map(|d| d.name.as_str()))
                .map_or_else(String::new, |s| format!(" (did you mean '{s}'?)"));
        return Err(TemplateError::syntax(format!(
            "{section}: unknown parameter '{name}'{hint}"
        )));
    };
    let val = match parse_default_value_full(
        raw_val,
        &decl.var_type,
        available_consts,
        type_aliases,
        resolved_imports,
    ) {
        Some(v) => v,
        None => {
            match eval_const_default_expr(raw_val, &decl.var_type, available_consts, type_aliases) {
                Ok(Some(v)) => v,
                Ok(None) => {
                    if let Some(msg) = qualified_variant_default_error(raw_val, &decl.var_type) {
                        return Err(TemplateError::syntax(format!("{section} '{name}': {msg}")));
                    }
                    return Err(TemplateError::syntax(format!(
                        "{section}: invalid value '{raw_val}' for parameter '{name}' of type '{}'",
                        decl.var_type
                    )));
                }
                Err(expr_err) => {
                    return Err(TemplateError::syntax(format!(
                        "{section}: invalid constant expression '{raw_val}' for '{name}': {expr_err}"
                    )));
                }
            }
        }
    };
    if let Err(err) = decl.var_type.check(&val) {
        return Err(TemplateError::syntax(format!(
            "{section}: parameter '{name}' failed type check: {err}"
        )));
    }
    Ok((name.to_string(), val))
}
