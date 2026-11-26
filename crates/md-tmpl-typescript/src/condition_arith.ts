/**
 * Checked inline arithmetic helpers shared by `evaluator.ts`,
 * `direct_renderer/condition.ts`, and `condition_validate.ts`.
 *
 * Mirrors Rust `scope/arith.rs` + `tmpl_core::expr::ArithOp`.
 *
 * @module
 */

import { TemplateArithmeticError, TemplateSyntaxError } from "./errors.js";
import { TokKind, type Token } from "./condition_tokenizer.js";
import { float, int, type Value } from "./value.js";
import { TYPE_FLOAT, TYPE_INT } from "./consts.js";

const I64_MIN = -(1n << 63n);
const I64_MAX = (1n << 63n) - 1n;

type AddTokKind = TokKind.Plus | TokKind.Minus;
type MulTokKind = TokKind.Star | TokKind.Slash | TokKind.Percent;
export type ArithTokKind = AddTokKind | MulTokKind;

export function isArithOp(kind: TokKind): kind is ArithTokKind {
  return (
    kind === TokKind.Plus ||
    kind === TokKind.Minus ||
    kind === TokKind.Star ||
    kind === TokKind.Slash ||
    kind === TokKind.Percent
  );
}

function isCmpOrArith(kind: TokKind): boolean {
  return (
    isArithOp(kind) ||
    kind === TokKind.Eq ||
    kind === TokKind.Ne ||
    kind === TokKind.Lt ||
    kind === TokKind.Le ||
    kind === TokKind.Gt ||
    kind === TokKind.Ge ||
    kind === TokKind.In
  );
}

/**
 * Decide whether a `(` at `tokens[lparenIdx]` opens an arithmetic operand group
 * (such as `(a + b) > 0` or `((a + b) * 2) == 10`) rather than a boolean
 * condition group (such as `(a > 0 && b > 0)`).
 */
export function parenGroupIsArith(
  tokens: readonly Token[],
  lparenIdx: number,
): boolean {
  let depth = 0;
  let closeIdx = -1;
  let hasBoolOrCmp = false;
  let hasArith = false;
  for (let i = lparenIdx; i < tokens.length; i++) {
    const k = tokens[i]?.kind;
    if (k === TokKind.LParen) {
      depth++;
    } else if (k === TokKind.RParen) {
      depth--;
      if (depth === 0) {
        closeIdx = i;
        break;
      }
    } else if (depth === 1 && k !== undefined) {
      if (
        k === TokKind.And ||
        k === TokKind.Or ||
        k === TokKind.Not ||
        k === TokKind.Match ||
        k === TokKind.Eq ||
        k === TokKind.Ne ||
        k === TokKind.Lt ||
        k === TokKind.Le ||
        k === TokKind.Gt ||
        k === TokKind.Ge ||
        k === TokKind.In
      ) {
        hasBoolOrCmp = true;
      } else if (isArithOp(k)) {
        hasArith = true;
      }
    }
  }
  if (closeIdx === -1) return false;
  const after = tokens[closeIdx + 1]?.kind;
  if (after !== undefined && isCmpOrArith(after) && !hasBoolOrCmp) {
    return true;
  }
  return hasArith && !hasBoolOrCmp;
}

function checkedI64Op(op: ArithTokKind, a: number, b: number): number {
  const ba = BigInt(Math.trunc(a));
  const bb = BigInt(Math.trunc(b));
  let res: bigint;
  switch (op) {
    case TokKind.Plus:
      res = ba + bb;
      break;
    case TokKind.Minus:
      res = ba - bb;
      break;
    case TokKind.Star:
      res = ba * bb;
      break;
    case TokKind.Slash:
      if (bb === 0n) {
        throw new TemplateArithmeticError("division by zero in '/'");
      }
      res = ba / bb;
      break;
    case TokKind.Percent:
      if (bb === 0n) {
        throw new TemplateArithmeticError("division by zero in '%'");
      }
      res = ba % bb;
      break;
  }
  if (res < I64_MIN || res > I64_MAX) {
    throw new TemplateArithmeticError(`integer overflow in '${op}'`);
  }
  return Number(res);
}

function checkedF64Op(op: ArithTokKind, a: number, b: number): number {
  if (op === TokKind.Percent) {
    throw new TemplateSyntaxError(
      "modulo '%' is only valid on integers, not floats",
    );
  }
  if (op === TokKind.Slash && b === 0) {
    throw new TemplateArithmeticError("division by zero in '/'");
  }
  let res: number;
  switch (op) {
    case TokKind.Plus:
      res = a + b;
      break;
    case TokKind.Minus:
      res = a - b;
      break;
    case TokKind.Star:
      res = a * b;
      break;
    case TokKind.Slash:
      res = a / b;
      break;
  }
  if (!Number.isFinite(res)) {
    throw new TemplateArithmeticError(`non-finite float result in '${op}'`);
  }
  return res;
}

/** Checked binary arithmetic on typed `Value` operands (`evaluator.ts`). */
export function applyCheckedValueArith(
  op: ArithTokKind,
  lhs: Value,
  rhs: Value,
): Value {
  if (lhs.type === TYPE_INT && rhs.type === TYPE_INT) {
    return int(checkedI64Op(op, lhs.value, rhs.value));
  }
  if (
    (lhs.type === TYPE_FLOAT || lhs.type === TYPE_INT) &&
    (rhs.type === TYPE_FLOAT || rhs.type === TYPE_INT)
  ) {
    return float(checkedF64Op(op, lhs.value, rhs.value));
  }
  throw new TemplateSyntaxError(
    `arithmetic operator '${op}' requires numeric operands, got ${lhs.type} and ${rhs.type}`,
  );
}

/** Checked unary negation on a typed `Value` operand (`evaluator.ts`). */
export function applyCheckedValueNeg(val: Value): Value {
  if (val.type === TYPE_INT) {
    const res = -BigInt(Math.trunc(val.value));
    if (res < I64_MIN || res > I64_MAX) {
      throw new TemplateArithmeticError("integer overflow in unary negation");
    }
    return int(Number(res));
  }
  if (val.type === TYPE_FLOAT) {
    const neg = -val.value;
    if (!Number.isFinite(neg)) {
      throw new TemplateArithmeticError("non-finite float in unary negation");
    }
    return float(neg);
  }
  throw new TemplateSyntaxError(
    `unary '-' requires int or float, got ${val.type}`,
  );
}

export interface DirectArithVal {
  readonly value: unknown;
  readonly isFloat: boolean;
}

/** Checked binary arithmetic on direct JS values (`direct_renderer/condition.ts`). */
export function applyCheckedDirectArith(
  op: ArithTokKind,
  lhs: DirectArithVal,
  rhs: DirectArithVal,
): DirectArithVal {
  if (typeof lhs.value !== "number" || typeof rhs.value !== "number") {
    throw new TemplateSyntaxError(
      `arithmetic operator '${op}' requires numeric operands`,
    );
  }
  const treatFloat =
    lhs.isFloat ||
    rhs.isFloat ||
    !Number.isInteger(lhs.value) ||
    !Number.isInteger(rhs.value);
  if (treatFloat) {
    return { value: checkedF64Op(op, lhs.value, rhs.value), isFloat: true };
  }
  return { value: checkedI64Op(op, lhs.value, rhs.value), isFloat: false };
}

/** Checked unary negation on a direct JS value (`direct_renderer/condition.ts`). */
export function applyCheckedDirectNeg(v: DirectArithVal): DirectArithVal {
  if (typeof v.value !== "number") {
    throw new TemplateSyntaxError("unary '-' requires int or float");
  }
  if (v.isFloat || !Number.isInteger(v.value)) {
    const neg = -v.value;
    if (!Number.isFinite(neg)) {
      throw new TemplateArithmeticError("non-finite float in unary negation");
    }
    return { value: neg, isFloat: true };
  }
  const res = -BigInt(Math.trunc(v.value));
  if (res < I64_MIN || res > I64_MAX) {
    throw new TemplateArithmeticError("integer overflow in unary negation");
  }
  return { value: Number(res), isFloat: false };
}
