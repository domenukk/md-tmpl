/**
 * Type-annotation parser: converts type strings into VarType trees.
 *
 * @module
 */

import { TemplateSyntaxError } from "../errors.js";
import {
  ANGLE_OPEN,
  BRACKET_CLOSE,
  BRACKET_OPEN,
  COMMA,
  EQUALS,
  ERR_COMPOUND_BRACKETS_PROHIBITED,
  PAREN_CLOSE,
  PAREN_OPEN,
  QUOTE_DOUBLE,
  QUOTE_SINGLE,
  TYPE_ALIAS,
  TYPE_BOOL,
  TYPE_ENUM,
  TYPE_FLOAT,
  TYPE_FLOAT_RANGE,
  TYPE_INT,
  TYPE_INT_ENUM,
  TYPE_INT_RANGE,
  TYPE_LIST,
  TYPE_OPTION,
  TYPE_SCALAR_LIST,
  TYPE_STR,
  TYPE_STRUCT,
  TYPE_TMPL,
  TYPE_TRUSTED,
  TYPE_UNSAFE_TRUST,
  ERR_UNSAFE_TRUST_DECLARATION,
  TYPE_UNTRUSTED,
} from "../consts.js";
import { type VarDecl, type VarType, type VariantDecl } from "./types.js";
import { stripStringLiteral } from "./paths.js";

/**
 * Strip a single leading `trusted` or `untrusted` modifier (`kw T` or `kw(T)`),
 * returning the inner type expression. Does not strip `kw("tag")` string-literal
 * arguments so invalid forms like `untrusted("doc") str` or `trusted("doc") str`
 * are rejected by the type parser.
 */
export function stripSingleTrustKeyword(
  s: string,
  kw: string,
): string | undefined {
  if (!s.startsWith(kw)) return undefined;
  const rest = s.slice(kw.length);
  const restTrimmed = rest.trim();
  if (rest.startsWith(" ") || rest.startsWith("\t")) {
    if (restTrimmed.length > 0) {
      return restTrimmed;
    }
  } else if (
    restTrimmed.startsWith(PAREN_OPEN) &&
    restTrimmed.endsWith(PAREN_CLOSE)
  ) {
    const inner = restTrimmed
      .slice(PAREN_OPEN.length, -PAREN_CLOSE.length)
      .trim();
    if (
      inner.length > 0 &&
      !inner.startsWith(QUOTE_DOUBLE) &&
      !inner.startsWith(QUOTE_SINGLE)
    ) {
      return inner;
    }
  }
  return undefined;
}

// ---------------------------------------------------------------------------
// Type parser
// ---------------------------------------------------------------------------

/** Parse a type annotation string into a VarType. */
export function startsWithCompoundType(s: string, keyword: string): boolean {
  if (!s.startsWith(keyword)) return false;
  const rest = s.slice(keyword.length).trimStart();
  if (rest.startsWith(ANGLE_OPEN) || rest.startsWith(BRACKET_OPEN)) {
    throw new TemplateSyntaxError(
      `compound type '${keyword}': ${ERR_COMPOUND_BRACKETS_PROHIBITED}`,
    );
  }
  return rest.startsWith(PAREN_OPEN);
}

/** Reserved type keywords that enum variant names cannot shadow. */
const RESERVED_TYPE_KEYWORDS: ReadonlySet<string> = new Set([
  TYPE_STR,
  TYPE_INT,
  TYPE_FLOAT,
  TYPE_BOOL,
  TYPE_LIST,
  TYPE_STRUCT,
  TYPE_ENUM,
  TYPE_OPTION,
  TYPE_TMPL,
]);

const VAR_TYPE_STR: VarType = { kind: TYPE_STR };
const VAR_TYPE_BOOL: VarType = { kind: TYPE_BOOL };
const VAR_TYPE_INT: VarType = { kind: TYPE_INT };
const VAR_TYPE_FLOAT: VarType = { kind: TYPE_FLOAT };

export function parseVarType(typeStr: string): VarType {
  let t = stripStringLiteral(typeStr);
  for (;;) {
    const innerUntrusted = stripSingleTrustKeyword(t, TYPE_UNTRUSTED);
    if (innerUntrusted !== undefined) {
      t = stripStringLiteral(innerUntrusted);
      continue;
    }
    const innerTrusted = stripSingleTrustKeyword(t, TYPE_TRUSTED);
    if (innerTrusted !== undefined) {
      t = stripStringLiteral(innerTrusted);
      continue;
    }
    if (stripSingleTrustKeyword(t, TYPE_UNSAFE_TRUST) !== undefined) {
      throw new TemplateSyntaxError(ERR_UNSAFE_TRUST_DECLARATION);
    }
    break;
  }

  if (t === TYPE_STR) return VAR_TYPE_STR;
  if (t === TYPE_BOOL) return VAR_TYPE_BOOL;
  if (t === TYPE_INT) return VAR_TYPE_INT;
  if (t === TYPE_FLOAT) return VAR_TYPE_FLOAT;

  if (t.startsWith(TYPE_INT)) {
    const afterInt = t.slice(TYPE_INT.length);
    const rest = afterInt.trimStart();
    if (
      afterInt.length > rest.length &&
      rest.startsWith(`${TYPE_ENUM}${PAREN_OPEN}`)
    ) {
      return parseIntEnumType(rest);
    }
    if (rest.startsWith(PAREN_OPEN) && rest.endsWith(PAREN_CLOSE)) {
      return parseIntRangeType(stripTypeBrackets(t, TYPE_INT));
    }
  }

  if (t.startsWith(TYPE_FLOAT)) {
    const rest = t.slice(TYPE_FLOAT.length).trimStart();
    if (rest.startsWith(PAREN_OPEN) && rest.endsWith(PAREN_CLOSE)) {
      return parseFloatRangeType(stripTypeBrackets(t, TYPE_FLOAT));
    }
  }

  if (startsWithCompoundType(t, TYPE_LIST)) {
    const inner = stripTypeBrackets(t, TYPE_LIST);
    if (inner === "") {
      throw new TemplateSyntaxError(
        "untyped list() is not allowed; must specify element type or fields (e.g., list(str) or list(name = str))",
      );
    }
    // Reject literal raw struct declarations inside list definitions (e.g. list(struct(name = str, count = int))).
    // Users should write named fields directly (e.g. list(name = str, count = int)) or reference a strong Type alias.
    const topItems = splitTopLevel(inner, COMMA);
    const hasTopLevelEquals = topItems.some((item) => {
      if (!item.includes(EQUALS)) return false;
      const itemTrimmed = item.trim();
      return (
        !startsWithCompoundType(itemTrimmed, TYPE_STRUCT) &&
        !startsWithCompoundType(itemTrimmed, TYPE_ENUM) &&
        !startsWithCompoundType(itemTrimmed, TYPE_LIST) &&
        !startsWithCompoundType(itemTrimmed, TYPE_TMPL)
      );
    });
    if (!hasTopLevelEquals) {
      if (topItems.length > 1) {
        throw new TemplateSyntaxError(
          "list with multiple fields must use named fields (e.g. list(name = str, count = int))",
        );
      }
      // Simple type list like list(str), list(int), list(enum(A, B)), list(MyStruct)
      const innerTrimmed = inner.trim();
      if (
        startsWithCompoundType(innerTrimmed, TYPE_STRUCT) ||
        innerTrimmed.startsWith(`${TYPE_STRUCT} `)
      ) {
        throw new TemplateSyntaxError(
          "list(struct(...)) is redundant; use named fields directly: list(name = str, count = int)",
        );
      }
      const elementType = parseVarType(innerTrimmed);
      if (elementType.kind === TYPE_STRUCT) {
        return { kind: TYPE_LIST, fields: elementType.fields };
      }
      return { kind: TYPE_SCALAR_LIST, elementType };
    }
    const fields = parseFieldListItems(topItems);
    return { kind: TYPE_LIST, fields };
  }

  if (startsWithCompoundType(t, TYPE_STRUCT)) {
    const inner = stripTypeBrackets(t, TYPE_STRUCT);
    if (inner === "") {
      throw new TemplateSyntaxError(
        "untyped struct() is not allowed; must specify fields (e.g., struct(name = str))",
      );
    }
    const fields = parseFieldList(inner);
    return { kind: TYPE_STRUCT, fields };
  }

  if (startsWithCompoundType(t, TYPE_OPTION)) {
    const inner = stripTypeBrackets(t, TYPE_OPTION);
    const innerType = parseVarType(inner);
    return { kind: TYPE_OPTION, innerType };
  }

  if (startsWithCompoundType(t, TYPE_ENUM)) {
    const inner = stripTypeBrackets(t, TYPE_ENUM);
    const variants = parseVariantList(inner);
    // Reject variant names that shadow builtin type keywords.
    for (const v of variants) {
      if (RESERVED_TYPE_KEYWORDS.has(v.name)) {
        throw new TemplateSyntaxError(
          `enum variant name '${v.name}' shadows a builtin type keyword`,
        );
      }
    }
    return { kind: TYPE_ENUM, variants };
  }

  if (startsWithCompoundType(t, TYPE_TMPL)) {
    const inner = stripTypeBrackets(t, TYPE_TMPL);
    const fields = inner === "" ? [] : parseFieldList(inner);
    return { kind: TYPE_TMPL, fields };
  }

  // Type alias reference
  return { kind: TYPE_ALIAS, name: t };
}

/** Extract content between parentheses: `list(...)` → `...`. */
export function stripTypeBrackets(s: string, keyword: string): string {
  const keywordIdx = s.indexOf(keyword);
  if (keywordIdx === -1) return "";
  let openIdx = -1;
  for (let i = keywordIdx + keyword.length; i < s.length; i++) {
    const code = s.charCodeAt(i);
    if (code === 40 /* '(' */) {
      openIdx = i;
      break;
    }
    if (code !== 32 /* ' ' */ && code !== 9 /* '\t' */) break;
  }
  if (openIdx === -1) return "";

  let depth = 1;
  let i = openIdx + 1;
  while (i < s.length && depth > 0) {
    const code = s.charCodeAt(i);
    if (code === 40 /* '(' */) depth++;
    else if (code === 41 /* ')' */) depth--;
    i++;
  }
  return s.slice(openIdx + 1, i - 1).trim();
}

function parseFieldListItems(items: readonly string[]): VarDecl[] {
  return items.map((item) => {
    const trimmed = stripStringLiteral(item);
    const eqIdx = trimmed.indexOf(EQUALS);
    if (eqIdx === -1) {
      throw new TemplateSyntaxError(
        `field must have form 'name = type': '${trimmed}'`,
      );
    }
    const name = stripStringLiteral(trimmed.slice(0, eqIdx).trim());
    const typeStr = trimmed.slice(eqIdx + 1).trim();
    return { name, varType: parseVarType(typeStr) };
  });
}

/** Parse a comma-separated field list: `name = str, score = int`. */
export function parseFieldList(inner: string): VarDecl[] {
  return parseFieldListItems(splitTopLevel(inner, COMMA));
}

/** Parse a comma-separated variant list: `Confirmed(evidence = str), Rejected`. */
export function parseVariantList(inner: string): VariantDecl[] {
  const items = splitTopLevel(inner, COMMA);
  return items.map((item) => {
    const trimmed = stripStringLiteral(item);
    const parenIdx = trimmed.indexOf("(");
    if (parenIdx === -1) {
      return { name: trimmed, fields: [] };
    }
    const name = stripStringLiteral(trimmed.slice(0, parenIdx).trim());
    const fieldsStr = trimmed.slice(parenIdx + 1, -1).trim();
    const fields = parseFieldList(fieldsStr);
    return { name, fields };
  });
}

/**
 * Split `s` on `delimiter` at bracket-depth 0, ignoring delimiters that appear
 * inside quoted string literals (`"..."` or `'...'`).
 *
 * Brackets, braces, parens, angle brackets, and the delimiter itself are treated
 * as literal characters while inside a string literal. This lets struct/list
 * default values contain quoted strings with embedded commas or brackets
 * (e.g. `{msg = "a, b", n = 1}`) without the field separator being misdetected.
 */
export function splitTopLevel(s: string, delimiter: string): string[] {
  if (!s.includes(delimiter)) {
    return s.trim().length > 0 ? [s] : [];
  }
  const result: string[] = [];
  const delimCode = delimiter.charCodeAt(0);
  let depth = 0;
  let start = 0;
  let inQuoteCode = 0;
  let escaped = false;

  for (let i = 0; i < s.length; i++) {
    const code = s.charCodeAt(i);
    if (inQuoteCode !== 0) {
      if (escaped) {
        escaped = false;
      } else if (code === 92 /* '\\' */) {
        escaped = true;
      } else if (code === inQuoteCode) {
        inQuoteCode = 0;
      }
    } else if (code === 34 /* '"' */ || code === 39 /* "'" */) {
      inQuoteCode = code;
    } else if (
      code === 60 /* '<' */ ||
      code === 40 /* '(' */ ||
      code === 123 /* '{' */ ||
      code === 91 /* '[' */
    ) {
      depth++;
    } else if (
      code === 62 /* '>' */ ||
      code === 41 /* ')' */ ||
      code === 125 /* '}' */ ||
      code === 93 /* ']' */
    ) {
      depth--;
    } else if (code === delimCode && depth === 0) {
      result.push(s.slice(start, i));
      start = i + 1;
    }
  }
  const tail = s.slice(start);
  if (tail.trim().length > 0) {
    result.push(tail);
  }
  return result;
}

/** Parse inline list like `[x = str, y = int]`. */
export function parseInlineList(s: string): string[] {
  const trimmed = s.trim();
  if (!trimmed.startsWith(BRACKET_OPEN) || !trimmed.endsWith(BRACKET_CLOSE)) {
    throw new TemplateSyntaxError(`expected inline list: ${s}`);
  }
  const inner = trimmed.slice(1, -1).trim();
  if (inner === "") return [];
  return splitTopLevel(inner, COMMA);
}

function splitRangeSpec(
  inner: string,
): { lo: string; hi: string; inclusiveMax: boolean } | undefined {
  const incIdx = inner.indexOf("..=");
  if (incIdx !== -1) {
    const lo = inner.slice(0, incIdx).trim();
    const hi = inner.slice(incIdx + 3).trim();
    return lo.length > 0 && hi.length > 0
      ? { lo, hi, inclusiveMax: true }
      : undefined;
  }
  const excIdx = inner.indexOf("..");
  if (excIdx !== -1) {
    const lo = inner.slice(0, excIdx).trim();
    const hi = inner.slice(excIdx + 2).trim();
    return lo.length > 0 && hi.length > 0
      ? { lo, hi, inclusiveMax: false }
      : undefined;
  }
  return undefined;
}

function parseIntLiteralStrict(raw: string): number | undefined {
  const trimmed = raw.trim();
  if (
    trimmed.length === 0 ||
    trimmed.startsWith("_") ||
    trimmed.endsWith("_") ||
    trimmed.includes("__")
  ) {
    return undefined;
  }
  const neg = trimmed.startsWith("-");
  const body = neg ? trimmed.slice(1) : trimmed;
  if (body.length === 0 || body.startsWith("_")) return undefined;
  const clean = body.replaceAll("_", "");
  if (/^0[xX][0-9a-fA-F]+$/.test(clean)) {
    const n = parseInt(clean.slice(2), 16);
    const signed = neg ? -n : n;
    return Number.isSafeInteger(signed) ? signed : undefined;
  }
  if (!/^[0-9]+$/.test(clean)) return undefined;
  const n = Number(neg ? `-${clean}` : clean);
  return Number.isSafeInteger(n) ? n : undefined;
}

function parseIntRangeType(inner: string): VarType {
  const spec = splitRangeSpec(inner);
  if (spec === undefined) {
    throw new TemplateSyntaxError(
      `invalid integer range 'int(${inner})': expected 'min..=max' or 'min..max'`,
    );
  }
  const min = parseIntLiteralStrict(spec.lo);
  const max = parseIntLiteralStrict(spec.hi);
  if (min === undefined || max === undefined) {
    throw new TemplateSyntaxError(`invalid integer bound in 'int(${inner})'`);
  }
  const valid = spec.inclusiveMax ? min <= max : min < max;
  if (!valid) {
    throw new TemplateSyntaxError(`empty integer range 'int(${inner})'`);
  }
  return { kind: TYPE_INT_RANGE, min, max, inclusiveMax: spec.inclusiveMax };
}

function parseFloatLiteralStrict(raw: string): number | undefined {
  const s = raw.trim();
  if (
    s.length === 0 ||
    s.startsWith("+") ||
    s.startsWith("_") ||
    s.endsWith("_") ||
    s.includes("__") ||
    /[xX]/.test(s)
  ) {
    return undefined;
  }
  if (
    !/^-?[0-9][0-9_]*(?:\.[0-9][0-9_]*)?(?:[eE][+-]?[0-9][0-9_]*)?$/.test(s)
  ) {
    return undefined;
  }
  for (let i = 0; i < s.length; i++) {
    if (s[i] === "_") {
      const prev = s.charCodeAt(i - 1);
      const next = s.charCodeAt(i + 1);
      if (prev < 48 || prev > 57 || next < 48 || next > 57) {
        return undefined;
      }
    }
  }
  const n = Number(s.replaceAll("_", ""));
  return Number.isFinite(n) ? n : undefined;
}

function parseFloatRangeType(inner: string): VarType {
  const spec = splitRangeSpec(inner);
  if (spec === undefined) {
    throw new TemplateSyntaxError(
      `invalid float range 'float(${inner})': expected 'min..=max' or 'min..max'`,
    );
  }
  const min = parseFloatLiteralStrict(spec.lo);
  const max = parseFloatLiteralStrict(spec.hi);
  if (min === undefined || max === undefined) {
    throw new TemplateSyntaxError("float range bounds must be finite");
  }
  const valid = spec.inclusiveMax ? min <= max : min < max;
  if (!valid) {
    throw new TemplateSyntaxError(`empty float range 'float(${inner})'`);
  }
  return {
    kind: TYPE_FLOAT_RANGE,
    min: min === 0 ? 0 : min,
    max: max === 0 ? 0 : max,
    inclusiveMax: spec.inclusiveMax,
  };
}

function parseIntEnumType(rest: string): VarType {
  if (!rest.endsWith(PAREN_CLOSE)) {
    throw new TemplateSyntaxError(`malformed int enum type: 'int ${rest}'`);
  }
  const inner = rest.slice(TYPE_ENUM.length + 1, -1).trim();
  if (inner.length === 0) {
    throw new TemplateSyntaxError("int enum must have at least one value");
  }
  const rawParts = inner.split(COMMA);
  const values: number[] = [];
  const seen = new Set<number>();
  for (const rawItem of rawParts) {
    const item = rawItem.trim();
    if (item.length === 0) {
      throw new TemplateSyntaxError(
        `empty entry in integer enum 'int ${rest}'`,
      );
    }
    const n = parseIntLiteralStrict(item);
    if (n === undefined) {
      throw new TemplateSyntaxError(
        `invalid integer literal '${item}' in int enum`,
      );
    }
    if (seen.has(n)) {
      throw new TemplateSyntaxError(
        `duplicate integer value '${String(n)}' in int enum`,
      );
    }
    seen.add(n);
    values.push(n);
  }
  return { kind: TYPE_INT_ENUM, values };
}
