/**
 * Checked compile-time constant-expression evaluator for frontmatter
 * `consts:`, `params:` defaults, `test-defaults:`, and `test-matrix:`.
 *
 * Mirrors `tmpl_core::expr::eval_const_expr`:
 * - Precedence: `()`, unary `!` / `-`, `*` `/` `%`, `+` `-`, comparisons
 *   (`==`, `!=`, `<`, `<=`, `>`, `>=`), short-circuit `&&`, short-circuit `||`.
 * - Checked 64-bit signed integer arithmetic via BigInt bounds
 *   `[-9223372036854775808n, 9223372036854775807n]` (overflow & div/mod-by-zero fail).
 * - Finite IEEE-754 `f64` arithmetic (div-by-zero & NaN/Infinity fail).
 *
 * @module
 */

import { TemplateSyntaxError } from "../errors.js";
import { bool, float, int, type Value } from "../value.js";
import {
  LIT_FALSE,
  LIT_TRUE,
  TYPE_BOOL,
  TYPE_FLOAT,
  TYPE_INT,
} from "../consts.js";

const I64_MIN = -(1n << 63n);
const I64_MAX = (1n << 63n) - 1n;
const MAX_EXPR_DEPTH = 64;

type ConstExpected = "int" | "float" | "bool";

/** Returns true if `expr` looks like a compound constant expression. */
export function looksLikeConstExpr(expr: string): boolean {
  const trimmed = expr.trim();
  if (trimmed.length === 0) return false;
  if (
    trimmed.startsWith('"') ||
    trimmed.startsWith("'") ||
    trimmed.startsWith("[") ||
    trimmed.startsWith("{")
  ) {
    return false;
  }
  return /[+\-*/%()!&|<>!=]/.test(trimmed);
}

/**
 * Evaluate a checked constant expression against `consts`, returning a typed `Value`.
 * Throws `TemplateSyntaxError` on syntax errors, division by zero, integer overflow,
 * non-finite float results, or type mismatches.
 */
export function evalConstExpr(
  expr: string,
  expected: ConstExpected,
  consts: ReadonlyMap<string, Value>,
): Value {
  const parser = new ConstExprParser(expr.trim(), consts);
  let out: Value;
  if (expected === "int") {
    out = int(Number(parser.parseIntAdd(0)));
  } else if (expected === "float") {
    out = float(parser.parseFloatAdd(0));
  } else {
    out = bool(parser.parseBoolOr(0));
  }
  parser.skipWs();
  if (parser.pos < parser.src.length) {
    throw new TemplateSyntaxError(
      `unexpected trailing token '${parser.src.slice(parser.pos)}' in constant expression '${expr}'`,
    );
  }
  return out;
}

class ConstExprParser {
  readonly src: string;
  readonly consts: ReadonlyMap<string, Value>;
  pos = 0;
  private skipEval = false;

  constructor(src: string, consts: ReadonlyMap<string, Value>) {
    this.src = src;
    this.consts = consts;
  }

  skipWs(): void {
    while (this.pos < this.src.length) {
      const ch = this.src.charCodeAt(this.pos);
      if (ch === 32 || ch === 9 || ch === 10 || ch === 13) this.pos++;
      else break;
    }
  }

  eat(lit: string): boolean {
    this.skipWs();
    if (this.src.startsWith(lit, this.pos)) {
      this.pos += lit.length;
      return true;
    }
    return false;
  }

  stepDepth(depth: number): number {
    if (depth >= MAX_EXPR_DEPTH) {
      throw new TemplateSyntaxError(
        `constant expression exceeds max nesting depth (${String(MAX_EXPR_DEPTH)})`,
      );
    }
    return depth + 1;
  }

  private checkI64(v: bigint, op: string): bigint {
    if (v < I64_MIN || v > I64_MAX) {
      throw new TemplateSyntaxError(`integer overflow in '${op}'`);
    }
    return v;
  }

  private resolveIdent(): string | undefined {
    this.skipWs();
    const start = this.pos;
    if (start >= this.src.length) return undefined;
    const first = this.src.charCodeAt(start);
    const isStart =
      (first >= 65 && first <= 90) ||
      (first >= 97 && first <= 122) ||
      first === 95;
    if (!isStart) return undefined;
    let end = start + 1;
    while (end < this.src.length) {
      const c = this.src.charCodeAt(end);
      const ok =
        (c >= 65 && c <= 90) ||
        (c >= 97 && c <= 122) ||
        (c >= 48 && c <= 57) ||
        c === 95 ||
        c === 46; /* '.' for stem.CONST */
      if (!ok) break;
      end++;
    }
    this.pos = end;
    return this.src.slice(start, end);
  }

  parseIntAdd(depth: number): bigint {
    const next = this.stepDepth(depth);
    let acc = this.parseIntMul(next);
    for (;;) {
      this.skipWs();
      if (this.src.startsWith("+", this.pos)) {
        this.pos++;
        const rhs = this.parseIntMul(next);
        acc = this.skipEval ? 0n : this.checkI64(acc + rhs, "+");
      } else if (this.src.startsWith("-", this.pos)) {
        this.pos++;
        const rhs = this.parseIntMul(next);
        acc = this.skipEval ? 0n : this.checkI64(acc - rhs, "-");
      } else {
        break;
      }
    }
    return acc;
  }

  private parseIntMul(depth: number): bigint {
    const next = this.stepDepth(depth);
    let acc = this.parseIntUnary(next);
    for (;;) {
      this.skipWs();
      if (this.src.startsWith("*", this.pos)) {
        this.pos++;
        const rhs = this.parseIntUnary(next);
        acc = this.skipEval ? 0n : this.checkI64(acc * rhs, "*");
      } else if (this.src.startsWith("/", this.pos)) {
        this.pos++;
        const rhs = this.parseIntUnary(next);
        if (!this.skipEval) {
          if (rhs === 0n) {
            throw new TemplateSyntaxError("division by zero");
          }
          acc = this.checkI64(acc / rhs, "/");
        }
      } else if (this.src.startsWith("%", this.pos)) {
        this.pos++;
        const rhs = this.parseIntUnary(next);
        if (!this.skipEval) {
          if (rhs === 0n) {
            throw new TemplateSyntaxError("division by zero");
          }
          acc = this.checkI64(acc % rhs, "%");
        }
      } else {
        break;
      }
    }
    return acc;
  }

  private parseIntUnary(depth: number): bigint {
    const next = this.stepDepth(depth);
    this.skipWs();
    if (this.src.startsWith("-", this.pos)) {
      this.pos++;
      this.skipWs();
      // Handle `i64::MIN` (`-9223372036854775808`) directly before checking bounds.
      const negNum = /^(?:0[xX][0-9a-fA-F_]+|[0-9][0-9_]*)/.exec(
        this.src.slice(this.pos),
      );
      if (negNum?.[0]) {
        const raw = negNum[0];
        if (raw.endsWith("_") || raw.includes("__")) {
          throw new TemplateSyntaxError(`invalid integer literal '-${raw}'`);
        }
        this.pos += raw.length;
        const clean = raw.replaceAll("_", "");
        const val = -BigInt(clean);
        return this.skipEval ? 0n : this.checkI64(val, `-${raw}`);
      }
      const inner = this.parseIntUnary(next);
      return this.skipEval ? 0n : this.checkI64(-inner, "-");
    }
    if (this.eat("(")) {
      const inner = this.parseIntAdd(next);
      if (!this.eat(")")) {
        throw new TemplateSyntaxError("unclosed '(' in constant expression");
      }
      return inner;
    }
    const numMatch = /^(?:0[xX][0-9a-fA-F_]+|[0-9][0-9_]*)/.exec(
      this.src.slice(this.pos),
    );
    if (numMatch?.[0]) {
      const raw = numMatch[0];
      const clean = raw.replaceAll("_", "");
      if (raw.endsWith("_") || raw.includes("__")) {
        throw new TemplateSyntaxError(`invalid integer literal '${raw}'`);
      }
      this.pos += raw.length;
      const val = BigInt(clean);
      return this.skipEval ? 0n : this.checkI64(val, raw);
    }
    const ident = this.resolveIdent();
    if (ident !== undefined) {
      const v = this.consts.get(ident);
      if (v === undefined) {
        throw new TemplateSyntaxError(`unknown constant '${ident}'`);
      }
      if (v.type !== TYPE_INT) {
        throw new TemplateSyntaxError(
          `constant '${ident}' has type '${v.type}', expected int`,
        );
      }
      return BigInt(Math.trunc(v.value));
    }
    throw new TemplateSyntaxError(
      `unexpected token '${this.src.slice(this.pos)}' in integer constant expression`,
    );
  }

  parseFloatAdd(depth: number): number {
    const next = this.stepDepth(depth);
    let acc = this.parseFloatMul(next);
    for (;;) {
      this.skipWs();
      if (this.src.startsWith("+", this.pos)) {
        this.pos++;
        const rhs = this.parseFloatMul(next);
        acc = this.skipEval ? 0 : this.checkFloat(acc + rhs, "+");
      } else if (this.src.startsWith("-", this.pos)) {
        this.pos++;
        const rhs = this.parseFloatMul(next);
        acc = this.skipEval ? 0 : this.checkFloat(acc - rhs, "-");
      } else {
        break;
      }
    }
    return acc;
  }

  private parseFloatMul(depth: number): number {
    const next = this.stepDepth(depth);
    let acc = this.parseFloatUnary(next);
    for (;;) {
      this.skipWs();
      if (this.src.startsWith("*", this.pos)) {
        this.pos++;
        const rhs = this.parseFloatUnary(next);
        acc = this.skipEval ? 0 : this.checkFloat(acc * rhs, "*");
      } else if (this.src.startsWith("/", this.pos)) {
        this.pos++;
        const rhs = this.parseFloatUnary(next);
        if (!this.skipEval) {
          if (rhs === 0) {
            throw new TemplateSyntaxError("division by zero");
          }
          acc = this.checkFloat(acc / rhs, "/");
        }
      } else if (this.src.startsWith("%", this.pos)) {
        throw new TemplateSyntaxError(
          "modulo '%' is only valid on integers, not floats",
        );
      } else {
        break;
      }
    }
    return acc;
  }

  private parseFloatUnary(depth: number): number {
    const next = this.stepDepth(depth);
    this.skipWs();
    if (this.src.startsWith("-", this.pos)) {
      this.pos++;
      const inner = this.parseFloatUnary(next);
      return this.skipEval ? 0 : this.checkFloat(-inner, "-");
    }
    if (this.eat("(")) {
      const inner = this.parseFloatAdd(next);
      if (!this.eat(")")) {
        throw new TemplateSyntaxError("unclosed '(' in constant expression");
      }
      return inner;
    }
    const numMatch = /^[0-9][0-9_]*(?:\.[0-9_]+)?(?:[eE][+-]?[0-9_]+)?/.exec(
      this.src.slice(this.pos),
    );
    if (numMatch?.[0]) {
      const raw = numMatch[0];
      const val = Number(raw.replaceAll("_", ""));
      if (!Number.isFinite(val)) {
        throw new TemplateSyntaxError(`invalid float literal '${raw}'`);
      }
      this.pos += raw.length;
      return val;
    }
    const ident = this.resolveIdent();
    if (ident !== undefined) {
      const v = this.consts.get(ident);
      if (v === undefined) {
        throw new TemplateSyntaxError(`unknown constant '${ident}'`);
      }
      if (v.type !== TYPE_FLOAT && v.type !== TYPE_INT) {
        throw new TemplateSyntaxError(
          `constant '${ident}' has type '${v.type}', expected float`,
        );
      }
      return v.value;
    }
    throw new TemplateSyntaxError(
      `unexpected token '${this.src.slice(this.pos)}' in float constant expression`,
    );
  }

  private checkFloat(v: number, op: string): number {
    if (!Number.isFinite(v)) {
      throw new TemplateSyntaxError(`non-finite float result in '${op}'`);
    }
    return v;
  }

  parseBoolOr(depth: number): boolean {
    const next = this.stepDepth(depth);
    let acc = this.parseBoolAnd(next);
    while (this.eat("||")) {
      if (acc) {
        const prev = this.skipEval;
        this.skipEval = true;
        try {
          this.parseBoolAnd(next);
        } finally {
          this.skipEval = prev;
        }
      } else {
        acc = this.parseBoolAnd(next);
      }
    }
    return acc;
  }

  private parseBoolAnd(depth: number): boolean {
    const next = this.stepDepth(depth);
    let acc = this.parseBoolNot(next);
    while (this.eat("&&")) {
      if (!acc) {
        const prev = this.skipEval;
        this.skipEval = true;
        try {
          this.parseBoolNot(next);
        } finally {
          this.skipEval = prev;
        }
        acc = false;
      } else {
        acc = this.parseBoolNot(next);
      }
    }
    return acc;
  }

  private parseBoolNot(depth: number): boolean {
    const next = this.stepDepth(depth);
    this.skipWs();
    if (
      this.src.startsWith("!", this.pos) &&
      !this.src.startsWith("!=", this.pos)
    ) {
      this.pos++;
      return !this.parseBoolNot(next);
    }
    return this.parseBoolAtom(next);
  }

  private takeCmpOp(): "==" | "!=" | "<=" | ">=" | "<" | ">" | undefined {
    this.skipWs();
    for (const op of ["==", "!=", "<=", ">=", "<", ">"] as const) {
      if (this.src.startsWith(op, this.pos)) {
        this.pos += op.length;
        return op;
      }
    }
    return undefined;
  }

  private parseBoolAtom(depth: number): boolean {
    const next = this.stepDepth(depth);
    this.skipWs();
    const saved = this.pos;
    if (this.src.startsWith("(", this.pos)) {
      this.pos++;
      try {
        const b = this.parseBoolOr(next);
        if (this.eat(")")) {
          const cmp = this.takeCmpOp();
          if (cmp !== undefined) {
            if (cmp !== "==" && cmp !== "!=") {
              throw new TemplateSyntaxError(
                "ordering operator is not valid on 'bool'",
              );
            }
            const rhs = this.parseBoolNot(next);
            return cmp === "==" ? b === rhs : b !== rhs;
          }
          return b;
        }
      } catch (probeErr) {
        this.pos = saved;
        // Fall through to numeric comparison like `(1 + 2) > 0`.
        try {
          return this.parseNumericCmp(next);
        } catch (numErr) {
          throw this.pos === saved ? probeErr : numErr;
        }
      }
      this.pos = saved;
    }

    const ident = this.resolveIdent();
    if (ident === LIT_TRUE || ident === LIT_FALSE) {
      const lhs = ident === LIT_TRUE;
      const cmp = this.takeCmpOp();
      if (cmp !== undefined) {
        if (cmp !== "==" && cmp !== "!=") {
          throw new TemplateSyntaxError(
            "ordering operator is not valid on 'bool'",
          );
        }
        const rhs = this.parseBoolNot(next);
        return cmp === "==" ? lhs === rhs : lhs !== rhs;
      }
      return lhs;
    }
    if (ident !== undefined) {
      const v = this.consts.get(ident);
      if (v?.type === TYPE_BOOL) {
        const cmp = this.takeCmpOp();
        if (cmp !== undefined) {
          if (cmp !== "==" && cmp !== "!=") {
            throw new TemplateSyntaxError(
              "ordering operator is not valid on 'bool'",
            );
          }
          const rhs = this.parseBoolNot(next);
          return cmp === "==" ? v.value === rhs : v.value !== rhs;
        }
        return v.value;
      }
    }
    this.pos = saved;
    return this.parseNumericCmp(next);
  }

  private looksFloatSide(slice: string): boolean {
    // Scope lookahead strictly to the current comparison atom (stop at depth-0 `&&`, `||`, `)`).
    let depth = 0;
    let end = slice.length;
    for (let i = 0; i < slice.length; i++) {
      const ch = slice[i];
      if (ch === "(") {
        depth++;
      } else if (ch === ")") {
        if (depth === 0) {
          end = i;
          break;
        }
        depth--;
      } else if (
        depth === 0 &&
        (slice.startsWith("&&", i) || slice.startsWith("||", i))
      ) {
        end = i;
        break;
      }
    }
    const scoped = slice.slice(0, end);
    if (/\d\.\d/.test(scoped)) return true;
    const idents = scoped.match(/[A-Za-z_][A-Za-z0-9_.]*/g) ?? [];
    for (const id of idents) {
      if (this.consts.get(id)?.type === TYPE_FLOAT) return true;
    }
    return false;
  }

  private parseNumericCmp(depth: number): boolean {
    const rest = this.src.slice(this.pos);
    const isFloat = this.looksFloatSide(rest);
    if (isFloat) {
      const lhs = this.parseFloatAdd(depth);
      const op = this.takeCmpOp();
      if (op === undefined) {
        throw new TemplateSyntaxError(
          "expected comparison operator in boolean constant expression",
        );
      }
      const rhs = this.parseFloatAdd(depth);
      return applyCmp(op, lhs, rhs);
    }
    const lhs = this.parseIntAdd(depth);
    const op = this.takeCmpOp();
    if (op === undefined) {
      throw new TemplateSyntaxError(
        "expected comparison operator in boolean constant expression",
      );
    }
    const rhs = this.parseIntAdd(depth);
    return applyCmp(op, lhs, rhs);
  }
}

function applyCmp<T extends number | bigint>(
  op: "==" | "!=" | "<=" | ">=" | "<" | ">",
  a: T,
  b: T,
): boolean {
  switch (op) {
    case "==":
      return a === b;
    case "!=":
      return a !== b;
    case "<=":
      return a <= b;
    case ">=":
      return a >= b;
    case "<":
      return a < b;
    case ">":
      return a > b;
  }
}
