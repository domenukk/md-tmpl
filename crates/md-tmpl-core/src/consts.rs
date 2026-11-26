//! Shared string constants for the template engine.
//!
//! Every string that appears as a magic literal in more than one module
//! or defines core syntax/grammar is defined here once.

// -- Built-in function names --------------------------------------------------

/// Name of the loop-index function: `idx(binding)`.
pub(crate) const FN_IDX: &str = "idx";

/// Name of the length function: `len(expr)`.
pub(crate) const FN_LEN: &str = "len";

/// Name of the explicit kind/variant-name function: `kind(expr)`.
pub(crate) const FN_KIND: &str = "kind";
/// Prefix for detecting `kind(...)` calls in expressions: `"kind("`.
pub(crate) const FN_KIND_PREFIX: &str = "kind(";
/// Name of the enum variants list function: `kinds(expr)`.
pub(crate) const FN_KINDS: &str = "kinds";

/// Name of the option-presence function: `has(expr)`.
pub(crate) const FN_HAS: &str = "has";

/// Name of the explicit trust opt-out function: `unsafe_trust(expr)`.
pub(crate) const FN_UNSAFE_TRUST: &str = "unsafe_trust";

/// All built-in function names.
///
/// Used by static analysis to avoid treating function names as variable
/// references (e.g. `idx` in `idx(item)` is not a variable).
pub(crate) const BUILTIN_FUNCTIONS: &[&str] =
    &[FN_IDX, FN_LEN, FN_KIND, FN_KINDS, FN_HAS, FN_UNSAFE_TRUST];

// -- Filter names -------------------------------------------------------------

/// Name of the `upper` filter.
pub(crate) const FILTER_UPPER: &str = "upper";
/// Name of the `lower` filter.
pub(crate) const FILTER_LOWER: &str = "lower";
/// Name of the `trim` filter.
pub(crate) const FILTER_TRIM: &str = "trim";
/// Name of the `fixed` filter.
pub(crate) const FILTER_FIXED: &str = "fixed";
/// Name of the `join` filter.
pub(crate) const FILTER_JOIN: &str = "join";
/// Name of the `limit` filter.
pub(crate) const FILTER_LIMIT: &str = "limit";
/// Name of the `add` filter.
pub(crate) const FILTER_ADD: &str = "add";
/// Name of the `sub` filter.
pub(crate) const FILTER_SUB: &str = "sub";
/// Name of the `escape_xml` filter.
pub(crate) const FILTER_ESCAPE_XML: &str = "escape_xml";
/// Short alias for the `escape_xml` filter: `xml`.
pub(crate) const FILTER_XML: &str = "xml";
/// Name of the `escape_json` filter.
pub(crate) const FILTER_ESCAPE_JSON: &str = "escape_json";
/// Name of the `tojson` filter.
pub(crate) const FILTER_TOJSON: &str = "tojson";
/// Underscore alias for the `tojson` filter: `to_json`.
pub(crate) const FILTER_TO_JSON: &str = "to_json";
/// Short alias for the `tojson` filter: `json`.
pub(crate) const FILTER_JSON: &str = "json";
/// Special loop variable name: `loop`.
pub const LOOP: &str = "loop";
/// `loop.first` property.
pub const LOOP_FIRST: &str = "first";
/// `loop.last` property.
pub const LOOP_LAST: &str = "last";
/// `loop.index0` property (0-based).
pub const LOOP_INDEX0: &str = "index0";
/// `loop.index` property (1-based).
pub const LOOP_INDEX: &str = "index";
/// `loop.length` property.
pub const LOOP_LENGTH: &str = "length";
/// `loop.len` alias for `loop.length`.
pub const LOOP_LEN: &str = "len";
/// Name of the `sanitize_tokens` filter.
pub(crate) const FILTER_SANITIZE_TOKENS: &str = "sanitize_tokens";
/// Name of the `fence` filter.
pub(crate) const FILTER_FENCE: &str = "fence";
/// Name of the `quarantine` filter.
pub(crate) const FILTER_QUARANTINE: &str = "quarantine";
/// Name of the unified `sanitize` filter.
pub(crate) const FILTER_SANITIZE: &str = "sanitize";
/// Name of the explicit trust opt-out filter: `unsafe_trust`.
pub(crate) const FILTER_UNSAFE_TRUST: &str = "unsafe_trust";
/// Name of the `truncate` filter.
pub(crate) const FILTER_TRUNCATE: &str = "truncate";
/// Name of the `truncate_middle` filter alias.
pub(crate) const FILTER_TRUNCATE_MIDDLE: &str = "truncate_middle";
/// Keyword prefix for untrusted type annotations: `untrusted`.
pub(crate) const TYPE_UNTRUSTED: &str = "untrusted";
/// Keyword prefix for trusted type annotations: `trusted`.
pub(crate) const TYPE_TRUSTED: &str = "trusted";
/// Keyword prefix for `unsafe_trust` type annotations: `unsafe_trust`.
pub(crate) const TYPE_UNSAFE_TRUST: &str = "unsafe_trust";

// -- Enum tag key -------------------------------------------------------------

/// Struct key used for internally-tagged enum variants:
/// `{"__kind__": "VariantName", ...}`.
///
/// Uses a dunder prefix to avoid collisions with user-defined field names.
pub const ENUM_TAG_KEY: &str = "__kind__";
/// Struct key used for enum variant lists: `__variants__`.
pub const ENUM_VARIANTS_KEY: &str = "__variants__";

// -- Expression syntax chars --------------------------------------------------

/// Opening parenthesis for function calls: `idx(item)`, `len(items)`.
pub const PAREN_OPEN: char = '(';
/// Closing parenthesis for function calls.
pub const PAREN_CLOSE: char = ')';
/// Dot separator for dotted path expressions: `item.label`.
pub const PATH_SEP: char = '.';
/// Pipe separator for filter chains: `{{ name | upper }}`.
pub const PIPE: char = '|';
/// Opening angle bracket for embed literals: `<file.txt>`.
pub const ANGLE_OPEN: char = '<';
/// Closing angle bracket for delimiters: `>`.
pub const ANGLE_CLOSE: char = '>';
/// Opening square bracket for delimiters: `[`.
pub const BRACKET_OPEN: char = '[';
/// Closing square bracket for delimiters: `]`.
pub const BRACKET_CLOSE: char = ']';
/// Opening brace character: `{`.
pub const BRACE_OPEN: char = '{';
/// Closing brace character: `}`.
pub const BRACE_CLOSE: char = '}';
/// Comma separator: `,`.
pub const COMMA: char = ',';
/// Colon separator: `:`.
pub const COLON: char = ':';
/// Equals separator: `=`.
pub const EQUALS: char = '=';
/// Slash separator: `/`.
pub const SLASH: char = '/';
/// Absolute path prefix: `/`.
pub const PATH_PREFIX_SLASH: &str = "/";
/// Relative current directory prefix: `./`.
pub const PATH_PREFIX_CUR: &str = "./";
/// Relative parent directory prefix: `../`.
pub const PATH_PREFIX_PARENT: &str = "../";
/// Windows relative current directory prefix: `.\`.
pub const PATH_PREFIX_CUR_WIN: &str = ".\\";
/// Windows relative parent directory prefix: `..\`.
pub const PATH_PREFIX_PARENT_WIN: &str = "..\\";
/// Windows UNC / extended-length path prefix: `\\`.
pub const PATH_PREFIX_UNC: &str = "\\\\";
/// Backslash separator: `\`.
pub const BACKSLASH: char = '\\';
/// Newline character: `\n`.
pub const CHAR_NEWLINE: char = '\n';
/// Carriage return character: `\r`.
pub const CHAR_CR: char = '\r';
/// Space character: `' '`.
pub const CHAR_SPACE: char = ' ';
/// Tab character: `\t`.
pub const CHAR_TAB: char = '\t';

/// Newline string literal: `"\n"`.
pub const STR_NEWLINE: &str = "\n";
/// Double newline string literal: `"\n\n"`.
pub const STR_DOUBLE_NEWLINE: &str = "\n\n";
/// Carriage return + newline string literal: `"\r\n"`.
pub const STR_CRLF: &str = "\r\n";

/// Normalize CRLF (`\r\n`) line endings to LF (`\n`).
///
/// Borrows `source` without allocating when it already uses LF line endings.
#[must_use]
pub fn normalize_line_endings(source: &str) -> alloc::borrow::Cow<'_, str> {
    tmpl_core::yaml::normalize_crlf(source)
}

/// Returns `true` if `path` starts with a Windows drive-letter absolute prefix
/// such as `C:\` or `C:/`.
fn is_windows_drive_abs(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Check if a resolved path starts with `/`, `./`, `../`, `.\`, `..\`,
/// a UNC prefix `\\`, or a Windows drive-letter absolute path (`C:\` / `C:/`).
#[must_use]
pub fn is_valid_resolved_path(path: &str) -> bool {
    path.starts_with(PATH_PREFIX_SLASH)
        || path.starts_with(PATH_PREFIX_CUR)
        || path.starts_with(PATH_PREFIX_PARENT)
        || path.starts_with(PATH_PREFIX_CUR_WIN)
        || path.starts_with(PATH_PREFIX_PARENT_WIN)
        || path.starts_with(PATH_PREFIX_UNC)
        || is_windows_drive_abs(path)
}

/// Check if a path starts with a valid import or include prefix (`/`, `./`, `../`, `.\`, `..\`, or an expression `{{`).
#[must_use]
pub fn is_valid_include_path(path: &str) -> bool {
    is_valid_resolved_path(path) || path.starts_with(EXPR_START)
}

/// Template extension: `.tmpl.md`.
pub const EXT_TMPL_MD: &str = ".tmpl.md";
/// Template extension: `.tmpl`.
pub const EXT_TMPL: &str = ".tmpl";
/// Markdown extension: `.md`.
pub const EXT_MD: &str = ".md";
/// Block list item separator: ` - `.
pub const LIST_BLOCK_SEP: &str = " - ";
/// Block list item prefix: `- `.
pub const LIST_ITEM_PREFIX: &str = "- ";
/// Double-quote character for string literal delimiters.
pub const QUOTE_DOUBLE: char = '"';
/// Single-quote character for string literal delimiters.
pub const QUOTE_SINGLE: char = '\'';

pub const PAREN_OPEN_BYTE: u8 = b'(';
pub const PAREN_CLOSE_BYTE: u8 = b')';
pub const ANGLE_OPEN_BYTE: u8 = b'<';
pub const ANGLE_CLOSE_BYTE: u8 = b'>';
pub const BRACKET_OPEN_BYTE: u8 = b'[';
pub const BRACKET_CLOSE_BYTE: u8 = b']';
pub const BRACE_OPEN_BYTE: u8 = b'{';
pub const BRACE_CLOSE_BYTE: u8 = b'}';
pub const COLON_BYTE: u8 = b':';
pub const EQUALS_BYTE: u8 = b'=';

// -- Template tag delimiters -------------------------------------------------

/// Delimiter indicating the start of an expression: `{{`.
pub const EXPR_START: &str = "{{";
/// Delimiter indicating the end of an expression: `}}`.
pub(crate) const EXPR_END: &str = "}}";

/// Delimiter indicating the start of a statement: `{%`.
pub(crate) const STMT_START: &str = "{%";
/// Delimiter indicating the end of a statement: `%}`.
pub(crate) const STMT_END: &str = "%}";

/// Delimiter indicating the start of a comment: `{#`.
pub(crate) const COMMENT_START: &str = "{#";
/// Delimiter indicating the end of a comment: `#}`.
pub(crate) const COMMENT_END: &str = "#}";

/// Whitespace control trim marker: `-`.
pub(crate) const TRIM_MARKER: char = '-';

// -- Grammar keywords and tags ------------------------------------------------

/// Spaced for loop tag prefix: `for `.
pub(crate) const TAG_FOR_PREFIX: &str = "for ";
/// Spaced in keyword for loops: ` in `.
pub(crate) const KW_IN_SPACED: &str = " in ";

pub(crate) const OP_EQ: &str = " == ";
pub(crate) const OP_NE: &str = " != ";
pub(crate) const OP_LE: &str = " <= ";
pub(crate) const OP_GE: &str = " >= ";
pub(crate) const OP_LT: &str = " < ";
pub(crate) const OP_GT: &str = " > ";

/// Logical AND operator: `&&`.
pub(crate) const OP_AND: &str = "&&";
/// Logical OR operator: `||`.
pub(crate) const OP_OR: &str = "||";
/// Logical NOT operator: `!`.
pub(crate) const OP_NOT: char = '!';

/// Spaced if statement tag prefix: `if `.
pub(crate) const TAG_IF_PREFIX: &str = "if ";
/// Spaced elif statement tag prefix: `elif `.
pub(crate) const TAG_ELIF_PREFIX: &str = "elif ";
/// Else keyword: `else`.
pub(crate) const KW_ELSE: &str = "else";

/// Raw literal block keyword: `raw`.
pub(crate) const KW_RAW: &str = "raw";
/// Raw custom delimiter assignment prefix: `raw=`.
pub(crate) const KW_RAW_ASSIGN: &str = "raw=";

/// Include keyword: `include`.
pub(crate) const KW_INCLUDE: &str = "include";
/// Include statement prefix: `include `.
pub(crate) const TAG_INCLUDE_PREFIX: &str = "include ";
/// Include `with` override statement prefix: `with `.
pub(crate) const TAG_WITH_PREFIX: &str = "with ";
/// Spaced include `with` override: ` with `.
pub(crate) const TAG_WITH_SPACED: &str = " with ";

/// Inline template tag name: `tmpl `.
pub(crate) const TAG_TMPL_PREFIX: &str = "tmpl ";

/// Match statement tag prefix: `match `.
pub(crate) const TAG_MATCH_PREFIX: &str = "match ";
/// Case arm tag prefix: `case `.
pub(crate) const TAG_CASE_PREFIX: &str = "case ";
/// Spaced case keyword: ` case`.
pub(crate) const TAG_CASE_SPACED: &str = " case";
/// Spaced case keyword for match-as-condition: ` case `.
pub(crate) const KW_CASE_SPACED: &str = " case ";
/// Variant separator in match case arms: `|`.
pub(crate) const VARIANT_SEP: char = '|';
pub(crate) const KW_PANIC: &str = "panic";
pub(crate) const TAG_PANIC_PREFIX: &str = "panic ";
pub(crate) const TAG_PANIC_PAREN: &str = "panic(";
/// Assert statement keyword: `assert`.
pub(crate) const KW_ASSERT: &str = "assert";
/// Assert statement prefix: `assert `.
pub(crate) const TAG_ASSERT_PREFIX: &str = "assert ";
/// Disallowed function-call assert form: `assert(`.
pub(crate) const TAG_ASSERT_PAREN: &str = "assert(";

// -- Closing block tags -------------------------------------------------------

/// Closing tag for `if` statement block: `/if`.
pub(crate) const CLOSE_IF: &str = "/if";
/// Closing tag for `for` statement block: `/for`.
pub(crate) const CLOSE_FOR: &str = "/for";
/// Closing tag for `raw` statement block: `/raw`.
pub(crate) const CLOSE_RAW: &str = "/raw";
/// Closing tag for inline template definition: `/tmpl`.
pub(crate) const CLOSE_TMPL: &str = "/tmpl";
/// Closing tag for match block: `/match`.
pub(crate) const CLOSE_MATCH: &str = "/match";

// -- Markdown Blockquote delimiters -------------------------------------------

/// Blockquote character used to prefix template directives: `>`.
pub(crate) const BLOCKQUOTE_PREFIX: char = '>';
/// Spaced blockquote prefix: `> `.
pub(crate) const BLOCKQUOTE_PREFIX_SPACED: &str = "> ";
/// Compact statement blockquote start: `>{`.
pub(crate) const BLOCKQUOTE_COMPACT_OPEN: &str = ">{";
/// Spaced statement blockquote start: `> {%`.
pub(crate) const BLOCKQUOTE_SPACED_OPEN: &str = "> {%";

// -- Frontmatter YAML delimiters & keys ---------------------------------------

/// YAML frontmatter block delimiter: `---`.
pub(crate) const FM_DELIMITER: &str = "---";
/// YAML frontmatter block delimiter ending line: `\n---`.
pub(crate) const FM_DELIMITER_NEWLINE: &str = "\n---";

/// Frontmatter key for template name: `name:`.
pub(crate) const FM_NAME_PREFIX: &str = "name:";
/// Frontmatter key for template description: `description:`.
pub(crate) const FM_DESC_PREFIX: &str = "description:";
/// Frontmatter key for template parameters: `params:`.
pub(crate) const FM_PARAMS_PREFIX: &str = "params:";
/// Frontmatter key to allow unused declared parameters: `allow_unused:`.
pub(crate) const FM_ALLOW_UNUSED_PREFIX: &str = "allow_unused:";
/// Frontmatter key for custom untrusted-data boundary notice: `sanitize_notice:`.
pub(crate) const FM_SANITIZE_NOTICE_PREFIX: &str = "sanitize_notice:";
/// Frontmatter key for local type aliases: `types:`.
pub(crate) const FM_TYPES_PREFIX: &str = "types:";
/// Frontmatter key for cross-template imports: `imports:`.
pub(crate) const FM_IMPORTS_PREFIX: &str = "imports:";
/// Frontmatter key for global constants: `consts:`.
pub(crate) const FM_CONSTS_PREFIX: &str = "consts:";
/// Frontmatter key for compile-time environment variables: `env:`.
pub(crate) const FM_ENV_PREFIX: &str = "env:";
/// Frontmatter key for compile-time verification defaults: `test-defaults:`.
pub(crate) const FM_TEST_DEFAULTS_PREFIX: &str = "test-defaults:";
/// Frontmatter key for compile-time verification matrix: `test-matrix:`.
pub(crate) const FM_TEST_MATRIX_PREFIX: &str = "test-matrix:";
/// Frontmatter full-line comment prefix: `#`.
///
/// A line whose first non-whitespace character is `#` is treated as a
/// documentation comment inside the frontmatter block. It is ignored during
/// parsing and, crucially, does not terminate an in-progress block list.
pub(crate) const FM_COMMENT_PREFIX: char = '#';

// -- Type annotations ---------------------------------------------------------

/// Type name for strings: `str`.
pub(crate) const TYPE_STR: &str = "str";
/// Type name for booleans: `bool`.
pub(crate) const TYPE_BOOL: &str = "bool";
/// Type name for integers: `int`.
pub(crate) const TYPE_INT: &str = "int";
/// Type name for floating point numbers: `float`.
pub(crate) const TYPE_FLOAT: &str = "float";
/// Type name for lists: `list`.
pub(crate) const TYPE_LIST: &str = "list";
/// Type name for structs: `struct`.
pub(crate) const TYPE_STRUCT: &str = "struct";
/// Type name for enums: `enum`.
pub(crate) const TYPE_ENUM: &str = "enum";
/// Type name for templates: `tmpl`.
pub(crate) const TYPE_TMPL: &str = "tmpl";
/// Type name for none/null: `none`.
pub(crate) const TYPE_NONE: &str = "none";

/// Type prefix for constrained integers: `int(`.
pub(crate) const TYPE_INT_PREFIX: &str = "int(";
/// Type prefix for closed-domain integer enums: `int enum(`.
pub(crate) const TYPE_INT_ENUM_PREFIX: &str = "int enum(";
/// Type prefix for constrained floats: `float(`.
pub(crate) const TYPE_FLOAT_PREFIX: &str = "float(";
/// Type prefix for lists with parentheses: `list(`.
pub(crate) const TYPE_LIST_PREFIX: &str = "list(";
/// Type prefix for structs with parentheses: `struct(`.
pub(crate) const TYPE_STRUCT_PREFIX: &str = "struct(";
/// Type prefix for structs with angle brackets: `struct<`.
pub(crate) const TYPE_STRUCT_ANGLE_PREFIX: &str = "struct<";
/// Type prefix for structs with square brackets: `struct[`.
pub(crate) const TYPE_STRUCT_BRACKET_PREFIX: &str = "struct[";
/// Type prefix for structs with trailing space: `struct `.
pub(crate) const TYPE_STRUCT_SPACE_PREFIX: &str = "struct ";
/// Type prefix for enums with parentheses: `enum(`.
pub(crate) const TYPE_ENUM_PREFIX: &str = "enum(";
/// Type prefix for templates with parentheses: `tmpl(`.
pub(crate) const TYPE_TMPL_PREFIX: &str = "tmpl(";
/// Type name for options: `option`.
pub(crate) const TYPE_OPTION: &str = "option";
/// Type prefix for options with parentheses: `option(`.
pub(crate) const TYPE_OPTION_PREFIX: &str = "option(";

/// Variant name for the `Some` variant of `option(T)`.
pub const OPTION_SOME: &str = "Some";
/// Variant name for the `None` variant of `option(T)`.
pub const OPTION_NONE: &str = "None";
/// Field name for the inner value of `option(T)`'s `Some` variant.
pub const OPTION_VAL_FIELD: &str = "val";
/// Wildcard/default pattern in match arms: `_`.
pub const MATCH_DEFAULT: &str = "_";

// -- Variable prefixes --------------------------------------------------------

/// Prefix for constant references: `consts.`.
pub(crate) const PREFIX_CONSTS_DOT: &str = "consts.";
/// Prefix for runtime options: `opts.`.
pub(crate) const PREFIX_OPTS_DOT: &str = "opts.";
/// Prefix for runtime options (alias): `options.`.
pub(crate) const PREFIX_OPTIONS_DOT: &str = "options.";
/// Prefix for parameter references: `params.`.
pub(crate) const PREFIX_PARAMS_DOT: &str = "params.";

// -- Literals -----------------------------------------------------------------

/// Boolean true literal: `true`.
pub(crate) const LIT_TRUE: &str = "true";
/// Boolean false literal: `false`.
pub(crate) const LIT_FALSE: &str = "false";

/// Try to strip balanced quotes from a string literal token.
///
/// Returns `Some(inner)` if `token` is a valid quoted string literal
/// (`"..."` or `'...'`), otherwise `None`.
#[must_use]
pub fn strip_string_literal(token: &str) -> Option<&str> {
    if token.len() >= 2
        && ((token.starts_with(QUOTE_DOUBLE) && token.ends_with(QUOTE_DOUBLE))
            || (token.starts_with(QUOTE_SINGLE) && token.ends_with(QUOTE_SINGLE)))
    {
        return Some(&token[1..token.len() - 1]);
    }
    None
}

/// Unescape the inner content of a string literal (surrounding quotes already
/// stripped) using md-tmpl's uniform escape rules.
///
/// Recognized escapes:
/// - `\\` → `\`
/// - `\"` → `"`
/// - `\'` → `'`
///
/// Any other backslash sequence `\X` is preserved VERBATIM (both the backslash
/// and `X` are kept), so pre-existing strings containing literal backslashes
/// (e.g. `\n`, `c:\path`) are unaffected. A trailing lone backslash is kept.
#[must_use]
pub fn unescape_string_literal(inner: &str) -> alloc::string::String {
    use alloc::string::{String, ToString};
    // Fast path: no backslash means nothing to unescape.
    if !inner.contains(BACKSLASH) {
        return inner.to_string();
    }
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == BACKSLASH {
            match chars.next() {
                Some(QUOTE_DOUBLE) => out.push(QUOTE_DOUBLE),
                Some(QUOTE_SINGLE) => out.push(QUOTE_SINGLE),
                // A `\\` escape, or a trailing lone backslash — keep one backslash.
                Some(BACKSLASH) | None => out.push(BACKSLASH),
                // Unknown escape — keep the backslash and the following char.
                Some(other) => {
                    out.push(BACKSLASH);
                    out.push(other);
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

// -- Error messages -----------------------------------------------------------

/// Error when attempting to insert the reserved `__kind__` discriminant key into a root `Context`.
pub(crate) const ERR_RESERVED_ENUM_TAG_KEY: &str = "cannot set reserved internal key '__kind__' directly in Context — use enum types in the template frontmatter instead";
/// Error when frontmatter block is missing.
/// Error for `unsafe_trust` used as a declaration modifier (`x = unsafe_trust str`,
/// `x = str | unsafe_trust`): trust is declared with `trusted`, and `unsafe_trust`
/// declassifies a single emission.
pub(crate) const ERR_UNSAFE_TRUST_DECLARATION: &str = "'unsafe_trust' marks a single emission, not a declaration: declare 'trusted str' for values the host vouches for, or write 'unsafe_trust(x)' where the value is emitted";
pub(crate) const ERR_MISSING_FM: &str =
    "missing mandatory YAML frontmatter block (starts with ---)";
/// Error when frontmatter block is unclosed.
pub(crate) const ERR_UNCLOSED_FM: &str = "unclosed YAML frontmatter block";
/// Prefix for undeclared variable references error.
pub(crate) const ERR_UNDECLARED_PREFIX: &str = "undeclared variable(s) referenced in body: ";

/// Error when a param is named after a reserved keyword.
pub(crate) const ERR_RESERVED_KEYWORD: &str = "reserved keyword used as name";
/// Error when two params have the same name.
pub(crate) const ERR_DUPLICATE_PARAM: &str = "duplicate parameter name";
/// Error when a `types:` entry has a duplicate name.
pub(crate) const ERR_DUPLICATE_TYPE_ALIAS: &str = "duplicate type alias";
/// Error when a `types:` entry shadows a built-in type name.
pub(crate) const ERR_BUILTIN_SHADOW: &str = "type alias shadows built-in type name";
/// Error when a type alias and param name collide in `PascalCase`.
pub(crate) const ERR_TYPE_PARAM_CONFLICT: &str =
    "type alias name conflicts with parameter name (PascalCase collision)";
/// Error for circular import chains.
#[cfg(feature = "std")]
pub(crate) const ERR_CIRCULAR_IMPORT: &str = "circular import detected";
/// Error when a type alias name shadows an import alias (stem).
pub(crate) const ERR_TYPE_SHADOWS_IMPORT: &str = "type alias shadows import alias";
/// Error when a param's `PascalCase` name shadows an import alias.
pub(crate) const ERR_PARAM_SHADOWS_IMPORT: &str =
    "parameter name (PascalCase) shadows import alias";
pub(crate) const ERR_UNUSED_TYPE_ALIAS: &str = "unused type alias";
/// Error when a constant name is duplicated.
pub(crate) const ERR_DUPLICATE_CONST: &str = "duplicate constant name";
/// Error when a param and a const share the same name.
pub(crate) const ERR_PARAM_CONST_CONFLICT: &str = "parameter name conflicts with constant name";
/// Error suffix when a for-loop binding shadows a declared name:
/// `for-loop binding '<name>' shadows a declared name (...)`.
pub(crate) const ERR_FOR_BINDING_SHADOWS: &str =
    "shadows a declared name (param, const, env, import stem, or inline template)";
/// Error when a `{% %}` tag starts a line without a blockquote `>` prefix.
pub(crate) const ERR_BARE_STMT_TAG: &str =
    "statement tag at line start must be blockquote-prefixed with '> '";
/// Error when a `{# #}` comment starts a line without a blockquote `>` prefix.
pub(crate) const ERR_BARE_COMMENT: &str =
    "comment at line start must be blockquote-prefixed with '> '";
/// Error when compound type uses angle or square brackets instead of parentheses.
pub(crate) const ERR_COMPOUND_BRACKETS_PROHIBITED: &str =
    "must use parentheses (...); angle brackets <...> and square brackets [...] are prohibited";

/// Built-in type names, pattern-syntax keywords, and internal keys that cannot
/// be used as user-defined names (params, consts, type aliases, import stems).
///
/// - Type names: `str`, `bool`, `int`, `float`, `list`, `struct`, `enum`, `tmpl`, `option`
/// - Namespace: `params`
/// - Pattern keywords: `true`, `false`, `Some`, `None`, `_` — used in `{% case %}` arms
/// - Internal keys: `__kind__`, `__variants__` — used for enum variant tagging
/// - Codegen collision guards: `__self`, `__Self`, `__super`, `__crate` — Rust
///   codegen renames `self` → `__self` etc. because these cannot be raw
///   identifiers; the mangled names are reserved to prevent collisions.
pub(crate) const RESERVED_NAMES: &[&str] = &[
    // Type names
    TYPE_LIST,
    TYPE_STRUCT,
    TYPE_ENUM,
    TYPE_TMPL,
    TYPE_OPTION,
    TYPE_STR,
    TYPE_INT,
    TYPE_FLOAT,
    TYPE_BOOL,
    // Namespace
    "params",
    // Pattern-syntax keywords (match/case arm labels)
    LIT_TRUE,
    LIT_FALSE,
    OPTION_SOME,
    OPTION_NONE,
    MATCH_DEFAULT,
    // Internal enum keys
    ENUM_TAG_KEY,
    ENUM_VARIANTS_KEY,
    // Codegen collision guards — Rust codegen renames `self` → `__self` etc.
    // because these cannot be raw identifiers.  Reserve the mangled names so
    // that a user-defined `__self` param doesn't collide with the rename.
    "__self",
    "__Self",
    "__super",
    "__crate",
];

/// Strip an optional leading namespace prefix (`params.`, `opts.`, `options.`, or `consts.`,
/// including whitespace around `.`) from `raw`, returning the trimmed remainder when non-empty.
#[inline]
#[must_use]
pub(crate) fn strip_namespace_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some((head, rest)) = trimmed.split_once(PATH_SEP) {
        let head_trimmed = head.trim();
        let rest_trimmed = rest.trim();
        if !rest_trimmed.is_empty()
            && matches!(head_trimmed, "params" | "opts" | "options" | "consts")
        {
            return rest_trimmed;
        }
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- strip_string_literal -------------------------------------------------

    #[test]
    fn strip_double_quoted_string() {
        assert_eq!(strip_string_literal("\"hello\""), Some("hello"));
    }

    #[test]
    fn strip_single_quoted_string() {
        assert_eq!(strip_string_literal("'world'"), Some("world"));
    }

    #[test]
    fn strip_empty_double_quoted_string() {
        assert_eq!(strip_string_literal("\"\""), Some(""));
    }

    #[test]
    fn strip_empty_single_quoted_string() {
        assert_eq!(strip_string_literal("''"), Some(""));
    }

    #[test]
    fn strip_unquoted_string_returns_none() {
        assert_eq!(strip_string_literal("hello"), None);
    }

    #[test]
    fn strip_mismatched_quotes_returns_none() {
        assert_eq!(strip_string_literal("\"hello'"), None);
        assert_eq!(strip_string_literal("'hello\""), None);
    }

    #[test]
    fn strip_single_quote_char_returns_none() {
        assert_eq!(strip_string_literal("\""), None);
        assert_eq!(strip_string_literal("'"), None);
    }

    #[test]
    fn strip_empty_input_returns_none() {
        assert_eq!(strip_string_literal(""), None);
    }

    #[test]
    fn strip_quoted_string_with_spaces() {
        assert_eq!(strip_string_literal("\"hello world\""), Some("hello world"));
        assert_eq!(strip_string_literal("'hello world'"), Some("hello world"));
    }

    #[test]
    fn strip_quoted_string_with_inner_quotes() {
        // Inner quotes of the opposite kind are preserved.
        assert_eq!(strip_string_literal("\"it's\""), Some("it's"));
        assert_eq!(strip_string_literal("'say \"hi\"'"), Some("say \"hi\""));
    }

    // -- RESERVED_NAMES -------------------------------------------------------

    #[test]
    fn reserved_names_contains_type_names() {
        for name in &[
            "list", "struct", "enum", "tmpl", "option", "str", "int", "float", "bool",
        ] {
            assert!(
                RESERVED_NAMES.contains(name),
                "{name} should be in RESERVED_NAMES"
            );
        }
    }

    #[test]
    fn reserved_names_contains_params() {
        assert!(RESERVED_NAMES.contains(&"params"));
    }

    #[test]
    fn reserved_names_contains_pattern_keywords() {
        for name in &["true", "false", "Some", "None", "_"] {
            assert!(
                RESERVED_NAMES.contains(name),
                "{name} should be in RESERVED_NAMES"
            );
        }
    }

    #[test]
    fn reserved_names_contains_internal_keys() {
        for name in &[ENUM_TAG_KEY, ENUM_VARIANTS_KEY] {
            assert!(
                RESERVED_NAMES.contains(name),
                "{name} should be in RESERVED_NAMES"
            );
        }
    }

    // -- BUILTIN_FUNCTIONS ----------------------------------------------------

    #[test]
    fn builtin_functions_contains_expected_entries() {
        assert!(BUILTIN_FUNCTIONS.contains(&"idx"));
        assert!(BUILTIN_FUNCTIONS.contains(&"len"));
        assert!(BUILTIN_FUNCTIONS.contains(&"kind"));
        assert!(BUILTIN_FUNCTIONS.contains(&"kinds"));
        assert!(BUILTIN_FUNCTIONS.contains(&"has"));
        assert!(BUILTIN_FUNCTIONS.contains(&"unsafe_trust"));
    }

    #[test]
    fn builtin_functions_length() {
        assert_eq!(BUILTIN_FUNCTIONS.len(), 6);
    }

    // -- Delimiter constants --------------------------------------------------

    #[test]
    fn expr_delimiters() {
        assert_eq!(EXPR_START, "{{");
        assert_eq!(EXPR_END, "}}");
    }

    #[test]
    fn stmt_delimiters() {
        assert_eq!(STMT_START, "{%");
        assert_eq!(STMT_END, "%}");
    }

    #[test]
    fn comment_delimiters() {
        assert_eq!(COMMENT_START, "{#");
        assert_eq!(COMMENT_END, "#}");
    }

    #[test]
    fn closing_block_tags() {
        assert_eq!(CLOSE_IF, "/if");
        assert_eq!(CLOSE_FOR, "/for");
        assert_eq!(CLOSE_RAW, "/raw");
        assert_eq!(CLOSE_TMPL, "/tmpl");
        assert_eq!(CLOSE_MATCH, "/match");
    }

    #[test]
    fn frontmatter_delimiter() {
        assert_eq!(FM_DELIMITER, "---");
    }

    #[test]
    fn enum_tag_key_value() {
        assert_eq!(ENUM_TAG_KEY, "__kind__");
    }

    #[test]
    fn syntax_chars() {
        assert_eq!(PAREN_OPEN, '(');
        assert_eq!(PAREN_CLOSE, ')');
        assert_eq!(PATH_SEP, '.');
        assert_eq!(PIPE, '|');
        assert_eq!(QUOTE_DOUBLE, '"');
        assert_eq!(QUOTE_SINGLE, '\'');
    }

    #[test]
    fn test_is_valid_include_path() {
        assert!(is_valid_include_path("./file.tmpl.md"));
        assert!(is_valid_include_path("../file.tmpl.md"));
        assert!(is_valid_include_path(".\\file.tmpl.md"));
        assert!(is_valid_include_path("..\\file.tmpl.md"));
        assert!(is_valid_include_path("/file.tmpl.md"));
        assert!(is_valid_include_path(r"C:\prompts\file.tmpl.md"));
        assert!(is_valid_include_path("c:/prompts/file.tmpl.md"));
        assert!(is_valid_include_path(r"\\server\share\file.tmpl.md"));
        assert!(is_valid_include_path(r"\\?\C:\prompts\file.tmpl.md"));
        assert!(is_valid_include_path("{{ consts.DIR }}/file.tmpl.md"));
        assert!(!is_valid_include_path("file.tmpl.md"));
        assert!(!is_valid_include_path("sub/file.tmpl.md"));
        assert!(!is_valid_include_path("C:relative.tmpl.md"));
        assert!(!is_valid_include_path("1:/not_a_drive.tmpl.md"));

        assert!(is_valid_resolved_path("./file.tmpl.md"));
        assert!(is_valid_resolved_path(r"C:\prompts\file.tmpl.md"));
        assert!(is_valid_resolved_path(r"\\server\share\file.tmpl.md"));
        assert!(!is_valid_resolved_path("{{ consts.DIR }}/file.tmpl.md"));
    }

    #[test]
    fn test_normalize_line_endings() {
        assert!(matches!(
            normalize_line_endings("hello\nworld\n"),
            alloc::borrow::Cow::Borrowed("hello\nworld\n")
        ));
        assert_eq!(normalize_line_endings("a\r\nb\r\n").as_ref(), "a\nb\n");
    }
}
