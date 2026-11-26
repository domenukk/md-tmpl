/**
 * Frontmatter `test-defaults:` and `test-matrix:` parsing and validation.
 * Mirrors Rust `frontmatter/test_matrix.rs`.
 *
 * @module
 */

import { TemplateSyntaxError } from "../errors.js";
import { closestName } from "../suggest.js";
import type { Value } from "../value.js";
import {
  BRACE_CLOSE,
  BRACE_OPEN,
  COMMA,
  EQUALS,
  TYPE_ALIAS,
} from "../consts.js";
import type { VarDecl, VarType } from "./types.js";
import { splitTopLevel } from "./var_type.js";
import { parseLiteralOrConst } from "./literals.js";

function resolveAlias(
  vt: VarType,
  typeAliases: ReadonlyMap<string, VarType>,
): VarType {
  let cur = vt;
  while (cur.kind === TYPE_ALIAS) {
    const resolved = typeAliases.get(cur.name);
    if (!resolved) break;
    cur = resolved;
  }
  return cur;
}

function parseAssignment(
  section: string,
  entry: string,
  declarations: readonly VarDecl[],
  constValues: ReadonlyMap<string, Value>,
  typeAliases: ReadonlyMap<string, VarType>,
): readonly [string, Value] {
  const eqIdx = entry.indexOf(EQUALS);
  if (eqIdx === -1) {
    throw new TemplateSyntaxError(
      `${section}: expected 'param = value', got '${entry}'`,
    );
  }
  const name = entry.slice(0, eqIdx).trim();
  const rawVal = entry.slice(eqIdx + 1).trim();
  if (name.length === 0 || rawVal.length === 0) {
    throw new TemplateSyntaxError(
      `${section}: expected 'param = value', got '${entry}'`,
    );
  }
  const decl = declarations.find((d) => d.name === name);
  if (!decl) {
    const hint = closestName(
      name,
      declarations.map((d) => d.name),
    );
    const suffix = hint !== undefined ? ` (did you mean '${hint}'?)` : "";
    throw new TemplateSyntaxError(
      `${section}: unknown parameter '${name}'${suffix}`,
    );
  }
  const resolvedType = resolveAlias(decl.varType, typeAliases);
  const val = parseLiteralOrConst(rawVal, resolvedType, constValues);
  return [name, val];
}

export function parseTestDefaults(
  rawItems: readonly string[],
  declarations: readonly VarDecl[],
  constValues: ReadonlyMap<string, Value>,
  typeAliases: ReadonlyMap<string, VarType>,
): (readonly [string, Value])[] {
  const seen = new Set<string>();
  const out: (readonly [string, Value])[] = [];
  for (const item of rawItems) {
    const trimmed = item.trim();
    if (trimmed.length === 0) continue;
    const [key, val] = parseAssignment(
      "test-defaults",
      trimmed,
      declarations,
      constValues,
      typeAliases,
    );
    if (seen.has(key)) {
      throw new TemplateSyntaxError(
        `test-defaults: duplicate parameter '${key}'`,
      );
    }
    seen.add(key);
    out.push([key, val]);
  }
  return out;
}

export function parseTestMatrix(
  rawItems: readonly string[],
  declarations: readonly VarDecl[],
  constValues: ReadonlyMap<string, Value>,
  typeAliases: ReadonlyMap<string, VarType>,
): (readonly [string, Value])[][] {
  const rows: (readonly [string, Value])[][] = [];
  for (let i = 0; i < rawItems.length; i++) {
    const trimmed = (rawItems[i] ?? "").trim();
    if (!trimmed.startsWith(BRACE_OPEN) || !trimmed.endsWith(BRACE_CLOSE)) {
      throw new TemplateSyntaxError(
        `test-matrix[${String(i)}]: expected '{key = value, ...}', got '${trimmed}'`,
      );
    }
    const label = `test-matrix[${String(i)}]`;
    const inner = trimmed.slice(1, -1).trim();
    const seen = new Set<string>();
    const row: (readonly [string, Value])[] = [];
    for (const pair of splitTopLevel(inner, COMMA)) {
      const p = pair.trim();
      if (p.length === 0) continue;
      const [key, val] = parseAssignment(
        label,
        p,
        declarations,
        constValues,
        typeAliases,
      );
      if (seen.has(key)) {
        throw new TemplateSyntaxError(`${label}: duplicate parameter '${key}'`);
      }
      seen.add(key);
      row.push([key, val]);
    }
    rows.push(row);
  }
  return rows;
}
