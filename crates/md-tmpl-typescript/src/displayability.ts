import { TemplateSyntaxError } from "./errors.js";
import type { VarDecl, VarType } from "./frontmatter.js";
import {
  TYPE_STR,
  TYPE_BOOL,
  TYPE_INT,
  TYPE_INT_RANGE,
  TYPE_INT_ENUM,
  TYPE_FLOAT,
  TYPE_FLOAT_RANGE,
  TYPE_LIST,
  TYPE_STRUCT,
  TYPE_ENUM,
  TYPE_TMPL,
  TYPE_OPTION,
  TYPE_ALIAS,
  TYPE_SCALAR_LIST,
  TYPE_UNTYPED_LIST,
  PIPE,
  OPTION_SOME,
  OPTION_NONE,
  MATCH_DEFAULT,
  OP_IN_SPACED,
  NODE_EXPR,
  NODE_IF,
  NODE_MATCH,
  NODE_FOR,
  NODE_INCLUDE,
  DOT,
  TAG_MATCH_PREFIX,
} from "./consts.js";
import { splitPipes } from "./evaluator.js";
import { TypeEnv } from "./type_env.js";
import { collectReferencedParams } from "./template/references.js";
import { nodeLoc } from "./ast.js";
import type { Node } from "./parser.js";
import {
  comparisonError,
  formatVarType,
  includeContractError,
  operandError,
  pathAccessError,
  resolveExprWithCheck,
  splitComparison,
} from "./type_rules.js";

// ---------------------------------------------------------------------------
// Type environment for flow-sensitive narrowing
// ---------------------------------------------------------------------------
// Compile-time displayability check (with flow-sensitive narrowing)
// ---------------------------------------------------------------------------

/** Scalar types that can appear in {{ expr }} interpolations. */
function isDisplayableType(ty: VarType): boolean {
  // Alias types can't be resolved here (we'd need the full type alias map).
  // Conservatively allow them — the resolved type may be scalar.
  if (ty.kind === TYPE_ALIAS) return true;
  // Enum types with only unit variants (no fields) are displayable since
  // they're just string values at runtime (e.g., enum(admin, guest)).
  if (ty.kind === TYPE_ENUM) {
    return ty.variants.every((v) => v.fields.length === 0);
  }
  return (
    ty.kind === TYPE_STR ||
    ty.kind === TYPE_INT ||
    ty.kind === TYPE_INT_RANGE ||
    ty.kind === TYPE_INT_ENUM ||
    ty.kind === TYPE_FLOAT ||
    ty.kind === TYPE_FLOAT_RANGE ||
    ty.kind === TYPE_BOOL
  );
}

/** Hint message for non-displayable types. */
function displayHint(ty: VarType): string {
  switch (ty.kind) {
    case TYPE_LIST:
    case TYPE_SCALAR_LIST:
    case TYPE_UNTYPED_LIST:
      return "use {% for %} to iterate, or | join()";
    case TYPE_TMPL:
    case TYPE_STRUCT:
      return "access fields with dot notation, e.g. {{ x.field }}";
    case TYPE_ENUM:
      return "use kind(x) for the variant name, or {% match %}";
    case TYPE_OPTION:
      return "use {% if has(x) %} to unwrap, or {% match %}";
    default:
      return "only str, int, float, bool can be displayed";
  }
}

/**
 * Returns a diagnostic message if `ty` has no truthiness and therefore cannot
 * be used directly as a bare `{% if %}` / `{% elif %}` condition. `struct`,
 * (non-option) `enum`, and `tmpl` have no truthiness; all other types do.
 * Mirrors the Rust core's `non_truthy_message`.
 */
function nonTruthyMessage(ty: VarType): string | undefined {
  if (ty.kind === TYPE_STRUCT) {
    return "cannot evaluate truthiness of struct — access a field or compare it instead";
  }
  if (ty.kind === TYPE_ENUM && !ty.isOption) {
    return "cannot evaluate truthiness of enum — use {% match %} instead";
  }
  if (ty.kind === TYPE_TMPL) {
    return "cannot evaluate truthiness of template handle — use {% include %} instead";
  }
  if (ty.kind === TYPE_OPTION || (ty.kind === TYPE_ENUM && ty.isOption)) {
    return "cannot evaluate truthiness of option — use has(x) to check presence";
  }
  return undefined;
}

// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Flow-sensitive AST walker
// ---------------------------------------------------------------------------

/**
 * Extract has() narrowing from a condition string.
 *
 * If the condition is `has(path)`, and `path` resolves to `option(T)` in the
 * current environment, returns `[path, T]` — the narrowed type.
 */
function extractHasNarrowing(
  condition: string,
  env: TypeEnv,
): [string, VarType] | undefined {
  const trimmed = condition.trim();
  const match = /^has\(\s*([^)]+?)\s*\)$/.exec(trimmed);
  if (!match?.[1]) return undefined;
  const path = match[1].trim();

  const ty = env.resolveExprType(path);
  if (!ty) return undefined;

  if (ty.kind === TYPE_OPTION) {
    return [path, ty.innerType];
  }

  if (ty.kind === TYPE_ENUM && ty.isOption) {
    const someVariant = ty.variants.find((v) => v.name === OPTION_SOME);
    if (someVariant?.fields.length === 1) {
      const someField = someVariant.fields[0];
      if (someField !== undefined) {
        return [path, someField.varType];
      }
    }
  }

  return undefined;
}

function extractAllHasNarrowings(
  condition: string,
  env: TypeEnv,
): [string, VarType][] {
  if (!condition.includes("has(")) return [];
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
  if (findTopLevelOp(s, ["||"]) !== -1) return [];
  const results: [string, VarType][] = [];
  const opIdx = findTopLevelOp(s, ["&&"]);
  if (opIdx !== -1) {
    const left = s.slice(0, opIdx).trim();
    const right = s.slice(opIdx + 2).trim();
    results.push(...extractAllHasNarrowings(left, env));
    results.push(...extractAllHasNarrowings(right, env));
  } else {
    const n = extractHasNarrowing(s, env);
    if (n) results.push(n);
  }
  return results;
}

/**
 * Extract !has() or !option_var negative narrowing.
 * When `!has(path)` or `!path` occurs in a branch, `path: option(T)` is proven
 * to be `Some(T)` in all subsequent fall-through branches and `else` blocks.
 */
function extractNotHasNarrowing(
  condition: string,
  env: TypeEnv,
): [string, VarType] | undefined {
  if (!condition.includes("has(")) return undefined;
  const trimmed = condition.trim();
  if (trimmed.startsWith("!")) {
    const inner = trimmed.slice(1).trim();
    return extractHasNarrowing(inner, env);
  }
  return undefined;
}

interface ValidationError {
  message: string;
  node?: Parameters<typeof nodeLoc>[0];
}

/** What the type checker needs to know about an inline `{% tmpl %}` definition. */
export interface InlineTemplateSignature {
  /** Declared params of the inline template. */
  readonly declarations: readonly VarDecl[];
  /** Parsed body of the inline template. */
  readonly nodes: readonly Node[];
  /** Names of the inline template's own constants. */
  readonly constNames: ReadonlySet<string>;
}

/** Shared state of one compile-time walk over a template body. */
interface WalkContext {
  readonly errors: ValidationError[];
  /** Inline `{% tmpl %}` definitions of the template, by name. */
  readonly inlineTemplates: ReadonlyMap<string, InlineTemplateSignature>;
  /** Names valid in every scope: import stems, enum types, inline templates. */
  readonly globalNames: ReadonlySet<string>;
  readonly typeAliases: ReadonlyMap<string, VarType> | undefined;
  /** Inline templates whose bodies are being walked (cycle guard). */
  readonly visitingInline: Set<string>;
}

const EMPTY_INLINE_SIGS: ReadonlyMap<string, InlineTemplateSignature> =
  new Map();
const EMPTY_GLOBAL_NAMES: ReadonlySet<string> = new Set();

function stripOuterMatchingParens(s: string): string {
  let cur = s.trim();
  while (cur.startsWith("(") && cur.endsWith(")")) {
    let depth = 0;
    let wrapsWhole = true;
    for (let i = 0; i < cur.length; i++) {
      const ch = cur[i];
      if (ch === "'" || ch === '"') {
        const q = ch;
        i++;
        while (i < cur.length && cur[i] !== q) {
          if (cur[i] === "\\" && i + 1 < cur.length) i += 2;
          else i++;
        }
        continue;
      }
      if (ch === "(") depth++;
      else if (ch === ")") {
        depth--;
        if (depth === 0 && i < cur.length - 1) {
          wrapsWhole = false;
          break;
        }
      }
    }
    if (!wrapsWhole || depth !== 0) break;
    cur = cur.slice(1, -1).trim();
  }
  return cur;
}

function checkConditionLeaf(
  sub: string,
  currentEnv: TypeEnv,
  errors: ValidationError[],
  node?: Parameters<typeof nodeLoc>[0],
): void {
  let s = stripOuterMatchingParens(sub);
  while (s.startsWith("!")) {
    s = stripOuterMatchingParens(s.slice(1));
  }
  if (!s) return;

  const opIdx =
    s.includes("&&") || s.includes("||") ? findTopLevelOp(s, ["&&", "||"]) : -1;
  if (opIdx !== -1) {
    const op = s.slice(opIdx, opIdx + 2);
    const leftStr = s.slice(0, opIdx).trim();
    const rightStr = s.slice(opIdx + 2).trim();
    checkConditionLeaf(leftStr, currentEnv, errors, node);
    let rightEnv = currentEnv;
    if (op === "&&" && leftStr.startsWith("has(")) {
      const hasMatch = /^has\(\s*([^)]+?)\s*\)$/.exec(leftStr);
      if (hasMatch?.[1]) {
        const target = hasMatch[1].trim();
        const targetType = currentEnv.resolveExprType(target);
        if (
          targetType &&
          (targetType.kind === TYPE_OPTION ||
            (targetType.kind === TYPE_ENUM && targetType.isOption))
        ) {
          const inner =
            targetType.kind === TYPE_OPTION
              ? targetType.innerType
              : targetType.variants.find((v) => v.name === "Some")?.fields[0]
                  ?.varType;
          if (inner) {
            rightEnv = currentEnv.withNarrowing(target, inner);
          }
        }
      }
    }
    checkConditionLeaf(rightStr, rightEnv, errors, node);
    return;
  }

  if (s.includes(OP_IN_SPACED)) {
    return;
  }
  if (s.startsWith(TAG_MATCH_PREFIX)) {
    const matchClause = s.slice(TAG_MATCH_PREFIX.length).trim();
    const caseIdx = matchClause.indexOf(" case ");
    if (caseIdx !== -1) {
      const targetExpr = matchClause.slice(0, caseIdx).trim();
      const variantsPart = matchClause.slice(caseIdx + 6).trim();
      const targetTy = currentEnv.resolveExprType(targetExpr);
      const variants = variantsPart
        .split("|")
        .map((v) => v.trim())
        .filter((v) => v.length > 0);
      if (targetTy?.kind === TYPE_INT_ENUM) {
        const domainCsv = targetTy.values.map(String).join(", ");
        for (const label of variants) {
          if (label === MATCH_DEFAULT) continue;
          if (
            !/^-?\d+$/.test(label) ||
            !targetTy.values.includes(Number(label))
          ) {
            errors.push({
              message: `match-as-condition on '${targetExpr}': unknown integer variant '${label}' (declared values: ${domainCsv})`,
              node,
            });
          }
        }
      } else if (targetTy?.kind === TYPE_ENUM) {
        const valid = targetTy.variants.map((v) => v.name);
        for (const label of variants) {
          if (label !== MATCH_DEFAULT && !valid.includes(label)) {
            errors.push({
              message: `match-as-condition on '${targetExpr}': unknown variant '${label}' (declared variants: ${valid.join(", ")})`,
              node,
            });
          }
        }
      } else if (targetTy?.kind === TYPE_OPTION) {
        for (const label of variants) {
          if (
            label !== MATCH_DEFAULT &&
            label !== OPTION_SOME &&
            label !== OPTION_NONE
          ) {
            errors.push({
              message: `match-as-condition on '${targetExpr}': unknown variant '${label}' (option type supports only '${OPTION_SOME}' and '${OPTION_NONE}')`,
              node,
            });
          }
        }
      } else if (targetTy !== undefined) {
        errors.push({
          message: `match-as-condition on '${targetExpr}': expected enum or option type, got ${formatVarType(targetTy)}`,
          node,
        });
      }
    }
    return;
  }

  const comparison = splitComparison(s);
  if (comparison !== undefined) {
    const message = comparisonError(comparison, currentEnv);
    if (message !== undefined) errors.push({ message, node });
    return;
  }

  const leafRes = resolveExprWithCheck(s, currentEnv);
  if (typeof leafRes === "string") {
    errors.push({ message: leafRes, node });
    return;
  }

  // Bare truthiness: struct, enum (non-option), tmpl, and option have no
  // truthiness and cannot be used directly as a condition.
  if (leafRes !== undefined) {
    const nonTruthy = nonTruthyMessage(leafRes);
    if (nonTruthy) {
      errors.push({
        message: `type error in condition: ${nonTruthy}, got ${formatVarType(leafRes)}`,
        node,
      });
    }
  }
}

/** Validate static condition checks at compile time (e.g., literal in kinds(Enum), condition operand types). */
function validateStaticCondition(
  condition: string,
  env: TypeEnv,
  errors: ValidationError[],
  node?: Parameters<typeof nodeLoc>[0],
): void {
  const trimmed = condition.trim();

  const inIdx = trimmed.indexOf(OP_IN_SPACED);
  if (inIdx !== -1) {
    const left = trimmed.slice(0, inIdx).trim();
    const right = trimmed.slice(inIdx + OP_IN_SPACED.length).trim();
    const kindsMatch = /^kinds\(\s*([a-zA-Z0-9_-]+)\s*\)$/.exec(right);
    if (kindsMatch?.[1] !== undefined) {
      const enumName = kindsMatch[1];
      const enumType = env.resolveExprType(enumName);
      if (enumType?.kind === TYPE_ENUM) {
        if (left.startsWith('"') && left.endsWith('"') && left.length >= 2) {
          const strVal = left.slice(1, -1);
          if (!enumType.variants.some((v) => v.name === strVal)) {
            errors.push({
              message: `static string "${strVal}" is not a valid variant of enum '${enumName}'`,
              node,
            });
          }
        }
      }
    }
  }

  checkConditionLeaf(trimmed, env, errors, node);
}

function findTopLevelOp(str: string, ops: string[]): number {
  let parenDepth = 0;
  let inString = false;
  let stringChar = "";
  for (let i = 0; i < str.length - 1; i++) {
    const ch = str[i];
    if (inString) {
      if (ch === stringChar && str[i - 1] !== "\\") inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = true;
      stringChar = ch;
      continue;
    }
    if (ch === "(") parenDepth++;
    else if (ch === ")") parenDepth--;
    else if (parenDepth === 0) {
      const pair = str.slice(i, i + 2);
      if (ops.includes(pair)) return i;
    }
  }
  return -1;
}

/**
 * Walk AST nodes with flow-sensitive narrowing, collecting displayability errors.
 *
 * This is the core of the compile-time type checker for the TS backend.
 * It mirrors the Rust `walk_segments` + `validate_compiled_path` logic.
 */
function walkNodesWithNarrowing(
  nodes: readonly import("./parser.js").Node[],
  initialEnv: TypeEnv,
  ctx: WalkContext,
): void {
  const { errors } = ctx;
  let env = initialEnv;
  for (const node of nodes) {
    switch (node.kind) {
      case "assert": {
        validateStaticCondition(node.condition, env, errors, node);
        walkNodesWithNarrowing(node.body, env, ctx);
        for (const [path, innerType] of extractAllHasNarrowings(
          node.condition,
          env,
        )) {
          env = env.withNarrowing(path, innerType);
        }
        break;
      }

      case NODE_EXPR: {
        const res = resolveExprWithCheck(node.expr, env);
        if (typeof res === "string") {
          errors.push({ message: res, node });
          break;
        }
        if (res === undefined) continue;
        if (!isDisplayableType(res)) {
          const hint = displayHint(res);
          errors.push({
            message: `'${node.expr.trim()}': cannot display value of type ${formatVarType(res)} — ${hint}`,
            node,
          });
        }
        break;
      }

      case NODE_IF: {
        let currentEnv = env;
        for (const branch of node.branches) {
          validateStaticCondition(branch.condition, currentEnv, errors, node);
          const posNarrowings = extractAllHasNarrowings(
            branch.condition,
            currentEnv,
          );
          let branchBodyEnv = currentEnv;
          for (const [path, innerType] of posNarrowings) {
            branchBodyEnv = branchBodyEnv.withNarrowing(path, innerType);
          }
          walkNodesWithNarrowing(branch.body, branchBodyEnv, ctx);

          const negNarrowing = extractNotHasNarrowing(
            branch.condition,
            currentEnv,
          );
          if (negNarrowing) {
            currentEnv = currentEnv.withNarrowing(
              negNarrowing[0],
              negNarrowing[1],
            );
          }
        }
        if (node.elseBody) {
          walkNodesWithNarrowing(node.elseBody, currentEnv, ctx);
        }
        break;
      }

      case NODE_MATCH: {
        const exprPath = node.expr.trim();
        const exprPathMessage = pathAccessError(exprPath, env);
        if (exprPathMessage !== undefined) {
          errors.push({ message: exprPathMessage, node });
        }
        const exprType = env.resolveExprType(exprPath);

        if (exprType?.kind === TYPE_ENUM) {
          // Narrow each arm to only the matched variant(s)
          for (const arm of node.arms) {
            const matchedVariants = exprType.variants.filter((v) =>
              arm.variants.includes(v.name),
            );
            if (matchedVariants.length > 0) {
              const narrowedType: VarType = {
                kind: TYPE_ENUM,
                variants: matchedVariants,
              };
              const narrowedEnv = env.withNarrowing(exprPath, narrowedType);
              walkNodesWithNarrowing(arm.body, narrowedEnv, ctx);
            } else if (
              arm.variants.length === 1 &&
              arm.variants[0] === MATCH_DEFAULT
            ) {
              // Default arm — no narrowing
              walkNodesWithNarrowing(arm.body, env, ctx);
            } else {
              walkNodesWithNarrowing(arm.body, env, ctx);
            }
          }
          if (
            node.arms.length > 1 &&
            !node.elseArm &&
            !node.arms.some((a) => a.variants.includes(MATCH_DEFAULT))
          ) {
            const covered = new Set<string>();
            for (const arm of node.arms) {
              for (const v of arm.variants) covered.add(v);
            }
            const missing = exprType.variants
              .filter((v) => !covered.has(v.name))
              .map((v) => v.name);
            if (missing.length > 0) {
              const cases = missing.map((m) => `{% case ${m} %}`).join(" ");
              const suggestion =
                missing.length > 1
                  ? `Try adding explicit arms: ${cases} or combined arm: {% case ${missing.join(" | ")} %}`
                  : `Try adding explicit arm: ${cases}`;
              errors.push({
                message: `match on '${exprPath}': non-exhaustive — missing variant(s): ${missing.join(", ")}. ${suggestion}`,
                node,
              });
            }
          }
        } else if (exprType?.kind === "int_enum") {
          const declared = exprType.values;
          const domainCsv = declared.map(String).join(", ");
          const covered = new Set<number>();
          let hasDefault =
            node.elseArm !== undefined || node.inlineGuard !== undefined;
          for (const arm of node.arms) {
            for (const rawLabel of arm.variants) {
              const label = rawLabel.trim();
              if (label === "_") {
                if (arm.guard === undefined) hasDefault = true;
                continue;
              }
              if (!/^-?\d+$/.test(label)) {
                errors.push({
                  message: `match on '${exprPath}': invalid integer enum variant '${label}' (declared values: ${domainCsv})`,
                  node,
                });
                continue;
              }
              const n = Number(label);
              if (!declared.includes(n)) {
                errors.push({
                  message: `match on '${exprPath}': unknown integer enum variant '${String(n)}' (declared values: ${domainCsv})`,
                  node,
                });
                continue;
              }
              if (arm.guard === undefined) {
                if (covered.has(n)) {
                  errors.push({
                    message: `match on '${exprPath}': duplicate case arm for integer variant '${String(n)}'`,
                    node,
                  });
                } else {
                  covered.add(n);
                }
              }
            }
            if (arm.guard !== undefined) {
              validateStaticCondition(arm.guard, env, errors, node);
            }
            walkNodesWithNarrowing(arm.body, env, ctx);
          }
          if (node.inlineGuard !== undefined) {
            const label = node.inlineGuard.variant.trim();
            if (
              label !== "_" &&
              (!/^-?\d+$/.test(label) || !declared.includes(Number(label)))
            ) {
              errors.push({
                message: `match on '${exprPath}': unknown integer enum variant '${label}' (declared values: ${domainCsv})`,
                node,
              });
            }
          }
          if (!hasDefault) {
            const missing = declared.filter((v) => !covered.has(v));
            if (missing.length > 0) {
              errors.push({
                message: `non-exhaustive match on '${exprPath}': missing integer variant(s): ${missing.map(String).join(", ")}`,
                node,
              });
            }
          }
        } else if (exprType?.kind === "int_range") {
          const checkRangeLabel = (rawLabel: string) => {
            const label = rawLabel.trim();
            if (label === "_") return;
            if (/^-?\d+$/.test(label)) {
              const n = Number(label);
              const inRange = exprType.inclusiveMax
                ? n >= exprType.min && n <= exprType.max
                : n >= exprType.min && n < exprType.max;
              if (!inRange) {
                errors.push({
                  message: `match on '${exprPath}': case label '${String(n)}' is outside declared range ${formatVarType(exprType)}`,
                  node,
                });
              }
            }
          };
          for (const arm of node.arms) {
            for (const rawLabel of arm.variants) {
              checkRangeLabel(rawLabel);
            }
            if (arm.guard !== undefined) {
              validateStaticCondition(arm.guard, env, errors, node);
            }
            walkNodesWithNarrowing(arm.body, env, ctx);
          }
          if (node.inlineGuard !== undefined) {
            checkRangeLabel(node.inlineGuard.variant);
          }
        } else if (exprType?.kind === TYPE_OPTION) {
          for (const arm of node.arms) {
            if (arm.variants.includes(OPTION_SOME)) {
              // Narrow option to inner type
              const narrowedEnv = env.withNarrowing(
                exprPath,
                exprType.innerType,
              );
              walkNodesWithNarrowing(arm.body, narrowedEnv, ctx);
            } else {
              walkNodesWithNarrowing(arm.body, env, ctx);
            }
          }
        } else {
          // Can't resolve match expression type — walk arms without narrowing
          for (const arm of node.arms) {
            walkNodesWithNarrowing(arm.body, env, ctx);
          }
        }

        if (node.elseArm) {
          walkNodesWithNarrowing(node.elseArm, env, ctx);
        }

        // Inline guard
        if (node.inlineGuard) {
          const guard = node.inlineGuard;
          if (exprType?.kind === TYPE_ENUM) {
            const matchedVariants = exprType.variants.filter(
              (v) => v.name === guard.variant,
            );
            if (matchedVariants.length > 0) {
              const narrowedType: VarType = {
                kind: TYPE_ENUM,
                variants: matchedVariants,
              };
              const narrowedEnv = env.withNarrowing(exprPath, narrowedType);
              walkNodesWithNarrowing(node.inlineGuard.body, narrowedEnv, ctx);
            } else {
              walkNodesWithNarrowing(node.inlineGuard.body, env, ctx);
            }
          } else {
            walkNodesWithNarrowing(node.inlineGuard.body, env, ctx);
          }
        }
        break;
      }

      case NODE_FOR: {
        if (node.iterExpr.includes(PIPE)) {
          const filterParts = splitPipes(node.iterExpr).slice(1);
          for (const rawFilter of filterParts) {
            const trimmedFilter = rawFilter.trim();
            const parenIdx = trimmedFilter.indexOf("(");
            const fname = (
              parenIdx === -1 ? trimmedFilter : trimmedFilter.slice(0, parenIdx)
            ).trim();
            if (
              fname !== "limit" &&
              fname !== "truncate" &&
              fname !== "truncate_middle"
            ) {
              errors.push({
                message: `for-loop iterable '${node.iterExpr.trim()}': filter '${fname}' does not return a list (only 'limit' and 'truncate' are valid on for-loop iterables)`,
                node,
              });
            }
          }
        }
        const iterRes = resolveExprWithCheck(node.iterExpr, env);
        let iterType: VarType | undefined;
        if (typeof iterRes === "string") {
          errors.push({ message: iterRes, node });
          iterType = env.resolveExprType(node.iterExpr);
        } else {
          iterType = iterRes;
        }
        if (iterType) {
          let elementType: VarType | undefined;
          if (iterType.kind === TYPE_LIST) {
            // list(name = str, ...) → struct(name = str, ...)
            elementType = { kind: TYPE_STRUCT, fields: iterType.fields };
          } else if (iterType.kind === TYPE_SCALAR_LIST) {
            elementType = iterType.elementType;
          } else if (iterType.kind === TYPE_UNTYPED_LIST) {
            // Can't determine element type
            elementType = undefined;
          }
          if (elementType) {
            const forEnv = env.withBinding(node.binding, elementType);
            walkNodesWithNarrowing(node.body, forEnv, ctx);
          } else {
            walkNodesWithNarrowing(node.body, env, ctx);
          }
        } else {
          walkNodesWithNarrowing(node.body, env, ctx);
        }

        if (node.elseBody) {
          walkNodesWithNarrowing(node.elseBody, env, ctx);
        }
        break;
      }

      case NODE_INCLUDE: {
        for (const valueExpr of node.withMappings.values()) {
          const message = operandError(valueExpr, env);
          if (message !== undefined) errors.push({ message, node });
        }
        const inline =
          node.path === undefined
            ? ctx.inlineTemplates.get(node.name)
            : undefined;
        if (inline !== undefined) {
          const provided = new Set(node.withMappings.keys());
          if (node.forBinding !== undefined) provided.add(node.forBinding);
          const message = includeContractError(
            node.name,
            inline.declarations,
            provided,
          );
          if (message !== undefined) errors.push({ message, node });
          walkInlineTemplateBody(node.name, inline, ctx);
        }
        break;
      }

      default:
        // text, comment, raw, tmpl — no expressions to check
        break;
    }
  }
}

/**
 * Type-check an included inline template's body in its own scope (its params
 * and consts plus the template-wide names), once per include chain — mirrors
 * the Rust include walker.
 */
function walkInlineTemplateBody(
  name: string,
  inline: InlineTemplateSignature,
  ctx: WalkContext,
): void {
  if (ctx.visitingInline.has(name)) return;
  ctx.visitingInline.add(name);
  const inScope = new Set([
    ...inline.declarations.map((d) => d.name),
    ...inline.constNames,
    ...ctx.globalNames,
  ]);
  const undeclared = [...collectReferencedParams(inline.nodes)]
    .filter((root) => !inScope.has(root))
    .sort();
  for (const root of undeclared) {
    ctx.errors.push({ message: `'${root}': undeclared variable` });
  }
  const childEnv = new TypeEnv(inline.declarations, undefined, ctx.typeAliases);
  walkNodesWithNarrowing(inline.nodes, childEnv, ctx);
  ctx.visitingInline.delete(name);
}

/**
 * Extend an import stem's namespace struct with the stem's imported type
 * aliases (keyed `stem.Name` in `typeAliases`), so `kinds(stem.Enum)` and
 * `stem.Enum.Variant` resolve like in the Rust checker. Const fields win on
 * a name collision.
 */
function withImportedTypeAliases(
  stem: string,
  nsType: VarType,
  typeAliases: ReadonlyMap<string, VarType> | undefined,
): VarType {
  if (nsType.kind !== TYPE_STRUCT || typeAliases === undefined) return nsType;
  const prefix = `${stem}${DOT}`;
  const constNames = new Set(nsType.fields.map((f) => f.name));
  const aliasFields: VarDecl[] = [...typeAliases]
    .filter(([key]) => key.startsWith(prefix))
    .map(([key, varType]) => ({ name: key.slice(prefix.length), varType }))
    .filter((f) => !constNames.has(f.name));
  return { kind: TYPE_STRUCT, fields: [...nsType.fields, ...aliasFields] };
}

/**
 * Validate that all `{{ expr }}` interpolations resolve to displayable
 * (scalar) types, with proper flow-sensitive narrowing through:
 *
 * - `{% if has(x) %}` — narrows `option(T)` to `T` in the true branch
 * - `{% match x %}{% case V %}` — narrows enum to matched variant
 * - `{% for item in list %}` — introduces element binding
 *
 * This is a compile-time check — called during `fromSource()`.
 *
 * @param nodes - Parsed AST nodes from the template body.
 * @param declarations - Parameter declarations from frontmatter.
 * @param consts - Constant declarations from frontmatter.
 * @param typeAliases - Type alias map from frontmatter.
 * @param importedNamespaceTypes - Typed import namespace map (stem → struct type).
 * @param inlineTemplates - Inline `{% tmpl %}` definitions, by name.
 * @param globalNames - Names valid in every scope (import stems, enum types, inline templates).
 * @throws {TemplateSyntaxError} If an expression resolves to a non-displayable type.
 */
export function validateDisplayability(
  nodes: readonly import("./parser.js").Node[],
  declarations: readonly VarDecl[],
  consts?: readonly VarDecl[],
  typeAliases?: ReadonlyMap<string, VarType>,
  importedNamespaceTypes?: ReadonlyMap<string, VarType>,
  inlineTemplates: ReadonlyMap<
    string,
    InlineTemplateSignature
  > = EMPTY_INLINE_SIGS,
  globalNames: ReadonlySet<string> = EMPTY_GLOBAL_NAMES,
): void {
  const hasConsts = consts !== undefined && consts.length > 0;
  const hasImportedNs =
    importedNamespaceTypes !== undefined && importedNamespaceTypes.size > 0;
  let allDecls: readonly VarDecl[] = declarations;
  if (hasConsts || hasImportedNs) {
    const merged: VarDecl[] = hasConsts
      ? [...declarations, ...consts]
      : [...declarations];
    if (hasImportedNs) {
      for (const [stem, nsType] of importedNamespaceTypes) {
        merged.push({
          name: stem,
          varType: withImportedTypeAliases(stem, nsType, typeAliases),
        });
      }
    }
    allDecls = merged;
  }
  const env = new TypeEnv(allDecls, undefined, typeAliases);
  const errors: ValidationError[] = [];

  walkNodesWithNarrowing(nodes, env, {
    errors,
    inlineTemplates,
    globalNames,
    typeAliases,
    visitingInline: new Set(),
  });

  if (errors.length > 0) {
    const err = errors[0];
    if (err !== undefined) {
      const loc = err.node !== undefined ? nodeLoc(err.node) : undefined;
      throw new TemplateSyntaxError(
        err.message,
        loc?.line,
        loc?.column,
        loc?.snippet,
      );
    }
  }
}
