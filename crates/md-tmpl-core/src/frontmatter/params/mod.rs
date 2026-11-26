//! Parameter declaration parsing for frontmatter `params:` blocks.
//!
//! Handles both inline (`[name = str, count = int]`) and block
//! (`- name = str`) formats, including default values and nested types.

use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};

use super::ImportedNamespace;
use crate::{
    compat::HashMap,
    error::TemplateError,
    types::{VarDecl, VarType},
    value::Value,
};

/// Join YAML continuation lines into one logical line per top-level entry.
///
/// Any line starting with whitespace is appended to the preceding logical line.
///
/// Blank lines and full-line `#` comments are layout/documentation only: they
/// are skipped entirely and, crucially, do **not** terminate an in-progress
/// block list. This lets block entries be separated by blank lines or
/// interleaved with comments for readability (e.g. a documented `consts:`
/// block) while still joining every entry onto its section's logical line
/// instead of orphaning entries after the first blank onto a stray line that
/// no section prefix matches.
#[cfg(test)]
pub(crate) fn join_continuation_lines(block: &str) -> Vec<String> {
    let mut logical: Vec<String> = Vec::new();
    for raw in block.lines() {
        let trimmed = raw.trim();
        // Skip blanks and full-line comments without breaking continuation.
        if trimmed.is_empty() || trimmed.starts_with(crate::consts::FM_COMMENT_PREFIX) {
            continue;
        }
        // For block list items, strip a YAML-consistent inline `#` comment from
        // the item scalar before joining (see `strip_list_item_comment`). Other
        // lines keep their original form so existing layout behavior is intact.
        let cleaned: Option<String> = match trimmed.strip_prefix(crate::consts::LIST_ITEM_PREFIX) {
            Some(scalar) => {
                let kept = strip_list_item_comment(scalar.trim_start());
                if kept.is_empty() {
                    // `- # comment` → empty list item; skip like a comment line.
                    continue;
                }
                Some(alloc::format!("{}{kept}", crate::consts::LIST_ITEM_PREFIX))
            }
            None => None,
        };
        if raw.starts_with(' ') || raw.starts_with('\t') {
            // Continuation of previous logical line.
            if let Some(prev) = logical.last_mut() {
                prev.push(' ');
                prev.push_str(cleaned.as_deref().unwrap_or(trimmed));
            } else {
                logical.push(cleaned.unwrap_or_else(|| raw.to_string()));
            }
        } else {
            logical.push(cleaned.unwrap_or_else(|| raw.to_string()));
        }
    }
    logical
}

/// Non-printable unit separator inserted between block-list items by
/// [`join_frontmatter_sections`] so spaced subtraction (`A - 2`) or strings
/// containing `" - "` never falsely split list items.
pub(crate) const BLOCK_ITEM_SEP: char = '\x1f';

fn is_list_section_header(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with(crate::consts::FM_PARAMS_PREFIX)
        || trimmed.starts_with("options:")
        || trimmed.starts_with(crate::consts::FM_CONSTS_PREFIX)
        || trimmed.starts_with(crate::consts::FM_ENV_PREFIX)
        || trimmed.starts_with(crate::consts::FM_TYPES_PREFIX)
        || trimmed.starts_with(crate::consts::FM_IMPORTS_PREFIX)
        || trimmed.starts_with(crate::consts::FM_TEST_DEFAULTS_PREFIX)
        || trimmed.starts_with(crate::consts::FM_TEST_MATRIX_PREFIX)
}

/// Like [`join_continuation_lines`], but preserves exact block-list item boundaries
/// with [`BLOCK_ITEM_SEP`] inside list sections so expressions like `A - 2` or
/// strings containing `" - "` are never split apart.
pub(crate) fn join_frontmatter_sections(block: &str) -> Vec<String> {
    let mut logical: Vec<String> = Vec::new();
    for raw in block.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with(crate::consts::FM_COMMENT_PREFIX) {
            continue;
        }
        let cleaned: Option<String> = match trimmed.strip_prefix(crate::consts::LIST_ITEM_PREFIX) {
            Some(scalar) => {
                let kept = strip_list_item_comment(scalar.trim_start());
                if kept.is_empty() {
                    continue;
                }
                Some(alloc::format!("{}{kept}", crate::consts::LIST_ITEM_PREFIX))
            }
            None => None,
        };
        if raw.starts_with(' ') || raw.starts_with('\t') {
            if let Some(prev) = logical.last_mut() {
                if cleaned.is_some() && is_list_section_header(prev) {
                    prev.push(BLOCK_ITEM_SEP);
                } else {
                    prev.push(' ');
                }
                prev.push_str(cleaned.as_deref().unwrap_or(trimmed));
            } else {
                logical.push(cleaned.unwrap_or_else(|| raw.to_string()));
            }
        } else {
            logical.push(cleaned.unwrap_or_else(|| raw.to_string()));
        }
    }
    logical
}

/// Split a frontmatter list section value (inline `[...]` or block `- ...`) into individual items
/// without ever splitting on `" - "` inside expressions or quoted strings.
pub(crate) fn split_section_items(raw: &str) -> Vec<String> {
    let rest = raw.trim();
    if rest.is_empty() {
        return Vec::new();
    }
    // Inline YAML flow sequence `[...]` — always split at depth-0 commas, never on `" - "`.
    if let Some(inner) = rest
        .strip_prefix(crate::consts::BRACKET_OPEN)
        .and_then(|s| s.strip_suffix(crate::consts::BRACKET_CLOSE))
    {
        return split_at_depth_zero(inner)
            .into_iter()
            .map(ToString::to_string)
            .collect();
    }
    // Block list joined by `join_frontmatter_sections` using `BLOCK_ITEM_SEP`.
    if rest.contains(BLOCK_ITEM_SEP) {
        let mut result = Vec::new();
        for part in rest.split(BLOCK_ITEM_SEP) {
            let trimmed = part.trim();
            let item = trimmed
                .strip_prefix(crate::consts::LIST_ITEM_PREFIX)
                .or_else(|| trimmed.strip_prefix(crate::consts::TRIM_MARKER))
                .unwrap_or(trimmed)
                .trim();
            if !item.is_empty() {
                result.push(item.to_string());
            }
        }
        return result;
    }
    // Direct unit-test callers that pass a flat `- a - b` string.
    if rest.starts_with(crate::consts::LIST_ITEM_PREFIX)
        || rest.contains(crate::consts::LIST_BLOCK_SEP)
    {
        let mut result = Vec::new();
        for part in rest.split(crate::consts::LIST_BLOCK_SEP) {
            let trimmed = part.trim();
            let item = trimmed
                .strip_prefix(crate::consts::LIST_ITEM_PREFIX)
                .or_else(|| trimmed.strip_prefix(crate::consts::TRIM_MARKER))
                .unwrap_or(trimmed)
                .trim();
            if !item.is_empty() {
                result.push(item.to_string());
            }
        }
        return result;
    }
    split_at_depth_zero(rest)
        .into_iter()
        .map(ToString::to_string)
        .collect()
}

/// Strip a YAML-consistent inline `#` comment from a block list-item scalar.
///
/// Delegates to [`tmpl_core::yaml::strip_list_item_comment`].
pub(crate) fn strip_list_item_comment(scalar: &str) -> &str {
    tmpl_core::yaml::strip_list_item_comment(scalar)
}

/// Map of param name → `(import_stem, imported_type_name)` for params whose
/// top-level type is a dotted import reference resolving to an **enum**.
///
/// Enables codegen backends (currently the Rust proc-macro) to reference the
/// imported, already-generated type directly instead of emitting a duplicate
/// per-template copy.
pub(crate) type ImportedTypeRefs = HashMap<String, ImportedTypeRef>;

/// A single imported-enum reference: `(import_stem, type_name)`.
///
/// E.g. a param typed `role = artist.WorkRole` yields `("artist", "WorkRole")`.
pub(crate) type ImportedTypeRef = (String, String);

type ParsedDeclaration = (
    VarDecl,
    Option<ImportedTypeRef>,
    HashMap<String, crate::types::SanitizeSpec>,
);

/// Parse the value part after `params:` or `consts:`.
pub(crate) fn parse_declarations(
    rest: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
    is_constant: bool,
    available_consts: &HashMap<String, Value>,
) -> Result<(Vec<VarDecl>, ImportedTypeRefs), TemplateError> {
    let empty_alias_sanitize = HashMap::new();
    let section = if is_constant {
        super::sanitize_decl::DeclSection::Const
    } else {
        super::sanitize_decl::DeclSection::Param
    };
    let (decls, import_refs, _) = parse_declarations_with_sanitize(
        rest,
        type_aliases,
        &empty_alias_sanitize,
        resolved_imports,
        section,
        available_consts,
    )?;
    Ok((decls, import_refs))
}

pub(crate) type ParsedDeclarationsWithSanitize = (
    Vec<VarDecl>,
    ImportedTypeRefs,
    HashMap<String, crate::types::SanitizeSpec>,
);

/// Parse `params:`, `env:`, or `consts:` along with declarative `| sanitize(...)` policies.
pub(crate) fn parse_declarations_with_sanitize(
    rest: &str,
    type_aliases: &HashMap<String, VarType>,
    type_alias_sanitize: &super::type_aliases::TypeAliasSanitizeMap,
    resolved_imports: &HashMap<String, ImportedNamespace>,
    section: super::sanitize_decl::DeclSection,
    available_consts: &HashMap<String, Value>,
) -> Result<ParsedDeclarationsWithSanitize, TemplateError> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok((vec![], HashMap::new(), HashMap::new()));
    }

    let entries = split_section_items(rest);

    let mut decls = Vec::new();
    let mut import_refs = ImportedTypeRefs::new();
    let mut param_sanitize = HashMap::new();
    let mut seen_names = crate::compat::HashSet::new();
    let mut current_consts = available_consts.clone();
    for entry in &entries {
        let e = entry.trim();
        let unescaped =
            crate::consts::strip_string_literal(e).map(crate::consts::unescape_string_literal);
        let trimmed = unescaped.as_deref().map_or(e, str::trim);
        if let Some((decl, import_ref, rel_specs)) = parse_single_declaration(
            trimmed,
            type_aliases,
            type_alias_sanitize,
            resolved_imports,
            section,
            &mut current_consts,
            &mut seen_names,
        )? {
            if !rel_specs.is_empty() {
                super::sanitize_decl::register_decl_sanitize_specs(
                    &decl,
                    rel_specs,
                    &mut param_sanitize,
                )?;
            }
            if let Some(r) = import_ref {
                import_refs.insert(decl.name.clone(), r);
            }
            decls.push(decl);
        }
    }

    Ok((decls, import_refs, param_sanitize))
}

/// Check whether a [`VarType`] can be represented in Rust without emitting
/// nominal child sub-structs or sub-enums whose names depend on the parent prefix.
fn is_flat_field_type(vt: &VarType) -> bool {
    match vt {
        VarType::Str
        | VarType::Int
        | VarType::IntRange(_)
        | VarType::Float
        | VarType::FloatRange(_)
        | VarType::Bool
        | VarType::Tmpl(_) => true,
        VarType::Option(inner) => is_flat_field_type(inner),
        VarType::Enum(_) if vt.is_option() => {
            vt.option_inner_type().is_some_and(is_flat_field_type)
        }
        VarType::List(fields) if fields.len() == 1 && fields[0].name.is_empty() => {
            is_flat_field_type(&fields[0].var_type)
        }
        _ => false,
    }
}

/// Strip surrounding quotes and any leading `trusted` / `untrusted` modifier from a type string.
fn strip_untrusted_and_quotes(s: &str) -> &str {
    let mut cur = crate::consts::strip_string_literal(s.trim())
        .unwrap_or(s.trim())
        .trim();
    loop {
        if let Some(inner) =
            super::sanitize_decl::strip_single_trust_keyword(cur, crate::consts::TYPE_UNTRUSTED)
        {
            cur = crate::consts::strip_string_literal(inner)
                .unwrap_or(inner)
                .trim();
        } else if let Some(inner) =
            super::sanitize_decl::strip_single_trust_keyword(cur, crate::consts::TYPE_TRUSTED)
        {
            cur = crate::consts::strip_string_literal(inner)
                .unwrap_or(inner)
                .trim();
        } else {
            break;
        }
    }
    cur
}

/// If `type_str` (or the inner type of `option(T)` / `list(T)`) references a
/// local `types:` alias or an imported `stem.TypeName` whose Rust representation
/// is a reusable nominal enum or struct, return `(stem, rust_type_name)`.
///
/// For local `types:` aliases, `stem` is `""` (empty string) and `rust_type_name`
/// is the generated type identifier in the same module (e.g. `"Status"`, `"User"`,
/// or `"RowsItem"` for a `types:` list alias). For imported types, `stem` is the
/// import namespace stem and `rust_type_name` is the type identifier in the
/// imported module.
fn resolve_param_type_ref(
    type_str: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Option<ImportedTypeRef> {
    let s = strip_untrusted_and_quotes(type_str);
    let (target_str, is_wrapped) = if starts_with_compound_type(s, crate::consts::TYPE_OPTION) {
        let rest = s.strip_prefix(crate::consts::TYPE_OPTION)?.trim();
        let inner = strip_type_brackets(rest)?;
        (strip_untrusted_and_quotes(inner), true)
    } else if starts_with_compound_type(s, crate::consts::TYPE_LIST) {
        let rest = s.strip_prefix(crate::consts::TYPE_LIST)?.trim();
        let inner = strip_type_brackets(rest)?;
        (strip_untrusted_and_quotes(inner), true)
    } else {
        (s, false)
    };

    let (stem_str, base_rust_name, var_type) =
        if let Some(dot) = target_str.find(crate::consts::PATH_SEP) {
            let stem = &target_str[..dot];
            let type_name = &target_str[dot + crate::consts::PATH_SEP.len_utf8()..];
            let ns = resolved_imports.get(stem)?;
            if let Some(vt) = ns.type_aliases.get(type_name) {
                (stem.to_string(), type_name.to_string(), vt)
            } else {
                let vt = ns.param_types.get(type_name)?;
                (
                    stem.to_string(),
                    format!("Params{}", crate::to_pascal_case(type_name)),
                    vt,
                )
            }
        } else {
            let vt = type_aliases.get(target_str)?;
            (String::new(), target_str.to_string(), vt)
        };

    match var_type {
        VarType::IntEnum(_) => Some((stem_str, base_rust_name)),
        VarType::Enum(variants)
            if !var_type.is_option()
                && variants
                    .iter()
                    .all(|v| v.fields.iter().all(|f| is_flat_field_type(&f.var_type))) =>
        {
            Some((stem_str, base_rust_name))
        }
        VarType::Struct(fields)
            if !fields.is_empty() && fields.iter().all(|f| is_flat_field_type(&f.var_type)) =>
        {
            Some((stem_str, base_rust_name))
        }
        VarType::List(fields)
            if !is_wrapped
                && !fields.is_empty()
                && (fields.len() > 1 || !fields[0].name.is_empty())
                && fields.iter().all(|f| is_flat_field_type(&f.var_type)) =>
        {
            Some((stem_str, format!("{base_rust_name}Item")))
        }
        _ => None,
    }
}

fn resolve_declaration_default(
    name: &str,
    cleaned_default_part: Option<&str>,
    var_type: &VarType,
    is_constant: bool,
    current_consts: &mut HashMap<String, Value>,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<Option<Value>, TemplateError> {
    let default_value = if let Some(dp) = cleaned_default_part {
        let default = match parse_default_value_full(
            dp,
            var_type,
            current_consts,
            type_aliases,
            resolved_imports,
        )
        .or_else(|| resolve_const_default(dp, current_consts))
        .or_else(|| resolve_kinds_default(dp, type_aliases, resolved_imports))
        {
            Some(v) => v,
            None => match eval_const_default_expr(dp, var_type, current_consts, type_aliases) {
                Ok(Some(v)) => v,
                Ok(None) => {
                    if let Some(msg) = qualified_variant_default_error(dp, var_type) {
                        return Err(TemplateError::syntax(format!(
                            "declaration '{name}': {msg}"
                        )));
                    }
                    return Err(TemplateError::syntax(format!(
                        "invalid default value '{dp}' for declaration '{name}' (strings must be quoted)"
                    )));
                }
                Err(expr_err) => {
                    return Err(TemplateError::syntax(format!(
                        "declaration '{name}': invalid constant expression '{dp}': {expr_err}"
                    )));
                }
            },
        };
        current_consts.insert(name.to_string(), default.clone());
        Some(default)
    } else {
        None
    };

    if is_constant && default_value.is_none() {
        return Err(TemplateError::syntax(format!(
            "constant '{name}' is missing a value (expected 'name = type := value')"
        )));
    }

    if let Some(ref default) = default_value
        && let Err(err) = var_type.check(default)
    {
        let label = if is_constant { "constant" } else { "param" };
        return Err(TemplateError::syntax(format!(
            "{label} '{name}': value has type '{}' but declared type is '{var_type}' ({err})",
            default.type_name()
        )));
    }

    Ok(default_value)
}

fn parse_single_declaration(
    trimmed: &str,
    type_aliases: &HashMap<String, VarType>,
    type_alias_sanitize: &super::type_aliases::TypeAliasSanitizeMap,
    resolved_imports: &HashMap<String, ImportedNamespace>,
    section: super::sanitize_decl::DeclSection,
    current_consts: &mut HashMap<String, Value>,
    seen_names: &mut crate::compat::HashSet<String>,
) -> Result<Option<ParsedDeclaration>, TemplateError> {
    if trimmed.is_empty() {
        return Ok(None);
    }
    let is_constant = section == super::sanitize_decl::DeclSection::Const;

    let Some(eq_pos) = find_char_at_depth_zero(trimmed, crate::consts::EQUALS) else {
        let label = if is_constant { "constant" } else { "param" };
        return Err(TemplateError::syntax(format!(
            "{label} '{trimmed}' is missing a type annotation (expected 'name = type')"
        )));
    };

    let name = trimmed[..eq_pos].trim().to_string();
    let type_and_default = trimmed[eq_pos + 1..].trim();

    if eq_pos > 0 && trimmed.as_bytes()[eq_pos - 1] == crate::consts::COLON_BYTE {
        let label = if is_constant { "constant" } else { "param" };
        let bare_name = trimmed[..eq_pos - 1].trim();
        return Err(TemplateError::syntax(format!(
            "{label} '{bare_name}' must have an explicit type (expected 'name = type := value')"
        )));
    }

    if !seen_names.insert(name.clone()) {
        let err = if is_constant {
            crate::consts::ERR_DUPLICATE_CONST
        } else {
            crate::consts::ERR_DUPLICATE_PARAM
        };
        return Err(TemplateError::syntax(format!("{err}: '{name}'")));
    }

    if crate::consts::RESERVED_NAMES.contains(&name.as_str()) {
        return Err(TemplateError::syntax(format!(
            "{}: '{name}'",
            crate::consts::ERR_RESERVED_KEYWORD
        )));
    }

    let (raw_type_str, raw_default_part) =
        if let Some(assign_pos) = find_assign_default_at_depth_zero(type_and_default) {
            (
                type_and_default[..assign_pos].trim(),
                Some(type_and_default[assign_pos + 2..].trim()),
            )
        } else {
            (type_and_default, None)
        };

    let (cleaned_type_str, cleaned_default_part, mut rel_specs, explicit_untrusted) =
        super::sanitize_decl::extract_declaration_sanitize(
            &name,
            raw_type_str,
            raw_default_part,
            section,
            type_alias_sanitize,
        )?;
    let type_str = cleaned_type_str.as_str();

    let var_type = parse_type_annotation(type_str, type_aliases, resolved_imports)
        .map_err(|e| TemplateError::syntax(format!("declaration '{name}': {e}")))?;

    if !explicit_untrusted.is_empty() {
        super::sanitize_decl::expand_explicit_untrusted_on_type(
            &var_type,
            &explicit_untrusted,
            &mut rel_specs,
        );
    }

    let default_value = resolve_declaration_default(
        &name,
        cleaned_default_part.as_deref(),
        &var_type,
        is_constant,
        current_consts,
        type_aliases,
        resolved_imports,
    )?;

    let import_ref = if section == super::sanitize_decl::DeclSection::Param {
        resolve_param_type_ref(type_str, type_aliases, resolved_imports)
    } else {
        None
    };

    Ok(Some((
        VarDecl {
            name,
            var_type,
            default_value,
        },
        import_ref,
        rel_specs,
    )))
}

// Compatibility wrapper for `params:` removed as it is now unused.

/// Strip enclosing compound type delimiter pair `(...)`.
pub(crate) fn strip_type_brackets(s: &str) -> Option<&str> {
    if let (Some(inner), true) = (
        s.strip_prefix(crate::consts::PAREN_OPEN),
        s.ends_with(crate::consts::PAREN_CLOSE),
    ) {
        Some(&inner[..inner.len() - 1])
    } else {
        None
    }
}

/// Split a string on commas at bracket-depth 0, ignoring commas inside quoted
/// string literals.
///
/// Delimiters (brackets, braces, parens, angle brackets, and the separating
/// comma) that appear inside a `"..."` or `'...'` string literal are treated as
/// literal characters. This lets struct/list default values contain quoted
/// strings with embedded commas or brackets (e.g. `{msg = "a, b", n = 1}`)
/// without the field separator being misdetected.
pub(crate) fn split_at_depth_zero(input: &str) -> Vec<&str> {
    use crate::consts::{
        ANGLE_CLOSE, ANGLE_OPEN, BRACE_CLOSE, BRACE_OPEN, BRACKET_CLOSE, BRACKET_OPEN, COMMA,
        PAREN_CLOSE, PAREN_OPEN, QUOTE_DOUBLE, QUOTE_SINGLE,
    };
    let mut entries = Vec::new();
    let mut depth: u32 = 0;
    let mut start = 0;
    // When inside a string literal, holds the opening quote char; delimiters are
    // ignored until the matching closing quote is seen.
    let mut in_quote: Option<char> = None;
    // When inside a quote, tracks whether the previous char was an unescaped
    // backslash (which escapes the current char, e.g. `\"` does not close).
    let mut escaped = false;
    for (i, ch) in input.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == crate::consts::BACKSLASH {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            QUOTE_DOUBLE | QUOTE_SINGLE => in_quote = Some(ch),
            ANGLE_OPEN | BRACKET_OPEN | PAREN_OPEN | BRACE_OPEN => depth += 1,
            ANGLE_CLOSE | BRACKET_CLOSE | PAREN_CLOSE | BRACE_CLOSE => {
                depth = depth.saturating_sub(1);
            }
            COMMA if depth == 0 => {
                entries.push(&input[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    entries.push(&input[start..]);
    entries
}

/// Find the first occurrence of `target` at bracket-depth 0.
pub(crate) fn find_char_at_depth_zero(input: &str, target: char) -> Option<usize> {
    use crate::consts::{
        ANGLE_CLOSE, ANGLE_OPEN, BRACE_CLOSE, BRACE_OPEN, BRACKET_CLOSE, BRACKET_OPEN, PAREN_CLOSE,
        PAREN_OPEN,
    };
    let mut depth: u32 = 0;
    for (i, ch) in input.char_indices() {
        match ch {
            ANGLE_OPEN | BRACKET_OPEN | PAREN_OPEN | BRACE_OPEN => depth += 1,
            ANGLE_CLOSE | BRACKET_CLOSE | PAREN_CLOSE | BRACE_CLOSE => {
                depth = depth.saturating_sub(1);
            }
            c if c == target && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// Find the position of `:=` at bracket-depth zero.
fn find_assign_default_at_depth_zero(input: &str) -> Option<usize> {
    use crate::consts::{
        ANGLE_CLOSE_BYTE, ANGLE_OPEN_BYTE, BRACE_CLOSE_BYTE, BRACE_OPEN_BYTE, BRACKET_CLOSE_BYTE,
        BRACKET_OPEN_BYTE, COLON_BYTE, EQUALS_BYTE, PAREN_CLOSE_BYTE, PAREN_OPEN_BYTE,
    };
    let mut depth: u32 = 0;
    let bytes = input.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            ANGLE_OPEN_BYTE | BRACKET_OPEN_BYTE | PAREN_OPEN_BYTE | BRACE_OPEN_BYTE => depth += 1,
            ANGLE_CLOSE_BYTE | BRACKET_CLOSE_BYTE | PAREN_CLOSE_BYTE | BRACE_CLOSE_BYTE => {
                depth = depth.saturating_sub(1);
            }
            COLON_BYTE if depth == 0 && bytes.get(i + 1) == Some(&EQUALS_BYTE) => return Some(i),
            _ => {}
        }
    }
    None
}

/// Parse a type annotation string into a [`VarType`].
///
/// Supported forms:
/// - `str` → [`VarType::Str`]
/// - `bool` → [`VarType::Bool`]
/// - `int` → [`VarType::Int`]
/// - `float` → [`VarType::Float`]
/// - `list(name = str, count = int)` → [`VarType::List`] with field declarations
/// - `struct(key = str)` → [`VarType::Struct`] with field declarations
/// - `enum(A, B(field = type))` → [`VarType::Enum`] with variant declarations
///
/// # Errors
///
/// Returns an error string if the type annotation is malformed or
/// references an unknown type name.
fn starts_with_compound_type(s: &str, keyword: &str) -> bool {
    if let Some(rest) = s.strip_prefix(keyword) {
        let rest = rest.trim_start();
        rest.starts_with(crate::consts::PAREN_OPEN)
    } else {
        false
    }
}

/// Parses a type annotation string into a `VarType`.
///
/// # Errors
/// Returns an error string if the type annotation syntax is invalid or references an unknown type alias.
pub fn parse_type_annotation(
    s: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<VarType, String> {
    use crate::consts::{
        ANGLE_OPEN, BRACKET_OPEN, ERR_COMPOUND_BRACKETS_PROHIBITED, TYPE_BOOL, TYPE_ENUM,
        TYPE_FLOAT, TYPE_INT, TYPE_LIST, TYPE_OPTION, TYPE_STR, TYPE_STRUCT, TYPE_TMPL,
    };

    let s = crate::consts::strip_string_literal(s.trim())
        .unwrap_or(s.trim())
        .trim();

    for kw in &[TYPE_LIST, TYPE_STRUCT, TYPE_ENUM, TYPE_TMPL, TYPE_OPTION] {
        if let Some(rest) = s.strip_prefix(kw) {
            let rest_trimmed = rest.trim_start();
            if rest_trimmed.starts_with(ANGLE_OPEN) || rest_trimmed.starts_with(BRACKET_OPEN) {
                return Err(format!(
                    "compound type '{kw}': {ERR_COMPOUND_BRACKETS_PROHIBITED}"
                ));
            }
        }
    }

    // Check type aliases first (own or inherited).
    if let Some(ty) = type_aliases.get(s) {
        return Ok(ty.clone());
    }

    // Check dotted import paths: `stem.TypeName` (skip when `(` is present, e.g. `int(0..=10)`).
    if !s.contains(crate::consts::PAREN_OPEN)
        && let Some(dot_pos) = s.find(crate::consts::PATH_SEP)
    {
        let stem = &s[..dot_pos];
        let type_name = &s[dot_pos + 1..];
        if let Some(ns) = resolved_imports.get(stem) {
            if let Some(ty) = ns.type_aliases.get(type_name) {
                return Ok(ty.clone());
            }
            if let Some(ty) = ns.param_types.get(type_name) {
                return Ok(ty.clone());
            }
            return Err(format!("import '{stem}' has no type '{type_name}'"));
        }
    }

    if let Some(inner) =
        super::sanitize_decl::strip_single_trust_keyword(s, crate::consts::TYPE_UNTRUSTED)
    {
        return parse_type_annotation(inner, type_aliases, resolved_imports);
    }
    if let Some(inner) =
        super::sanitize_decl::strip_single_trust_keyword(s, crate::consts::TYPE_TRUSTED)
    {
        return parse_type_annotation(inner, type_aliases, resolved_imports);
    }
    if super::sanitize_decl::strip_single_trust_keyword(s, crate::consts::TYPE_UNSAFE_TRUST)
        .is_some()
    {
        return Err(crate::consts::ERR_UNSAFE_TRUST_DECLARATION.to_string());
    }

    if s == TYPE_STR {
        Ok(VarType::Str)
    } else if s == TYPE_BOOL {
        Ok(VarType::Bool)
    } else if s == TYPE_INT {
        Ok(VarType::Int)
    } else if s == TYPE_FLOAT {
        Ok(VarType::Float)
    } else if let Some(rest) = s.strip_prefix(TYPE_INT)
        && rest.starts_with(char::is_whitespace)
        && let Some(enum_body) = rest
            .trim_start()
            .strip_prefix(tmpl_core::constraint::ENUM_OPEN)
    {
        let Some(inner) = enum_body.strip_suffix(tmpl_core::constraint::DOMAIN_CLOSE) else {
            return Err(format!("malformed int enum type: '{s}'"));
        };
        tmpl_core::constraint::parse_int_enum(inner).map(VarType::IntEnum)
    } else if starts_with_compound_type(s, TYPE_INT) {
        let rest = s.strip_prefix(TYPE_INT).unwrap_or("").trim();
        let Some(inner) = strip_type_brackets(rest) else {
            return Err(format!("malformed int range type: '{s}'"));
        };
        tmpl_core::constraint::parse_int_range(inner).map(VarType::IntRange)
    } else if starts_with_compound_type(s, TYPE_FLOAT) {
        let rest = s.strip_prefix(TYPE_FLOAT).unwrap_or("").trim();
        let Some(inner) = strip_type_brackets(rest) else {
            return Err(format!("malformed float range type: '{s}'"));
        };
        tmpl_core::constraint::parse_float_range(inner).map(VarType::FloatRange)
    } else if starts_with_compound_type(s, TYPE_LIST) {
        parse_compound_type_list(s, type_aliases, resolved_imports)
    } else if starts_with_compound_type(s, TYPE_STRUCT) {
        parse_compound_type_struct(s, type_aliases, resolved_imports)
    } else if starts_with_compound_type(s, TYPE_ENUM) {
        parse_enum_type(s, type_aliases, resolved_imports)
    } else if starts_with_compound_type(s, TYPE_TMPL) {
        parse_tmpl_type(s, type_aliases, resolved_imports)
    } else if starts_with_compound_type(s, TYPE_OPTION) {
        parse_option_type(s, type_aliases, resolved_imports)
    } else {
        Err(format!("unknown type '{s}'"))
    }
}

/// Parse an enum type like `enum(Confirmed(evidence = list(text = str)), Inconclusive)`.
fn parse_enum_type(
    s: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<VarType, String> {
    use crate::{consts::TYPE_ENUM, types::VariantDecl};

    let rest = s.strip_prefix(TYPE_ENUM).unwrap_or("").trim();
    let Some(inner) = strip_type_brackets(rest) else {
        return Err(format!("malformed enum type: '{s}'"));
    };
    let entries = split_at_depth_zero(inner);
    let mut variants = Vec::new();
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        if let (Some(open_idx), Some(close_idx)) = (
            entry.find(crate::consts::PAREN_OPEN),
            entry.rfind(crate::consts::PAREN_CLOSE),
        ) {
            let name = entry[..open_idx].trim().to_string();
            let fields_str = &entry[open_idx + 1..close_idx];
            let fields = parse_field_declarations(fields_str, type_aliases, resolved_imports)?;
            if fields.iter().any(|f| f.name.is_empty()) {
                return Err(
                    "enum struct variant must use named fields (e.g. Variant(name = str))"
                        .to_string(),
                );
            }
            variants.push(VariantDecl { name, fields });
            continue;
        }
        variants.push(VariantDecl {
            name: entry.to_string(),
            fields: vec![],
        });
    }
    if variants.is_empty() {
        return Err("enum must have at least one variant".to_string());
    }
    // Reject variant names that shadow builtin type keywords.
    for v in &variants {
        if crate::consts::RESERVED_NAMES.contains(&v.name.as_str()) {
            return Err(format!(
                "enum variant name '{}' shadows a builtin type keyword",
                v.name
            ));
        }
    }
    Ok(VarType::Enum(variants))
}

/// Parse a compound type like `list(name = str, count = int)`.
fn parse_compound_type_list(
    s: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<VarType, String> {
    use crate::consts::TYPE_LIST;

    let rest = s.strip_prefix(TYPE_LIST).unwrap_or("").trim();
    let Some(inner) = strip_type_brackets(rest) else {
        return Err(format!("malformed list type: '{s}'"));
    };
    let fields = parse_field_declarations(inner, type_aliases, resolved_imports)?;
    if fields.is_empty() {
        return Err("untyped list() is not allowed; must specify element type or fields (e.g., list(str) or list(name = str))".to_string());
    }
    if fields.len() > 1 && fields.iter().any(|f| f.name.is_empty()) {
        return Err(
            "list with multiple fields must use named fields (e.g. list(name = str, count = int))"
                .to_string(),
        );
    }
    // Reject literal raw struct declarations inside list definitions (e.g. list(struct(name = str, count = int))).
    // Users should write named fields directly (e.g. list(name = str, count = int)) or reference a strong Type alias.
    let inner_trimmed = inner.trim();
    if inner_trimmed.starts_with(crate::consts::TYPE_STRUCT_ANGLE_PREFIX)
        || inner_trimmed.starts_with(crate::consts::TYPE_STRUCT_PREFIX)
        || inner_trimmed.starts_with(crate::consts::TYPE_STRUCT_BRACKET_PREFIX)
        || inner_trimmed.starts_with(crate::consts::TYPE_STRUCT_SPACE_PREFIX)
    {
        return Err(
            "list(struct(..)) is redundant; use named fields directly: list(name = str, count = int)"
                .to_string(),
        );
    }
    // If the inner type resolved to a strong struct alias (e.g. list(MyStruct)),
    // unwrap the struct fields directly into the list fields.
    if fields.len() == 1 && fields[0].name.is_empty() {
        if let VarType::Struct(ref struct_fields) = fields[0].var_type {
            return Ok(VarType::List(struct_fields.clone()));
        }
    }
    Ok(VarType::List(fields))
}

/// Parse a compound type like `struct(key = str, value = int)`.
fn parse_compound_type_struct(
    s: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<VarType, String> {
    use crate::consts::TYPE_STRUCT;

    let rest = s.strip_prefix(TYPE_STRUCT).unwrap_or("").trim();
    let Some(inner) = strip_type_brackets(rest) else {
        return Err(format!("malformed struct type: '{s}'"));
    };
    let fields = parse_field_declarations(inner, type_aliases, resolved_imports)?;
    if fields.is_empty() {
        return Err(
            "untyped struct() is not allowed; must specify fields (e.g., struct(name = str))"
                .to_string(),
        );
    }
    if fields.iter().any(|f| f.name.is_empty()) {
        return Err(
            "struct must use named fields (e.g. struct(name = str, count = int))".to_string(),
        );
    }
    Ok(VarType::Struct(fields))
}

/// Parse a tmpl type like `tmpl(name = str, count = int)`.
fn parse_tmpl_type(
    s: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<VarType, String> {
    use crate::consts::TYPE_TMPL;

    let rest = s.strip_prefix(TYPE_TMPL).unwrap_or("").trim();
    let Some(inner) = strip_type_brackets(rest) else {
        return Err(format!("malformed tmpl type: '{s}'"));
    };
    let fields = parse_field_declarations(inner, type_aliases, resolved_imports)?;
    if fields.iter().any(|f| f.name.is_empty()) {
        return Err("tmpl must use named fields (e.g. tmpl(name = str, count = int))".to_string());
    }
    Ok(VarType::Tmpl(fields))
}

/// Parse `option(T)` into [`VarType::Option`].
fn parse_option_type(
    s: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<VarType, String> {
    use crate::consts::TYPE_OPTION;

    let rest = s.strip_prefix(TYPE_OPTION).unwrap_or("").trim();
    let Some(inner) = strip_type_brackets(rest) else {
        return Err(format!("malformed option type: '{s}'"));
    };
    let inner = inner.trim();
    if inner.is_empty() {
        return Err("option() requires an inner type (e.g. option(str))".to_string());
    }
    let inner_type = parse_type_annotation(inner, type_aliases, resolved_imports)?;
    Ok(VarType::Option(Box::new(inner_type)))
}

/// Parse field declarations like `name = str, count = int` into [`VarDecl`]s.
fn parse_field_declarations(
    inner: &str,
    type_aliases: &HashMap<String, VarType>,
    resolved_imports: &HashMap<String, ImportedNamespace>,
) -> Result<Vec<VarDecl>, String> {
    let entries = split_at_depth_zero(inner);
    let mut decls = Vec::new();
    for f in &entries {
        let f = f.trim();
        if f.is_empty() {
            continue;
        }
        let (name, type_str) =
            if let Some(eq_pos) = find_char_at_depth_zero(f, crate::consts::EQUALS) {
                (f[..eq_pos].trim().to_string(), f[eq_pos + 1..].trim())
            } else {
                (String::new(), f)
            };
        let var_type = parse_type_annotation(type_str, type_aliases, resolved_imports)?;
        // Reject reserved names (incl. codegen collision guards like __self).
        if !name.is_empty() && crate::consts::RESERVED_NAMES.contains(&name.as_str()) {
            return Err(format!("{}: '{name}'", crate::consts::ERR_RESERVED_KEYWORD));
        }
        decls.push(VarDecl {
            name,
            var_type,
            default_value: None,
        });
    }
    Ok(decls)
}

mod param_defaults;
pub(crate) use param_defaults::*;

#[cfg(test)]
mod tests_decls;
#[cfg(test)]
mod tests_defaults;
#[cfg(test)]
mod tests_lexing;
#[cfg(test)]
mod tests_types;
