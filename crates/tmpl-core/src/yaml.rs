//! YAML 1.2 frontmatter comment stripping, quote scanning, and CRLF line-ending normalization.

use alloc::borrow::Cow;

/// Comment opener character inside YAML frontmatter.
pub const YAML_COMMENT: char = '#';

/// Double-quote delimiter.
pub const QUOTE_DOUBLE: char = '"';

/// Single-quote delimiter.
pub const QUOTE_SINGLE: char = '\'';

/// Backslash escape character inside double-quoted scalars.
pub const BACKSLASH: char = '\\';

/// CRLF line ending.
pub const STR_CRLF: &str = "\r\n";

/// LF line ending.
pub const STR_LF: &str = "\n";

/// Normalizes `\r\n` to `\n`, borrowing `source` with zero allocation when already pure LF.
#[must_use]
pub fn normalize_crlf(source: &str) -> Cow<'_, str> {
    if source.contains(STR_CRLF) {
        Cow::Owned(source.replace(STR_CRLF, STR_LF))
    } else {
        Cow::Borrowed(source)
    }
}

/// Finds the byte offset of a YAML `#` comment (preceded by `' '` or `'\t'`, or at index `0` when
/// `start_is_comment` is `true`).
#[must_use]
pub fn find_yaml_comment(text: &str, start_is_comment: bool) -> Option<usize> {
    let mut prev: Option<char> = None;
    for (i, c) in text.char_indices() {
        if c == YAML_COMMENT {
            let starts = match prev {
                None => start_is_comment,
                Some(p) => p == ' ' || p == '\t',
            };
            if starts {
                return Some(i);
            }
        }
        prev = Some(c);
    }
    None
}

/// Returns the byte offset just past the closing `"` of a double-quoted YAML scalar starting at
/// index `0`, honoring `\` escapes, or `None` if unterminated.
#[must_use]
pub fn closing_double_quote_end(text: &str) -> Option<usize> {
    if !text.starts_with(QUOTE_DOUBLE) {
        return None;
    }
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == BACKSLASH {
            escaped = true;
        } else if c == QUOTE_DOUBLE {
            return Some(i + c.len_utf8());
        }
    }
    None
}

/// Returns the byte offset just past the closing `'` of a YAML 1.2 single-quoted scalar starting
/// at index `0`, honoring doubled `''` escapes, or `None` if unterminated.
#[must_use]
pub fn closing_single_quote_end(text: &str) -> Option<usize> {
    if !text.starts_with(QUOTE_SINGLE) {
        return None;
    }
    let mut iter = text.char_indices().skip(1).peekable();
    while let Some((i, c)) = iter.next() {
        if c == QUOTE_SINGLE {
            if iter.peek().map(|&(_, c2)| c2) == Some(QUOTE_SINGLE) {
                let _escaped = iter.next();
                continue;
            }
            return Some(i + c.len_utf8());
        }
    }
    None
}

/// Strips a YAML 1.2 `#` comment from a block-list item scalar (protecting `#` only when the
/// entire scalar begins with `"..."` or `'...'`, matching YAML plain-scalar rules).
#[must_use]
pub fn strip_list_item_comment(scalar: &str) -> &str {
    match scalar.chars().next() {
        Some(QUOTE_DOUBLE) => match closing_double_quote_end(scalar) {
            Some(end) => match find_yaml_comment(&scalar[end..], false) {
                Some(pos) => scalar[..end + pos].trim_end(),
                None => scalar,
            },
            None => scalar,
        },
        Some(QUOTE_SINGLE) => match closing_single_quote_end(scalar) {
            Some(end) => match find_yaml_comment(&scalar[end..], false) {
                Some(pos) => scalar[..end + pos].trim_end(),
                None => scalar,
            },
            None => scalar,
        },
        _ => match find_yaml_comment(scalar, true) {
            Some(pos) => scalar[..pos].trim_end(),
            None => scalar,
        },
    }
}

/// Strips a full-line or whitespace-preceded `# ...` comment from a frontmatter line while
/// honoring YAML 1.2 scalar quoting rules:
/// - Opens `"..."` (`\` escapes) or `'...'` (`''` escapes) only at scalar boundaries (start of
///   line or after `:`, `=`, `,`, `{`, `[`, `(`, or a list-item `-`), never on interior quotes
///   or apostrophes inside unquoted prose (e.g. `rock 'n roll # comment` strips `# comment`).
///
/// Returns `(kept_trimmed, comment_tail)` where `comment_tail` holds the stripped `# ...` slice
/// when present (allowing callers such as `wgsl-tmpl` to reject block-comment closers `*/`).
#[must_use]
pub fn split_frontmatter_line_comment(line: &str) -> (&str, Option<&str>) {
    let trimmed = line.trim();
    if trimmed.starts_with(YAML_COMMENT) {
        return ("", Some(trimmed));
    }
    if !trimmed.contains(YAML_COMMENT) {
        return (trimmed, None);
    }
    let mut active_quote: Option<char> = None;
    let mut escaped = false;
    let mut prev_was_ws = true;
    let mut at_scalar_start = true;
    let mut chars = trimmed.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        if let Some(q) = active_quote {
            if q == QUOTE_DOUBLE {
                if escaped {
                    escaped = false;
                } else if ch == BACKSLASH {
                    escaped = true;
                } else if ch == QUOTE_DOUBLE {
                    active_quote = None;
                }
            } else if ch == QUOTE_SINGLE {
                if chars.peek().is_some_and(|&(_, next)| next == QUOTE_SINGLE) {
                    let _escaped_quote = chars.next();
                } else {
                    active_quote = None;
                }
            }
            prev_was_ws = false;
            at_scalar_start = false;
            continue;
        }
        match ch {
            QUOTE_DOUBLE | QUOTE_SINGLE if at_scalar_start => {
                active_quote = Some(ch);
                prev_was_ws = false;
                at_scalar_start = false;
            }
            YAML_COMMENT if prev_was_ws => {
                let head = trimmed.get(..idx).unwrap_or(trimmed).trim_end();
                let comment = trimmed.get(idx..).unwrap_or("");
                return (head, Some(comment));
            }
            ':' | '=' | ',' | '{' | '[' | '(' => {
                prev_was_ws = false;
                at_scalar_start = true;
            }
            '-' if at_scalar_start => {
                prev_was_ws = false;
                at_scalar_start = true;
            }
            c if c.is_ascii_whitespace() => {
                prev_was_ws = true;
            }
            _ => {
                prev_was_ws = false;
                at_scalar_start = false;
            }
        }
    }
    (trimmed, None)
}

/// Strips one matched pair of outer `"..."` or `'...'` quotes when `text.len() >= 2`.
#[must_use]
pub fn unquote_outer(text: &str) -> &str {
    text.strip_prefix(QUOTE_DOUBLE)
        .and_then(|s| s.strip_suffix(QUOTE_DOUBLE))
        .or_else(|| {
            text.strip_prefix(QUOTE_SINGLE)
                .and_then(|s| s.strip_suffix(QUOTE_SINGLE))
        })
        .unwrap_or(text)
}
