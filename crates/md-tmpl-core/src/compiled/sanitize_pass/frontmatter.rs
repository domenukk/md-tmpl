//! Declarative frontmatter sanitization propagation across compiled segment trees.

use alloc::{
    borrow::Cow,
    string::{String, ToString},
    vec::Vec,
};

use super::{SanitizeFilterMode, ensure_sanitize_mode};
use crate::{
    compat::HashMap,
    compiled::{Condition, FilterKind, FilterOrigin, ParsedFilter, Segment},
    scope::{CompiledExpr, CompiledPath, ConditionOperand},
    types::SanitizeSpec,
};

/// Propagate a declarative `param_sanitize` policy onto `segments` (no loop aliases in scope).
pub(in crate::compiled) fn propagate_param_sanitization(
    segments: &mut [Segment],
    param_sanitize: &HashMap<String, SanitizeSpec>,
    sanitize_notice: Option<&str>,
) {
    let mut loop_aliases = HashMap::new();
    propagate_frontmatter_sanitization_inner(
        segments,
        param_sanitize,
        sanitize_notice,
        &mut loop_aliases,
    );
}

/// Canonical (loop-alias resolved, namespace-prefix stripped) dot path for `path`.
pub(in crate::compiled) fn canonical_path(
    path: &CompiledPath,
    loop_aliases: &HashMap<String, String>,
) -> String {
    resolve_canonical_path(path, loop_aliases)
}

fn resolve_canonical_path(path: &CompiledPath, loop_aliases: &HashMap<String, String>) -> String {
    let parts = path.parts();
    if parts.is_empty() {
        return String::new();
    }
    let root = &parts[0];
    let resolved_root = loop_aliases.get(root).map_or(root.as_str(), String::as_str);
    if parts.len() == 1 {
        resolved_root.to_string()
    } else {
        let mut out = String::with_capacity(resolved_root.len() + path.as_str().len());
        out.push_str(resolved_root);
        for part in &parts[1..] {
            out.push(crate::consts::PATH_SEP);
            out.push_str(part);
        }
        out
    }
}

/// Look up the effective [`SanitizeSpec`] for `canonical` when emitted directly,
/// falling back to any untrusted ancestor path `key` (`canonical == "{key}.{rest}"`).
fn lookup_direct_path_spec<'a>(
    canonical: &str,
    param_sanitize: &'a HashMap<String, SanitizeSpec>,
) -> Option<&'a SanitizeSpec> {
    if let Some(exact) = param_sanitize.get(canonical) {
        return Some(exact);
    }
    for (key, spec) in param_sanitize {
        if let Some(rest) = canonical.strip_prefix(key.as_str())
            && rest.starts_with(crate::consts::PATH_SEP)
        {
            return Some(spec);
        }
    }
    None
}

/// Returns `true` if `canonical` or any nested field (`"{canonical}.{rest}"`) or ancestor
/// (`canonical == "{key}.{rest}"`) is marked untrusted in `param_sanitize`.
fn path_has_any_untrusted(canonical: &str, param_sanitize: &HashMap<String, SanitizeSpec>) -> bool {
    if param_sanitize.contains_key(canonical) {
        return true;
    }
    param_sanitize.keys().any(|key| {
        key.strip_prefix(canonical)
            .is_some_and(|rest| rest.starts_with(crate::consts::PATH_SEP))
            || canonical
                .strip_prefix(key.as_str())
                .is_some_and(|rest| rest.starts_with(crate::consts::PATH_SEP))
    })
}

fn apply_sanitize_to_path_filters(
    path: &CompiledPath,
    filters: &mut Vec<ParsedFilter>,
    param_sanitize: &HashMap<String, SanitizeSpec>,
    sanitize_notice: Option<&str>,
    loop_aliases: &HashMap<String, String>,
) {
    let canonical = resolve_canonical_path(path, loop_aliases);
    let has_tojson = filters.iter().any(|f| f.kind == FilterKind::ToJson);
    let resolved_spec: Option<Cow<'_, SanitizeSpec>> = if has_tojson {
        if path_has_any_untrusted(&canonical, param_sanitize) {
            Some(Cow::Owned(SanitizeSpec::Inline))
        } else {
            None
        }
    } else {
        lookup_direct_path_spec(&canonical, param_sanitize).map(Cow::Borrowed)
    };
    if let Some(spec) = resolved_spec {
        let has_token_sanitize = filters.iter().any(|f| {
            matches!(
                f.kind,
                FilterKind::Sanitize | FilterKind::SanitizeTokens | FilterKind::UnsafeTrust
            )
        });
        if let Some(q_idx) = filters
            .iter()
            .position(|f| f.kind == FilterKind::Quarantine)
        {
            if !has_token_sanitize {
                filters.insert(
                    q_idx,
                    ParsedFilter {
                        kind: FilterKind::SanitizeTokens,
                        args: None,
                        parsed_num: None,
                        sanitize_mode: None,
                        origin: FilterOrigin::Declaration,
                    },
                );
            }
        } else if !has_token_sanitize {
            filters.push(ParsedFilter::from_sanitize_spec(&spec, sanitize_notice));
        }
    }
    if let Some(fm_notice) = sanitize_notice {
        for f in filters.iter_mut() {
            if f.kind == FilterKind::Sanitize {
                ensure_sanitize_mode(f);
                if let Some(SanitizeFilterMode::Block { notice, .. }) = &mut f.sanitize_mode
                    && notice.is_none()
                {
                    *notice = Some(Cow::Owned(fm_notice.to_string()));
                }
            }
        }
    }
}

fn apply_notice_to_filters(filters: &mut [ParsedFilter], sanitize_notice: Option<&str>) {
    let Some(fm_notice) = sanitize_notice else {
        return;
    };
    for f in filters.iter_mut() {
        if f.kind == FilterKind::Sanitize {
            ensure_sanitize_mode(f);
            if let Some(SanitizeFilterMode::Block { notice, .. }) = &mut f.sanitize_mode
                && notice.is_none()
            {
                *notice = Some(Cow::Owned(fm_notice.to_string()));
            }
        }
    }
}

fn propagate_condition_sanitization(cond: &mut Condition, sanitize_notice: Option<&str>) {
    match cond {
        Condition::Truthy(op) => {
            propagate_operand_sanitization(op, sanitize_notice);
        }
        Condition::Not(inner) => {
            propagate_condition_sanitization(inner, sanitize_notice);
        }
        Condition::Comparison { left, right, .. } => {
            propagate_operand_sanitization(left, sanitize_notice);
            propagate_operand_sanitization(right, sanitize_notice);
        }
        Condition::And(a, b) | Condition::Or(a, b) => {
            propagate_condition_sanitization(a, sanitize_notice);
            propagate_condition_sanitization(b, sanitize_notice);
        }
        Condition::MatchVariant { .. } => {}
    }
}

fn propagate_operand_sanitization(op: &mut ConditionOperand, sanitize_notice: Option<&str>) {
    match op {
        ConditionOperand::Path { filters, .. } => {
            apply_notice_to_filters(filters, sanitize_notice);
        }
        ConditionOperand::Filtered { base, filters } => {
            propagate_operand_sanitization(base, sanitize_notice);
            apply_notice_to_filters(filters, sanitize_notice);
        }
        ConditionOperand::Neg(inner) => propagate_operand_sanitization(inner, sanitize_notice),
        ConditionOperand::BinOp { left, right, .. } => {
            propagate_operand_sanitization(left, sanitize_notice);
            propagate_operand_sanitization(right, sanitize_notice);
        }
        ConditionOperand::InterpolatedStr(segs) => {
            let empty_sanitize = HashMap::new();
            let mut empty_aliases = HashMap::new();
            propagate_frontmatter_sanitization_inner(
                segs,
                &empty_sanitize,
                sanitize_notice,
                &mut empty_aliases,
            );
        }
        ConditionOperand::Literal(_)
        | ConditionOperand::Idx(_)
        | ConditionOperand::Len(_)
        | ConditionOperand::Kind(_)
        | ConditionOperand::Kinds(_)
        | ConditionOperand::Has(_) => {}
    }
}

/// Propagate declarative sanitization into a for-loop body (with `binding` aliased to the
/// canonical list path) and its `else` body.
fn propagate_for_loop_sanitization(
    binding: &str,
    list_expr: &CompiledExpr,
    body: &mut [Segment],
    else_body: &mut [Segment],
    param_sanitize: &HashMap<String, SanitizeSpec>,
    sanitize_notice: Option<&str>,
    loop_aliases: &mut HashMap<String, String>,
) {
    let prev = if let CompiledExpr::Path(list_path) = list_expr {
        let canonical_list = resolve_canonical_path(list_path, loop_aliases);
        loop_aliases.insert(binding.to_string(), canonical_list)
    } else {
        None
    };
    propagate_frontmatter_sanitization_inner(body, param_sanitize, sanitize_notice, loop_aliases);
    if let Some(old) = prev {
        loop_aliases.insert(binding.to_string(), old);
    } else {
        loop_aliases.remove(binding);
    }
    propagate_frontmatter_sanitization_inner(
        else_body,
        param_sanitize,
        sanitize_notice,
        loop_aliases,
    );
}

pub(in crate::compiled) fn propagate_frontmatter_sanitization_inner(
    segments: &mut [Segment],
    param_sanitize: &HashMap<String, SanitizeSpec>,
    sanitize_notice: Option<&str>,
    loop_aliases: &mut HashMap<String, String>,
) {
    for seg in segments {
        match seg {
            Segment::Expr { expr, filters } => {
                if let CompiledExpr::Path(path) = expr {
                    apply_sanitize_to_path_filters(
                        path,
                        filters,
                        param_sanitize,
                        sanitize_notice,
                        loop_aliases,
                    );
                } else {
                    apply_notice_to_filters(filters, sanitize_notice);
                }
            }
            Segment::ForLoop {
                binding,
                list_expr,
                body,
                else_body,
                ..
            } => propagate_for_loop_sanitization(
                binding,
                list_expr,
                body,
                else_body,
                param_sanitize,
                sanitize_notice,
                loop_aliases,
            ),
            Segment::If {
                branches,
                else_body,
            } => {
                for (cond, branch_body) in branches {
                    propagate_condition_sanitization(cond, sanitize_notice);
                    propagate_frontmatter_sanitization_inner(
                        branch_body,
                        param_sanitize,
                        sanitize_notice,
                        loop_aliases,
                    );
                }
                propagate_frontmatter_sanitization_inner(
                    else_body,
                    param_sanitize,
                    sanitize_notice,
                    loop_aliases,
                );
            }
            Segment::Match { arms, .. } => {
                for arm in arms {
                    if let Some(guard) = &mut arm.guard {
                        propagate_condition_sanitization(guard, sanitize_notice);
                    }
                    propagate_frontmatter_sanitization_inner(
                        &mut arm.body,
                        param_sanitize,
                        sanitize_notice,
                        loop_aliases,
                    );
                }
            }
            Segment::Panic(inner) => propagate_frontmatter_sanitization_inner(
                inner,
                param_sanitize,
                sanitize_notice,
                loop_aliases,
            ),
            Segment::Assert {
                condition, message, ..
            } => {
                propagate_condition_sanitization(condition, sanitize_notice);
                propagate_frontmatter_sanitization_inner(
                    message,
                    param_sanitize,
                    sanitize_notice,
                    loop_aliases,
                );
            }
            Segment::Include(inc) => {
                crate::compiled::include_sanitize::propagate_include_taint(
                    inc,
                    param_sanitize,
                    sanitize_notice,
                    loop_aliases,
                );
            }
            Segment::Static(_) | Segment::Raw(_) | Segment::Comment(_) => {}
        }
    }
}
