//! Condition validation, `in` comparisons, `has()` narrowing, and type
//! compatibility checks.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};

use super::{environment::TypeEnv, paths::validate_compiled_path};
use crate::{
    compiled::{
        ComparisonOp, Condition,
        type_resolve::{
            operand_to_str, resolve_compiled_path_type, resolve_operand_type, validate_operand,
        },
    },
    scope::ConditionOperand,
    types::{VarDecl, VarType},
};

pub(super) fn validate_condition(
    condition: &Condition,
    env: &TypeEnv<'_>,
    errors: &mut Vec<String>,
) {
    match condition {
        Condition::Truthy(operand) => {
            validate_operand(operand, env, errors);
            if let Some(ty) = resolve_operand_vartype(operand, env) {
                // Valid conditions: bool, option(T) (presence + narrow),
                // str (non-empty), int/float (non-zero), list (non-empty).
                // struct, enum, and tmpl have no truthiness.
                if let Some(msg) = non_truthy_message(&ty) {
                    errors.push(format!("type error in condition: {msg}, got {ty}"));
                }
            }
        }
        Condition::Not(inner) => {
            validate_condition(inner, env, errors);
        }
        Condition::And(left, right) => {
            validate_condition(left, env, errors);
            let mut left_narrowed_env = env.clone();
            for (path_str, inner_ty) in extract_all_has_narrowings(left, env) {
                left_narrowed_env.narrowed.insert(path_str, inner_ty);
            }
            validate_condition(right, &left_narrowed_env, errors);
        }
        Condition::Or(left, right) => {
            validate_condition(left, env, errors);
            validate_condition(right, env, errors);
        }
        Condition::Comparison { left, op, right } => {
            if matches!(op, ComparisonOp::In) {
                validate_in_comparison(left, right, env, errors);
                return;
            }

            let left_is_enum =
                resolve_operand_type(left, env).is_some_and(|ty| matches!(ty, VarType::Enum(_)));
            let right_is_enum =
                resolve_operand_type(right, env).is_some_and(|ty| matches!(ty, VarType::Enum(_)));

            if left_is_enum || right_is_enum {
                let enum_side = if left_is_enum { left } else { right };
                errors.push(format!(
                    "cannot compare enum '{}' with '==' — use {{% match %}} instead",
                    operand_to_str(enum_side)
                ));
                return;
            }

            validate_operand(left, env, errors);
            validate_operand(right, env, errors);
        }
        Condition::MatchVariant { expr, variants, .. } => {
            validate_match_variant_condition(expr, variants, env, errors);
        }
    }
}

fn validate_match_variant_condition(
    expr: &crate::scope::CompiledPath,
    variants: &[alloc::borrow::Cow<'static, str>],
    env: &TypeEnv<'_>,
    errors: &mut Vec<String>,
) {
    validate_compiled_path(expr, env, errors);
    let Some(resolved_type) = resolve_compiled_path_type(expr, env) else {
        return;
    };
    match resolved_type {
        VarType::Enum(declared) => {
            for v in variants {
                let name = v.as_ref();
                if name != crate::consts::MATCH_DEFAULT && !declared.iter().any(|d| d.name == name)
                {
                    let valid: Vec<&str> = declared.iter().map(|d| d.name.as_str()).collect();
                    errors.push(format!(
                        "match-as-condition on '{}': unknown variant '{name}' \
                         (declared variants: {})",
                        expr.as_str(),
                        valid.join(", ")
                    ));
                }
            }
        }
        VarType::Option(_) => {
            for v in variants {
                let name = v.as_ref();
                if name != crate::consts::OPTION_SOME
                    && name != crate::consts::OPTION_NONE
                    && name != crate::consts::MATCH_DEFAULT
                {
                    errors.push(format!(
                        "match-as-condition on '{}': unknown variant '{name}' \
                         (option type supports only 'Some' and 'None')",
                        expr.as_str(),
                    ));
                }
            }
        }
        VarType::IntEnum(declared) => {
            let valid = declared
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            for v in variants {
                let label = v.as_ref();
                if label == crate::consts::MATCH_DEFAULT {
                    continue;
                }
                let Ok(n) = label.parse::<i64>() else {
                    errors.push(format!(
                        "match-as-condition on '{}': invalid integer variant '{label}' \
                         (declared values: {valid})",
                        expr.as_str(),
                    ));
                    continue;
                };
                if !declared.contains(&n) {
                    errors.push(format!(
                        "match-as-condition on '{}': unknown variant '{n}' \
                         (declared values: {valid})",
                        expr.as_str(),
                    ));
                }
            }
        }
        other => {
            errors.push(format!(
                "match-as-condition on '{}': expected enum or option type, got {other}",
                expr.as_str(),
            ));
        }
    }
}

/// Returns a diagnostic message if `ty` has no truthiness and therefore cannot
/// be used directly as a condition in `{% if %}` / `{% elif %}` / guards.
///
/// `struct`, `enum`, and `tmpl` have no truthiness. All other types
/// (`bool`, `option(T)`, `str`, `int`, `float`, `list`) are valid conditions.
fn non_truthy_message(ty: &VarType) -> Option<&'static str> {
    match ty {
        VarType::Struct(_) => {
            Some("cannot evaluate truthiness of struct — access a field or compare it instead")
        }
        VarType::Enum(_) => Some("cannot evaluate truthiness of enum — use {% match %} instead"),
        VarType::Tmpl(_) => {
            Some("cannot evaluate truthiness of template handle — use {% include %} instead")
        }
        VarType::Option(_) => {
            Some("cannot evaluate truthiness of option — use has(x) to check presence")
        }
        _ => None,
    }
}

fn in_types_compatible(a: &VarType, b: &VarType) -> bool {
    match (a, b) {
        (VarType::Str, VarType::Enum(_)) | (VarType::Enum(_), VarType::Str) => true,
        _ => types_compatible(a, b),
    }
}

pub(in crate::compiled) fn resolve_operand_vartype(
    operand: &ConditionOperand,
    env: &TypeEnv<'_>,
) -> Option<VarType> {
    match operand {
        ConditionOperand::Literal(lit) => match lit {
            crate::value::Value::Str(_) => Some(VarType::Str),
            crate::value::Value::Int(_) => Some(VarType::Int),
            crate::value::Value::Float(_) => Some(VarType::Float),
            crate::value::Value::Bool(_) => Some(VarType::Bool),
            _ => None,
        },
        ConditionOperand::InterpolatedStr(_) | ConditionOperand::Kind(_) => Some(VarType::Str),
        ConditionOperand::Kinds(_) => Some(VarType::List(vec![VarDecl {
            name: String::new(),
            var_type: VarType::Str,
            default_value: None,
        }])),
        ConditionOperand::Len(_) | ConditionOperand::Idx(_) => Some(VarType::Int),
        ConditionOperand::Has(_) => Some(VarType::Bool),
        ConditionOperand::Path { path, .. } => resolve_compiled_path_type(path, env).cloned(),
        ConditionOperand::Filtered { base, filters } => match filters.last().map(|f| f.kind) {
            Some(
                crate::compiled::FilterKind::Add
                | crate::compiled::FilterKind::Sub
                | crate::compiled::FilterKind::Limit,
            )
            | None => resolve_operand_vartype(base, env),
            Some(_) => Some(VarType::Str),
        },
        ConditionOperand::Neg(inner) => match resolve_operand_vartype(inner, env) {
            Some(ty) if ty.is_int_like() => Some(VarType::Int),
            Some(ty) if ty.is_float_like() => Some(VarType::Float),
            other => other,
        },
        ConditionOperand::BinOp { left, right, .. } => {
            let l = resolve_operand_vartype(left, env)?;
            let r = resolve_operand_vartype(right, env)?;
            if l.is_float_like() || r.is_float_like() {
                Some(VarType::Float)
            } else if l.is_int_like() && r.is_int_like() {
                Some(VarType::Int)
            } else {
                None
            }
        }
    }
}

fn validate_in_comparison(
    left: &ConditionOperand,
    right: &ConditionOperand,
    env: &TypeEnv<'_>,
    errors: &mut Vec<String>,
) {
    validate_operand(left, env, errors);
    validate_operand(right, env, errors);

    // Static enum variant check: if right is kinds(EnumPath), check left literal string(s).
    if let ConditionOperand::Kinds(path) = right {
        if let Some(VarType::Enum(variants)) = resolve_compiled_path_type(path, env) {
            if let ConditionOperand::Literal(crate::value::Value::Str(str_val)) = left {
                if !variants.iter().any(|v| v.name == *str_val) {
                    errors.push(format!(
                        "static string \"{str_val}\" is not a valid variant of enum '{}'",
                        path.as_str()
                    ));
                }
            }
        }
    }

    let left_ty = resolve_operand_vartype(left, env);
    let right_ty = resolve_operand_vartype(right, env);

    let (Some(l_ty), Some(r_ty)) = (&left_ty, &right_ty) else {
        return;
    };

    match r_ty {
        VarType::Str => {
            let valid = match l_ty {
                VarType::Str => true,
                VarType::List(fields)
                    if !fields.is_empty() && fields[0].var_type == VarType::Str =>
                {
                    true
                }
                _ => false,
            };
            if !valid {
                errors.push(format!(
                    "type mismatch for 'in': checking substring in string requires string or list of strings on left, got {l_ty}"
                ));
            }
        }
        VarType::List(fields) => {
            let elem_ty = if fields.is_empty() {
                &VarType::Str // fallback for empty list
            } else {
                &fields[0].var_type
            };
            match l_ty {
                VarType::List(left_fields) => {
                    let left_elem = if left_fields.is_empty() {
                        &VarType::Str
                    } else {
                        &left_fields[0].var_type
                    };
                    if !in_types_compatible(left_elem, elem_ty) {
                        errors.push(format!(
                            "list element type mismatch in subset check: expected list of {elem_ty}, got list of {left_elem}"
                        ));
                    }
                }
                scalar => {
                    if !in_types_compatible(scalar, elem_ty) {
                        errors.push(format!(
                            "element type mismatch for 'in': expected {elem_ty}, got {scalar}"
                        ));
                    }
                }
            }
        }
        other => {
            errors.push(format!(
                "cannot use 'in' with right operand '{}': expected list or string, got {other}",
                operand_to_str(right)
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// has() flow-sensitive narrowing
// ---------------------------------------------------------------------------

/// If the condition is `has(path)` and `path` resolves to an option type,
/// return `(path_str, narrowed_type)` where `narrowed_type` is the inner
/// type of the option (transparent unwrap).
///
/// This enables `{% if has(x) %} {{ x }} {% /if %}` to type-check.
fn extract_has_narrowing(condition: &Condition, env: &TypeEnv<'_>) -> Option<(String, VarType)> {
    let Condition::Truthy(ConditionOperand::Has(path) | ConditionOperand::Path { path, .. }) =
        condition
    else {
        return None;
    };

    let path_str = path.as_str();

    // Resolve the type for this path; only `option(T)` supports has()-narrowing.
    let ty = resolve_compiled_path_type(path, env)?;

    // Narrow option to its inner type (transparent unwrap).
    match ty {
        VarType::Option(inner) => Some((path_str.to_string(), inner.as_ref().clone())),
        _ => None,
    }
}

/// Extract all has()-based narrowings from a condition tree.
///
/// For `&&` chains like `has(a) && has(b)`, this returns both narrowings.
/// For `||` and `!`, no narrowings are extracted (they would be unsound).
pub(super) fn extract_all_has_narrowings(
    condition: &Condition,
    env: &TypeEnv<'_>,
) -> Vec<(String, VarType)> {
    let mut narrowings = Vec::new();
    collect_and_narrowings(condition, env, &mut narrowings);
    narrowings
}

/// Recursively collect has()-based narrowings from `&&` chains.
fn collect_and_narrowings(
    condition: &Condition,
    env: &TypeEnv<'_>,
    out: &mut Vec<(String, VarType)>,
) {
    match condition {
        Condition::And(left, right) => {
            collect_and_narrowings(left, env, out);
            collect_and_narrowings(right, env, out);
        }
        other => {
            if let Some(narrowing) = extract_has_narrowing(other, env) {
                out.push(narrowing);
            }
        }
    }
}

/// If a branch condition is exactly `!has(path)`, then in
/// every fall-through position (any later branch and the final `{% else %}`)
/// the option is guaranteed present. Return the same `(path_str, inner_type)`
/// narrowing that a positive `has(path)` would produce.
///
/// Only the single, top-level negation form is handled: compound conditions
/// like `!has(a) && !has(b)` cannot be soundly narrowed on fall-through, so
/// they contribute nothing.
pub(super) fn extract_not_has_narrowing(
    condition: &Condition,
    env: &TypeEnv<'_>,
) -> Option<(String, VarType)> {
    let Condition::Not(inner) = condition else {
        return None;
    };
    extract_has_narrowing(inner, env)
}

/// Check if two types are compatible for include parameter passing.
///
/// Types are compatible if they are structurally equal. Containers with
/// empty field lists (which may arise internally) are treated as compatible
/// with any same-kind type. Note: untyped `list()` and `struct()` are
/// rejected at parse time, so this case only applies to internal types.
pub(super) fn types_compatible(provided: &VarType, expected: &VarType) -> bool {
    match (provided, expected) {
        // Exact scalar match (and constrained numeric subtyping: constrained -> unconstrained or subset).
        (VarType::Str, VarType::Str)
        | (VarType::Int | VarType::IntRange(_) | VarType::IntEnum(_), VarType::Int)
        | (VarType::Float | VarType::FloatRange(_), VarType::Float)
        | (VarType::Bool, VarType::Bool) => true,

        (VarType::IntRange(p), VarType::IntRange(e)) => {
            let p_hi = if p.inclusive_max {
                p.max
            } else {
                p.max.saturating_sub(1)
            };
            let e_hi = if e.inclusive_max {
                e.max
            } else {
                e.max.saturating_sub(1)
            };
            p.min >= e.min && p_hi <= e_hi
        }
        (VarType::IntEnum(vals), VarType::IntRange(e)) => vals.iter().all(|&v| e.contains(v)),
        (VarType::IntEnum(p), VarType::IntEnum(e)) => p.iter().all(|v| e.contains(v)),
        (VarType::FloatRange(p), VarType::FloatRange(e)) => {
            use core::cmp::Ordering;
            p.min >= e.min
                && match p.max.total_cmp(&e.max) {
                    Ordering::Less => true,
                    Ordering::Equal => !p.inclusive_max || e.inclusive_max,
                    Ordering::Greater => false,
                }
        }

        // Untyped containers are compatible with any same-kind type.
        (VarType::List(a), VarType::List(b)) | (VarType::Struct(a), VarType::Struct(b)) => {
            a.is_empty() || b.is_empty() || a == b
        }

        // Enum types: compare variant names and field types.
        (VarType::Enum(a), VarType::Enum(b)) => a == b,

        // Option types: compatible if inner types are compatible.
        (VarType::Option(a), VarType::Option(b)) => types_compatible(a, b),

        // Template types: compare signatures.
        (VarType::Tmpl(a), VarType::Tmpl(b)) => a == b,

        _ => false,
    }
}
