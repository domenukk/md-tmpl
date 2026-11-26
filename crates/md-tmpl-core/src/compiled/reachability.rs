//! Compile-time finite-domain unreachable-branch static analysis.
//!
//! Uses [`tmpl_core::reachability::search_finite_product`] to prove when an
//! `{% if %}` / `{% elif %}` / `{% else %}` branch, `{% match %}` arm, or
//! `{% assert %}` guard is mathematically unsatisfiable under the template's
//! declared finite parameter domains (`bool`, `enum(...)`, `int enum(...)`,
//! small `int(lo..=hi)` <= 64, and `option(...)` `has()`/`match`) and
//! enclosing path conditions.
//!
//! Conservatively skips (never false-positives on) open-domain parameters
//! (`str`, unconstrained `int`, `float`, `list`, `struct`, large ranges),
//! compile-time `env:` feature flags, loop bindings, and literal-only /
//! const-only conditions.

use alloc::{
    borrow::Cow,
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

use tmpl_core::reachability::{
    MAX_FINITE_PRODUCT_STATES, MAX_RANGE_ENUMERATION, SatVerdict, search_finite_product,
};

use crate::{
    compat::{HashMap, HashSet},
    compiled::{ComparisonOp, Condition, Segment},
    error::TemplateError,
    frontmatter::Frontmatter,
    scope::{CompiledPath, ConditionOperand},
    types::VarType,
    value::Value,
};

#[derive(Debug, Clone, PartialEq)]
enum DomainVal {
    Bool(bool),
    Int(i64),
    EnumTag(String),
    /// `option(T)` when `T` is open-domain and the option is `Some(...)`.
    OptionPresent,
    /// `option(T)` when `T` is finite-domain and the option is `Some(inner)`.
    OptionSome(Box<Self>),
    OptionAbsent,
}

#[derive(Debug, Clone)]
enum Pred<'a> {
    Cond(&'a Condition),
    Not(Box<Self>),
    And(Box<Self>, Box<Self>),
    MatchArm {
        expr: &'a CompiledPath,
        variants: &'a [Cow<'static, str>],
        is_option: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EvalTri {
    True,
    False,
    Undecidable,
}

struct ReachabilityCtx<'a> {
    param_domains: HashMap<&'a str, Vec<DomainVal>>,
    param_names: HashSet<&'a str>,
    env_names: HashSet<&'a str>,
    const_vals: HashMap<&'a str, &'a Value>,
}

/// Check `segments` for unreachable branches over finite parameter domains.
///
/// # Errors
///
/// Returns [`TemplateError::Syntax`] describing the first provably unreachable
/// branch, arm, or always-failing assertion.
pub(crate) fn check_reachability(
    segments: &[Segment],
    fm: &Frontmatter,
) -> Result<(), TemplateError> {
    let mut param_domains = HashMap::new();
    let mut param_names = HashSet::new();
    for decl in &fm.declarations {
        param_names.insert(decl.name.as_str());
        if let Some(domain) = finite_domain_for_type(&decl.var_type) {
            param_domains.insert(decl.name.as_str(), domain);
        }
    }
    if param_domains.is_empty() {
        return Ok(());
    }
    let env_names: HashSet<&str> = fm.env.iter().map(|d| d.name.as_str()).collect();
    let const_vals: HashMap<&str, &Value> = fm
        .consts
        .iter()
        .filter_map(|d| d.default_value.as_ref().map(|v| (d.name.as_str(), v)))
        .collect();
    let ctx = ReachabilityCtx {
        param_domains,
        param_names,
        env_names,
        const_vals,
    };
    let mut path_preds = Vec::new();
    let mut shadowed = HashSet::new();
    walk_segments(&ctx, segments, &mut path_preds, &mut shadowed)
}

fn finite_domain_for_type(ty: &VarType) -> Option<Vec<DomainVal>> {
    match ty {
        VarType::Bool => Some(alloc::vec![DomainVal::Bool(false), DomainVal::Bool(true)]),
        VarType::IntEnum(values) if !values.is_empty() => {
            Some(values.iter().copied().map(DomainVal::Int).collect())
        }
        VarType::IntRange(range) => range
            .enumerate_bounded(MAX_RANGE_ENUMERATION)
            .map(|vs| vs.into_iter().map(DomainVal::Int).collect()),
        VarType::Enum(variants) if !variants.is_empty() => Some(
            variants
                .iter()
                .map(|v| DomainVal::EnumTag(v.name.clone()))
                .collect(),
        ),
        VarType::Option(inner) => {
            let mut vals = alloc::vec![DomainVal::OptionAbsent];
            if let Some(inner_vals) = finite_domain_for_type(inner)
                && inner_vals.len() < MAX_RANGE_ENUMERATION
            {
                for v in inner_vals {
                    vals.push(DomainVal::OptionSome(Box::new(v)));
                }
            } else {
                vals.push(DomainVal::OptionPresent);
            }
            Some(vals)
        }
        _ => None,
    }
}

fn walk_segments<'a>(
    ctx: &ReachabilityCtx<'a>,
    segments: &'a [Segment],
    path_preds: &mut Vec<Pred<'a>>,
    shadowed: &mut HashSet<&'a str>,
) -> Result<(), TemplateError> {
    let saved_len = path_preds.len();
    for seg in segments {
        match seg {
            Segment::If {
                branches,
                else_body,
            } => walk_if(ctx, branches, else_body, path_preds, shadowed)?,
            Segment::Match {
                expr,
                arms,
                is_option,
            } => walk_match(ctx, expr, arms, *is_option, path_preds, shadowed)?,
            Segment::Assert {
                condition,
                raw_condition,
                ..
            } => {
                path_preds.push(Pred::Cond(condition));
                if check_conjunction_sat(ctx, path_preds, shadowed) == SatVerdict::Unsatisfiable {
                    return Err(TemplateError::syntax(format!(
                        "unreachable branch: assertion '{raw_condition}' can never be satisfied"
                    )));
                }
            }
            Segment::ForLoop {
                binding,
                body,
                else_body,
                ..
            } => {
                let inserted = shadowed.insert(binding.as_ref());
                walk_segments(ctx, body, path_preds, shadowed)?;
                if inserted {
                    shadowed.remove(binding.as_ref());
                }
                walk_segments(ctx, else_body, path_preds, shadowed)?;
            }
            Segment::Static(_)
            | Segment::Raw(_)
            | Segment::Expr { .. }
            | Segment::Include(_)
            | Segment::Comment(_)
            | Segment::Panic(_) => {}
        }
    }
    path_preds.truncate(saved_len);
    Ok(())
}

fn walk_if<'a>(
    ctx: &ReachabilityCtx<'a>,
    branches: &'a [(Condition, Vec<Segment>)],
    else_body: &'a [Segment],
    path_preds: &mut Vec<Pred<'a>>,
    shadowed: &mut HashSet<&'a str>,
) -> Result<(), TemplateError> {
    let base_len = path_preds.len();
    for (idx, (cond, body)) in branches.iter().enumerate() {
        path_preds.push(Pred::Cond(cond));
        if check_conjunction_sat(ctx, path_preds, shadowed) == SatVerdict::Unsatisfiable {
            let kind = if idx == 0 { "if" } else { "elif" };
            path_preds.truncate(base_len);
            return Err(TemplateError::syntax(format!(
                "unreachable branch: '{kind}' branch #{} can never be reached",
                idx + 1
            )));
        }
        walk_segments(ctx, body, path_preds, shadowed)?;
        path_preds.pop();
        path_preds.push(Pred::Not(Box::new(Pred::Cond(cond))));
    }
    if !else_body.is_empty() {
        if check_conjunction_sat(ctx, path_preds, shadowed) == SatVerdict::Unsatisfiable {
            path_preds.truncate(base_len);
            return Err(TemplateError::syntax(
                "unreachable branch: 'else' branch can never be reached because prior branches cover all valid values",
            ));
        }
        walk_segments(ctx, else_body, path_preds, shadowed)?;
    }
    path_preds.truncate(base_len);
    Ok(())
}

fn walk_match<'a>(
    ctx: &ReachabilityCtx<'a>,
    expr: &'a CompiledPath,
    arms: &'a [crate::compiled::MatchArm],
    is_option: bool,
    path_preds: &mut Vec<Pred<'a>>,
    shadowed: &mut HashSet<&'a str>,
) -> Result<(), TemplateError> {
    let base_len = path_preds.len();
    for arm in arms {
        let arm_match = Pred::MatchArm {
            expr,
            variants: &arm.variants,
            is_option,
        };
        let arm_pred = match &arm.guard {
            Some(guard) => Pred::And(Box::new(arm_match), Box::new(Pred::Cond(guard))),
            None => arm_match,
        };
        path_preds.push(arm_pred.clone());
        if check_conjunction_sat(ctx, path_preds, shadowed) == SatVerdict::Unsatisfiable {
            let label = arm
                .variants
                .iter()
                .map(AsRef::as_ref)
                .collect::<Vec<_>>()
                .join(" | ");
            path_preds.truncate(base_len);
            return Err(TemplateError::syntax(format!(
                "unreachable branch: match case '{label}' on '{}' can never be reached",
                expr.as_str()
            )));
        }
        walk_segments(ctx, &arm.body, path_preds, shadowed)?;
        path_preds.pop();
        path_preds.push(Pred::Not(Box::new(arm_pred)));
    }
    path_preds.truncate(base_len);
    Ok(())
}

/// Evaluate whether the conjunction of `preds` is satisfiable over finite domains.
fn check_conjunction_sat<'a>(
    ctx: &ReachabilityCtx<'a>,
    preds: &[Pred<'a>],
    shadowed: &HashSet<&'a str>,
) -> SatVerdict {
    // Literal-only / const-only / env-only predicates (`saw_param == false`) are transparent
    // compile-time feature flags and must never poison inner finite-domain reachability checks.
    let active_preds: Vec<&Pred<'a>> = preds
        .iter()
        .filter(|pred| {
            let mut p_vars = Vec::new();
            let mut p_seen = HashSet::new();
            let mut p_saw_param = false;
            let decidable = collect_pred_vars(
                ctx,
                pred,
                shadowed,
                &mut p_vars,
                &mut p_seen,
                &mut p_saw_param,
            );
            !decidable || p_saw_param
        })
        .collect();
    if active_preds.is_empty() {
        return SatVerdict::Satisfiable;
    }
    let mut vars: Vec<&'a str> = Vec::new();
    let mut seen: HashSet<&'a str> = HashSet::new();
    let mut saw_param = false;
    for pred in &active_preds {
        if !collect_pred_vars(ctx, pred, shadowed, &mut vars, &mut seen, &mut saw_param) {
            return SatVerdict::Satisfiable;
        }
    }
    if !saw_param {
        return SatVerdict::Satisfiable;
    }
    let domains: Vec<(&'a str, &[DomainVal])> = vars
        .iter()
        .filter_map(|&name| ctx.param_domains.get(name).map(|d| (name, d.as_slice())))
        .collect();
    if domains.len() != vars.len() {
        return SatVerdict::Satisfiable;
    }
    let arities: Vec<usize> = domains.iter().map(|(_, d)| d.len()).collect();
    let mut assignment: Vec<(&'a str, &DomainVal)> = Vec::with_capacity(domains.len());
    search_finite_product(&arities, MAX_FINITE_PRODUCT_STATES, |indices| {
        assignment.clear();
        for (slot, &idx) in indices.iter().enumerate() {
            let (name, dom) = domains[slot];
            assignment.push((name, &dom[idx]));
        }
        for pred in &active_preds {
            match eval_pred(ctx, pred, &assignment) {
                EvalTri::True => {}
                EvalTri::False => return false,
                EvalTri::Undecidable => return true,
            }
        }
        true
    })
}

fn collect_pred_vars<'a>(
    ctx: &ReachabilityCtx<'a>,
    pred: &Pred<'a>,
    shadowed: &HashSet<&'a str>,
    vars: &mut Vec<&'a str>,
    seen: &mut HashSet<&'a str>,
    saw_param: &mut bool,
) -> bool {
    match pred {
        Pred::Cond(cond) => collect_cond_vars(ctx, cond, shadowed, vars, seen, saw_param),
        Pred::Not(inner) => collect_pred_vars(ctx, inner, shadowed, vars, seen, saw_param),
        Pred::And(a, b) => {
            collect_pred_vars(ctx, a, shadowed, vars, seen, saw_param)
                && collect_pred_vars(ctx, b, shadowed, vars, seen, saw_param)
        }
        Pred::MatchArm { expr, variants, .. } => {
            for v in *variants {
                let s = v.as_ref();
                if s != crate::consts::MATCH_DEFAULT
                    && crate::consts::strip_string_literal(s).is_some_and(|i| i.contains("{{"))
                {
                    return false;
                }
            }
            register_path_var(ctx, expr, true, shadowed, vars, seen, saw_param)
        }
    }
}

fn collect_cond_vars<'a>(
    ctx: &ReachabilityCtx<'a>,
    cond: &'a Condition,
    shadowed: &HashSet<&'a str>,
    vars: &mut Vec<&'a str>,
    seen: &mut HashSet<&'a str>,
    saw_param: &mut bool,
) -> bool {
    match cond {
        Condition::Truthy(op) => collect_op_vars(ctx, op, shadowed, vars, seen, saw_param),
        Condition::Not(inner) => collect_cond_vars(ctx, inner, shadowed, vars, seen, saw_param),
        Condition::And(a, b) | Condition::Or(a, b) => {
            collect_cond_vars(ctx, a, shadowed, vars, seen, saw_param)
                && collect_cond_vars(ctx, b, shadowed, vars, seen, saw_param)
        }
        Condition::Comparison { left, op, right } => {
            if matches!(op, ComparisonOp::In) {
                return false;
            }
            collect_op_vars(ctx, left, shadowed, vars, seen, saw_param)
                && collect_op_vars(ctx, right, shadowed, vars, seen, saw_param)
        }
        Condition::MatchVariant { expr, .. } => {
            register_path_var(ctx, expr, true, shadowed, vars, seen, saw_param)
        }
    }
}

fn collect_op_vars<'a>(
    ctx: &ReachabilityCtx<'a>,
    op: &'a ConditionOperand,
    shadowed: &HashSet<&'a str>,
    vars: &mut Vec<&'a str>,
    seen: &mut HashSet<&'a str>,
    saw_param: &mut bool,
) -> bool {
    match op {
        ConditionOperand::Literal(_) => true,
        ConditionOperand::Has(path) | ConditionOperand::Kind(path) => {
            register_path_var(ctx, path, true, shadowed, vars, seen, saw_param)
        }
        ConditionOperand::Path { path, filters } => {
            if !filters.is_empty() {
                return false;
            }
            register_path_var(ctx, path, false, shadowed, vars, seen, saw_param)
        }
        ConditionOperand::Neg(inner) => {
            collect_op_vars(ctx, inner, shadowed, vars, seen, saw_param)
        }
        ConditionOperand::BinOp { left, right, .. } => {
            collect_op_vars(ctx, left, shadowed, vars, seen, saw_param)
                && collect_op_vars(ctx, right, shadowed, vars, seen, saw_param)
        }
        ConditionOperand::InterpolatedStr(_)
        | ConditionOperand::Idx(_)
        | ConditionOperand::Len(_)
        | ConditionOperand::Kinds(_)
        | ConditionOperand::Filtered { .. } => false,
    }
}

fn register_path_var<'a>(
    ctx: &ReachabilityCtx<'a>,
    path: &'a CompiledPath,
    tag_or_presence_only: bool,
    shadowed: &HashSet<&'a str>,
    vars: &mut Vec<&'a str>,
    seen: &mut HashSet<&'a str>,
    saw_param: &mut bool,
) -> bool {
    if path.parts().len() != 1 {
        return false;
    }
    let root = path.parts()[0].as_str();
    if shadowed.contains(root) || ctx.env_names.contains(root) {
        return false;
    }
    if ctx.const_vals.contains_key(root) {
        return true;
    }
    if !ctx.param_names.contains(root) {
        return false;
    }
    let Some(domain) = ctx.param_domains.get(root) else {
        return false;
    };
    // An Option with an open-domain inner value (`OptionPresent`) cannot be inspected
    // directly unless accessed strictly via `has()`/`match`/`kind()`.
    if !tag_or_presence_only && domain.iter().any(|v| matches!(v, DomainVal::OptionPresent)) {
        return false;
    }
    *saw_param = true;
    if seen.insert(root) {
        vars.push(root);
    }
    true
}

fn eval_pred(ctx: &ReachabilityCtx<'_>, pred: &Pred<'_>, assign: &[(&str, &DomainVal)]) -> EvalTri {
    match pred {
        Pred::Cond(c) => eval_cond(ctx, c, assign),
        Pred::Not(inner) => match eval_pred(ctx, inner, assign) {
            EvalTri::True => EvalTri::False,
            EvalTri::False => EvalTri::True,
            EvalTri::Undecidable => EvalTri::Undecidable,
        },
        Pred::And(a, b) => match eval_pred(ctx, a, assign) {
            EvalTri::False => EvalTri::False,
            EvalTri::Undecidable => EvalTri::Undecidable,
            EvalTri::True => eval_pred(ctx, b, assign),
        },
        Pred::MatchArm {
            expr,
            variants,
            is_option,
        } => eval_match_variant(ctx, expr, variants, *is_option, assign),
    }
}

fn eval_cond(
    ctx: &ReachabilityCtx<'_>,
    cond: &Condition,
    assign: &[(&str, &DomainVal)],
) -> EvalTri {
    match cond {
        Condition::Truthy(op) => match eval_op(ctx, op, assign) {
            Some(v) => {
                if v.is_truthy() {
                    EvalTri::True
                } else {
                    EvalTri::False
                }
            }
            None => EvalTri::Undecidable,
        },
        Condition::Not(inner) => match eval_cond(ctx, inner, assign) {
            EvalTri::True => EvalTri::False,
            EvalTri::False => EvalTri::True,
            EvalTri::Undecidable => EvalTri::Undecidable,
        },
        Condition::And(a, b) => match eval_cond(ctx, a, assign) {
            EvalTri::False => EvalTri::False,
            EvalTri::Undecidable => EvalTri::Undecidable,
            EvalTri::True => eval_cond(ctx, b, assign),
        },
        Condition::Or(a, b) => match eval_cond(ctx, a, assign) {
            EvalTri::True => EvalTri::True,
            EvalTri::Undecidable => EvalTri::Undecidable,
            EvalTri::False => eval_cond(ctx, b, assign),
        },
        Condition::Comparison { left, op, right } => {
            let (Some(lv), Some(rv)) = (eval_op(ctx, left, assign), eval_op(ctx, right, assign))
            else {
                return EvalTri::Undecidable;
            };
            let eq_values = |a: &Value, b: &Value| {
                if matches!(a, Value::Int(_) | Value::Float(_))
                    && matches!(b, Value::Int(_) | Value::Float(_))
                {
                    cmp_values(a, b) == Some(core::cmp::Ordering::Equal)
                } else {
                    a == b
                }
            };
            let matched = match op {
                ComparisonOp::Eq => eq_values(&lv, &rv),
                ComparisonOp::Ne => !eq_values(&lv, &rv),
                ComparisonOp::Lt => cmp_values(&lv, &rv).is_some_and(core::cmp::Ordering::is_lt),
                ComparisonOp::Le => cmp_values(&lv, &rv).is_some_and(core::cmp::Ordering::is_le),
                ComparisonOp::Gt => cmp_values(&lv, &rv).is_some_and(core::cmp::Ordering::is_gt),
                ComparisonOp::Ge => cmp_values(&lv, &rv).is_some_and(core::cmp::Ordering::is_ge),
                ComparisonOp::In => return EvalTri::Undecidable,
            };
            if matched {
                EvalTri::True
            } else {
                EvalTri::False
            }
        }
        Condition::MatchVariant {
            expr,
            variants,
            is_option,
        } => eval_match_variant(ctx, expr, variants, *is_option, assign),
    }
}

fn domain_val_to_tag(dv: &DomainVal, is_option: bool) -> Option<Cow<'_, str>> {
    match dv {
        DomainVal::OptionAbsent => Some(Cow::Borrowed(crate::consts::OPTION_NONE)),
        DomainVal::OptionPresent => {
            if is_option {
                Some(Cow::Borrowed(crate::consts::OPTION_SOME))
            } else {
                None
            }
        }
        DomainVal::OptionSome(inner) => {
            if is_option {
                Some(Cow::Borrowed(crate::consts::OPTION_SOME))
            } else {
                domain_val_to_tag(inner, false)
            }
        }
        DomainVal::EnumTag(s) => Some(Cow::Borrowed(s.as_str())),
        DomainVal::Int(n) => Some(Cow::Owned(n.to_string())),
        DomainVal::Bool(b) => Some(Cow::Borrowed(if *b {
            crate::consts::LIT_TRUE
        } else {
            crate::consts::LIT_FALSE
        })),
    }
}

fn eval_match_variant(
    ctx: &ReachabilityCtx<'_>,
    expr: &CompiledPath,
    variants: &[Cow<'static, str>],
    is_option: bool,
    assign: &[(&str, &DomainVal)],
) -> EvalTri {
    let root = expr.parts()[0].as_str();
    let tag: Cow<'_, str> = if let Some((_, dv)) = assign.iter().find(|(k, _)| *k == root) {
        let Some(t) = domain_val_to_tag(dv, is_option) else {
            return EvalTri::Undecidable;
        };
        t
    } else if let Some(val) = ctx.const_vals.get(root) {
        match val {
            Value::None => Cow::Borrowed(crate::consts::OPTION_NONE),
            _ if is_option => Cow::Borrowed(crate::consts::OPTION_SOME),
            Value::Str(s) => Cow::Borrowed(s.as_str()),
            Value::Int(n) => Cow::Owned(n.to_string()),
            Value::Bool(b) => Cow::Borrowed(if *b {
                crate::consts::LIT_TRUE
            } else {
                crate::consts::LIT_FALSE
            }),
            _ => return EvalTri::Undecidable,
        }
    } else {
        return EvalTri::Undecidable;
    };
    let hit = variants.iter().any(|v| {
        let label = v.as_ref();
        label == crate::consts::MATCH_DEFAULT
            || tag.as_ref() == label
            || crate::consts::strip_string_literal(label)
                .is_some_and(|i| tag.as_ref() == crate::consts::unescape_string_literal(i))
    });
    if hit { EvalTri::True } else { EvalTri::False }
}

fn eval_op(
    ctx: &ReachabilityCtx<'_>,
    op: &ConditionOperand,
    assign: &[(&str, &DomainVal)],
) -> Option<Value> {
    match op {
        ConditionOperand::Literal(v) => Some(v.clone()),
        ConditionOperand::Has(path) => {
            let root = path.parts()[0].as_str();
            if let Some((_, dv)) = assign.iter().find(|(k, _)| *k == root) {
                return match dv {
                    DomainVal::OptionPresent | DomainVal::OptionSome(_) => Some(Value::Bool(true)),
                    DomainVal::OptionAbsent => Some(Value::Bool(false)),
                    _ => None,
                };
            }
            None
        }
        ConditionOperand::Kind(path) => {
            let root = path.parts()[0].as_str();
            if let Some((_, dv)) = assign.iter().find(|(k, _)| *k == root) {
                return match dv {
                    DomainVal::EnumTag(s) => Some(Value::Str(s.clone())),
                    DomainVal::OptionAbsent => Some(Value::Str(crate::consts::OPTION_NONE.into())),
                    _ => None,
                };
            }
            None
        }
        ConditionOperand::Path { path, filters } if filters.is_empty() => {
            let root = path.parts()[0].as_str();
            if let Some((_, dv)) = assign.iter().find(|(k, _)| *k == root) {
                return domain_val_to_value(dv);
            }
            ctx.const_vals.get(root).copied().cloned()
        }
        ConditionOperand::Neg(inner) => match eval_op(ctx, inner, assign)? {
            Value::Int(n) => n.checked_neg().map(Value::Int),
            Value::Float(f) if f.is_finite() => Some(Value::Float(-f)),
            _ => None,
        },
        ConditionOperand::BinOp {
            op: arith_op,
            left,
            right,
        } => {
            let lv = eval_op(ctx, left, assign)?;
            let rv = eval_op(ctx, right, assign)?;
            match eval_finite_binop(*arith_op, lv, rv) {
                FiniteBinOp::Value(v) => Some(v),
                FiniteBinOp::Undecidable => None,
            }
        }
        _ => None,
    }
}

enum FiniteBinOp {
    Value(Value),
    Undecidable,
}

fn domain_val_to_value(dv: &DomainVal) -> Option<Value> {
    match dv {
        DomainVal::Bool(b) => Some(Value::Bool(*b)),
        DomainVal::Int(n) => Some(Value::Int(*n)),
        DomainVal::EnumTag(s) => Some(Value::Str(s.clone())),
        DomainVal::OptionSome(inner) => domain_val_to_value(inner),
        DomainVal::OptionPresent | DomainVal::OptionAbsent => None,
    }
}

fn eval_finite_binop(op: tmpl_core::expr::ArithOp, lv: Value, rv: Value) -> FiniteBinOp {
    use tmpl_core::expr::{ArithError, ArithOp};
    let res = match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => op.eval_i64_checked(a, b).map(Value::Int),
        (Value::Float(a), Value::Float(b)) if op != ArithOp::Rem => {
            op.eval_f64_checked(a, b).map(Value::Float)
        }
        (Value::Int(a), Value::Float(b)) if op != ArithOp::Rem => op
            .eval_f64_checked(crate::filter::i64_to_f64(a), b)
            .map(Value::Float),
        (Value::Float(a), Value::Int(b)) if op != ArithOp::Rem => op
            .eval_f64_checked(a, crate::filter::i64_to_f64(b))
            .map(Value::Float),
        _ => return FiniteBinOp::Undecidable,
    };
    match res {
        Ok(v) => FiniteBinOp::Value(v),
        Err(ArithError::DivisionByZero | ArithError::Overflow) => FiniteBinOp::Undecidable,
    }
}

fn cmp_values(a: &Value, b: &Value) -> Option<core::cmp::Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.partial_cmp(y),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y),
        (Value::Int(x), Value::Float(y)) => crate::compiled::render::cmp_int_float(*x, *y),
        (Value::Float(x), Value::Int(y)) => {
            crate::compiled::render::cmp_int_float(*y, *x).map(core::cmp::Ordering::reverse)
        }
        _ => None,
    }
}
