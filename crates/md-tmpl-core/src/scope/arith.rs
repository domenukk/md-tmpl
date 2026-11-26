//! Checked inline arithmetic parsing and evaluation for condition operands.
//!
//! Supports `+`, `-`, `*`, `/`, `%`, unary `-`, and `(...)` grouping with
//! standard precedence (`unary -` > `*`, `/`, `%` > `+`, `-`). Respects quoted
//! string literals and hyphenated kebab-case identifiers (`my-param`): binary
//! `-` requires whitespace or `)` immediately before it so `my-param` is never
//! misparsed as `my - param`.

use alloc::{boxed::Box, format};

use tmpl_core::expr::{ArithError, ArithOp};

use super::ConditionOperand;
use crate::{error::TemplateError, value::Value};

/// Attempt to parse `token` as a binary arithmetic expression (`+`, `-`, `*`, `/`, `%`)
/// or a parenthesised sub-operand `(expr)`.
///
/// Called before scalar literal/path parsing in [`ConditionOperand::compile`] so
/// `-42 + 1` splits on `+` rather than failing `parse_number_literal`.
pub(super) fn try_parse_binary_or_paren(
    token: &str,
) -> Result<Option<ConditionOperand>, TemplateError> {
    if let Some((idx, op)) = find_rightmost_additive(token) {
        return build_binop(token, idx, op).map(Some);
    }
    if let Some((idx, op)) = find_rightmost_multiplicative(token) {
        return build_binop(token, idx, op).map(Some);
    }
    if let Some(inner) = strip_balanced_parens_quote_aware(token) {
        let inner = inner.trim();
        if inner.is_empty() {
            return Err(TemplateError::syntax("empty parenthesised expression '()'"));
        }
        return ConditionOperand::compile(inner).map(Some);
    }
    Ok(None)
}

/// Attempt to parse a unary negation `-operand` (called after `parse_number_literal`
/// so plain negative literals like `-42` stay `ConditionOperand::Literal`).
pub(super) fn try_parse_unary_neg(token: &str) -> Result<Option<ConditionOperand>, TemplateError> {
    let Some(rest) = token.strip_prefix('-') else {
        return Ok(None);
    };
    let rest = rest.trim();
    if rest.is_empty() {
        return Err(TemplateError::syntax(
            "dangling unary '-' operator: missing operand",
        ));
    }
    let inner = ConditionOperand::compile(rest)?;
    Ok(Some(ConditionOperand::Neg(Box::new(inner))))
}

fn build_binop(token: &str, idx: usize, op: ArithOp) -> Result<ConditionOperand, TemplateError> {
    let lhs_str = token[..idx].trim();
    let rhs_str = token[idx + 1..].trim();
    if lhs_str.is_empty() {
        return Err(TemplateError::syntax(format!(
            "missing left-hand operand before '{}'",
            op.symbol()
        )));
    }
    if rhs_str.is_empty() {
        return Err(TemplateError::syntax(format!(
            "missing right-hand operand after '{}'",
            op.symbol()
        )));
    }
    let left = ConditionOperand::compile(lhs_str)?;
    let right = ConditionOperand::compile(rhs_str)?;
    Ok(ConditionOperand::BinOp {
        op,
        left: Box::new(left),
        right: Box::new(right),
    })
}

fn find_rightmost_additive(s: &str) -> Option<(usize, ArithOp)> {
    let bytes = s.as_bytes();
    let mut depth: u32 = 0;
    let mut last: Option<(usize, ArithOp)> = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' => {
                i = skip_quoted(bytes, i);
                continue;
            }
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'+' if depth == 0 && !is_unary_position(bytes, i) => {
                last = Some((i, ArithOp::Add));
            }
            b'-' if depth == 0 && is_binary_minus_position(bytes, i) => {
                last = Some((i, ArithOp::Sub));
            }
            _ => {}
        }
        i += 1;
    }
    last
}

fn find_rightmost_multiplicative(s: &str) -> Option<(usize, ArithOp)> {
    let bytes = s.as_bytes();
    let mut depth: u32 = 0;
    let mut last: Option<(usize, ArithOp)> = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' => {
                i = skip_quoted(bytes, i);
                continue;
            }
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'*' if depth == 0 => last = Some((i, ArithOp::Mul)),
            b'/' if depth == 0 => last = Some((i, ArithOp::Div)),
            b'%' if depth == 0 => last = Some((i, ArithOp::Rem)),
            _ => {}
        }
        i += 1;
    }
    last
}

fn is_unary_position(bytes: &[u8], idx: usize) -> bool {
    let Some(prev) = bytes[..idx]
        .iter()
        .rev()
        .copied()
        .find(|b| !b.is_ascii_whitespace())
    else {
        return true;
    };
    matches!(prev, b'+' | b'-' | b'*' | b'/' | b'%' | b'(')
}

/// Binary `-` requires whitespace or `)` immediately before it (protecting kebab-case
/// identifiers like `my-param` and `item-2`), and must not immediately follow another
/// operator (protecting `a + -1` and `a * -b`).
fn is_binary_minus_position(bytes: &[u8], idx: usize) -> bool {
    if idx == 0 {
        return false;
    }
    let immediate_prev = bytes[idx - 1];
    if !immediate_prev.is_ascii_whitespace() && immediate_prev != b')' {
        return false;
    }
    !is_unary_position(bytes, idx)
}

fn skip_quoted(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() && bytes[i] != quote {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
        } else {
            i += 1;
        }
    }
    if i < bytes.len() { i + 1 } else { i }
}

fn strip_balanced_parens_quote_aware(s: &str) -> Option<&str> {
    if !s.starts_with('(') || !s.ends_with(')') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut depth: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' => {
                i = skip_quoted(bytes, i);
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return if i == bytes.len() - 1 {
                        Some(&s[1..i])
                    } else {
                        None
                    };
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Evaluate a checked unary negation on a resolved runtime [`Value`].
pub(super) fn eval_neg(val: &Value) -> Result<Value, TemplateError> {
    match val {
        Value::Int(n) => n
            .checked_neg()
            .map(Value::Int)
            .ok_or_else(|| TemplateError::arithmetic("integer overflow in unary negation")),
        Value::Float(f) => {
            let neg = -*f;
            if neg.is_finite() {
                Ok(Value::Float(neg))
            } else {
                Err(TemplateError::arithmetic(
                    "non-finite float in unary negation",
                ))
            }
        }
        other => Err(TemplateError::syntax(format!(
            "unary '-' requires int or float, got {}",
            other.type_name()
        ))),
    }
}

/// Evaluate a checked binary arithmetic operation on two resolved runtime [`Value`]s.
pub(super) fn eval_binop(op: ArithOp, lhs: &Value, rhs: &Value) -> Result<Value, TemplateError> {
    match (lhs, rhs) {
        (Value::Int(a), Value::Int(b)) => op
            .eval_i64_checked(*a, *b)
            .map(Value::Int)
            .map_err(|err| map_arith_error(op, err, false)),
        (Value::Float(a), Value::Float(b)) => eval_float_binop(op, *a, *b),
        (Value::Int(a), Value::Float(b)) => eval_float_binop(op, crate::filter::i64_to_f64(*a), *b),
        (Value::Float(a), Value::Int(b)) => eval_float_binop(op, *a, crate::filter::i64_to_f64(*b)),
        (l, r) => Err(TemplateError::syntax(format!(
            "arithmetic operator '{}' requires numeric operands, got {} and {}",
            op.symbol(),
            l.type_name(),
            r.type_name()
        ))),
    }
}

fn eval_float_binop(op: ArithOp, a: f64, b: f64) -> Result<Value, TemplateError> {
    if op == ArithOp::Rem {
        return Err(TemplateError::syntax(
            "modulo '%' is only valid on integers, not floats",
        ));
    }
    op.eval_f64_checked(a, b)
        .map(Value::Float)
        .map_err(|err| map_arith_error(op, err, true))
}

fn map_arith_error(op: ArithOp, err: ArithError, is_float: bool) -> TemplateError {
    match err {
        ArithError::DivisionByZero => {
            TemplateError::arithmetic(format!("division by zero in '{}'", op.symbol()))
        }
        ArithError::Overflow if is_float => {
            TemplateError::arithmetic(format!("non-finite float result in '{}'", op.symbol()))
        }
        ArithError::Overflow => {
            TemplateError::arithmetic(format!("integer overflow in '{}'", op.symbol()))
        }
    }
}
