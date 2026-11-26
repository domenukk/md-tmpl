//! Segment tree walker.
//!
//! Recursively walks the compiled segment tree, dispatching each segment to
//! the appropriate validation routine and threading the flow-sensitive type
//! environment through loops, conditionals, matches, and includes.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};

use super::{
    conditions::{extract_all_has_narrowings, extract_not_has_narrowing, validate_condition},
    environment::TypeEnv,
    includes::validate_include,
    matching::validate_match,
    paths::validate_compiled_path,
};
use crate::{
    compat::HashSet,
    compiled::{
        Condition, Segment,
        type_resolve::{resolve_compiled_expr_type, resolve_compiled_path_type},
    },
    scope::CompiledExpr,
    types::VarType,
};

pub(super) fn walk_segments(
    segments: &[Segment],
    env: &mut TypeEnv<'_>,
    errors: &mut Vec<String>,
    visited: &mut HashSet<String>,
) {
    let mut restored_narrowings: Vec<(String, Option<VarType>)> = Vec::new();
    for seg in segments {
        walk_segment(seg, env, errors, visited);
        if let Segment::Assert { condition, .. } = seg {
            for (path_str, inner_ty) in extract_all_has_narrowings(condition, env) {
                let prev = env.narrow(&path_str, inner_ty);
                restored_narrowings.push((path_str, prev));
            }
        }
    }
    for (path_str, prev) in restored_narrowings.into_iter().rev() {
        match prev {
            Some(ty) => {
                env.narrow(&path_str, ty);
            }
            None => {
                env.unnarrow(&path_str);
            }
        }
    }
}

fn walk_segment(
    seg: &Segment,
    env: &mut TypeEnv<'_>,
    errors: &mut Vec<String>,
    visited: &mut HashSet<String>,
) {
    match seg {
        Segment::Static(_) | Segment::Raw(_) | Segment::Comment(_) => {}
        Segment::Panic(segs) => {
            for s in segs {
                walk_segment(s, env, errors, visited);
            }
        }
        Segment::Assert {
            condition, message, ..
        } => {
            validate_condition(condition, env, errors);
            walk_segments(message, env, errors, visited);
        }

        Segment::Expr { expr, filters, .. } => {
            validate_expr_segment(expr, filters, env, errors);
        }

        Segment::ForLoop {
            binding,
            list_expr,
            filters,
            body,
            else_body,
        } => {
            validate_for_loop(
                ForLoopNode {
                    binding,
                    list_expr,
                    filters,
                    body,
                    else_body,
                },
                env,
                errors,
                visited,
            );
        }

        Segment::If {
            branches,
            else_body,
        } => {
            validate_if_segment(branches, else_body, env, errors, visited);
        }

        Segment::Match { expr, arms, .. } => {
            validate_match(expr, arms, env, errors, visited);
        }

        Segment::Include(inc) => {
            validate_include(inc, env, errors, visited);
        }
    }
}

fn validate_expr_segment(
    expr: &CompiledExpr,
    filters: &[crate::compiled::ParsedFilter],
    env: &mut TypeEnv<'_>,
    errors: &mut Vec<String>,
) {
    let starts_with_unsafe_trust = filters
        .first()
        .is_some_and(|f| f.kind == crate::compiled::FilterKind::UnsafeTrust);
    match expr {
        CompiledExpr::Path(path) => {
            validate_compiled_path(path, env, errors);
            if let Some(resolved) = resolve_compiled_path_type(path, env) {
                if starts_with_unsafe_trust && *resolved != VarType::Str {
                    errors.push(format!(
                        "'{}': 'unsafe_trust' requires a string, got {resolved}",
                        path.as_str()
                    ));
                } else if (filters.is_empty()
                    || filters.iter().all(|f| {
                        matches!(
                            f.kind,
                            crate::compiled::FilterKind::Sanitize
                                | crate::compiled::FilterKind::SanitizeTokens
                                | crate::compiled::FilterKind::Quarantine
                                | crate::compiled::FilterKind::UnsafeTrust
                                | crate::compiled::FilterKind::Limit
                                | crate::compiled::FilterKind::Truncate
                        )
                    }))
                    && !resolved.is_displayable()
                {
                    let hint = match resolved {
                        VarType::List(_) => "use {% for %} to iterate, or | join()",
                        VarType::Struct(_) => "access fields with dot notation, e.g. {{ x.field }}",
                        VarType::Enum(_) => "use kind(x) for the variant name, or {% match %}",
                        VarType::Tmpl(_) => "use {% include %} to render a template",
                        VarType::Option(_) => "use {% if has(x) %} to unwrap, or {% match %}",
                        _ => "only str, int, float, bool can be displayed",
                    };
                    errors.push(format!(
                        "'{}': cannot display value of type {resolved} — {hint}",
                        path.as_str()
                    ));
                }
            }
        }
        CompiledExpr::Len(_)
        | CompiledExpr::Kind(_)
        | CompiledExpr::Has(_)
        | CompiledExpr::Kinds(_) => {
            let resolved = resolve_compiled_expr_type(expr, env, errors);
            if starts_with_unsafe_trust && resolved.is_some_and(|ty| ty != VarType::Str) {
                errors.push("'unsafe_trust' requires a string".to_string());
            }
        }
        CompiledExpr::Literal(val) => {
            if starts_with_unsafe_trust && !matches!(val, crate::value::Value::Str(_)) {
                errors.push("'unsafe_trust' requires a string".to_string());
            }
        }
        CompiledExpr::Idx(_) => {
            if starts_with_unsafe_trust {
                errors.push("'unsafe_trust' requires a string".to_string());
            }
        }
    }
}

#[derive(Copy, Clone)]
struct ForLoopNode<'a> {
    binding: &'a str,
    list_expr: &'a CompiledExpr,
    filters: &'a [crate::compiled::ParsedFilter],
    body: &'a [Segment],
    else_body: &'a [Segment],
}

fn validate_for_loop_list_body(
    binding: &str,
    fields: &[crate::types::VarDecl],
    body: &[Segment],
    env: &mut TypeEnv<'_>,
    errors: &mut Vec<String>,
    visited: &mut HashSet<String>,
) {
    let elem_ty = if fields.len() == 1 && fields[0].name.is_empty() {
        fields[0].var_type.clone()
    } else {
        VarType::Struct(fields.to_vec())
    };
    let prev = env.narrow(binding, elem_ty);
    let loop_ty = VarType::Struct(alloc::vec![
        crate::types::VarDecl {
            name: "first".into(),
            var_type: VarType::Bool,
            default_value: None,
        },
        crate::types::VarDecl {
            name: "last".into(),
            var_type: VarType::Bool,
            default_value: None,
        },
        crate::types::VarDecl {
            name: "index0".into(),
            var_type: VarType::Int,
            default_value: None,
        },
        crate::types::VarDecl {
            name: "index".into(),
            var_type: VarType::Int,
            default_value: None,
        },
        crate::types::VarDecl {
            name: "length".into(),
            var_type: VarType::Int,
            default_value: None,
        },
        crate::types::VarDecl {
            name: "len".into(),
            var_type: VarType::Int,
            default_value: None,
        },
    ]);
    let prev_loop = env.narrow(crate::consts::LOOP, loop_ty);
    walk_segments(body, env, errors, visited);
    match prev_loop {
        Some(t) => {
            env.narrow(crate::consts::LOOP, t);
        }
        None => {
            env.unnarrow(crate::consts::LOOP);
        }
    }
    match prev {
        Some(t) => {
            env.narrow(binding, t);
        }
        None => {
            env.unnarrow(binding);
        }
    }
}

fn validate_for_loop(
    node: ForLoopNode<'_>,
    env: &mut TypeEnv<'_>,
    errors: &mut Vec<String>,
    visited: &mut HashSet<String>,
) {
    let ForLoopNode {
        binding,
        list_expr,
        filters,
        body,
        else_body,
    } = node;
    for f in filters {
        if !matches!(
            f.kind,
            crate::compiled::FilterKind::Limit | crate::compiled::FilterKind::Truncate
        ) {
            errors.push(format!(
                "for-loop iterable: filter '{}' does not return a list (only 'limit' and 'truncate' are valid on for-loop iterables)",
                f.kind.as_str()
            ));
        }
    }
    let resolved = resolve_compiled_expr_type(list_expr, env, errors);
    match resolved {
        Some(VarType::List(ref fields)) => {
            validate_for_loop_list_body(binding, fields, body, env, errors, visited);
        }
        Some(other) => {
            let expr_str = match list_expr {
                CompiledExpr::Path(p)
                | CompiledExpr::Len(p)
                | CompiledExpr::Kind(p)
                | CompiledExpr::Kinds(p)
                | CompiledExpr::Has(p) => p.as_str(),
                CompiledExpr::Literal(_) => "literal",
                CompiledExpr::Idx(b) => b.as_ref(),
            };
            if matches!(other, VarType::Enum(_)) {
                errors.push(format!(
                    "for loop over '{expr_str}': expected list, got enum — use kinds({expr_str}) to iterate over variant names"
                ));
            } else {
                errors.push(format!(
                    "for loop over '{expr_str}': expected list, got {other}"
                ));
            }
            walk_segments(body, env, errors, visited);
        }
        None => {
            // The element type is unknown. If the iterable is rooted at an
            // opaque root (e.g. an imported constant like
            // `artist.SEVERITY_LADDER`, whose structure is resolved at runtime
            // rather than statically typed), the loop binding is likewise
            // opaque: skip field-level validation on it inside the body,
            // consistent with how field access on the imported constant itself
            // is skipped. Without this, every `binding.field` access in the
            // body would be spuriously flagged as an undeclared variable.
            let binding_is_opaque =
                for_loop_iterable_root(list_expr).is_some_and(|root| env.is_opaque(root));
            if binding_is_opaque {
                let newly_inserted = env.opaque_roots.insert(binding.to_string());
                walk_segments(body, env, errors, visited);
                if newly_inserted {
                    env.opaque_roots.remove(binding);
                }
            } else {
                walk_segments(body, env, errors, visited);
            }
        }
    }
    walk_segments(else_body, env, errors, visited);
}

/// Return the root variable name of a for-loop iterable expression when it is
/// a plain path (or path-like builtin). Used to detect loops over opaque
/// imported constants so the loop binding can inherit their opacity.
fn for_loop_iterable_root(list_expr: &CompiledExpr) -> Option<&str> {
    let path = match list_expr {
        CompiledExpr::Path(p)
        | CompiledExpr::Len(p)
        | CompiledExpr::Kind(p)
        | CompiledExpr::Kinds(p)
        | CompiledExpr::Has(p) => p,
        CompiledExpr::Literal(_) | CompiledExpr::Idx(_) => return None,
    };
    path.parts().first().map(String::as_str)
}

fn validate_if_segment(
    branches: &[(Condition, Vec<Segment>)],
    else_body: &[Segment],
    env: &mut TypeEnv<'_>,
    errors: &mut Vec<String>,
    visited: &mut HashSet<String>,
) {
    // Narrowings carried into fall-through positions. When an earlier branch
    // condition is `!has(o)`, the option `o` is guaranteed present in every
    // later branch and in the final `{% else %}`, so it can be used as a value
    // there. Positive `has()` narrowings, by contrast, apply only to their own
    // branch body and are never carried.
    let mut carry: Vec<(String, VarType)> = Vec::new();

    for (condition, branch_body) in branches {
        validate_condition(condition, env, errors);

        // Positive narrowings from `has()` in this condition (incl. `&&` chains)
        // plus any carried negative narrowings from earlier branches.
        let positive = extract_all_has_narrowings(condition, env);
        let applied = apply_narrowings(env, carry.iter().chain(positive.iter()));
        walk_segments(branch_body, env, errors, visited);
        restore_narrowings(env, applied);

        // If this branch is `!has(o)`, then once it is skipped we know `o` is
        // present — carry that into subsequent branches and the else body.
        if let Some(neg) = extract_not_has_narrowing(condition, env) {
            carry.push(neg);
        }
    }

    let applied = apply_narrowings(env, carry.iter());
    walk_segments(else_body, env, errors, visited);
    restore_narrowings(env, applied);
}

/// Apply a sequence of `(path, narrowed_type)` overrides to `env`, returning
/// the previous bindings so they can be restored in reverse order.
fn apply_narrowings<'a, I>(env: &mut TypeEnv<'_>, narrowings: I) -> Vec<(String, Option<VarType>)>
where
    I: IntoIterator<Item = &'a (String, VarType)>,
{
    let mut applied = Vec::new();
    for (path_str, narrowed_type) in narrowings {
        let prev = env.narrow(path_str, narrowed_type.clone());
        applied.push((path_str.clone(), prev));
    }
    applied
}

/// Restore bindings captured by [`apply_narrowings`], in reverse order.
fn restore_narrowings(env: &mut TypeEnv<'_>, applied: Vec<(String, Option<VarType>)>) {
    for (path_str, prev) in applied.into_iter().rev() {
        match prev {
            Some(t) => {
                env.narrow(&path_str, t);
            }
            None => {
                env.unnarrow(&path_str);
            }
        }
    }
}
