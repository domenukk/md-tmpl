/**
 * Template error types.
 *
 * Mirrors the Rust `TemplateError` enum and the Python exception hierarchy.
 * All errors extend `TemplateError` (which extends `Error`) so callers
 * can catch the base class or specific subclasses.
 *
 * @module
 */

/**
 * Stable, machine-readable error kind identifiers.
 *
 * These mirror the Rust core's `ErrorKind::as_str()` values and the Go
 * binding's `Kind*` constants. They are part of the public contract and must
 * not change between releases. The empty string `""` is the
 * unknown/unclassified sentinel (matching the Go binding's `KindUnknown`).
 */
export type ErrorKind =
  | "io"
  | "undefined_variable"
  | "syntax"
  | "missing_params"
  | "type_mismatch"
  | "unknown_filter"
  | "include_not_found"
  | "declarations_mutated"
  | "extra_params"
  | "panic"
  | "assertion_failed"
  | "arithmetic_error";

/** Base class for all template errors. */
export class TemplateError extends Error {
  /**
   * Stable, machine-readable identifier for this error's kind.
   *
   * Empty string `""` denotes an unknown/unclassified error.
   */
  readonly kind: ErrorKind | "";

  constructor(message: string, kind: ErrorKind | "" = "") {
    super(message);
    this.name = "TemplateError";
    this.kind = kind;
  }
}

/** Raised when template source contains syntax errors. */
export class TemplateSyntaxError extends TemplateError {
  /** 1-based, file-absolute line of the offending source (when known). */
  readonly line?: number;
  /** 1-based column of the offending source (when known). */
  readonly column?: number;
  /** The offending source line (when known). */
  readonly snippet?: string;
  /** The message without the `(line N, --> snippet)` location suffix. */
  readonly baseMessage: string;

  constructor(
    message: string,
    line?: number,
    column?: number,
    snippet?: string,
    kind: ErrorKind = "syntax",
  ) {
    const formattedMessage =
      line !== undefined
        ? `${message} (line ${String(line)}${snippet ? `, --> ${snippet}` : ""})`
        : message;
    super(formattedMessage, kind);
    this.name = "TemplateSyntaxError";
    this.baseMessage = message;
    this.line = line;
    this.column = column;
    this.snippet = snippet;
  }
}

/** Raised when required parameters are not provided at render time. */
export class MissingParamsError extends TemplateError {
  readonly missing: readonly string[];

  constructor(missing: readonly string[]) {
    super(
      `missing required parameter(s): ${missing.join(", ")}`,
      "missing_params",
    );
    this.name = "MissingParamsError";
    this.missing = missing;
  }
}

/** Raised when a parameter value has the wrong type. */
export class TypeMismatchError extends TemplateError {
  readonly path: string;
  readonly expected: string;
  readonly actual: string;

  constructor(path: string, expected: string, actual: string) {
    super(
      `type mismatch at '${path}': expected ${expected}, got ${actual}`,
      "type_mismatch",
    );
    this.name = "TypeMismatchError";
    this.path = path;
    this.expected = expected;
    this.actual = actual;
  }
}

/** Raised when undeclared parameters are provided at render time. */
export class ExtraParamsError extends TemplateError {
  readonly extra: readonly string[];

  constructor(extra: readonly string[]) {
    super(`extra undeclared parameter(s): ${extra.join(", ")}`, "extra_params");
    this.name = "ExtraParamsError";
    this.extra = extra;
  }
}

/** Raised when an undefined variable is referenced during rendering. */
export class UndefinedVariableError extends TemplateError {
  readonly variable: string;

  constructor(variable: string) {
    super(`undefined variable: ${variable}`, "undefined_variable");
    this.name = "UndefinedVariableError";
    this.variable = variable;
  }
}

/**
 * Raised when an unknown filter is used.
 *
 * Found while compiling a template, it is a located syntax error: `kind` is
 * `"syntax"`, the message is `unknown filter '<name>'`, and `line` / `snippet`
 * point at the expression — exactly like the Rust, Python, Go, and WASM
 * backends. Only a filter first encountered while rendering (no source
 * location) reports `kind` `"unknown_filter"`, matching Rust's
 * `TemplateError::UnknownFilter`. Either way it is an instance of
 * `TemplateSyntaxError` and carries the filter name in `filter`.
 */
export class UnknownFilterError extends TemplateSyntaxError {
  /** The unknown filter name. */
  readonly filter: string;

  constructor(
    filter: string,
    line?: number,
    column?: number,
    snippet?: string,
  ) {
    const located = line !== undefined;
    super(
      located ? `unknown filter '${filter}'` : `unknown filter: ${filter}`,
      line,
      column,
      snippet,
      located ? "syntax" : "unknown_filter",
    );
    this.name = "UnknownFilterError";
    this.filter = filter;
  }
}

/** Raised when a {% panic(...) %} statement is executed during rendering. */
export class TemplatePanicError extends TemplateError {
  constructor(message: string) {
    super(`template panic: ${message}`, "panic");
    this.name = "TemplatePanicError";
  }
}

/** Raised when a {% assert COND : "message" %} guard evaluates to false. */
export class AssertionFailedError extends TemplateError {
  readonly condition: string;
  readonly assertionMessage: string;

  constructor(condition: string, assertionMessage: string) {
    super(
      `assertion failed (${condition}): ${assertionMessage}`,
      "assertion_failed",
    );
    this.name = "AssertionFailedError";
    this.condition = condition;
    this.assertionMessage = assertionMessage;
  }
}

/** Raised when checked condition arithmetic fails (division by zero, overflow, NaN). */
export class TemplateArithmeticError extends TemplateError {
  readonly details: string;

  constructor(details: string) {
    super(`arithmetic error: ${details}`, "arithmetic_error");
    this.name = "TemplateArithmeticError";
    this.details = details;
  }
}

/**
 * Raised when an included template file cannot be found or loaded.
 *
 * Mirrors the Rust core's `TemplateError::IncludeNotFound`.
 */
export class IncludeNotFoundError extends TemplateError {
  /** The include path that could not be resolved. */
  readonly include: string;

  constructor(include: string) {
    super(`include not found: ${include}`, "include_not_found");
    this.name = "IncludeNotFoundError";
    this.include = include;
  }
}

/**
 * Raised when a runtime-reloaded template's parameter declarations differ
 * from the compile-time contract.
 *
 * The frontmatter `params:` block is part of the compile-time contract and
 * must not be changed. Mirrors the Rust core's
 * `TemplateError::DeclarationsMutated`.
 */
export class DeclarationsMutatedError extends TemplateError {
  /** Human-readable description of what changed. */
  readonly details: string;

  constructor(details: string) {
    super(
      `template parameter declarations were modified at runtime: ${details}. ` +
        "The frontmatter `params:` block is part of the compile-time " +
        "contract and must not be changed",
      "declarations_mutated",
    );
    this.name = "DeclarationsMutatedError";
    this.details = details;
  }
}
