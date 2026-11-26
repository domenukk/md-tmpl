//! Canonical identifier rules, case conversion, cross-template reference splitting, Rust keyword
//! hygiene, and built-in `#[derive(...)]` conflict filtering.

use alloc::{format, string::String, vec::Vec};

/// Strictly sorted list of all reserved Rust keywords across editions 2015–2024.
pub const RUST_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Rust keywords that cannot be written as raw identifiers (`r#...`).
pub const UNRAWABLE_RUST_KEYWORDS: &[&str] = &["Self", "crate", "self", "super"];

/// Returns `true` if `ch` may start an ASCII identifier (`[A-Za-z_]`).
#[must_use]
#[inline]
pub const fn is_ascii_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

/// Returns `true` if `ch` may continue an ASCII identifier (`[A-Za-z0-9_]`).
#[must_use]
#[inline]
pub const fn is_ascii_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Returns `true` if `text` is a non-empty ASCII identifier (`[A-Za-z_][A-Za-z0-9_]*`).
#[must_use]
pub fn is_ascii_ident(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_ascii_ident_start(first) && chars.all(is_ascii_ident_char)
}

/// Returns `true` if `ident` is a reserved Rust keyword.
#[must_use]
pub fn is_rust_keyword(ident: &str) -> bool {
    let mut lo = 0usize;
    let mut hi = RUST_KEYWORDS.len();
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match RUST_KEYWORDS[mid].cmp(ident) {
            core::cmp::Ordering::Equal => return true,
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
        }
    }
    false
}

/// Returns `true` if `name` is non-empty, starts with an uppercase ASCII letter, and contains
/// only ASCII alphanumeric characters (`[A-Z][A-Za-z0-9]*`, no underscores).
#[must_use]
pub fn is_pascal_case(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_uppercase() && chars.all(|c| c.is_ascii_alphanumeric())
}

/// Returns `true` if `name` is `SCREAMING_SNAKE_CASE` (`[A-Z][A-Z0-9_]*`, no `__` or trailing `_`).
#[must_use]
pub fn is_screaming_snake_case(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_uppercase() || name.ends_with('_') || name.contains("__") {
        return false;
    }
    chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Converts a `PascalCase`, `camelCase`, `kebab-case`, or `SCREAMING_SNAKE_CASE` identifier to
/// `snake_case`, splitting acronym runs cleanly (`LinearRGB` -> `linear_rgb`,
/// `SRGBMode` -> `srgb_mode`, `max-items` -> `max_items`).
#[must_use]
pub fn to_snake_case(name: &str) -> String {
    if name.bytes().all(|b| !b.is_ascii_lowercase() && b != b'-') {
        return name.to_ascii_lowercase();
    }
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len().saturating_add(4));
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == '_' || ch == '-' {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
            continue;
        }
        if ch.is_ascii_uppercase() {
            let prev = idx.checked_sub(1).and_then(|p| chars.get(p)).copied();
            let next = chars.get(idx.saturating_add(1)).copied();
            let prev_triggers = prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit());
            let acronym_boundary = prev.is_some_and(|p| p.is_ascii_uppercase())
                && next.is_some_and(|n| n.is_ascii_lowercase());
            if !out.is_empty() && !out.ends_with('_') && (prev_triggers || acronym_boundary) {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Converts a `PascalCase`, `camelCase`, or `snake_case` identifier to `SCREAMING_SNAKE_CASE`.
#[must_use]
pub fn to_screaming_snake_case(name: &str) -> String {
    to_snake_case(name).to_ascii_uppercase()
}

/// Converts a `SCREAMING_SNAKE_CASE`, `snake_case`, or acronym-heavy `PascalCase` (`SRGBTransfer`,
/// `LinearRGB`) identifier into Clippy-clean Rust `UpperCamelCase` (`SrgbTransfer`, `LinearRgb`).
#[must_use]
pub fn to_rust_pascal_case(name: &str) -> String {
    let snake = to_snake_case(name);
    let mut out = String::with_capacity(snake.len());
    for part in snake.split('_').filter(|s| !s.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// Splits a cross-template `<path_or_stem>.<Item>` reference (supporting `common.Scalar`,
/// `./common.NORM`, `../shared/my-lib.Mode`, and `3d_lut.SIZE`) while rejecting floating-point
/// literals (`1.0`, `0.5f`, `1.0e3`) and invalid paths.
#[must_use]
pub fn split_cross_template_ref(token: &str) -> Option<(&str, &str)> {
    let trimmed = token.trim();
    let (raw_stem, item_name) = trimmed.rsplit_once('.')?;
    if raw_stem.is_empty() || !is_ascii_ident(item_name) {
        return None;
    }
    let mut segments = raw_stem.split('/').peekable();
    let mut saw_stem_seg = false;
    while let Some(seg) = segments.next() {
        if seg == "." || seg == ".." {
            segments.peek()?;
            continue;
        }
        if seg.is_empty()
            || seg.starts_with('-')
            || seg.ends_with('-')
            || !seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return None;
        }
        // Final segment must contain at least one letter or underscore so `1.0f` never matches.
        if segments.peek().is_none() && !seg.bytes().any(|b| b.is_ascii_alphabetic() || b == b'_') {
            return None;
        }
        saw_stem_seg = true;
    }
    saw_stem_seg.then_some((raw_stem, item_name))
}

/// Extracts the bare template stem from an include path or key (e.g. `"./include/foo.tmpl.wgsl"`
/// -> `"foo"`, `"shared/bar.tmpl.md"` -> `"bar"`, `"baz"` -> `"baz"`).
#[must_use]
pub fn extract_file_stem<'a>(path: &'a str, known_extensions: &[&str]) -> &'a str {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    for ext in known_extensions {
        if let Some(stripped) = base.strip_suffix(ext) {
            return stripped;
        }
    }
    base
}

/// Formats optional extra `#[derive(...)]` trait paths as `", Path1, Path2"`, deduplicating
/// entries and omitting any standard-library derive already listed in `already_derived` (matching
/// both bare `Ord` and `[::](core|std)::cmp::Ord`).
#[must_use]
pub fn format_filtered_derive_suffix<S: AsRef<str>>(
    derives: &[S],
    already_derived: &[&str],
) -> String {
    let mut kept: Vec<&str> = Vec::new();
    for raw in derives {
        let trimmed = raw.as_ref().trim();
        if trimmed.is_empty() || is_std_derive_in(trimmed, already_derived) {
            continue;
        }
        if !kept.contains(&trimmed) {
            kept.push(trimmed);
        }
    }
    if kept.is_empty() {
        String::new()
    } else {
        format!(", {}", kept.join(", "))
    }
}

/// Returns `true` if `path` denotes one of the built-in standard derive names in `already`.
#[must_use]
pub fn is_std_derive_in(path: &str, already: &[&str]) -> bool {
    let no_lead = path.strip_prefix("::").unwrap_or(path);
    let tail = match no_lead.split_once("::") {
        None => no_lead,
        Some(("core" | "std", rest)) => rest.rsplit("::").next().unwrap_or(rest),
        Some(_) => return false,
    };
    already.contains(&tail)
}
