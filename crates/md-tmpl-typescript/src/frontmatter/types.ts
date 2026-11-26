/**
 * Frontmatter data types and their string representation.
 *
 * @module
 */

import { type Value } from "../value.js";
import {
  OPTION_SOME,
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
  TYPE_UNTYPED_LIST,
} from "../consts.js";

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/** A single parameter declaration from frontmatter. */
export interface VarDecl {
  readonly name: string;
  readonly varType: VarType;
  readonly defaultValue?: Value;
  readonly loc?: { line: number; column: number; snippet: string };
  readonly trustedPaths?: ReadonlySet<string>;
  readonly explicitUntrustedPaths?: ReadonlySet<string>;
}

/** The type of a template variable. */
export type VarType =
  | { kind: typeof TYPE_STR }
  | { kind: typeof TYPE_BOOL }
  | { kind: typeof TYPE_INT }
  | {
      kind: typeof TYPE_INT_RANGE;
      min: number;
      max: number;
      inclusiveMax: boolean;
    }
  | { kind: typeof TYPE_INT_ENUM; values: readonly number[] }
  | { kind: typeof TYPE_FLOAT }
  | {
      kind: typeof TYPE_FLOAT_RANGE;
      min: number;
      max: number;
      inclusiveMax: boolean;
    }
  | { kind: typeof TYPE_LIST; fields: readonly VarDecl[] }
  | { kind: typeof TYPE_SCALAR_LIST; elementType: VarType }
  | { kind: typeof TYPE_STRUCT; fields: readonly VarDecl[] }
  | { kind: typeof TYPE_TMPL; fields: readonly VarDecl[] }
  | {
      kind: typeof TYPE_ENUM;
      variants: readonly VariantDecl[];
      isOption?: boolean;
    }
  | { kind: typeof TYPE_OPTION; innerType: VarType }
  | { kind: typeof TYPE_ALIAS; name: string }
  | { kind: typeof TYPE_UNTYPED_LIST };

/** A variant in an enum type. */
export interface VariantDecl {
  readonly name: string;
  readonly fields: readonly VarDecl[];
}

/** Parsed frontmatter. */
export interface Frontmatter {
  readonly name?: string;
  readonly description?: string;
  readonly params: readonly VarDecl[];
  readonly allowUnused: boolean;
  readonly typeAliases: ReadonlyMap<string, VarType>;
  readonly consts: readonly VarDecl[];
  /** Compile-time environment variable declarations. */
  readonly env: readonly VarDecl[];
  readonly imports: readonly ImportDecl[];
  /** Resolved constants from imports, keyed by `stem.NAME`. */
  readonly importedConsts: Readonly<Record<string, unknown>>;
  /**
   * Type information for imported namespaces, keyed by import stem.
   *
   * Each entry maps a stem name (e.g. `"artist"`) to a `Struct` type
   * whose fields correspond to the imported template's typed consts.
   * Used by the type checker to validate field accesses and for-loop
   * iteration over imported consts.
   */
  readonly importedNamespaceTypes: ReadonlyMap<string, VarType>;
  /**
   * Param defaults that couldn't be resolved during frontmatter parsing
   * (e.g., references to imported consts like `stem.NAME`).
   * Maps param name → raw default text.
   */
  readonly unresolvedDefaults: ReadonlyMap<
    string,
    { text: string; varType: VarType }
  >;
  /** Parameter sanitization rules declared in `params:` or inherited from `types:`. Maps canonical param path -> SanitizeSpec. */
  readonly paramSanitize: ReadonlyMap<
    string,
    import("../sanitize_pass.js").SanitizeSpec
  >;
  /** Type alias sanitization rules declared in `types:`. Maps alias name -> (relative path -> SanitizeSpec). */
  readonly typeAliasSanitize: ReadonlyMap<
    string,
    ReadonlyMap<string, import("../sanitize_pass.js").SanitizeSpec>
  >;
  /** Optional template-level untrusted-data boundary notice from `sanitize_notice:`. */
  readonly sanitizeNotice?: string;
  /** Type alias names declared locally in this frontmatter block (excluding inherited parent aliases). */
  readonly localTypeAliasNames?: ReadonlySet<string>;
  readonly bodyStartLine?: number;
  /** Compile-time verification default bindings from `test-defaults:`. */
  readonly testDefaults?: readonly (readonly [string, Value])[];
  /** Compile-time verification rows from `test-matrix:`. */
  readonly testMatrix?: readonly (readonly (readonly [string, Value])[])[];
}

/** An import declaration. */
export interface ImportDecl {
  readonly stem: string;
  readonly path: string;
  readonly loc?: { line: number; column: number; snippet: string };
}

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

/** Returns true when `vt` is an integer type (`int`, `int(lo..=hi)`, or `int enum(...)`). */
export function isIntLike(vt: VarType): boolean {
  return (
    vt.kind === TYPE_INT ||
    vt.kind === TYPE_INT_RANGE ||
    vt.kind === TYPE_INT_ENUM
  );
}

/** Returns true when `vt` is a float type (`float` or `float(lo..=hi)`). */
export function isFloatLike(vt: VarType): boolean {
  return vt.kind === TYPE_FLOAT || vt.kind === TYPE_FLOAT_RANGE;
}

/** Returns true when `vt` is numeric (`int`-like or `float`-like). */
export function isNumericType(vt: VarType): boolean {
  return isIntLike(vt) || isFloatLike(vt);
}

/** Returns true when integer `n` lies inside an `int(lo..=hi)` / `int(lo..hi)` range. */
export function intRangeContains(
  range: { min: number; max: number; inclusiveMax: boolean },
  n: number,
): boolean {
  if (!Number.isInteger(n)) return false;
  return range.inclusiveMax
    ? n >= range.min && n <= range.max
    : n >= range.min && n < range.max;
}

/** Returns true when finite float `f` lies inside a `float(lo..=hi)` / `float(lo..hi)` range. */
export function floatRangeContains(
  range: { min: number; max: number; inclusiveMax: boolean },
  f: number,
): boolean {
  if (!Number.isFinite(f)) return false;
  return range.inclusiveMax
    ? f >= range.min && f <= range.max
    : f >= range.min && f < range.max;
}

function fmtFloatBound(v: number): string {
  const s = String(v);
  return s.includes(".") || s.includes("e") || s.includes("E") ? s : `${s}.0`;
}

/** Format a VarType as a string (for declarations output). */
export function varTypeToString(vt: VarType): string {
  switch (vt.kind) {
    case TYPE_STR:
    case TYPE_BOOL:
    case TYPE_INT:
    case TYPE_FLOAT:
      return vt.kind;
    case TYPE_INT_RANGE:
      return `int(${String(vt.min)}${vt.inclusiveMax ? "..=" : ".."}${String(vt.max)})`;
    case TYPE_INT_ENUM:
      return `int enum(${vt.values.map(String).join(", ")})`;
    case TYPE_FLOAT_RANGE:
      return `float(${fmtFloatBound(vt.min)}${vt.inclusiveMax ? "..=" : ".."}${fmtFloatBound(vt.max)})`;
    case TYPE_LIST:
      if (vt.fields.length === 0) return "list()";
      return `list(${vt.fields.map((f) => `${f.name} = ${varTypeToString(f.varType)}`).join(", ")})`;
    case TYPE_SCALAR_LIST:
      return `list(${varTypeToString(vt.elementType)})`;
    case TYPE_STRUCT:
      if (vt.fields.length === 0) return "struct()";
      return `struct(${vt.fields.map((f) => `${f.name} = ${varTypeToString(f.varType)}`).join(", ")})`;
    case TYPE_TMPL:
      if (vt.fields.length === 0) return "tmpl()";
      return `tmpl(${vt.fields.map((f) => `${f.name} = ${varTypeToString(f.varType)}`).join(", ")})`;
    case TYPE_ENUM: {
      if (vt.isOption) {
        const someVariant = vt.variants.find((v) => v.name === OPTION_SOME);
        if (someVariant?.fields.length === 1) {
          const firstField = someVariant.fields[0];
          if (firstField) {
            return `option(${varTypeToString(firstField.varType)})`;
          }
        }
      }
      const parts = vt.variants.map((v) => {
        if (v.fields.length === 0) return v.name;
        return `${v.name}(${v.fields.map((f) => `${f.name} = ${varTypeToString(f.varType)}`).join(", ")})`;
      });
      return `enum(${parts.join(", ")})`;
    }
    case TYPE_OPTION:
      return `option(${varTypeToString(vt.innerType)})`;
    case TYPE_ALIAS:
      return vt.name;
    case TYPE_UNTYPED_LIST:
      return "list()";
  }
}
