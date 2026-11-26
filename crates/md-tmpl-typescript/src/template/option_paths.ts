/**
 * Collect option-typed parameter paths from a VarType tree.
 *
 * @module
 */

import { type Frontmatter, type VarType } from "../frontmatter.js";
import {
  OPTION_SOME,
  TYPE_ALIAS,
  TYPE_ENUM,
  TYPE_FLOAT,
  TYPE_FLOAT_RANGE,
  TYPE_OPTION,
  TYPE_STRUCT,
} from "../consts.js";

/**
 * Recursively collect parameter paths that are option-typed.
 *
 * For a param like `person = struct(name = str, email = option(str))`,
 * this adds `"person.email"` to the set.  For a top-level
 * `x = option(str)`, it adds `"x"`.
 */
export function collectOptionPaths(
  prefix: string,
  varType: VarType,
  typeAliases: ReadonlyMap<string, VarType>,
  out: Set<string>,
): void {
  // Resolve type aliases
  if (varType.kind === TYPE_ALIAS) {
    const resolved = typeAliases.get(varType.name);
    if (resolved) {
      collectOptionPaths(prefix, resolved, typeAliases, out);
    }
    return;
  }

  if (varType.kind === TYPE_OPTION) {
    out.add(prefix);
    return;
  }

  // Legacy isOption enum
  if (varType.kind === TYPE_ENUM && varType.isOption) {
    out.add(prefix);
    return;
  }

  // Recurse into struct fields
  if (varType.kind === TYPE_STRUCT) {
    for (const field of varType.fields) {
      collectOptionPaths(
        `${prefix}.${field.name}`,
        field.varType,
        typeAliases,
        out,
      );
    }
  }

  // Note: list item option fields are accessed via loop bindings (e.g.,
  // `item.field`) whose prefix isn't known at declaration time. The
  // match/kind heuristic (isOptionMatchNode) handles those cases.
}

/**
 * Collect declared `float` and `float(lo..hi)` variable and field paths from
 * `params:`, `consts:`, and `env:` so JS `number` values preserve float
 * arithmetic semantics even when holding whole numbers like `1.0`.
 */
export function collectFloatVarNames(fm: Frontmatter): ReadonlySet<string> {
  const out = new Set<string>();
  const resolveAlias = (vt: VarType): VarType => {
    let cur = vt;
    const seen = new Set<string>();
    while (cur.kind === TYPE_ALIAS && !seen.has(cur.name)) {
      seen.add(cur.name);
      const next = fm.typeAliases.get(cur.name);
      if (next === undefined) break;
      cur = next;
    }
    return cur;
  };
  const visit = (prefix: string, vt: VarType): void => {
    const resolved = resolveAlias(vt);
    if (resolved.kind === TYPE_FLOAT || resolved.kind === TYPE_FLOAT_RANGE) {
      out.add(prefix);
    } else if (resolved.kind === TYPE_OPTION) {
      visit(prefix, resolved.innerType);
    } else if (resolved.kind === TYPE_STRUCT) {
      for (const f of resolved.fields) {
        if (f.name !== "") visit(`${prefix}.${f.name}`, f.varType);
      }
    } else if (resolved.kind === TYPE_ENUM) {
      for (const v of resolved.variants) {
        if (
          resolved.isOption === true &&
          v.name === OPTION_SOME &&
          v.fields[0] !== undefined
        ) {
          visit(prefix, v.fields[0].varType);
        } else {
          for (const f of v.fields) {
            if (f.name !== "") visit(`${prefix}.${f.name}`, f.varType);
          }
        }
      }
    }
  };
  for (const d of fm.params) visit(d.name, d.varType);
  for (const d of fm.consts) visit(d.name, d.varType);
  for (const d of fm.env) visit(d.name, d.varType);
  for (const [stem, vt] of fm.importedNamespaceTypes) visit(stem, vt);
  return out;
}
