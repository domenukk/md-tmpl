//! Compilation for `{% assert COND : "message" %}` directives.

use alloc::{borrow::Cow, string::ToString};

use super::{Segment, analysis, compile_body};
use crate::error::TemplateError;

/// Compile an `{% assert COND : "message {{ expr }}" %}` directive.
pub(super) fn compile_assert<'a>(
    stmt: &str,
    after_tag: &'a str,
) -> Result<(Segment, &'a str), TemplateError> {
    if stmt.starts_with(crate::consts::TAG_ASSERT_PAREN) {
        return Err(TemplateError::syntax(
            "invalid assert syntax: use '{% assert COND : \"message\" %}' instead of function-call syntax",
        ));
    }
    let Some(rest) = stmt.strip_prefix(crate::consts::TAG_ASSERT_PREFIX) else {
        return Err(TemplateError::syntax(
            "assert statement requires a condition and message: '{% assert COND : \"message\" %}'",
        ));
    };
    let rest = rest.trim();
    let Some(colon_pos) = find_top_level_colon(rest) else {
        return Err(TemplateError::syntax(
            "assert statement requires ': \"message\"': '{% assert COND : \"message\" %}'",
        ));
    };
    let cond_str = rest[..colon_pos].trim();
    let msg_raw = rest[colon_pos + 1..].trim();
    if cond_str.is_empty() {
        return Err(TemplateError::syntax("assert condition must not be empty"));
    }
    let Some(inner) = strip_exact_quoted_literal(msg_raw) else {
        return Err(TemplateError::syntax(
            "assert message must be a quoted string literal (e.g. '{% assert COND : \"reason\" %}')",
        ));
    };
    let unescaped = crate::consts::unescape_string_literal(inner);
    if unescaped.trim().is_empty() {
        return Err(TemplateError::syntax("assert message must not be empty"));
    }
    let condition = analysis::parse_condition(cond_str)?;
    let message = compile_body(&unescaped)?;
    Ok((
        Segment::Assert {
            condition,
            raw_condition: Cow::Owned(cond_str.to_string()),
            message,
        },
        after_tag,
    ))
}

/// Strip outer matching quotes only when the closing quote at the end is genuinely unescaped
/// and no earlier unescaped matching quote closes the literal before the end of `s`.
fn strip_exact_quoted_literal(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let quote = bytes[0];
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            if i + 1 >= bytes.len() {
                return None;
            }
            i += 2;
            continue;
        }
        if b == quote {
            return (i + 1 == bytes.len()).then(|| &s[1..i]);
        }
        i += 1;
    }
    None
}

/// Locate the first top-level `:` outside parentheses and quoted string literals.
fn find_top_level_colon(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
            crate::consts::PAREN_OPEN_BYTE => {
                depth += 1;
                i += 1;
            }
            crate::consts::PAREN_CLOSE_BYTE => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            crate::consts::COLON_BYTE if depth == 0 => return Some(i),
            _ => i += 1,
        }
    }
    None
}
