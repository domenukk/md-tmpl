/**
 * AST-based referenced-parameter collection (for unused-param checks).
 *
 * @module
 */

import type { Node } from "../parser.js";
import { splitPipes } from "../evaluator.js";
import {
  BACKSLASH,
  EXPR_START,
  FN_UNSAFE_TRUST,
  PIPE,
  PATH_SEP,
  NODE_TEXT,
  NODE_EXPR,
  NODE_COMMENT,
  NODE_FOR,
  NODE_IF,
  NODE_MATCH,
  NODE_RAW,
  NODE_INCLUDE,
  NODE_TMPL,
  NODE_PANIC,
  NODE_ASSERT,
  normalizeVariablePath,
} from "../consts.js";

// ---------------------------------------------------------------------------
// AST-based referenced parameter collection
// ---------------------------------------------------------------------------

/** Built-in function names whose argument is extracted as the reference. */
const BUILTIN_FUNCTIONS = new Set([
  "idx",
  "len",
  "kind",
  "kinds",
  "has",
  "unsafe_trust",
]);

/**
 * Extract the root variable name from an expression string.
 * Handles `path.field`, `func(arg)`, `expr | filter`, and literals.
 * Returns undefined for literals, loop bindings, and unknown functions.
 */
function extractRootVariable(
  expr: string,
  loopBindings: ReadonlySet<string>,
): string | undefined {
  const trimmed = expr.trim();
  if (trimmed.length === 0) return undefined;

  // Handle pipe expressions first so `unsafe_trust(x) | trim` unwraps `x`
  const pipeIdx = trimmed.indexOf(PIPE);
  const beforePipe = (
    pipeIdx >= 0 ? trimmed.slice(0, pipeIdx) : trimmed
  ).trim();

  // Handle function calls: func(arg)
  const parenIdx = beforePipe.indexOf("(");
  if (parenIdx > 0 && beforePipe.endsWith(")")) {
    const funcName = beforePipe.slice(0, parenIdx).trim();
    if (BUILTIN_FUNCTIONS.has(funcName)) {
      const arg = stripPathPrefix(beforePipe.slice(parenIdx + 1, -1).trim());
      const dotIdx = arg.indexOf(PATH_SEP);
      const root = (dotIdx >= 0 ? arg.slice(0, dotIdx) : arg).trim();
      if (
        !loopBindings.has(root) &&
        !isLiteralToken(root) &&
        isValidIdentifier(root)
      ) {
        return root;
      }
      return undefined;
    }
  }

  const base = stripPathPrefix(beforePipe);
  const dotIdx = base.indexOf(PATH_SEP);
  const root = (dotIdx >= 0 ? base.slice(0, dotIdx) : base).trim();
  // isValidIdentifier rejects malformed roots (e.g. fragments containing
  // whitespace or operators), mirroring the Rust core exactly.
  if (
    root.length === 0 ||
    isLiteralToken(root) ||
    loopBindings.has(root) ||
    !isValidIdentifier(root)
  ) {
    return undefined;
  }
  return root;
}

/**
 * Strip any leading namespace prefix (`consts.`, `opts.`, `options.`,
 * `params.`) and normalize dotted whitespace, mirroring Rust core.
 */
function stripPathPrefix(token: string): string {
  return normalizeVariablePath(token);
}

/**
 * Returns true if `token` is a syntactically valid identifier
 * (`[A-Za-z_][A-Za-z0-9_-]*`). Mirrors the Rust core so both engines agree on
 * which tokens can name a variable, rejecting malformed roots that would
 * otherwise produce spurious "undeclared variable" errors.
 */
function isValidIdentifier(token: string): boolean {
  const len = token.length;
  if (len === 0) return false;
  const first = token.charCodeAt(0);
  const validStart =
    (first >= 65 && first <= 90) ||
    (first >= 97 && first <= 122) ||
    first === 95;
  if (!validStart) {
    return false;
  }
  for (let i = 1; i < len; i++) {
    const c = token.charCodeAt(i);
    const validCont =
      (c >= 65 && c <= 90) ||
      (c >= 97 && c <= 122) ||
      (c >= 48 && c <= 57) ||
      c === 95 ||
      c === 45;
    if (!validCont) {
      return false;
    }
  }
  return true;
}

/** Returns true if the token looks like a literal (string, number, bool). */
function isLiteralToken(token: string): boolean {
  if (token === "true" || token === "false") return true;
  const first = token.charCodeAt(0);
  if (
    (first === 34 /* '"' */ && token.endsWith('"')) ||
    (first === 39 /* "'" */ && token.endsWith("'"))
  ) {
    return true;
  }
  if ((first >= 48 && first <= 57) || first === 45 /* '-' */) {
    return /^-?\d+(\.\d+)?$/.test(token);
  }
  return false;
}

/**
 * Extract variable references from a condition string (used in {% if %} tags).
 * Handles &&, ||, !, comparisons, 'in' operator, and match-as-condition.
 */
function extractConditionVariables(
  condition: string,
  refs: Set<string>,
  loopBindings: ReadonlySet<string>,
): void {
  const trimmed = condition.trim();

  // Remove balanced outer parens
  if (trimmed.startsWith("(") && trimmed.endsWith(")")) {
    let depth = 0;
    let balanced = true;
    for (let i = 0; i < trimmed.length - 1; i++) {
      if (trimmed[i] === "(") depth++;
      else if (trimmed[i] === ")") depth--;
      if (depth === 0) {
        balanced = false;
        break;
      }
    }
    if (balanced) {
      extractConditionVariables(trimmed.slice(1, -1), refs, loopBindings);
      return;
    }
  }

  // Remove leading ! or `not ` (logical negation)
  if (trimmed.startsWith("!")) {
    extractConditionVariables(trimmed.slice(1), refs, loopBindings);
    return;
  }
  if (trimmed.startsWith("not ")) {
    extractConditionVariables(trimmed.slice(4), refs, loopBindings);
    return;
  }

  // Try to split on top-level && or ||
  for (const delim of [" && ", " || "]) {
    if (!trimmed.includes(delim)) continue;
    const parts = splitTopLevel(trimmed, delim);
    if (parts.length > 1) {
      for (const part of parts) {
        extractConditionVariables(part, refs, loopBindings);
      }
      return;
    }
  }

  // Handle match-as-condition: "match expr case Variant"
  if (trimmed.startsWith("match ")) {
    const caseIdx = trimmed.indexOf(" case ");
    if (caseIdx > 0) {
      const matchExpr = trimmed.slice(6, caseIdx).trim();
      const root = extractRootVariable(matchExpr, loopBindings);
      if (root) refs.add(root);
      return;
    }
  }

  // Handle comparisons: ==, !=, <=, >=, <, >, ' in ', ' not in '
  const cmp = findFirstTopLevelComparison(trimmed);
  if (cmp !== undefined) {
    const left = trimmed.slice(0, cmp.idx).trim();
    const right = trimmed.slice(cmp.idx + cmp.len).trim();
    extractOperandRefs(left, refs, loopBindings);
    extractOperandRefs(right, refs, loopBindings);
    return;
  }

  // Plain truthiness: extract the root variable of the operand only.
  // Mirrors the Rust core, which extracts path roots and never scans raw
  // identifiers — so struct field names (e.g. `item.active`) are never
  // mistaken for standalone variable references.
  extractOperandRefs(trimmed, refs, loopBindings);
}

/**
 * Extract variable refs from a condition operand.
 * Handles plain variables, function calls, and string interpolation.
 */
function unwrapUnsafeTrustCall(raw: string): string {
  let cur = raw.trim();
  while (cur.startsWith(FN_UNSAFE_TRUST) && cur.endsWith(")")) {
    const rest = cur.slice(FN_UNSAFE_TRUST.length).trimStart();
    if (!rest.startsWith("(")) {
      break;
    }
    cur = rest.slice(1, -1).trim();
  }
  return cur;
}

function extractOperandRefs(
  operand: string,
  refs: Set<string>,
  loopBindings: ReadonlySet<string>,
): void {
  // Split top-level arithmetic operands (`a + b`, `(a + b) * c`, `-x`) so all referenced vars count as used.
  const arithSplit = splitTopLevelArithRef(operand.trim());
  if (arithSplit !== undefined) {
    extractOperandRefs(arithSplit[0], refs, loopBindings);
    extractOperandRefs(arithSplit[1], refs, loopBindings);
    return;
  }
  const trimmedOp = operand.trim();
  if (trimmedOp.startsWith("(") && trimmedOp.endsWith(")")) {
    const inner = stripMatchingParensRef(trimmedOp);
    if (inner !== undefined) {
      extractOperandRefs(inner, refs, loopBindings);
      return;
    }
  }
  if (trimmedOp.startsWith("-") && !/^-\d+(?:\.\d+)?$/.test(trimmedOp)) {
    extractOperandRefs(trimmedOp.slice(1).trim(), refs, loopBindings);
    return;
  }
  // If the base (before any trailing filters and inside any `unsafe_trust(...)`
  // wrapper) is a string literal with interpolation, extract {{ expr }} refs.
  const baseOperand = unwrapUnsafeTrustCall(
    (splitPipes(operand)[0] ?? "").trim(),
  );
  if (
    (baseOperand.startsWith('"') && baseOperand.endsWith('"')) ||
    (baseOperand.startsWith("'") && baseOperand.endsWith("'"))
  ) {
    extractInterpolationRefs(baseOperand.slice(1, -1), refs, loopBindings);
    return;
  }
  // Otherwise extract the root variable. If none is found, there is no
  // reference to record (mirrors the Rust core — no raw identifier scan).
  const root = extractRootVariable(operand, loopBindings);
  if (root) {
    refs.add(root);
  }
}

function stripMatchingParensRef(s: string): string | undefined {
  if (!s.startsWith("(") || !s.endsWith(")")) return undefined;
  let depth = 0;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "'" || ch === '"') {
      const q = ch;
      i++;
      while (i < s.length && s[i] !== q) {
        if (s[i] === BACKSLASH && i + 1 < s.length) i += 2;
        else i++;
      }
      continue;
    }
    if (ch === "(") depth++;
    else if (ch === ")") {
      depth--;
      if (depth === 0) return i === s.length - 1 ? s.slice(1, i) : undefined;
    }
  }
  return undefined;
}

function splitTopLevelArithRef(s: string): [string, string] | undefined {
  let depth = 0;
  let addIdx = -1;
  let mulIdx = -1;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "'" || ch === '"') {
      const q = ch;
      i++;
      while (i < s.length && s[i] !== q) {
        if (s[i] === BACKSLASH && i + 1 < s.length) i += 2;
        else i++;
      }
      continue;
    }
    if (ch === "(") depth++;
    else if (ch === ")") depth = Math.max(0, depth - 1);
    else if (depth === 0) {
      if (ch === "+" && i > 0) {
        addIdx = i;
      } else if (
        ch === "-" &&
        i > 0 &&
        (s[i - 1] === " " || s[i - 1] === "\t" || s[i - 1] === ")")
      ) {
        // Only treat `-` as binary subtraction when the previous non-space char
        // is an operand end (not another arithmetic operator or `(`).
        let prev = i - 1;
        while (prev >= 0 && (s[prev] === " " || s[prev] === "\t")) prev--;
        const pc = prev >= 0 ? s[prev] : undefined;
        if (
          pc !== undefined &&
          pc !== "+" &&
          pc !== "-" &&
          pc !== "*" &&
          pc !== "/" &&
          pc !== "%" &&
          pc !== "("
        ) {
          addIdx = i;
        }
      } else if (ch === "*" || ch === "/" || ch === "%") {
        mulIdx = i;
      }
    }
  }
  const idx = addIdx !== -1 ? addIdx : mulIdx;
  if (idx === -1) return undefined;
  const lhs = s.slice(0, idx).trim();
  const rhs = s.slice(idx + 1).trim();
  if (lhs.length === 0 || rhs.length === 0) return undefined;
  return [lhs, rhs];
}

/** Extract variable references from {{ expr }} interpolations inside a string. */
export function extractInterpolationRefs(
  s: string,
  refs: Set<string>,
  loopBindings: ReadonlySet<string>,
): void {
  let remaining = s;
  while (remaining.includes(EXPR_START)) {
    const startIdx = remaining.indexOf(EXPR_START);
    remaining = remaining.slice(startIdx + EXPR_START.length);
    const endIdx = remaining.indexOf("}}");
    if (endIdx >= 0) {
      const expr = remaining.slice(0, endIdx).trim();
      const root = extractRootVariable(expr, loopBindings);
      if (root) refs.add(root);
      remaining = remaining.slice(endIdx + 2);
    } else {
      break;
    }
  }
}

/** Split a string at top-level occurrences of a delimiter (not inside parens
 * or string literals). */
function splitTopLevel(s: string, delim: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "(") depth++;
    else if (ch === ")") depth--;
    else if (ch === "'" || ch === '"') {
      // Skip string literals; a backslash escapes the next char so an escaped
      // quote does not close the literal (mirrors the Rust analysis parser).
      const quote = ch;
      i++;
      while (i < s.length && s[i] !== quote) {
        if (s[i] === BACKSLASH && i + 1 < s.length) i += 2;
        else i++;
      }
    } else if (
      depth === 0 &&
      i + delim.length <= s.length &&
      s.slice(i, i + delim.length) === delim
    ) {
      parts.push(s.slice(start, i).trim());
      i += delim.length - 1;
      start = i + 1;
    }
  }
  const last = s.slice(start).trim();
  if (last.length > 0) parts.push(last);
  return parts;
}

/** Find the first top-level comparison operator in `s` in a single pass. */
function findFirstTopLevelComparison(
  s: string,
): { idx: number; len: number } | undefined {
  let depth = 0;
  let ltGtIdx = -1;
  let inIdx = -1;
  let notInIdx = -1;
  const len = s.length;
  for (let i = 0; i < len; i++) {
    const code = s.charCodeAt(i);
    if (code === 40 /* '(' */) depth++;
    else if (code === 41 /* ')' */) depth--;
    else if (code === 39 /* "'" */ || code === 34 /* '"' */) {
      i++;
      while (i < len && s.charCodeAt(i) !== code) {
        if (s.charCodeAt(i) === 92 /* '\\' */ && i + 1 < len) i += 2;
        else i++;
      }
    } else if (depth === 0) {
      const next = s.charCodeAt(i + 1);
      if (
        (code === 61 || code === 33 || code === 60 || code === 62) &&
        next === 61
      ) {
        return { idx: i, len: 2 };
      }
      if ((code === 60 || code === 62) && ltGtIdx === -1) {
        ltGtIdx = i;
      } else if (code === 32 /* ' ' */) {
        if (inIdx === -1 && s.startsWith(" in ", i)) {
          inIdx = i;
        } else if (notInIdx === -1 && s.startsWith(" not in ", i)) {
          notInIdx = i;
        }
      }
    }
  }
  if (ltGtIdx !== -1) return { idx: ltGtIdx, len: 1 };
  if (inIdx !== -1) return { idx: inIdx, len: 4 };
  if (notInIdx !== -1) return { idx: notInIdx, len: 8 };
  return undefined;
}

/**
 * Collect all root parameter names referenced in parsed AST nodes.
 *
 * Mirrors Rust's `collect_referenced_params`:
 * - Walks expressions, conditions, match targets, includes
 * - Excludes text and raw nodes (plain text does NOT count as a reference)
 * - Tracks for-loop bindings to exclude shadowed names
 */
export function collectReferencedParams(nodes: readonly Node[]): Set<string> {
  const refs = new Set<string>();
  const loopBindings = new Set<string>();
  collectRefsInner(nodes, refs, loopBindings);
  return refs;
}

export function collectRefsAndForBindings(
  nodes: readonly Node[],
): [Set<string>, Set<string>] {
  const refs = new Set<string>();
  const loopBindings = new Set<string>();
  const forBindings = new Set<string>();
  collectRefsInner(nodes, refs, loopBindings, forBindings);
  return [refs, forBindings];
}

function collectRefsInner(
  nodes: readonly Node[],
  refs: Set<string>,
  loopBindings: Set<string>,
  forBindings?: Set<string>,
): void {
  for (const node of nodes) {
    switch (node.kind) {
      case NODE_TEXT:
      case NODE_RAW:
      case NODE_COMMENT:
        // Plain text, raw blocks, and comments do NOT count as variable refs.
        break;

      case NODE_EXPR: {
        const root = extractRootVariable(node.expr, loopBindings);
        if (root) refs.add(root);
        break;
      }

      case NODE_FOR: {
        // Collect refs from the list expression
        const iterRoot = extractRootVariable(node.iterExpr, loopBindings);
        if (iterRoot) refs.add(iterRoot);
        forBindings?.add(node.binding);
        // The binding and `loop` are local — track them to exclude from refs
        loopBindings.add(node.binding);
        const hadLoop = loopBindings.has("loop");
        loopBindings.add("loop");
        collectRefsInner(node.body, refs, loopBindings, forBindings);
        if (!hadLoop) {
          loopBindings.delete("loop");
        }
        loopBindings.delete(node.binding);
        // else_body runs when the list is empty — binding NOT in scope
        if (node.elseBody) {
          collectRefsInner(node.elseBody, refs, loopBindings, forBindings);
        }
        break;
      }

      case NODE_IF:
        for (const branch of node.branches) {
          extractConditionVariables(branch.condition, refs, loopBindings);
          collectRefsInner(branch.body, refs, loopBindings, forBindings);
        }
        if (node.elseBody) {
          collectRefsInner(node.elseBody, refs, loopBindings, forBindings);
        }
        break;

      case NODE_MATCH: {
        const matchRoot = extractRootVariable(node.expr, loopBindings);
        if (matchRoot) refs.add(matchRoot);
        for (const arm of node.arms) {
          // Scan quoted case labels for {{ expr }} interpolation refs, and
          // dotted unquoted case labels (`cfg.expected`) for root variable refs.
          for (const variant of arm.variants) {
            if (
              (variant.startsWith('"') && variant.endsWith('"')) ||
              (variant.startsWith("'") && variant.endsWith("'"))
            ) {
              extractInterpolationRefs(
                variant.slice(1, -1),
                refs,
                loopBindings,
              );
            } else if (variant.includes(PATH_SEP)) {
              const dottedRoot = extractRootVariable(variant, loopBindings);
              if (dottedRoot) refs.add(dottedRoot);
            }
          }
          if (arm.guard) {
            extractConditionVariables(arm.guard, refs, loopBindings);
          }
          collectRefsInner(arm.body, refs, loopBindings, forBindings);
        }
        if (node.elseArm) {
          collectRefsInner(node.elseArm, refs, loopBindings, forBindings);
        }
        if (node.inlineGuard) {
          const igVariant = node.inlineGuard.variant;
          if (
            (igVariant.startsWith('"') && igVariant.endsWith('"')) ||
            (igVariant.startsWith("'") && igVariant.endsWith("'"))
          ) {
            extractInterpolationRefs(
              igVariant.slice(1, -1),
              refs,
              loopBindings,
            );
          } else if (igVariant.includes(PATH_SEP)) {
            const dottedRoot = extractRootVariable(igVariant, loopBindings);
            if (dottedRoot) refs.add(dottedRoot);
          }
          collectRefsInner(
            node.inlineGuard.body,
            refs,
            loopBindings,
            forBindings,
          );
        }
        break;
      }

      case NODE_INCLUDE:
        if (node.forBinding) {
          forBindings?.add(node.forBinding);
        }
        // Include with-mappings reference variables. A quoted value is a
        // string literal that may embed {{ expr }} interpolation (mirrors the
        // renderer); collect those refs the same way. An unquoted value is a
        // plain expression (path/function/filter).
        for (const [, valExpr] of node.withMappings) {
          const baseExpr = unwrapUnsafeTrustCall(
            (splitPipes(valExpr)[0] ?? "").trim(),
          );
          if (
            (baseExpr.startsWith('"') && baseExpr.endsWith('"')) ||
            (baseExpr.startsWith("'") && baseExpr.endsWith("'"))
          ) {
            extractInterpolationRefs(baseExpr.slice(1, -1), refs, loopBindings);
          } else {
            const root = extractRootVariable(valExpr, loopBindings);
            if (root) refs.add(root);
          }
        }
        // Include for-binding iteration expression
        if (node.forExpr) {
          const root = extractRootVariable(node.forExpr, loopBindings);
          if (root) refs.add(root);
        }
        // Dynamic include paths with {{ expr }}
        if (node.path?.includes(EXPR_START)) {
          let remaining = node.path;
          while (remaining.includes(EXPR_START)) {
            const startIdx = remaining.indexOf(EXPR_START);
            remaining = remaining.slice(startIdx + EXPR_START.length);
            const endIdx = remaining.indexOf("}}");
            if (endIdx >= 0) {
              const innerExpr = remaining.slice(0, endIdx);
              const root = extractRootVariable(innerExpr, loopBindings);
              if (root) refs.add(root);
              remaining = remaining.slice(endIdx + 2);
            } else {
              break;
            }
          }
        }
        // Static include name that isn't a file path → might be a variable
        if (
          node.name &&
          !node.path &&
          !node.name.endsWith(".tmpl.md") &&
          !node.name.endsWith(".md")
        ) {
          const root = extractRootVariable(node.name, loopBindings);
          if (root) refs.add(root);
        }
        break;

      case NODE_TMPL:
        // Inline template definitions don't reference parent params
        break;

      case NODE_PANIC:
        collectRefsInner(node.body, refs, loopBindings, forBindings);
        break;

      case NODE_ASSERT:
        extractConditionVariables(node.condition, refs, loopBindings);
        collectRefsInner(node.body, refs, loopBindings, forBindings);
        break;
    }
  }
}

/** Collect all for-loop binding names from parsed nodes (recursive). */
export function collectForBindings(nodes: readonly Node[]): Set<string> {
  const bindings = new Set<string>();
  collectForBindingsInto(nodes, bindings);
  return bindings;
}

function collectForBindingsInto(
  nodes: readonly Node[],
  bindings: Set<string>,
): void {
  for (const node of nodes) {
    if (node.kind === "for") {
      bindings.add(node.binding);
      collectForBindingsInto(node.body, bindings);
      if (node.elseBody) {
        collectForBindingsInto(node.elseBody, bindings);
      }
    } else if (node.kind === "if") {
      for (const branch of node.branches) {
        collectForBindingsInto(branch.body, bindings);
      }
      if (node.elseBody) {
        collectForBindingsInto(node.elseBody, bindings);
      }
    } else if (node.kind === "match") {
      for (const arm of node.arms) {
        collectForBindingsInto(arm.body, bindings);
      }
      if (node.elseArm) {
        collectForBindingsInto(node.elseArm, bindings);
      }
      if (node.inlineGuard) {
        collectForBindingsInto(node.inlineGuard.body, bindings);
      }
    } else if (node.kind === "include" && node.forBinding) {
      bindings.add(node.forBinding);
    }
  }
}

/**
 * Collect all unquoted case labels from match nodes in the AST.
 *
 * Used by the unused-param checker: if a declared param name appears as an
 * unquoted case label, the runtime reads that param's value for comparison,
 * so it counts as "used". The collector cannot do this directly because it
 * doesn't have access to the declared param set (and would confuse enum
 * variant names like "Active" with param names).
 */
export function collectUnquotedCaseLabels(nodes: readonly Node[]): Set<string> {
  const labels = new Set<string>();
  collectLabelsInner(nodes, labels);
  return labels;
}

function addUnquotedLabel(variant: string, labels: Set<string>): void {
  const isDoubleQuoted = variant.startsWith('"') && variant.endsWith('"');
  const isSingleQuoted = variant.startsWith("'") && variant.endsWith("'");
  if (!isDoubleQuoted && !isSingleQuoted) {
    labels.add(variant);
    const root = extractRootVariable(variant, new Set());
    if (root) labels.add(root);
  }
}

function collectLabelsInner(nodes: readonly Node[], labels: Set<string>): void {
  for (const node of nodes) {
    if (node.kind === NODE_MATCH) {
      for (const arm of node.arms) {
        for (const variant of arm.variants) {
          addUnquotedLabel(variant, labels);
        }
        collectLabelsInner(arm.body, labels);
      }
      if (node.elseArm) {
        collectLabelsInner(node.elseArm, labels);
      }
      if (node.inlineGuard) {
        addUnquotedLabel(node.inlineGuard.variant, labels);
        collectLabelsInner(node.inlineGuard.body, labels);
      }
    } else if ("body" in node && Array.isArray(node.body)) {
      collectLabelsInner(node.body, labels);
    }
    if ("branches" in node && Array.isArray(node.branches)) {
      for (const branch of node.branches as { body: Node[] }[]) {
        collectLabelsInner(branch.body, labels);
      }
    }
    if ("elseBody" in node && Array.isArray(node.elseBody)) {
      collectLabelsInner(node.elseBody, labels);
    }
  }
}
