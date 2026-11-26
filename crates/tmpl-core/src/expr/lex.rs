//! Tokenization and cross-template stem scanning for [`super`].

use alloc::{string::String, vec::Vec};

use crate::ident::{
    extract_file_stem, is_ascii_ident, is_ascii_ident_char, split_cross_template_ref,
};

/// Returns `true` when `raw` looks like a compound arithmetic/boolean constant expression rather
/// than a bare literal, bare identifier, bare string, or bare `<stem>.<NAME>` reference.
#[must_use]
pub fn looks_like_const_expr(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Quoted strings, list literals `[...]`, struct literals `{...}`, and `<file>` embeds are not
    // scalar arithmetic/boolean expressions.
    if matches!(
        trimmed.as_bytes().first(),
        Some(b'"' | b'\'' | b'[' | b'{' | b'<')
    ) {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let mut i = 0_usize;
    if bytes.first() == Some(&b'-') {
        if bytes.get(1).is_some_and(u8::is_ascii_digit) {
            i = 1;
        } else {
            return true;
        }
    }
    let starts_numeric = bytes.get(i).is_some_and(u8::is_ascii_digit);
    let is_hex = starts_numeric
        && trimmed
            .get(i..)
            .is_some_and(|s| s.starts_with("0x") || s.starts_with("0X"));
    if !starts_numeric {
        while let Some(rem) = trimmed.get(i..) {
            if rem.starts_with("../") {
                i = i.saturating_add(3);
            } else if rem.starts_with("./") {
                i = i.saturating_add(2);
            } else {
                break;
            }
        }
    }
    while let Some(&b) = bytes.get(i) {
        match b {
            b'+' | b'-' => {
                let prev = i.checked_sub(1).and_then(|p| bytes.get(p)).copied();
                let is_exp = starts_numeric
                    && if is_hex {
                        matches!(prev, Some(b'p' | b'P'))
                    } else {
                        matches!(prev, Some(b'e' | b'E'))
                    };
                if !is_exp {
                    return true;
                }
            }
            b'*' | b'/' | b'%' | b'(' | b')' | b'!' | b'&' | b'|' | b'=' | b'<' | b'>' => {
                return true;
            }
            _ => {}
        }
        i = i.saturating_add(1);
    }
    false
}

/// Returns `true` when `raw_stem` split before `.CONST` is an unspaced division or subtraction
/// (`TOTAL/common`, `TOTAL-common`, `16-common`) rather than a file/import stem.
#[must_use]
pub fn is_disguised_arith_stem<F>(raw_stem: &str, mut is_local_name: F) -> bool
where
    F: FnMut(&str) -> bool,
{
    let has_rel = raw_stem.starts_with("./") || raw_stem.starts_with("../");
    if !has_rel
        && let Some((lhs, _rhs)) = raw_stem.split_once('/')
        && (lhs.is_empty()
            || lhs.bytes().all(|b| b.is_ascii_digit() || b == b'_')
            || lhs.bytes().any(|b| b.is_ascii_uppercase())
            || is_local_name(lhs))
    {
        return true;
    }
    let tail = raw_stem.rsplit('/').next().unwrap_or(raw_stem);
    if let Some((lhs, _rhs)) = tail.split_once('-')
        && !lhs.is_empty()
        && (lhs.bytes().all(|b| b.is_ascii_digit() || b == b'_')
            || (!has_rel && (lhs.bytes().any(|b| b.is_ascii_uppercase()) || is_local_name(lhs))))
    {
        return true;
    }
    false
}

/// Consumes a local identifier or cross-template reference (`common.PI`, `../dir/my-lib.PI`,
/// `3d_lut.SIZE`) from the front of `cursor`, returning `Some((token, remainder))`.
#[must_use]
pub(super) fn take_ref_token<F>(cursor: &str, mut is_local_name: F) -> Option<(&str, &str)>
where
    F: FnMut(&str) -> bool,
{
    let s = cursor.trim_start();
    let bytes = s.as_bytes();
    let mut i = 0_usize;
    let mut had_rel = false;
    while let Some(rem) = s.get(i..) {
        if rem.starts_with("../") {
            i = i.saturating_add(3);
            had_rel = true;
        } else if rem.starts_with("./") {
            i = i.saturating_add(2);
            had_rel = true;
        } else {
            break;
        }
    }
    if !had_rel && bytes.get(i).is_some_and(u8::is_ascii_digit) {
        let mut j = i;
        let mut saw_alpha = false;
        while let Some(&b) = bytes.get(j) {
            if b.is_ascii_alphabetic() || b == b'_' {
                saw_alpha = true;
                j = j.saturating_add(1);
            } else if b.is_ascii_digit() || (b == b'-' && saw_alpha) {
                j = j.saturating_add(1);
            } else {
                break;
            }
        }
        if saw_alpha && bytes.get(j) == Some(&b'.') {
            let end = scan_ident_end(s, j.saturating_add(1));
            let cand = s.get(..end)?;
            if split_cross_template_ref(cand).is_some() {
                return Some((cand, s.get(end..).unwrap_or("")));
            }
        }
        return None;
    }

    let first_ch = s.get(i..)?.chars().next()?;
    if !(first_ch.is_ascii_alphabetic() || first_ch == '_') {
        return None;
    }
    let mut j = i;
    while let Some(&b) = bytes.get(j) {
        if b.is_ascii_alphanumeric() || b == b'_' {
            j = j.saturating_add(1);
        } else if b == b'/' && had_rel {
            let mut probe = j.saturating_add(1);
            while let Some(&pb) = bytes.get(probe) {
                if pb.is_ascii_alphanumeric() || matches!(pb, b'_' | b'-' | b'/') {
                    probe = probe.saturating_add(1);
                } else if pb == b'.' {
                    let end = scan_ident_end(s, probe.saturating_add(1));
                    let cand = s.get(..end)?;
                    if split_cross_template_ref(cand).is_some() {
                        return Some((cand, s.get(end..).unwrap_or("")));
                    }
                    return None;
                } else {
                    break;
                }
            }
            break;
        } else if b == b'-' {
            let prefix = s.get(i..j).unwrap_or("");
            if prefix.bytes().any(|c| c.is_ascii_uppercase()) || is_local_name(prefix) {
                break;
            }
            let mut probe = j.saturating_add(1);
            while let Some(&pb) = bytes.get(probe) {
                if pb.is_ascii_alphanumeric() || pb == b'_' || pb == b'-' {
                    probe = probe.saturating_add(1);
                } else {
                    break;
                }
            }
            if bytes.get(probe) == Some(&b'.') {
                let end = scan_ident_end(s, probe.saturating_add(1));
                let cand = s.get(..end)?;
                if split_cross_template_ref(cand).is_some() {
                    return Some((cand, s.get(end..).unwrap_or("")));
                }
            }
            break;
        } else if b == b'.' {
            let end = scan_ident_end(s, j.saturating_add(1));
            let cand = s.get(..end)?;
            if split_cross_template_ref(cand).is_some() {
                return Some((cand, s.get(end..).unwrap_or("")));
            }
            return None;
        } else {
            break;
        }
    }
    if had_rel {
        return None;
    }
    let tok = s.get(..j)?;
    is_ascii_ident(tok).then(|| (tok, s.get(j..).unwrap_or("")))
}

fn scan_ident_end(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s.get(pos..).and_then(|r| r.chars().next()) {
        if is_ascii_ident_char(ch) {
            pos = pos.saturating_add(ch.len_utf8());
        } else {
            break;
        }
    }
    pos
}

/// Consumes an unsigned integer or float literal (including `1e-5` / `0x1p+2` exponents and
/// optional type suffixes like `u`/`i`/`f`/`h`), returning `(token, remainder)`.
#[must_use]
pub(super) fn take_number_token(cursor: &str) -> (&str, &str) {
    let s = cursor.trim_start();
    let bytes = s.as_bytes();
    if !bytes.first().is_some_and(u8::is_ascii_digit) {
        return ("", s);
    }
    let is_hex = s.starts_with("0x") || s.starts_with("0X");
    let mut i = if is_hex { 2 } else { 0 };
    while let Some(&b) = bytes.get(i) {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' {
            i = i.saturating_add(1);
        } else if b == b'+' || b == b'-' {
            let prev = i.checked_sub(1).and_then(|p| bytes.get(p)).copied();
            let is_exp = if is_hex {
                matches!(prev, Some(b'p' | b'P'))
            } else {
                matches!(prev, Some(b'e' | b'E'))
            };
            if is_exp {
                i = i.saturating_add(1);
            } else {
                break;
            }
        } else {
            break;
        }
    }
    (s.get(..i).unwrap_or(""), s.get(i..).unwrap_or(""))
}

/// Extracts every unique cross-template `<stem>` referenced inside `raw` (including unspaced
/// `sibling.TILE/2`, `sibling.TILE-1`, `TOTAL/common.TILE`, `32-common.TILE`, and
/// `../dir/my-lib.TILE/2`), stripping any suffix in `known_extensions`.
pub fn collect_expr_ref_stems(raw: &str, known_extensions: &[&str], out: &mut Vec<String>) {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    for (dot_idx, &b) in bytes.iter().enumerate() {
        if b != b'.' {
            continue;
        }
        let after_start = dot_idx.saturating_add(1);
        let Some(first_right) = trimmed.get(after_start..).and_then(|s| s.chars().next()) else {
            continue;
        };
        if !(first_right.is_ascii_alphabetic() || first_right == '_') {
            continue;
        }
        let right_end = scan_ident_end(trimmed, after_start);
        let mut left = dot_idx;
        while let Some(prev_idx) = left.checked_sub(1)
            && let Some(&prev) = bytes.get(prev_idx)
        {
            if prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'-' {
                left = prev_idx;
            } else {
                break;
            }
        }
        if left == dot_idx {
            continue;
        }
        while let Some(rel_dash) = trimmed.get(left..dot_idx).and_then(|s| s.find('-')) {
            let lhs = trimmed.get(left..left + rel_dash).unwrap_or("");
            if lhs.is_empty()
                || lhs.bytes().all(|c| c.is_ascii_digit() || c == b'_')
                || lhs.bytes().any(|c| c.is_ascii_uppercase())
            {
                left = left.saturating_add(rel_dash).saturating_add(1);
            } else {
                break;
            }
        }
        let mut full_left = left;
        while let Some(prev_idx) = full_left.checked_sub(1)
            && let Some(&prev) = bytes.get(prev_idx)
        {
            if prev.is_ascii_alphanumeric() || matches!(prev, b'_' | b'-' | b'/' | b'.') {
                full_left = prev_idx;
            } else {
                break;
            }
        }
        let full_slice = trimmed.get(full_left..).unwrap_or("");
        let candidate = if full_slice.starts_with("./") || full_slice.starts_with("../") {
            trimmed.get(full_left..right_end)
        } else {
            trimmed.get(left..right_end)
        };
        if let Some(cand) = candidate
            && let Some((raw_stem, _item)) = split_cross_template_ref(cand)
        {
            let stem = extract_file_stem(raw_stem, known_extensions);
            if !stem.is_empty() && !out.iter().any(|s| s == stem) {
                out.push(stem.into());
            }
        }
    }
}
