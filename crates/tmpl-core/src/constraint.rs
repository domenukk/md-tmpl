//! Shared numeric range (`int(lo..=hi)`, `float(lo..hi)`) and integer enum (`int enum(8, 16, 32)`)
//! constraint types, syntax parsers, and Rust variant naming.

use alloc::{format, string::String, vec::Vec};
use core::fmt;

/// Inclusive range operator (`min..=max`).
pub const RANGE_INCLUSIVE: &str = "..=";

/// Half-open upper-exclusive range operator (`min..max`).
pub const RANGE_EXCLUSIVE: &str = "..";

/// Prefix introducing an enum domain (`enum(`).
pub const ENUM_OPEN: &str = "enum(";

/// Suffix closing an enum or range domain (`)`).
pub const DOMAIN_CLOSE: char = ')';

/// A validated 64-bit signed integer range constraint (`int(min..=max)` or `int(min..max)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IntRange {
    /// Inclusive lower bound.
    pub min: i64,
    /// Upper bound (inclusive when [`Self::inclusive_max`] is `true`, exclusive otherwise).
    pub max: i64,
    /// `true` for `min..=max`, `false` for `min..max`.
    pub inclusive_max: bool,
}

impl IntRange {
    /// Constructs a validated [`IntRange`], rejecting empty intervals (`min > max` or `min >= max`).
    ///
    /// # Errors
    ///
    /// Returns a human-readable reason string if the interval is empty.
    pub fn new(min: i64, max: i64, inclusive_max: bool) -> Result<Self, String> {
        let valid = if inclusive_max { min <= max } else { min < max };
        if !valid {
            let sep = if inclusive_max {
                RANGE_INCLUSIVE
            } else {
                RANGE_EXCLUSIVE
            };
            return Err(format!("empty integer range `{min}{sep}{max}`"));
        }
        Ok(Self {
            min,
            max,
            inclusive_max,
        })
    }

    /// Returns `true` if `value` lies within this range.
    #[must_use]
    #[inline]
    pub const fn contains(self, value: i64) -> bool {
        if self.inclusive_max {
            value >= self.min && value <= self.max
        } else {
            value >= self.min && value < self.max
        }
    }

    /// Enumerates every integer in this range when its cardinality is `<= max_cardinality`
    /// (used by finite-domain [`crate::reachability`] checking).
    #[must_use]
    pub fn enumerate_bounded(self, max_cardinality: usize) -> Option<Vec<i64>> {
        let end = if self.inclusive_max {
            self.max
        } else {
            self.max.checked_sub(1)?
        };
        let span = i128::from(end)
            .checked_sub(i128::from(self.min))?
            .checked_add(1)?;
        let Ok(cap) = usize::try_from(span) else {
            return None;
        };
        if cap > max_cardinality {
            return None;
        }
        Some((self.min..=end).collect())
    }
}

impl fmt::Display for IntRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sep = if self.inclusive_max {
            RANGE_INCLUSIVE
        } else {
            RANGE_EXCLUSIVE
        };
        write!(f, "{}{sep}{}", self.min, self.max)
    }
}

/// A validated finite IEEE-754 `f64` range constraint (`float(min..=max)` or `float(min..max)`).
///
/// Implements `Eq` via canonicalized bit representation (`-0.0` normalized to `+0.0`; both bounds
/// are strictly finite and never `NaN`).
#[derive(Debug, Clone, Copy)]
pub struct FloatRange {
    /// Inclusive finite lower bound.
    pub min: f64,
    /// Finite upper bound (inclusive when [`Self::inclusive_max`] is `true`, exclusive otherwise).
    pub max: f64,
    /// `true` for `min..=max`, `false` for `min..max`.
    pub inclusive_max: bool,
}

impl PartialEq for FloatRange {
    fn eq(&self, other: &Self) -> bool {
        canon_f64_bits(self.min) == canon_f64_bits(other.min)
            && canon_f64_bits(self.max) == canon_f64_bits(other.max)
            && self.inclusive_max == other.inclusive_max
    }
}

impl Eq for FloatRange {}

impl core::hash::Hash for FloatRange {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        canon_f64_bits(self.min).hash(state);
        canon_f64_bits(self.max).hash(state);
        self.inclusive_max.hash(state);
    }
}

#[inline]
const fn canon_f64_bits(v: f64) -> u64 {
    if v == 0.0 {
        0.0_f64.to_bits()
    } else {
        v.to_bits()
    }
}

impl FloatRange {
    /// Constructs a validated [`FloatRange`], rejecting non-finite bounds and empty intervals.
    ///
    /// # Errors
    ///
    /// Returns a human-readable reason string if either bound is non-finite or the range is empty.
    pub fn new(min: f64, max: f64, inclusive_max: bool) -> Result<Self, String> {
        if !min.is_finite() || !max.is_finite() {
            return Err("float range bounds must be finite".into());
        }
        let valid = if inclusive_max { min <= max } else { min < max };
        if !valid {
            let sep = if inclusive_max {
                RANGE_INCLUSIVE
            } else {
                RANGE_EXCLUSIVE
            };
            return Err(format!(
                "empty float range `{}{sep}{}`",
                fmt_f64(min),
                fmt_f64(max)
            ));
        }
        Ok(Self {
            min: if min == 0.0 { 0.0 } else { min },
            max: if max == 0.0 { 0.0 } else { max },
            inclusive_max,
        })
    }

    /// Returns `true` if `value` is finite and lies within this range (`NaN` is always rejected).
    #[must_use]
    #[inline]
    pub const fn contains(self, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        if self.inclusive_max {
            value >= self.min && value <= self.max
        } else {
            value >= self.min && value < self.max
        }
    }
}

impl fmt::Display for FloatRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sep = if self.inclusive_max {
            RANGE_INCLUSIVE
        } else {
            RANGE_EXCLUSIVE
        };
        write!(f, "{}{sep}{}", fmt_f64(self.min), fmt_f64(self.max))
    }
}

fn fmt_f64(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

/// Splits the interior of `lo..=hi` or `lo..hi` into `(lo_trimmed, hi_trimmed, inclusive_max)`.
#[must_use]
pub fn split_range_spec(inner: &str) -> Option<(&str, &str, bool)> {
    let (lo, hi, inc) = if let Some((l, h)) = inner.split_once(RANGE_INCLUSIVE) {
        (l.trim(), h.trim(), true)
    } else if let Some((l, h)) = inner.split_once(RANGE_EXCLUSIVE) {
        (l.trim(), h.trim(), false)
    } else {
        return None;
    };
    if lo.is_empty() || hi.is_empty() {
        return None;
    }
    Some((lo, hi, inc))
}

/// Parses an `i64` literal supporting optional `_` digit separators and `0x`/`0X` hex
/// (rejecting leading `+`, interior signs, and malformed underscores such as `0_x10`).
///
/// # Errors
///
/// Returns the offending trimmed text on invalid syntax or overflow.
pub fn parse_i64_literal(raw: &str) -> Result<i64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('+')
        || trimmed.starts_with('_')
        || trimmed.ends_with('_')
    {
        return Err(trimmed.into());
    }
    let (neg, body) = match trimmed.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, trimmed),
    };
    if body.is_empty() || body.starts_with('_') || body.ends_with('_') || body.contains("__") {
        return Err(trimmed.into());
    }
    if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        if hex.is_empty()
            || hex.starts_with('_')
            || hex.ends_with('_')
            || hex.contains("__")
            || !hex.bytes().all(|b| b.is_ascii_hexdigit() || b == b'_')
        {
            return Err(trimmed.into());
        }
        let clean: String = hex.chars().filter(|&c| c != '_').collect();
        let combined = if neg { format!("-{clean}") } else { clean };
        i64::from_str_radix(&combined, 16).map_err(|_e| String::from(trimmed))
    } else {
        if !body.bytes().all(|b| b.is_ascii_digit() || b == b'_') {
            return Err(trimmed.into());
        }
        let clean: String = body.chars().filter(|&c| c != '_').collect();
        let combined = if neg { format!("-{clean}") } else { clean };
        combined.parse::<i64>().map_err(|_e| String::from(trimmed))
    }
}

/// Parses a finite `f64` literal supporting optional `_` digit separators (rejecting leading `+`,
/// `NaN`/`inf`, and `_` adjacent to `.`, `e`/`E`, or signs).
///
/// # Errors
///
/// Returns the offending trimmed text on invalid syntax or non-finite value.
pub fn parse_f64_literal(raw: &str) -> Result<f64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('+')
        || trimmed.starts_with('_')
        || trimmed.ends_with('_')
        || trimmed.contains("__")
    {
        return Err(trimmed.into());
    }
    let bytes = trimmed.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'_' {
            let prev_digit = idx
                .checked_sub(1)
                .and_then(|p| bytes.get(p))
                .is_some_and(u8::is_ascii_digit);
            let next_digit = bytes
                .get(idx.saturating_add(1))
                .is_some_and(u8::is_ascii_digit);
            if !prev_digit || !next_digit {
                return Err(trimmed.into());
            }
        }
    }
    let clean: String = trimmed.chars().filter(|&c| c != '_').collect();
    let v = clean.parse::<f64>().map_err(|_e| String::from(trimmed))?;
    if !v.is_finite() {
        return Err(trimmed.into());
    }
    Ok(v)
}

/// Parses `int(lo..=hi)` / `int(lo..hi)` from its parenthesized `inner` string.
///
/// # Errors
///
/// Returns a human-readable diagnostic on syntax, overflow, or empty-interval failure.
pub fn parse_int_range(inner: &str) -> Result<IntRange, String> {
    let Some((lo_s, hi_s, inc)) = split_range_spec(inner) else {
        return Err(format!(
            "invalid integer range `int({inner})`: expected `lo..=hi` or `lo..hi`"
        ));
    };
    let lo = parse_i64_literal(lo_s)
        .map_err(|bad| format!("invalid integer range lower bound `{bad}`"))?;
    let hi = parse_i64_literal(hi_s)
        .map_err(|bad| format!("invalid integer range upper bound `{bad}`"))?;
    IntRange::new(lo, hi, inc)
}

/// Parses `float(lo..=hi)` / `float(lo..hi)` from its parenthesized `inner` string.
///
/// # Errors
///
/// Returns a human-readable diagnostic on syntax, non-finite bound, or empty-interval failure.
pub fn parse_float_range(inner: &str) -> Result<FloatRange, String> {
    let Some((lo_s, hi_s, inc)) = split_range_spec(inner) else {
        return Err(format!(
            "invalid float range `float({inner})`: expected `lo..=hi` or `lo..hi`"
        ));
    };
    let lo = parse_f64_literal(lo_s)
        .map_err(|bad| format!("invalid float range lower bound `{bad}`"))?;
    let hi = parse_f64_literal(hi_s)
        .map_err(|bad| format!("invalid float range upper bound `{bad}`"))?;
    FloatRange::new(lo, hi, inc)
}

/// Parses `int enum(v1, v2, ...)` from the comma-separated interior of `enum(...)`, preserving
/// declaration order and rejecting duplicate values.
///
/// # Errors
///
/// Returns a human-readable diagnostic if empty, contains duplicates, or any entry is not a valid
/// `i64` literal.
pub fn parse_int_enum(inner: &str) -> Result<Vec<i64>, String> {
    let mut out = Vec::new();
    for raw in inner.split(',') {
        let tok = raw.trim();
        if tok.is_empty() {
            if !out.is_empty() || inner.contains(',') {
                return Err(format!("empty entry in integer enum `int enum({inner})`"));
            }
            continue;
        }
        let val = parse_i64_literal(tok)
            .map_err(|bad| format!("invalid `int` literal `{bad}` in `int enum(...)`"))?;
        if out.contains(&val) {
            return Err(format!(
                "duplicate integer value `{val}` in `int enum(...)`"
            ));
        }
        out.push(val);
    }
    if out.is_empty() {
        return Err("`int enum()` must list at least one integer variant".into());
    }
    Ok(out)
}

/// Formats the canonical Rust enum variant identifier for an integer enum value (`64` -> `"V64"`,
/// `-1` -> `"Neg1"`, `i64::MIN` -> `"Neg9223372036854775808"`), shared by `md-tmpl` and `wgsl-tmpl`.
#[must_use]
pub fn int_enum_variant_ident(value: i64) -> String {
    if value < 0 {
        let mag = value.unsigned_abs();
        format!("Neg{mag}")
    } else {
        format!("V{value}")
    }
}
