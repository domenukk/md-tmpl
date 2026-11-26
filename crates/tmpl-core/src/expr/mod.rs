//! Checked compile-time arithmetic, comparison, and boolean constant-expression evaluator shared
//! by `md-tmpl` (`i64`, `f64`, `bool`, unit `enum`) and `wgsl-tmpl` (`u32`, `i32`, `f32`, `f16`,
//! `bool`, symbolic `enum`).
//!
//! Precedence (tightest first): `()`, unary `!` / `-`, `*` `/` `%`, `+` `-`, comparisons
//! (`==`, `!=`, `<`, `<=`, `>`, `>=`, non-chaining), `&&` (short-circuit), `||` (short-circuit).

mod lex;

use alloc::{format, string::String};
use core::{cmp::Ordering, fmt};

pub use lex::{collect_expr_ref_stems, is_disguised_arith_stem, looks_like_const_expr};
use lex::{take_number_token, take_ref_token};

use crate::constraint::{parse_f64_literal, parse_i64_literal};

/// Maximum parenthesis / operator nesting depth before failing cleanly without stack overflow.
pub const MAX_EXPR_DEPTH: usize = 64;

/// Binary arithmetic operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArithOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
}

impl ArithOp {
    /// Returns the source symbol of this operator.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Rem => "%",
        }
    }

    /// Evaluates checked `i64` arithmetic, failing with `DivisionByZero` or overflow reason.
    ///
    /// # Errors
    ///
    /// Returns [`ArithError::DivisionByZero`] when dividing/modulo by `0`, or
    /// [`ArithError::Overflow`] on signed `i64` overflow (including `i64::MIN / -1`).
    pub const fn eval_i64_checked(self, lhs: i64, rhs: i64) -> Result<i64, ArithError> {
        if matches!(self, Self::Div | Self::Rem) && rhs == 0 {
            return Err(ArithError::DivisionByZero);
        }
        let out = match self {
            Self::Add => lhs.checked_add(rhs),
            Self::Sub => lhs.checked_sub(rhs),
            Self::Mul => lhs.checked_mul(rhs),
            Self::Div => lhs.checked_div(rhs),
            Self::Rem => lhs.checked_rem(rhs),
        };
        match out {
            Some(v) => Ok(v),
            None => Err(ArithError::Overflow),
        }
    }

    /// Evaluates finite `f64` arithmetic, rejecting division/modulo by `0.0` and `±inf`/`NaN`.
    ///
    /// # Errors
    ///
    /// Returns [`ArithError::DivisionByZero`] when `rhs == 0.0` on `/` or `%`, or
    /// [`ArithError::Overflow`] when the result is non-finite.
    pub fn eval_f64_checked(self, lhs: f64, rhs: f64) -> Result<f64, ArithError> {
        if matches!(self, Self::Div | Self::Rem) && rhs == 0.0 {
            return Err(ArithError::DivisionByZero);
        }
        let out = match self {
            Self::Add => lhs + rhs,
            Self::Sub => lhs - rhs,
            Self::Mul => lhs * rhs,
            Self::Div => lhs / rhs,
            Self::Rem => lhs % rhs,
        };
        if out.is_finite() {
            Ok(out)
        } else {
            Err(ArithError::Overflow)
        }
    }
}

impl fmt::Display for ArithOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol())
    }
}

/// Arithmetic evaluation failure reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArithError {
    /// Division or remainder by zero.
    DivisionByZero,
    /// Checked integer overflow/underflow or non-finite floating-point result.
    Overflow,
}

/// Binary comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CmpOp {
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
}

impl CmpOp {
    /// Applies this comparison to an [`Ordering`].
    #[must_use]
    pub const fn apply(self, ord: Ordering) -> bool {
        match self {
            Self::Eq => matches!(ord, Ordering::Equal),
            Self::Ne => !matches!(ord, Ordering::Equal),
            Self::Lt => matches!(ord, Ordering::Less),
            Self::Le => matches!(ord, Ordering::Less | Ordering::Equal),
            Self::Gt => matches!(ord, Ordering::Greater),
            Self::Ge => matches!(ord, Ordering::Greater | Ordering::Equal),
        }
    }

    /// Returns `true` for `<`, `<=`, `>`, `>=` (invalid on `bool` and unit enums).
    #[must_use]
    pub const fn is_ordering(self) -> bool {
        !matches!(self, Self::Eq | Self::Ne)
    }
}

/// Target scalar type for generic `md-tmpl` constant expression evaluation (`int`, `float`, `bool`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConstType {
    /// 64-bit signed integer (`int`).
    Int,
    /// 64-bit IEEE-754 finite float (`float`).
    Float,
    /// Boolean (`bool`).
    Bool,
}

impl ConstType {
    /// Human-readable type name (`"int"`, `"float"`, `"bool"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Float => "float",
            Self::Bool => "bool",
        }
    }
}

/// Typed value participating in generic constant expression evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum ConstVal {
    /// 64-bit signed integer.
    Int(i64),
    /// 64-bit finite floating-point number.
    Float(f64),
    /// Boolean.
    Bool(bool),
    /// Symbolic unit enum constant (for `MODE == Fast` inside boolean initializers).
    Enum {
        /// Optional nominal `types:` enum name (rejects comparing distinct named enums).
        type_name: Option<String>,
        /// Bound variant name.
        variant: String,
        /// All declared variants of this enum (validates bare RHS variant names).
        domain: alloc::vec::Vec<String>,
    },
}

/// Resolver hooks supplied by the caller (`md-tmpl-core`) when evaluating a constant expression.
pub trait ConstEnv {
    /// Returns `true` if `ident` is a local `consts:` or `params:` name (disambiguates `A-b.C`).
    fn is_local_name(&self, ident: &str) -> bool;

    /// Looks up a local constant or `<stem>.<CONST>` reference, recording usage as appropriate.
    ///
    /// # Errors
    ///
    /// Returns a human-readable diagnostic if the reference is unknown or disallowed (e.g. a
    /// caller `params:` name inside a `consts:` initializer).
    fn resolve(&mut self, token: &str) -> Result<ConstVal, String>;
}

/// Evaluates `raw` as a checked compile-time expression of type `expected` against `env`.
///
/// # Errors
///
/// Returns a human-readable diagnostic on syntax error, type mismatch, unknown reference, checked
/// integer overflow/underflow, division/remainder by zero, non-finite float, or excessive nesting.
pub fn eval_const_expr<E: ConstEnv>(
    raw: &str,
    expected: ConstType,
    env: &mut E,
) -> Result<ConstVal, String> {
    let trimmed = raw.trim();
    let mut parser = Parser {
        env,
        full: trimmed,
        cursor: trimmed,
        skip_eval: false,
    };
    let result = match expected {
        ConstType::Bool => ConstVal::Bool(parser.parse_bool_or(0)?),
        ConstType::Int | ConstType::Float => parser.parse_arith(expected, 0)?,
    };
    parser.cursor = parser.cursor.trim_start();
    if !parser.cursor.is_empty() {
        return Err(format!(
            "unexpected trailing tokens {:?} in constant expression {:?}",
            parser.cursor, parser.full
        ));
    }
    Ok(result)
}

struct Parser<'a, E> {
    env: &'a mut E,
    full: &'a str,
    cursor: &'a str,
    skip_eval: bool,
}

impl<'a, E: ConstEnv> Parser<'a, E> {
    fn step_depth(&self, depth: usize) -> Result<usize, String> {
        let next = depth.saturating_add(1);
        if next > MAX_EXPR_DEPTH {
            Err(format!(
                "constant expression {:?} exceeds maximum nesting depth ({MAX_EXPR_DEPTH})",
                self.full
            ))
        } else {
            Ok(next)
        }
    }

    fn eat(&mut self, tok: &str) -> bool {
        self.cursor = self.cursor.trim_start();
        if let Some(rest) = self.cursor.strip_prefix(tok) {
            self.cursor = rest;
            true
        } else {
            false
        }
    }

    fn parse_arith(&mut self, ty: ConstType, depth: usize) -> Result<ConstVal, String> {
        let next = self.step_depth(depth)?;
        let mut lhs = self.parse_mul(ty, next)?;
        loop {
            let op = if self.eat("+") {
                ArithOp::Add
            } else if self.eat("-") {
                ArithOp::Sub
            } else {
                break;
            };
            let rhs = self.parse_mul(ty, next)?;
            lhs = self.apply_arith(lhs, op, rhs, ty)?;
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self, ty: ConstType, depth: usize) -> Result<ConstVal, String> {
        let next = self.step_depth(depth)?;
        let mut lhs = self.parse_unary(ty, next)?;
        loop {
            let op = if self.eat("*") {
                ArithOp::Mul
            } else if self.eat("/") {
                ArithOp::Div
            } else if self.eat("%") {
                ArithOp::Rem
            } else {
                break;
            };
            let rhs = self.parse_unary(ty, next)?;
            lhs = self.apply_arith(lhs, op, rhs, ty)?;
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, ty: ConstType, depth: usize) -> Result<ConstVal, String> {
        let next = self.step_depth(depth)?;
        self.cursor = self.cursor.trim_start();
        if self.eat("-") {
            self.cursor = self.cursor.trim_start();
            // Handle `i64::MIN` literal directly when `-` precedes a pure numeric literal
            // (never a cross-template ref like `-3d_lut.SIZE`).
            if ty == ConstType::Int
                && self
                    .cursor
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_digit)
                && take_ref_token(self.cursor, |id| self.env.is_local_name(id)).is_none()
            {
                let (lit, rest) = take_number_token(self.cursor);
                self.cursor = rest;
                let v = parse_i64_literal(&format!("-{lit}"))
                    .map_err(|bad| format!("invalid `int` literal `{bad}`"))?;
                return Ok(ConstVal::Int(v));
            }
            let inner = self.parse_unary(ty, next)?;
            if self.skip_eval {
                return Ok(witness(ty));
            }
            return match inner {
                ConstVal::Int(v) => v
                    .checked_neg()
                    .map(ConstVal::Int)
                    .ok_or_else(|| format!("`int` overflow negating `{v}`")),
                ConstVal::Float(v) => Ok(ConstVal::Float(-v)),
                _ => Err("unary `-` requires a numeric operand".into()),
            };
        }
        if self.eat("(") {
            let v = self.parse_arith(ty, next)?;
            if !self.eat(")") {
                return Err(format!(
                    "unclosed `(` in constant expression {:?}",
                    self.full
                ));
            }
            return Ok(v);
        }
        self.parse_num_atom(ty)
    }

    fn parse_num_atom(&mut self, ty: ConstType) -> Result<ConstVal, String> {
        self.cursor = self.cursor.trim_start();
        if self.cursor.is_empty() {
            return Err(format!(
                "unexpected end of constant expression {:?}",
                self.full
            ));
        }
        if let Some((tok, rest)) = take_ref_token(self.cursor, |id| self.env.is_local_name(id)) {
            self.cursor = rest;
            let val = self.env.resolve(tok)?;
            return match (ty, val) {
                (ConstType::Int, ConstVal::Int(v)) => Ok(ConstVal::Int(v)),
                (ConstType::Float, ConstVal::Float(v)) => Ok(ConstVal::Float(v)),
                (ConstType::Float, ConstVal::Int(v)) => {
                    let f = format!("{v}").parse::<f64>().map_err(|parse_err| {
                        format!("failed to widen `{v}` to `float`: {parse_err}")
                    })?;
                    Ok(ConstVal::Float(f))
                }
                (exp, got) => Err(format!(
                    "type mismatch in constant expression: `{tok}` is `{}`, expected `{}`",
                    val_type_name(&got),
                    exp.as_str()
                )),
            };
        }
        let (lit, rest) = take_number_token(self.cursor);
        if lit.is_empty() {
            return Err(format!(
                "expected `{}` literal or constant at {:?} in {:?}",
                ty.as_str(),
                self.cursor,
                self.full
            ));
        }
        self.cursor = rest;
        match ty {
            ConstType::Int => parse_i64_literal(lit)
                .map(ConstVal::Int)
                .map_err(|bad| format!("invalid `int` literal `{bad}`")),
            ConstType::Float => parse_f64_literal(lit)
                .map(ConstVal::Float)
                .map_err(|bad| format!("invalid `float` literal `{bad}`")),
            ConstType::Bool => Err(format!("expected `bool`, found `{lit}`")),
        }
    }

    fn apply_arith(
        &self,
        lhs: ConstVal,
        op: ArithOp,
        rhs: ConstVal,
        ty: ConstType,
    ) -> Result<ConstVal, String> {
        if self.skip_eval {
            return Ok(witness(ty));
        }
        match (lhs, rhs) {
            (ConstVal::Int(a), ConstVal::Int(b)) => op
                .eval_i64_checked(a, b)
                .map(ConstVal::Int)
                .map_err(|e| match e {
                    ArithError::DivisionByZero => {
                        format!("division or modulo by zero in `{a} {op} {b}`")
                    }
                    ArithError::Overflow => format!("`int` overflow in `{a} {op} {b}`"),
                }),
            (ConstVal::Float(a), ConstVal::Float(b)) => {
                if op == ArithOp::Rem {
                    return Err("modulo `%` is only valid on `int`, not `float`".into());
                }
                op.eval_f64_checked(a, b)
                    .map(ConstVal::Float)
                    .map_err(|e| match e {
                        ArithError::DivisionByZero => {
                            format!("division or modulo by zero in `{a} {op} {b}`")
                        }
                        ArithError::Overflow => {
                            format!("`float` overflow to non-finite value in `{a} {op} {b}`")
                        }
                    })
            }
            _ => Err("incompatible operands in constant arithmetic".into()),
        }
    }

    fn parse_bool_or(&mut self, depth: usize) -> Result<bool, String> {
        let next = self.step_depth(depth)?;
        let mut acc = self.parse_bool_and(next)?;
        while self.eat("||") {
            if acc {
                let prev = self.skip_eval;
                self.skip_eval = true;
                let _checked = self.parse_bool_and(next)?;
                self.skip_eval = prev;
            } else {
                acc = self.parse_bool_and(next)?;
            }
        }
        Ok(acc)
    }

    fn parse_bool_and(&mut self, depth: usize) -> Result<bool, String> {
        let next = self.step_depth(depth)?;
        let mut acc = self.parse_bool_not(next)?;
        while self.eat("&&") {
            if acc {
                acc = self.parse_bool_not(next)?;
            } else {
                let prev = self.skip_eval;
                self.skip_eval = true;
                let _checked = self.parse_bool_not(next)?;
                self.skip_eval = prev;
            }
        }
        Ok(acc)
    }

    fn parse_bool_not(&mut self, depth: usize) -> Result<bool, String> {
        let next = self.step_depth(depth)?;
        self.cursor = self.cursor.trim_start();
        if self.cursor.starts_with('!') && !self.cursor.starts_with("!=") {
            self.cursor = &self.cursor[1..];
            return Ok(!self.parse_bool_neg_operand(next)?);
        }
        self.parse_bool_atom(next)
    }

    /// Parses the operand of unary `!` or the RHS of a boolean `==`/`!=` comparison without
    /// allowing bare numeric comparisons (`!1 == 2`) or chained boolean equalities (`a == b == c`).
    fn parse_bool_neg_operand(&mut self, depth: usize) -> Result<bool, String> {
        let next = self.step_depth(depth)?;
        self.cursor = self.cursor.trim_start();
        if self.cursor.starts_with('!') && !self.cursor.starts_with("!=") {
            self.cursor = &self.cursor[1..];
            return Ok(!self.parse_bool_neg_operand(next)?);
        }
        if self.eat("(") {
            let b = self.parse_bool_or(next)?;
            if !self.eat(")") {
                return Err(format!(
                    "unclosed `(` in constant expression {:?}",
                    self.full
                ));
            }
            return Ok(b);
        }
        if let Some((tok, rest)) = take_ref_token(self.cursor, |id| self.env.is_local_name(id)) {
            self.cursor = rest;
            if tok == "true" || tok == "false" {
                return Ok(tok == "true");
            }
            let val = self.env.resolve(tok)?;
            return match val {
                ConstVal::Bool(b) => Ok(b),
                other => Err(format!(
                    "expected `bool` operand in constant expression, got `{}` (`{tok}`)",
                    val_type_name(&other)
                )),
            };
        }
        Err(format!(
            "expected `bool` operand at {:?} in {:?}",
            self.cursor, self.full
        ))
    }

    fn parse_bool_atom(&mut self, depth: usize) -> Result<bool, String> {
        let next = self.step_depth(depth)?;
        self.cursor = self.cursor.trim_start();
        let mut paren_err: Option<String> = None;
        if self.cursor.starts_with('(') {
            let saved = self.cursor;
            self.cursor = &self.cursor[1..];
            match self.parse_bool_or(next) {
                Ok(b) if self.eat(")") => {
                    if let Some(op) = self.take_opt_cmp() {
                        if op.is_ordering() {
                            return Err("ordering operator is not valid on `bool`".into());
                        }
                        let rhs = self.parse_bool_neg_operand(next)?;
                        return Ok(if op == CmpOp::Eq { b == rhs } else { b != rhs });
                    }
                    return Ok(b);
                }
                Ok(_) => {}
                Err(err) => {
                    paren_err = Some(err);
                }
            }
            self.cursor = saved;
        }
        let saved = self.cursor;
        if let Some((tok, rest)) = take_ref_token(self.cursor, |id| self.env.is_local_name(id)) {
            self.cursor = rest;
            if tok == "true" || tok == "false" {
                let lhs = tok == "true";
                if let Some(op) = self.take_opt_cmp() {
                    if op.is_ordering() {
                        return Err("ordering operator is not valid on `bool`".into());
                    }
                    let rhs = self.parse_bool_neg_operand(next)?;
                    return Ok(if op == CmpOp::Eq {
                        lhs == rhs
                    } else {
                        lhs != rhs
                    });
                }
                return Ok(lhs);
            }
            let val = self.env.resolve(tok)?;
            match val {
                ConstVal::Bool(lhs) => {
                    if let Some(op) = self.take_opt_cmp() {
                        if op.is_ordering() {
                            return Err("ordering operator is not valid on `bool`".into());
                        }
                        let rhs = self.parse_bool_neg_operand(next)?;
                        return Ok(if op == CmpOp::Eq {
                            lhs == rhs
                        } else {
                            lhs != rhs
                        });
                    }
                    return Ok(lhs);
                }
                ConstVal::Enum {
                    type_name,
                    variant,
                    domain,
                } => return self.parse_enum_cmp(tok, type_name.as_deref(), &variant, &domain),
                ConstVal::Int(_) => {
                    self.cursor = saved;
                    return self.parse_num_cmp(ConstType::Int, next);
                }
                ConstVal::Float(_) => {
                    self.cursor = saved;
                    return self.parse_num_cmp(ConstType::Float, next);
                }
            }
        }
        let ty = match self.infer_cmp_type(saved) {
            Ok(ty) => ty,
            Err(num_err) => return Err(paren_err.unwrap_or(num_err)),
        };
        self.cursor = saved;
        self.parse_num_cmp(ty, next).map_err(|num_err| {
            if self.cursor == saved {
                paren_err.unwrap_or(num_err)
            } else {
                num_err
            }
        })
    }

    fn parse_enum_cmp(
        &mut self,
        tok: &str,
        type_name: Option<&str>,
        variant: &str,
        domain: &[String],
    ) -> Result<bool, String> {
        let op = self.take_req_cmp()?;
        if op.is_ordering() {
            return Err(format!("enum `{tok}` only supports `==` and `!=`"));
        }
        let Some((rtok, rrest)) = take_ref_token(self.cursor, |id| self.env.is_local_name(id))
        else {
            return Err(format!("expected variant name in `{tok}` comparison"));
        };
        self.cursor = rrest;
        let rvar = if domain.iter().any(|v| v == rtok) {
            rtok.into()
        } else {
            match self.env.resolve(rtok)? {
                ConstVal::Enum {
                    type_name: rty,
                    variant: rv,
                    ..
                } => {
                    if let (Some(lt), Some(rt)) = (type_name, rty.as_deref())
                        && lt != rt
                    {
                        return Err(format!(
                            "cannot compare `{tok}` (`{lt}`) with `{rtok}` (`{rt}`)"
                        ));
                    }
                    if !domain.iter().any(|v| v == &rv) {
                        return Err(format!("variant `{rv}` is not in the domain of `{tok}`"));
                    }
                    rv
                }
                _ => return Err(format!("`{rtok}` is not a valid variant for `{tok}`")),
            }
        };
        Ok(if op == CmpOp::Eq {
            variant == rvar
        } else {
            variant != rvar
        })
    }

    fn parse_num_cmp(&mut self, ty: ConstType, depth: usize) -> Result<bool, String> {
        let lhs = self.parse_arith(ty, depth)?;
        let op = self.take_req_cmp()?;
        let rhs = self.parse_arith(ty, depth)?;
        let ord = match (lhs, rhs) {
            (ConstVal::Int(a), ConstVal::Int(b)) => Some(a.cmp(&b)),
            (ConstVal::Float(a), ConstVal::Float(b)) => a.partial_cmp(&b),
            _ => None,
        }
        .ok_or_else(|| String::from("incomparable operands in constant comparison"))?;
        Ok(op.apply(ord))
    }

    fn infer_cmp_type(&mut self, slice: &'a str) -> Result<ConstType, String> {
        let mut scan = slice;
        let mut pdepth = 0_usize;
        let mut float_hint = false;
        while !scan.is_empty() {
            scan = scan.trim_start();
            if pdepth == 0 && (scan.starts_with("&&") || scan.starts_with("||")) {
                break;
            }
            if scan.starts_with(')') {
                if pdepth == 0 {
                    break;
                }
                pdepth -= 1;
                scan = &scan[1..];
                continue;
            }
            if scan.starts_with('(') {
                pdepth += 1;
                scan = &scan[1..];
                continue;
            }
            if let Some(n) = ["==", "!=", "<=", ">=", "<", ">"]
                .iter()
                .find_map(|op| scan.starts_with(op).then_some(op.len()))
            {
                scan = &scan[n..];
                continue;
            }
            if matches!(
                scan.as_bytes().first(),
                Some(b'+' | b'-' | b'*' | b'/' | b'%')
            ) {
                scan = &scan[1..];
                continue;
            }
            if let Some((tok, rest)) = take_ref_token(scan, |id| self.env.is_local_name(id)) {
                match self.env.resolve(tok)? {
                    ConstVal::Int(_) => return Ok(ConstType::Int),
                    ConstVal::Float(_) => return Ok(ConstType::Float),
                    ConstVal::Bool(_) | ConstVal::Enum { .. } => {}
                }
                scan = rest;
                continue;
            }
            let (num, rest) = take_number_token(scan);
            if num.is_empty() {
                break;
            }
            let is_hex = num.starts_with("0x") || num.starts_with("0X");
            if !is_hex && (num.contains('.') || num.contains('e') || num.contains('E')) {
                float_hint = true;
            }
            scan = rest;
        }
        Ok(if float_hint {
            ConstType::Float
        } else {
            ConstType::Int
        })
    }

    fn take_opt_cmp(&mut self) -> Option<CmpOp> {
        self.cursor = self.cursor.trim_start();
        let (op, n) = if self.cursor.starts_with("==") {
            (CmpOp::Eq, 2)
        } else if self.cursor.starts_with("!=") {
            (CmpOp::Ne, 2)
        } else if self.cursor.starts_with("<=") {
            (CmpOp::Le, 2)
        } else if self.cursor.starts_with(">=") {
            (CmpOp::Ge, 2)
        } else if self.cursor.starts_with('<') {
            (CmpOp::Lt, 1)
        } else if self.cursor.starts_with('>') {
            (CmpOp::Gt, 1)
        } else {
            return None;
        };
        self.cursor = &self.cursor[n..];
        Some(op)
    }

    fn take_req_cmp(&mut self) -> Result<CmpOp, String> {
        self.take_opt_cmp().ok_or_else(|| {
            format!(
                "expected comparison operator at {:?} in {:?}",
                self.cursor, self.full
            )
        })
    }
}

const fn witness(ty: ConstType) -> ConstVal {
    match ty {
        ConstType::Int => ConstVal::Int(1),
        ConstType::Float => ConstVal::Float(1.0),
        ConstType::Bool => ConstVal::Bool(false),
    }
}

const fn val_type_name(v: &ConstVal) -> &'static str {
    match v {
        ConstVal::Int(_) => "int",
        ConstVal::Float(_) => "float",
        ConstVal::Bool(_) => "bool",
        ConstVal::Enum { .. } => "enum",
    }
}
