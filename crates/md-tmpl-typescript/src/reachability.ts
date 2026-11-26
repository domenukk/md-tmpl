/**
 * Compile-time finite-domain unreachable-branch static analysis.
 *
 * Exact TypeScript mirror of Rust `compiled/reachability.rs` +
 * `tmpl_core::reachability::search_finite_product`.
 *
 * @module
 */

import type { Node } from "./ast.js";
import { TemplateSyntaxError } from "./errors.js";
import type { Frontmatter, VarType } from "./frontmatter.js";
import { Scope } from "./scope.js";
import { evaluateCondition, getVariantName } from "./evaluator.js";
import { bool, int, NONE, str, type Value } from "./value.js";
import {
  MATCH_DEFAULT,
  NODE_ASSERT,
  NODE_FOR,
  NODE_IF,
  NODE_MATCH,
  OPTION_NONE,
  OPTION_SOME,
  TYPE_ALIAS,
  TYPE_BOOL,
  TYPE_ENUM,
  TYPE_INT_ENUM,
  TYPE_INT_RANGE,
  TYPE_OPTION,
} from "./consts.js";
import { TokKind, tokenizeCondition } from "./condition_tokenizer.js";

const MAX_RANGE_ENUMERATION = 64;
const MAX_FINITE_PRODUCT_STATES = 4096;

type DomainVal =
  | { readonly kind: "bool"; readonly value: boolean }
  | { readonly kind: "int"; readonly value: number }
  | { readonly kind: "enum"; readonly tag: string }
  | { readonly kind: "opt_absent" }
  | { readonly kind: "opt_present" }
  | { readonly kind: "opt_some"; readonly inner: DomainVal };

type Pred =
  | { readonly kind: "cond"; readonly cond: string }
  | { readonly kind: "not"; readonly inner: Pred }
  | { readonly kind: "and"; readonly a: Pred; readonly b: Pred }
  | {
      readonly kind: "match_arm";
      readonly expr: string;
      readonly variants: readonly string[];
      readonly isOption: boolean;
    };

interface ReachCtx {
  readonly paramDomains: ReadonlyMap<string, readonly DomainVal[]>;
  readonly paramNames: ReadonlySet<string>;
  readonly envNames: ReadonlySet<string>;
  readonly constVals: ReadonlyMap<string, Value>;
}

function resolveTypeAlias(
  vt: VarType,
  aliases: ReadonlyMap<string, VarType>,
): VarType {
  let cur = vt;
  while (cur.kind === TYPE_ALIAS) {
    const next = aliases.get(cur.name);
    if (!next) break;
    cur = next;
  }
  return cur;
}

function finiteDomainForType(
  vt: VarType,
  aliases: ReadonlyMap<string, VarType>,
): DomainVal[] | undefined {
  const resolved = resolveTypeAlias(vt, aliases);
  switch (resolved.kind) {
    case TYPE_BOOL:
      return [
        { kind: "bool", value: false },
        { kind: "bool", value: true },
      ];
    case TYPE_INT_ENUM:
      return resolved.values.length > 0
        ? resolved.values.map((v) => ({ kind: "int", value: v }))
        : undefined;
    case TYPE_INT_RANGE: {
      const end = resolved.inclusiveMax ? resolved.max : resolved.max - 1;
      const span = end - resolved.min + 1;
      if (span <= 0 || span > MAX_RANGE_ENUMERATION) return undefined;
      const out: DomainVal[] = [];
      for (let v = resolved.min; v <= end; v++) {
        out.push({ kind: "int", value: v });
      }
      return out;
    }
    case TYPE_ENUM:
      if (resolved.isOption) {
        return [{ kind: "opt_absent" }, { kind: "opt_present" }];
      }
      return resolved.variants.length > 0
        ? resolved.variants.map((v) => ({ kind: "enum", tag: v.name }))
        : undefined;
    case TYPE_OPTION: {
      const out: DomainVal[] = [{ kind: "opt_absent" }];
      const innerDom = finiteDomainForType(resolved.innerType, aliases);
      if (innerDom !== undefined && innerDom.length < MAX_RANGE_ENUMERATION) {
        for (const v of innerDom) {
          out.push({ kind: "opt_some", inner: v });
        }
      } else {
        out.push({ kind: "opt_present" });
      }
      return out;
    }
    default:
      return undefined;
  }
}

/** Check `nodes` for provably unreachable branches over finite parameter domains. */
export function checkReachability(
  nodes: readonly Node[],
  fm: Frontmatter,
): void {
  const paramDomains = new Map<string, readonly DomainVal[]>();
  const paramNames = new Set<string>();
  for (const decl of fm.params) {
    paramNames.add(decl.name);
    const dom = finiteDomainForType(decl.varType, fm.typeAliases);
    if (dom !== undefined) {
      paramDomains.set(decl.name, dom);
    }
  }
  if (paramDomains.size === 0) return;

  const envNames = new Set(fm.env.map((d) => d.name));
  const constVals = new Map<string, Value>();
  for (const d of fm.consts) {
    if (d.defaultValue !== undefined) {
      constVals.set(d.name, d.defaultValue);
    }
  }
  const ctx: ReachCtx = { paramDomains, paramNames, envNames, constVals };
  walkNodes(ctx, nodes, [], new Set(), new Set());
}

function extractNarrowedHas(condition: string): string[] {
  let s = condition.trim();
  while (s.startsWith("(") && s.endsWith(")")) {
    let depth = 0;
    let wraps = true;
    for (let i = 0; i < s.length - 1; i++) {
      if (s[i] === "(") depth++;
      else if (s[i] === ")") {
        depth--;
        if (depth === 0) {
          wraps = false;
          break;
        }
      }
    }
    if (!wraps) break;
    s = s.slice(1, -1).trim();
  }
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "(") depth++;
    else if (ch === ")") depth = Math.max(0, depth - 1);
    else if (depth === 0) {
      if (s.startsWith("||", i)) return [];
      if (s.startsWith("&&", i)) {
        parts.push(s.slice(start, i).trim());
        start = i + 2;
        i++;
      }
    }
  }
  parts.push(s.slice(start).trim());
  const out: string[] = [];
  for (const part of parts) {
    if (part.startsWith("has(") && part.endsWith(")")) {
      const inner = part.slice(4, -1).trim();
      if (inner.length > 0 && !inner.includes(" ")) out.push(inner);
    }
  }
  return out;
}

function walkNodes(
  ctx: ReachCtx,
  nodes: readonly Node[],
  pathPreds: Pred[],
  shadowed: Set<string>,
  narrowedOpts: ReadonlySet<string>,
): void {
  const savedLen = pathPreds.length;
  let activeNarrowed = narrowedOpts;
  for (const node of nodes) {
    switch (node.kind) {
      case NODE_IF: {
        const baseLen = pathPreds.length;
        for (let i = 0; i < node.branches.length; i++) {
          const br = node.branches[i];
          if (!br) continue;
          pathPreds.push({ kind: "cond", cond: br.condition });
          if (!isConjunctionSat(ctx, pathPreds, shadowed, activeNarrowed)) {
            const label = i === 0 ? "if" : "elif";
            pathPreds.length = baseLen;
            throw new TemplateSyntaxError(
              `unreachable branch: '${label}' branch #${String(i + 1)} can never be reached`,
            );
          }
          const brHas = extractNarrowedHas(br.condition);
          const brNarrowed =
            brHas.length > 0
              ? new Set([...activeNarrowed, ...brHas])
              : activeNarrowed;
          walkNodes(ctx, br.body, pathPreds, shadowed, brNarrowed);
          pathPreds.pop();
          pathPreds.push({
            kind: "not",
            inner: { kind: "cond", cond: br.condition },
          });
        }
        if (node.elseBody && node.elseBody.length > 0) {
          if (!isConjunctionSat(ctx, pathPreds, shadowed, activeNarrowed)) {
            pathPreds.length = baseLen;
            throw new TemplateSyntaxError(
              "unreachable branch: 'else' branch can never be reached because prior branches cover all valid values",
            );
          }
          walkNodes(ctx, node.elseBody, pathPreds, shadowed, activeNarrowed);
        }
        pathPreds.length = baseLen;
        break;
      }
      case NODE_MATCH: {
        const baseLen = pathPreds.length;
        const isOpt = node.arms.some((a) =>
          a.variants.some((v) => v === OPTION_SOME || v === OPTION_NONE),
        );
        for (const arm of node.arms) {
          const armMatch: Pred = {
            kind: "match_arm",
            expr: node.expr.trim(),
            variants: arm.variants,
            isOption: isOpt,
          };
          const armPred: Pred =
            arm.guard !== undefined
              ? {
                  kind: "and",
                  a: armMatch,
                  b: { kind: "cond", cond: arm.guard },
                }
              : armMatch;
          pathPreds.push(armPred);
          if (!isConjunctionSat(ctx, pathPreds, shadowed, activeNarrowed)) {
            pathPreds.length = baseLen;
            throw new TemplateSyntaxError(
              `unreachable branch: match case '${arm.variants.join(" | ")}' on '${node.expr.trim()}' can never be reached`,
            );
          }
          const armNarrowed =
            arm.variants.length === 1 && arm.variants[0] === OPTION_SOME
              ? new Set([...activeNarrowed, node.expr.trim()])
              : activeNarrowed;
          walkNodes(ctx, arm.body, pathPreds, shadowed, armNarrowed);
          pathPreds.pop();
          pathPreds.push({ kind: "not", inner: armPred });
        }
        pathPreds.length = baseLen;
        break;
      }
      case NODE_ASSERT: {
        pathPreds.push({ kind: "cond", cond: node.condition });
        if (!isConjunctionSat(ctx, pathPreds, shadowed, activeNarrowed)) {
          pathPreds.length = savedLen;
          throw new TemplateSyntaxError(
            `unreachable branch: assertion '${node.condition}' can never be satisfied`,
          );
        }
        const assertHas = extractNarrowedHas(node.condition);
        if (assertHas.length > 0) {
          activeNarrowed = new Set([...activeNarrowed, ...assertHas]);
        }
        break;
      }
      case NODE_FOR: {
        const added = !shadowed.has(node.binding);
        shadowed.add(node.binding);
        walkNodes(ctx, node.body, pathPreds, shadowed, activeNarrowed);
        if (added) shadowed.delete(node.binding);
        if (node.elseBody) {
          walkNodes(ctx, node.elseBody, pathPreds, shadowed, activeNarrowed);
        }
        break;
      }
      default:
        break;
    }
  }
  pathPreds.length = savedLen;
}

function collectPredVars(
  ctx: ReachCtx,
  pred: Pred,
  shadowed: ReadonlySet<string>,
  vars: string[],
  seen: Set<string>,
  state: { sawParam: boolean },
): boolean {
  switch (pred.kind) {
    case "not":
      return collectPredVars(ctx, pred.inner, shadowed, vars, seen, state);
    case "and":
      return (
        collectPredVars(ctx, pred.a, shadowed, vars, seen, state) &&
        collectPredVars(ctx, pred.b, shadowed, vars, seen, state)
      );
    case "match_arm": {
      for (const v of pred.variants) {
        if (v !== MATCH_DEFAULT && v.includes("{{")) return false;
      }
      return registerVar(ctx, pred.expr, true, shadowed, vars, seen, state);
    }
    case "cond": {
      let tokens;
      try {
        tokens = tokenizeCondition(pred.cond);
      } catch (err) {
        if (err instanceof Error) return false;
        return false;
      }
      for (let i = 0; i < tokens.length; i++) {
        const tok = tokens[i];
        if (!tok) continue;
        if (tok.kind === TokKind.In) return false;
        if (tok.kind === TokKind.StrLit && tok.value.includes("{{")) {
          return false;
        }
        if (tok.kind === TokKind.Ident) {
          if (tok.value.includes("|")) return false;
          // Builtin function calls
          const fnMatch = /^([a-zA-Z_]\w*)\(([^()]+)\)$/.exec(tok.value);
          if (fnMatch?.[1] && fnMatch[2]) {
            const fn = fnMatch[1];
            const arg = fnMatch[2].trim();
            if (fn === "has" || fn === "kind") {
              if (!registerVar(ctx, arg, true, shadowed, vars, seen, state)) {
                return false;
              }
              continue;
            }
            return false;
          }
          // Skip variant labels right after `case` / `|` in `match x case A | B`
          const prev = tokens[i - 1]?.kind;
          if (prev === TokKind.Case || prev === TokKind.Pipe) continue;
          const isMatchTarget = prev === TokKind.Match;
          if (
            !registerVar(
              ctx,
              tok.value,
              isMatchTarget,
              shadowed,
              vars,
              seen,
              state,
            )
          ) {
            return false;
          }
        }
      }
      return true;
    }
  }
}

function registerVar(
  ctx: ReachCtx,
  name: string,
  tagOrPresenceOnly: boolean,
  shadowed: ReadonlySet<string>,
  vars: string[],
  seen: Set<string>,
  state: { sawParam: boolean },
): boolean {
  if (name.includes(".")) return false;
  if (shadowed.has(name) || ctx.envNames.has(name)) return false;
  if (ctx.constVals.has(name)) return true;
  if (!ctx.paramNames.has(name)) return false;
  const dom = ctx.paramDomains.get(name);
  if (!dom) return false;
  if (!tagOrPresenceOnly && dom.some((v) => v.kind === "opt_present")) {
    return false;
  }
  state.sawParam = true;
  if (!seen.has(name)) {
    seen.add(name);
    vars.push(name);
  }
  return true;
}

function domainValToValue(dv: DomainVal): Value | undefined {
  switch (dv.kind) {
    case "bool":
      return bool(dv.value);
    case "int":
      return int(dv.value);
    case "enum":
      return str(dv.tag);
    case "opt_absent":
      return NONE;
    case "opt_present":
      return str("__present__");
    case "opt_some":
      return domainValToValue(dv.inner);
  }
}

function isConjunctionSat(
  ctx: ReachCtx,
  preds: readonly Pred[],
  shadowed: ReadonlySet<string>,
  narrowedOpts: ReadonlySet<string>,
): boolean {
  // Literal-only / const-only / env-only predicates (`sawParam === false`) are transparent
  // compile-time feature flags and must never poison inner finite-domain checks.
  const activePreds = preds.filter((pred) => {
    const pVars: string[] = [];
    const pSeen = new Set<string>();
    const pState = { sawParam: false };
    const decidable = collectPredVars(
      ctx,
      pred,
      shadowed,
      pVars,
      pSeen,
      pState,
    );
    return !decidable || pState.sawParam;
  });
  if (activePreds.length === 0) return true;

  const vars: string[] = [];
  const seen = new Set<string>();
  const state = { sawParam: false };
  for (const pred of activePreds) {
    if (!collectPredVars(ctx, pred, shadowed, vars, seen, state)) {
      return true;
    }
  }
  if (!state.sawParam) return true;

  const domains: (readonly DomainVal[])[] = [];
  let total = 1;
  for (const name of vars) {
    const dom = ctx.paramDomains.get(name);
    if (!dom || dom.length === 0) return true;
    total *= dom.length;
    if (total > MAX_FINITE_PRODUCT_STATES) return true;
    domains.push(dom);
  }

  const indices = new Array<number>(domains.length).fill(0);
  const optParams = new Set<string>();
  for (let i = 0; i < vars.length; i++) {
    const dom = domains[i];
    if (dom?.some((v) => v.kind === "opt_absent")) {
      const varName = vars[i];
      if (varName !== undefined && !narrowedOpts.has(varName)) {
        optParams.add(varName);
      }
    }
  }

  for (;;) {
    const assignMap = new Map<string, Value>();
    const dvMap = new Map<string, DomainVal>();
    for (let i = 0; i < vars.length; i++) {
      const name = vars[i];
      const dv = domains[i]?.[indices[i] ?? 0];
      if (name === undefined || dv === undefined) continue;
      dvMap.set(name, dv);
      const v = domainValToValue(dv);
      if (v !== undefined) assignMap.set(name, v);
    }
    const scope = new Scope(assignMap, ctx.constVals, optParams);
    let allTrue = true;
    for (const pred of activePreds) {
      const ev = evalPred(pred, scope, dvMap);
      if (ev === "undecidable") return true;
      if (ev === "false") {
        allTrue = false;
        break;
      }
    }
    if (allTrue) return true;

    let carry = true;
    for (let pos = domains.length - 1; pos >= 0; pos--) {
      const next = (indices[pos] ?? 0) + 1;
      const arity = domains[pos]?.length ?? 0;
      if (next < arity) {
        indices[pos] = next;
        carry = false;
        break;
      }
      indices[pos] = 0;
    }
    if (carry) return false;
  }
}

function evalPred(
  pred: Pred,
  scope: Scope,
  dvMap: ReadonlyMap<string, DomainVal>,
): "true" | "false" | "undecidable" {
  switch (pred.kind) {
    case "not": {
      const inner = evalPred(pred.inner, scope, dvMap);
      return inner === "true"
        ? "false"
        : inner === "false"
          ? "true"
          : "undecidable";
    }
    case "and": {
      const a = evalPred(pred.a, scope, dvMap);
      if (a !== "true") return a;
      return evalPred(pred.b, scope, dvMap);
    }
    case "match_arm": {
      const dv = dvMap.get(pred.expr);
      if (dv?.kind === "opt_present" && !pred.isOption) return "undecidable";
      const val = scope.resolve(pred.expr);
      if (val === undefined) return "undecidable";
      const tag = getVariantName(val, pred.isOption);
      const hit = pred.variants.some((v) => v === MATCH_DEFAULT || v === tag);
      return hit ? "true" : "false";
    }
    case "cond": {
      try {
        return evaluateCondition(pred.cond, scope) ? "true" : "false";
      } catch (err) {
        if (err instanceof Error) return "undecidable";
        return "undecidable";
      }
    }
  }
}
