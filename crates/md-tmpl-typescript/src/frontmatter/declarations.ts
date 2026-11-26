/**
 * Parsers for individual frontmatter declaration lines (params, type
 * aliases, consts, imports).
 *
 * @module
 */

import { TemplateSyntaxError } from "../errors.js";
import { type Value } from "../value.js";
import {
  DOT,
  EQUALS,
  ERR_BARE_VARIANT_HINT,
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
  TYPE_UNTYPED_LIST,
  unescapeStringLiteral,
} from "../consts.js";
import { type ImportDecl, type VarDecl, type VarType } from "./types.js";
import { isValidPathPrefix, stripStringLiteral } from "./paths.js";
import { parseVarType } from "./var_type.js";
import { parseLiteralOrConst, splitDefault } from "./literals.js";
import {
  type DeclSection,
  extractDeclarationSanitize,
  type SanitizeSpec,
  type TypeAliasSanitize,
} from "../sanitize_pass.js";

/**
 * Strip an outer YAML quoted scalar wrapping a whole declaration and unescape
 * its inner content, mirroring the Rust core's `parse_declarations`
 * (`strip_string_literal` followed by `unescape_string_literal`).
 *
 * A declaration may be wrapped in outer YAML quotes (e.g.
 * `"name = str := \"a # b\""`) to protect an inner `#` (or quotes) from YAML
 * inline-comment stripping. When wrapped, the outer quotes are removed and the
 * inner `\\`, `\"`, `\'` escapes are decoded so the underlying md-tmpl
 * declaration is recovered. Unwrapped declarations are returned trimmed and
 * otherwise unchanged.
 */
function stripOuterQuotedDecl(raw: string): string {
  const trimmed = raw.trim();
  const outerQuoted =
    trimmed.length >= 2 &&
    ((trimmed.startsWith(QUOTE_DOUBLE) && trimmed.endsWith(QUOTE_DOUBLE)) ||
      (trimmed.startsWith(QUOTE_SINGLE) && trimmed.endsWith(QUOTE_SINGLE)));
  return outerQuoted
    ? unescapeStringLiteral(trimmed.slice(1, -1)).trim()
    : trimmed;
}

/**
 * Decide whether a dotted default like `Stage.Build` is a (rejected) qualified
 * enum-variant reference for the given declared type.
 *
 * `option(...)` wrappers are unwrapped first. An inline `enum(...)` type always
 * qualifies (any dotted variant form is wrong). A bare type alias qualifies
 * only when the stem matches the alias name (e.g. type `Stage` with default
 * `Stage.Build`), so genuine imported-const references (`lib.MAX`) are left to
 * the defer path.
 */
function isQualifiedEnumVariantContext(
  varType: VarType,
  dottedDefault: string,
): boolean {
  let vt = varType;
  while (vt.kind === TYPE_OPTION) {
    vt = vt.innerType;
  }
  if (vt.kind === TYPE_ENUM) {
    return true;
  }
  if (vt.kind === TYPE_ALIAS) {
    const stem = dottedDefault.slice(0, dottedDefault.indexOf(DOT));
    return stem === vt.name;
  }
  return false;
}

function resolveTypeAliasForDefault(
  vt: VarType,
  typeAliases?: ReadonlyMap<string, VarType>,
): VarType {
  if (!typeAliases) return vt;
  let cur = vt;
  const seen = new Set<string>();
  while (cur.kind === TYPE_ALIAS) {
    if (seen.has(cur.name)) break;
    seen.add(cur.name);
    const next = typeAliases.get(cur.name);
    if (!next) break;
    cur = next;
  }
  return cur;
}

export function parseParamDecl(
  raw: string,
  constValues?: ReadonlyMap<string, Value>,
  sectionOrIsConstant: DeclSection | boolean = false,
  typeAliasSanitize?: TypeAliasSanitize,
  loc?: VarDecl["loc"],
  typeAliases?: ReadonlyMap<string, VarType>,
): VarDecl {
  return parseParamDeclDeferred(
    raw,
    constValues,
    sectionOrIsConstant,
    typeAliasSanitize,
    loc,
    typeAliases,
  )[0];
}

export function parseParamDeclDeferred(
  raw: string,
  constValues?: ReadonlyMap<string, Value>,
  sectionOrIsConstant: DeclSection | boolean = false,
  typeAliasSanitize?: TypeAliasSanitize,
  loc?: VarDecl["loc"],
  typeAliases?: ReadonlyMap<string, VarType>,
): [
  VarDecl,
  { text: string; varType: VarType } | undefined,
  Map<string, SanitizeSpec>,
] {
  const section: DeclSection =
    typeof sectionOrIsConstant === "boolean"
      ? sectionOrIsConstant
        ? "const"
        : "param"
      : sectionOrIsConstant;
  const isConstant = section === "const";
  const cleaned = stripOuterQuotedDecl(raw);
  const defaultSplit = splitDefault(cleaned);
  const [nameType, defaultLiteral] = defaultSplit;

  const label = isConstant ? "constant" : "param";
  const eqIdx = nameType.indexOf(EQUALS);
  if (eqIdx === -1) {
    if (defaultLiteral !== undefined) {
      throw new TemplateSyntaxError(
        `${label} '${nameType.trim()}' must have an explicit type ` +
          `(expected 'name = type := value')`,
      );
    }
    throw new TemplateSyntaxError(
      `${label} '${nameType.trim()}' is missing a type annotation ` +
        `(expected 'name = type')`,
    );
  }

  const name = stripStringLiteral(nameType.slice(0, eqIdx).trim());
  const typeStr = nameType.slice(eqIdx + 1).trim();

  const [
    cleanedType,
    cleanedDefaultLit,
    relSpecs,
    trustedSet,
    explicitUntrustedSet,
  ] = extractDeclarationSanitize(
    name,
    typeStr,
    defaultLiteral,
    section,
    typeAliasSanitize,
  );

  const varType = parseVarType(cleanedType);
  const trustedPaths = trustedSet.size > 0 ? trustedSet : undefined;
  const explicitUntrustedPaths =
    explicitUntrustedSet.size > 0 ? explicitUntrustedSet : undefined;
  if (cleanedDefaultLit === undefined) {
    return [
      { name, varType, loc, trustedPaths, explicitUntrustedPaths },
      undefined,
      relSpecs,
    ];
  }
  const trimmedDefault = cleanedDefaultLit.trim();

  const resolvedForDefault = resolveTypeAliasForDefault(varType, typeAliases);

  if (/^[a-zA-Z_]\w*\.[A-Z_]\w*$/.test(trimmedDefault)) {
    if (isQualifiedEnumVariantContext(varType, trimmedDefault)) {
      const suffix = trimmedDefault
        .slice(trimmedDefault.lastIndexOf(DOT) + 1)
        .trim();
      throw new TemplateSyntaxError(
        `declaration '${name}': invalid enum default '${trimmedDefault}': ` +
          `${ERR_BARE_VARIANT_HINT} '${suffix}' ` +
          `(a qualified 'Type.Variant' is only valid in expressions)`,
      );
    }
    try {
      const defaultValue = parseLiteralOrConst(
        trimmedDefault,
        resolvedForDefault,
        constValues,
      );
      return [
        {
          name,
          varType,
          defaultValue,
          loc,
          trustedPaths,
          explicitUntrustedPaths,
        },
        undefined,
        relSpecs,
      ];
    } catch (err: unknown) {
      if (!(err instanceof TemplateSyntaxError)) {
        throw err;
      }
      return [
        { name, varType, loc, trustedPaths, explicitUntrustedPaths },
        { text: trimmedDefault, varType: resolvedForDefault },
        relSpecs,
      ];
    }
  }

  const defaultValue = parseLiteralOrConst(
    trimmedDefault,
    resolvedForDefault,
    constValues,
  );
  return [
    {
      name,
      varType,
      defaultValue,
      loc,
      trustedPaths,
      explicitUntrustedPaths,
    },
    undefined,
    relSpecs,
  ];
}

/**
 * Reject type references that resolve to no known type, mirroring the Rust core's
 * `unknown type '<name>'` error. `label` is the error prefix (`declaration 'x'`
 * or `type 'Name'`). A dotted `stem.Type` reference is accepted when `stem` is a
 * declared import (it is resolved once the import is loaded).
 */
export function assertKnownTypeRefs(
  label: string,
  varType: VarType,
  typeAliases: ReadonlyMap<string, VarType>,
  importStems: ReadonlySet<string>,
): void {
  switch (varType.kind) {
    case TYPE_STR:
    case TYPE_BOOL:
    case TYPE_INT:
    case TYPE_INT_RANGE:
    case TYPE_INT_ENUM:
    case TYPE_FLOAT:
    case TYPE_FLOAT_RANGE:
    case TYPE_UNTYPED_LIST:
      return;
    case TYPE_ALIAS: {
      const ref = varType.name;
      if (typeAliases.has(ref)) return;
      const dotIdx = ref.indexOf(DOT);
      if (dotIdx !== -1 && importStems.has(ref.slice(0, dotIdx))) return;
      throw new TemplateSyntaxError(`${label}: unknown type '${ref}'`);
    }
    case TYPE_LIST:
    case TYPE_STRUCT:
    case TYPE_TMPL:
      for (const field of varType.fields) {
        assertKnownTypeRefs(label, field.varType, typeAliases, importStems);
      }
      return;
    case TYPE_SCALAR_LIST:
      assertKnownTypeRefs(label, varType.elementType, typeAliases, importStems);
      return;
    case TYPE_OPTION:
      assertKnownTypeRefs(label, varType.innerType, typeAliases, importStems);
      return;
    case TYPE_ENUM:
      for (const variant of varType.variants) {
        for (const field of variant.fields) {
          assertKnownTypeRefs(label, field.varType, typeAliases, importStems);
        }
      }
      return;
  }
}

/** Parse `Name = type` for type aliases. */
export function parseTypeAlias(
  raw: string,
  typeAliasSanitize?: TypeAliasSanitize,
): [string, VarType, Map<string, SanitizeSpec>, Set<string>] {
  const cleaned = stripStringLiteral(raw);
  const eqIdx = cleaned.indexOf(EQUALS);
  if (eqIdx === -1) {
    throw new TemplateSyntaxError(
      `type alias must have form 'Name = type': '${raw}'`,
    );
  }
  const name = stripStringLiteral(cleaned.slice(0, eqIdx).trim());
  const typeStr = cleaned.slice(eqIdx + 1).trim();
  const [cleanedType, , relSpecs, , explicitUntrustedPaths] =
    extractDeclarationSanitize(
      name,
      typeStr,
      undefined,
      "param",
      typeAliasSanitize,
    );
  return [name, parseVarType(cleanedType), relSpecs, explicitUntrustedPaths];
}

/** Parse `NAME = type := value` for constants. */
export function parseConstDecl(
  raw: string,
  constValues?: ReadonlyMap<string, Value>,
  loc?: VarDecl["loc"],
  typeAliases?: ReadonlyMap<string, VarType>,
): VarDecl {
  return parseParamDecl(raw, constValues, "const", undefined, loc, typeAliases);
}

/** Parse `NAME = type [:= value]` for `env:` declarations (trusted by default, honoring explicit `untrusted` / `| sanitize`). */
export function parseEnvDeclDeferred(
  raw: string,
  constValues?: ReadonlyMap<string, Value>,
  typeAliasSanitize?: TypeAliasSanitize,
  loc?: VarDecl["loc"],
  typeAliases?: ReadonlyMap<string, VarType>,
): [VarDecl, Map<string, SanitizeSpec>] {
  const [decl, , relSpecs] = parseParamDeclDeferred(
    raw,
    constValues,
    "env",
    typeAliasSanitize,
    loc,
    typeAliases,
  );
  return [decl, relSpecs];
}

/** Parse `"[stem](path.tmpl.md)"` for imports. */
export function parseImportDecl(raw: string): ImportDecl {
  const unquoted = stripStringLiteral(raw);
  const match = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(unquoted);
  if (!match?.[1] || !match[2]) {
    throw new TemplateSyntaxError(
      `import must be in format "[stem](path.tmpl.md)": '${raw}'`,
    );
  }
  const stem = match[1];
  const path = match[2].trim();
  if (!isValidPathPrefix(path)) {
    throw new TemplateSyntaxError(
      `import path must begin with './', '../', or '/': '${path}'`,
    );
  }
  return { stem, path };
}
