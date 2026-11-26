//! Frontmatter type declarations and validation.

use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};
use core::fmt;

use crate::value::Value;

/// Expected type of a template variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VarType {
    /// `str` — expects a string value.
    Str,
    /// `bool` — expects a boolean value.
    Bool,
    /// `int` — expects an integer value.
    Int,
    /// `int(lo..=hi)` or `int(lo..hi)` — expects an integer within validated bounds.
    IntRange(tmpl_core::constraint::IntRange),
    /// `int enum(v1, v2, ...)` — expects one of a closed set of distinct integers.
    IntEnum(Vec<i64>),
    /// `float` — expects a floating-point value.
    Float,
    /// `float(lo..=hi)` or `float(lo..hi)` — expects a finite float within validated bounds.
    FloatRange(tmpl_core::constraint::FloatRange),
    /// `list(field = type, ...)` — required fields per item.
    List(Vec<VarDecl>),
    /// `struct(field = type, ...)` — required fields.
    Struct(Vec<VarDecl>),
    /// `enum(Option1, Option2, ...)` — expects one of these variants.
    Enum(Vec<VariantDecl>),
    /// `tmpl(field = type, ...)` — expects a template with matching params.
    Tmpl(Vec<VarDecl>),
    /// `option(T)` — syntactic sugar for `enum(Some(val = T), None)`.
    /// Accepts `Value::None` or the inner `T` type directly.
    Option(Box<VarType>),
}

/// Exact IEEE-754 check whether integer `n` lies inside `FloatRange` without lossy casts.
fn int_in_float_range(n: i64, range: tmpl_core::constraint::FloatRange) -> bool {
    use core::cmp::Ordering;
    let ge_min = matches!(
        crate::compiled::render::cmp_int_float(n, range.min),
        Some(Ordering::Greater | Ordering::Equal)
    );
    let le_max = match crate::compiled::render::cmp_int_float(n, range.max) {
        Some(Ordering::Less) => true,
        Some(Ordering::Equal) => range.inclusive_max,
        _ => false,
    };
    ge_min && le_max
}

/// Write a comma-separated `name = type` field list.
fn fmt_fields(fields: &[VarDecl], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    for (i, decl) in fields.iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        if decl.name.is_empty() {
            write!(f, "{}", decl.var_type)?;
        } else {
            write!(f, "{} = {}", decl.name, decl.var_type)?;
        }
    }
    Ok(())
}

impl fmt::Display for VarType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Str => f.write_str(crate::consts::TYPE_STR),
            Self::Bool => f.write_str(crate::consts::TYPE_BOOL),
            Self::Int => f.write_str(crate::consts::TYPE_INT),
            Self::IntRange(range) => write!(f, "{}{range})", crate::consts::TYPE_INT_PREFIX),
            Self::IntEnum(values) => {
                f.write_str(crate::consts::TYPE_INT_ENUM_PREFIX)?;
                for (i, v) in values.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{v}")?;
                }
                f.write_str(")")
            }
            Self::Float => f.write_str(crate::consts::TYPE_FLOAT),
            Self::FloatRange(range) => write!(f, "{}{range})", crate::consts::TYPE_FLOAT_PREFIX),
            Self::List(fields) => {
                f.write_str(crate::consts::TYPE_LIST_PREFIX)?;
                fmt_fields(fields, f)?;
                write!(f, ")")
            }
            Self::Struct(fields) => {
                f.write_str(crate::consts::TYPE_STRUCT_PREFIX)?;
                fmt_fields(fields, f)?;
                write!(f, ")")
            }
            Self::Enum(variants) => {
                f.write_str(crate::consts::TYPE_ENUM_PREFIX)?;
                for (i, var) in variants.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", var.name)?;
                    if !var.fields.is_empty() {
                        write!(f, "(")?;
                        fmt_fields(&var.fields, f)?;
                        write!(f, ")")?;
                    }
                }
                write!(f, ")")
            }
            Self::Tmpl(fields) => {
                f.write_str(crate::consts::TYPE_TMPL_PREFIX)?;
                fmt_fields(fields, f)?;
                write!(f, ")")
            }
            Self::Option(inner) => write!(f, "{}{inner})", crate::consts::TYPE_OPTION_PREFIX),
        }
    }
}

impl VarType {
    /// Returns `true` if this type can be directly displayed via `{{ expr }}`.
    ///
    /// Scalar types (`str`, `int`, `float`, `bool`) and unit-only enums (all
    /// variants have zero fields) are displayable. Compound types (`list`,
    /// `struct`, data `enum`, `tmpl`, `option`) must be accessed through
    /// iteration, field access, `kind()`, `has()`, or `{% match %}` instead.
    #[must_use]
    pub fn is_displayable(&self) -> bool {
        match self {
            Self::Str
            | Self::Int
            | Self::IntRange(_)
            | Self::IntEnum(_)
            | Self::Float
            | Self::FloatRange(_)
            | Self::Bool => true,
            Self::Enum(variants) => variants.iter().all(|v| v.fields.is_empty()),
            Self::List(_) | Self::Struct(_) | Self::Tmpl(_) | Self::Option(_) => false,
        }
    }

    /// Returns `true` if this type is an integer (`int`, `int(lo..=hi)`, or `int enum(...)`).
    #[must_use]
    pub const fn is_int_like(&self) -> bool {
        matches!(self, Self::Int | Self::IntRange(_) | Self::IntEnum(_))
    }

    /// Returns `true` if this type is a float (`float` or `float(lo..=hi)`).
    #[must_use]
    pub const fn is_float_like(&self) -> bool {
        matches!(self, Self::Float | Self::FloatRange(_))
    }

    /// Returns `true` if this type is numeric (`int`-like or `float`-like).
    #[must_use]
    pub const fn is_numeric(&self) -> bool {
        self.is_int_like() || self.is_float_like()
    }

    /// Returns `true` if `value` is compatible with this declared type.
    ///
    /// - Scalar types match their corresponding `Value` variant.
    /// - `List(fields)` matches `Value::List`; if `fields` is non-empty,
    ///   **every** item must be a `Struct` with all required keys **and**
    ///   matching value types (recursive).
    /// - `Struct(fields)` matches `Value::Struct`; required keys must be present
    ///   with matching value types (recursive).
    /// - `Enum(variants)` matches unit variants as `Value::Str`, struct
    ///   variants as `Value::Struct` with `__kind__` + typed fields.
    #[must_use]
    pub fn matches(&self, value: &Value) -> bool {
        self.check_fast(value)
    }

    /// Validate `value` against this type, returning a structured error with
    /// the path to the first mismatch on failure.
    ///
    /// Uses a two-pass strategy: a fast discriminant-only check first (zero
    /// allocations), falling back to the full path-building check only when
    /// a mismatch is detected.
    ///
    /// # Errors
    ///
    /// Returns [`TypeCheckError`] with the dotted path to the mismatched field,
    /// the expected type, the actual type, and a preview of the actual value.
    pub fn check(&self, value: &Value) -> Result<(), TypeCheckError> {
        // Fast path: discriminant-only check, zero allocations.
        if self.check_fast(value) {
            return Ok(());
        }
        // Slow path: build the full error path.
        self.check_inner(value, String::new())
    }

    /// Fast discriminant-only type check — returns `true` if the value matches.
    ///
    /// This avoids all `String` allocations (no path building, no error
    /// formatting) and is used as the first pass in [`check`](Self::check).
    /// For deeply nested types with many list items, this is dramatically
    /// faster than the full `check_inner` path on the success case.
    #[inline]
    fn check_fast(&self, value: &Value) -> bool {
        match self {
            Self::Str => matches!(value, Value::Str(_)),
            Self::Bool => matches!(value, Value::Bool(_)),
            Self::Int => matches!(value, Value::Int(_)),
            Self::IntRange(range) => matches!(value, Value::Int(n) if range.contains(*n)),
            Self::IntEnum(values) => matches!(value, Value::Int(n) if values.contains(n)),
            // Accept Int as Float (lossless widening) — important for
            // JS/JSON backends where 5.0 is indistinguishable from 5.
            Self::Float => matches!(value, Value::Float(_) | Value::Int(_)),
            Self::FloatRange(range) => match value {
                Value::Float(f) => range.contains(*f),
                Value::Int(n) => int_in_float_range(*n, *range),
                _ => false,
            },
            Self::List(fields) => Self::check_fast_list(fields, value),
            Self::Struct(fields) => Self::check_fast_struct(fields, value),
            Self::Enum(variants) => Self::check_fast_enum(variants, value),
            Self::Tmpl(expected) => Self::check_fast_tmpl(expected, value),
            Self::Option(inner) => matches!(value, Value::None) || inner.check_fast(value),
        }
    }

    /// Fast check for `List` types: each item must match the declared fields.
    #[inline]
    fn check_fast_list(fields: &[VarDecl], value: &Value) -> bool {
        let Value::List(items) = value else {
            return false;
        };
        if fields.is_empty() {
            return true;
        }
        if fields.len() == 1 && fields[0].name.is_empty() {
            let elem_type = &fields[0].var_type;
            return items.iter().all(|item| elem_type.check_fast(item));
        }
        for item in items.iter() {
            let Value::Struct(map) = item else {
                return false;
            };
            if !Self::check_fast_struct_fields(fields, map) {
                return false;
            }
        }
        true
    }

    /// Fast check for `Struct` types: extract the map and delegate to field checking.
    #[inline]
    fn check_fast_struct(fields: &[VarDecl], value: &Value) -> bool {
        let Value::Struct(map) = value else {
            return false;
        };
        Self::check_fast_struct_fields(fields, map)
    }

    /// Shared struct field checking: every declared field must be present with a
    /// matching value type (recursive).
    #[inline]
    fn check_fast_struct_fields(
        fields: &[VarDecl],
        map: &crate::compat::HashMap<String, Value>,
    ) -> bool {
        for decl in fields {
            match map.get(&decl.name) {
                Some(v) => {
                    if !decl.var_type.check_fast(v) {
                        return false;
                    }
                }
                None => return false,
            }
        }
        true
    }

    /// Fast check for `Enum` types: unit variants match strings, struct variants
    /// match dicts with an `ENUM_TAG_KEY` field and typed fields.
    fn check_fast_enum(variants: &[VariantDecl], value: &Value) -> bool {
        match value {
            Value::Str(s) => variants.iter().any(|v| v.name == *s && v.fields.is_empty()),
            Value::Struct(map) => {
                let tag_key = crate::consts::ENUM_TAG_KEY;
                let Some(Value::Str(tag)) = map.get(tag_key) else {
                    return false;
                };
                let Some(var) = variants.iter().find(|v| v.name == *tag) else {
                    return false;
                };
                for decl in &var.fields {
                    match map.get(&decl.name) {
                        Some(v) => {
                            if !decl.var_type.check_fast(v) {
                                return false;
                            }
                        }
                        None => return false,
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Fast check for `Tmpl` types: the template's parameters must match the
    /// expected signature.
    fn check_fast_tmpl(expected: &[VarDecl], value: &Value) -> bool {
        let Value::Tmpl(tmpl) = value else {
            return false;
        };
        let actual_decls = tmpl.declarations();
        for exp in expected {
            match actual_decls.iter().find(|d| d.name == exp.name) {
                Some(act) => {
                    if act.var_type != exp.var_type {
                        return false;
                    }
                }
                None => return false,
            }
        }
        for act in actual_decls {
            if act.default_value.is_none() && !expected.iter().any(|e| e.name == act.name) {
                return false;
            }
        }
        true
    }

    fn check_inner(&self, value: &Value, path: String) -> Result<(), TypeCheckError> {
        match self {
            Self::Str => {
                if matches!(value, Value::Str(_)) {
                    Ok(())
                } else {
                    Err(TypeCheckError::new(path, crate::consts::TYPE_STR, value))
                }
            }
            Self::Bool => {
                if matches!(value, Value::Bool(_)) {
                    Ok(())
                } else {
                    Err(TypeCheckError::new(path, crate::consts::TYPE_BOOL, value))
                }
            }
            Self::Int => {
                if matches!(value, Value::Int(_)) {
                    Ok(())
                } else {
                    Err(TypeCheckError::new(path, crate::consts::TYPE_INT, value))
                }
            }
            Self::IntRange(range) => match value {
                Value::Int(n) if range.contains(*n) => Ok(()),
                Value::Int(n) => Err(TypeCheckError {
                    path,
                    expected: self.to_string(),
                    actual: format!("int({n})"),
                    actual_value: n.to_string(),
                }),
                _ => Err(TypeCheckError::new(path, &self.to_string(), value)),
            },
            Self::IntEnum(values) => match value {
                Value::Int(n) if values.contains(n) => Ok(()),
                Value::Int(n) => Err(TypeCheckError {
                    path,
                    expected: self.to_string(),
                    actual: format!("int({n})"),
                    actual_value: n.to_string(),
                }),
                _ => Err(TypeCheckError::new(path, &self.to_string(), value)),
            },
            Self::Float => {
                // Accept Int as Float (lossless widening) — important for
                // JS/JSON backends where 5.0 is indistinguishable from 5.
                if matches!(value, Value::Float(_) | Value::Int(_)) {
                    Ok(())
                } else {
                    Err(TypeCheckError::new(path, crate::consts::TYPE_FLOAT, value))
                }
            }
            Self::FloatRange(range) => match value {
                Value::Float(f) if range.contains(*f) => Ok(()),
                Value::Int(n) if int_in_float_range(*n, *range) => Ok(()),
                Value::Float(f) => Err(TypeCheckError {
                    path,
                    expected: self.to_string(),
                    actual: format!("float({f})"),
                    actual_value: f.to_string(),
                }),
                Value::Int(n) => Err(TypeCheckError {
                    path,
                    expected: self.to_string(),
                    actual: format!("int({n})"),
                    actual_value: n.to_string(),
                }),
                _ => Err(TypeCheckError::new(path, &self.to_string(), value)),
            },
            Self::List(fields) => Self::check_list(fields, value, path),
            Self::Struct(fields) => Self::check_dict(fields, value, path),
            Self::Enum(variants) => Self::check_enum(variants, value, path),
            Self::Tmpl(params) => Self::check_tmpl(params, value, path),
            Self::Option(inner) => {
                if matches!(value, Value::None) {
                    Ok(())
                } else {
                    inner.check_inner(value, path)
                }
            }
        }
    }

    /// Validate a `List` type: each item must be a dict with all required fields.
    fn check_list(fields: &[VarDecl], value: &Value, path: String) -> Result<(), TypeCheckError> {
        let Value::List(items) = value else {
            return Err(TypeCheckError::new(path, crate::consts::TYPE_LIST, value));
        };
        if fields.is_empty() {
            return Ok(());
        }
        for (i, item) in items.iter().enumerate() {
            if fields.len() == 1 && fields[0].name.is_empty() {
                // Scalar list: each item must match the first field's type.
                fields[0]
                    .var_type
                    .check_inner(item, format!("{path}[{i}]"))?;
                continue;
            }
            let Value::Struct(map) = item else {
                return Err(TypeCheckError::new(
                    format!("{path}[{i}]"),
                    crate::consts::TYPE_STRUCT,
                    item,
                ));
            };
            for decl in fields {
                let field_path = if path.is_empty() {
                    format!("[{i}].{}", decl.name)
                } else {
                    format!("{path}[{i}].{}", decl.name)
                };
                match map.get(&decl.name) {
                    Some(v) => decl.var_type.check_inner(v, field_path)?,
                    None => {
                        return Err(TypeCheckError {
                            path: field_path,
                            expected: decl.var_type.to_string(),
                            actual: "missing".into(),
                            actual_value: String::new(),
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Validate a `Struct` type: all required keys must be present with matching types.
    fn check_dict(fields: &[VarDecl], value: &Value, path: String) -> Result<(), TypeCheckError> {
        let Value::Struct(map) = value else {
            return Err(TypeCheckError::new(path, crate::consts::TYPE_STRUCT, value));
        };
        for decl in fields {
            let field_path = if path.is_empty() {
                decl.name.clone()
            } else {
                format!("{path}.{}", decl.name)
            };
            match map.get(&decl.name) {
                Some(v) => decl.var_type.check_inner(v, field_path)?,
                None => {
                    return Err(TypeCheckError {
                        path: field_path,
                        expected: decl.var_type.to_string(),
                        actual: "missing".into(),
                        actual_value: String::new(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Validate an `Enum` type: unit variants match strings, struct variants
    /// match dicts with an `ENUM_TAG_KEY` field and typed fields.
    fn check_enum(
        variants: &[VariantDecl],
        value: &Value,
        path: String,
    ) -> Result<(), TypeCheckError> {
        match value {
            Value::Str(s) => {
                if variants.iter().any(|v| v.name == *s && v.fields.is_empty()) {
                    Ok(())
                } else {
                    let variant_names: Vec<&str> =
                        variants.iter().map(|v| v.name.as_str()).collect();
                    Err(TypeCheckError {
                        path,
                        expected: format!("enum({})", variant_names.join(", ")),
                        actual: format!("str({s})"),
                        actual_value: s.clone(),
                    })
                }
            }
            Value::Struct(map) => {
                let tag_key = crate::consts::ENUM_TAG_KEY;
                let Some(Value::Str(tag)) = map.get(tag_key) else {
                    return Err(TypeCheckError {
                        path,
                        expected: format!("enum dict with '{tag_key}' field"),
                        actual: value.type_name().into(),
                        actual_value: value.to_string(),
                    });
                };
                let Some(var) = variants.iter().find(|v| v.name == *tag) else {
                    let variant_names: Vec<&str> =
                        variants.iter().map(|v| v.name.as_str()).collect();
                    return Err(TypeCheckError {
                        path: format!("{path}.{tag_key}"),
                        expected: format!("one of [{}]", variant_names.join(", ")),
                        actual: format!("'{tag}'"),
                        actual_value: tag.clone(),
                    });
                };
                for decl in &var.fields {
                    let field_path = if path.is_empty() {
                        decl.name.clone()
                    } else {
                        format!("{path}.{}", decl.name)
                    };
                    match map.get(&decl.name) {
                        Some(v) => decl.var_type.check_inner(v, field_path)?,
                        None => {
                            return Err(TypeCheckError {
                                path: field_path,
                                expected: decl.var_type.to_string(),
                                actual: "missing".into(),
                                actual_value: String::new(),
                            });
                        }
                    }
                }
                Ok(())
            }
            _ => Err(TypeCheckError::new(
                path,
                &VarType::Enum(variants.to_vec()).to_string(),
                value,
            )),
        }
    }

    /// Validate a `Tmpl` type: the value must be a template whose parameters
    /// match the expected signature.
    fn check_tmpl(expected: &[VarDecl], value: &Value, path: String) -> Result<(), TypeCheckError> {
        let Value::Tmpl(tmpl) = value else {
            return Err(TypeCheckError::new(path, crate::consts::TYPE_TMPL, value));
        };

        // Check if the template's parameters match the expected signature.
        // Rule: The template must accept ALL parameters defined in the signature
        // with matching types. It may have additional parameters IF they have
        // default values.
        let actual_decls = tmpl.declarations();

        for exp in expected {
            let found = actual_decls.iter().find(|d| d.name == exp.name);
            match found {
                Some(act) => {
                    if act.var_type != exp.var_type {
                        return Err(TypeCheckError {
                            path: if path.is_empty() {
                                exp.name.clone()
                            } else {
                                format!("{path}.{}", exp.name)
                            },
                            expected: exp.var_type.to_string(),
                            actual: act.var_type.to_string(),
                            actual_value: String::new(),
                        });
                    }
                }
                None => {
                    return Err(TypeCheckError {
                        path: if path.is_empty() {
                            exp.name.clone()
                        } else {
                            format!("{path}.{}", exp.name)
                        },
                        expected: exp.var_type.to_string(),
                        actual: "missing".into(),
                        actual_value: String::new(),
                    });
                }
            }
        }

        // Also check if the template has any REQUIRED parameters not in the signature.
        for act in actual_decls {
            if act.default_value.is_none() && !expected.iter().any(|e| e.name == act.name) {
                return Err(TypeCheckError {
                    path: if path.is_empty() {
                        act.name.clone()
                    } else {
                        format!("{path}.{}", act.name)
                    },
                    expected: "in signature".into(),
                    actual: "missing".into(),
                    actual_value: String::new(),
                });
            }
        }

        Ok(())
    }
}

/// Structured error from [`VarType::check`] with the path to the mismatch.
#[derive(Debug, Clone)]
pub struct TypeCheckError {
    /// Dotted path to the mismatched field (e.g. `"tasks[2].title"`).
    pub path: String,
    /// The expected type at that path.
    pub expected: String,
    /// The actual type found.
    pub actual: String,
    /// Preview of the actual value.
    pub actual_value: String,
}

/// Maximum length for the actual-value preview in error messages.
const MAX_PREVIEW_LEN: usize = 60;

impl TypeCheckError {
    fn new(path: String, expected: &str, value: &Value) -> Self {
        let preview = value.to_string();
        let actual_value = if preview.len() > MAX_PREVIEW_LEN {
            // Truncate at a character boundary to avoid panicking on multi-byte UTF-8.
            let truncate_at = crate::error::floor_char_boundary(&preview, MAX_PREVIEW_LEN - 3);
            format!("{}…", &preview[..truncate_at])
        } else {
            preview
        };
        Self {
            path,
            expected: expected.into(),
            actual: value.type_name().into(),
            actual_value,
        }
    }
}

impl fmt::Display for TypeCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "expected {}, got {}", self.expected, self.actual)?;
        } else {
            write!(
                f,
                "at '{}': expected {}, got {}",
                self.path, self.expected, self.actual
            )?;
        }
        if !self.actual_value.is_empty() {
            write!(f, " ({})", self.actual_value)?;
        }
        Ok(())
    }
}

/// Declarative sanitization policy attached to a template parameter or field in frontmatter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SanitizeSpec {
    /// In-place control-token + enclosing-XML-tag sanitization (`| sanitize`).
    Inline,
    /// Boundary-wrapped XML block sanitization (`| sanitize("tag")` or `| sanitize("tag", "notice")`).
    Block {
        /// Validated XML `NCName` tag specification (`"tag"` or `"tag,outer"`).
        tag: String,
        /// Optional custom boundary notice (`Some("")` omits notice; `None` uses template/default notice).
        notice: Option<String>,
    },
}

/// A variant declaration inside an enum type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantDecl {
    /// Variant name.
    pub name: String,
    /// Optional associated fields for struct variants.
    pub fields: Vec<VarDecl>,
}

/// A variable declaration: name + type + optional default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarDecl {
    /// Variable name.
    pub name: String,
    /// Expected type.
    pub var_type: VarType,
    /// Optional default value for this parameter (or mandatory value for a constant).
    pub default_value: Option<crate::value::Value>,
}

impl VarDecl {
    /// Returns the default value for this declaration, if any.
    #[must_use]
    pub fn default_value(&self) -> Option<&crate::value::Value> {
        self.default_value.as_ref()
    }
}

impl VarType {
    /// Returns `true` if a declarative `| sanitize` policy can be attached directly to this type
    /// (`str`, `option(str)`, or scalar `list(str)`).
    #[must_use]
    pub fn allows_sanitize(&self) -> bool {
        match self {
            Self::Str => true,
            Self::Option(inner) => inner.allows_sanitize(),
            Self::List(fields) => {
                fields.len() == 1
                    && fields[0].name.is_empty()
                    && fields[0].var_type.allows_sanitize()
            }
            _ => false,
        }
    }

    /// Returns `true` if this type is an `option(T)`.
    ///
    /// `option` is a first-class type: a literal `enum(Some(val = T), None)`
    /// is an ordinary enum, not an option. Use `option(T)` for options.
    #[must_use]
    pub fn is_option(&self) -> bool {
        matches!(self, VarType::Option(_))
    }

    /// Returns `true` if this type or any nested field/variant type contains `option(T)`.
    #[must_use]
    pub(crate) fn contains_option(&self) -> bool {
        match self {
            Self::Option(_) => true,
            Self::List(fields) | Self::Struct(fields) | Self::Tmpl(fields) => {
                fields.iter().any(|d| d.var_type.contains_option())
            }
            Self::Enum(variants) => variants
                .iter()
                .any(|v| v.fields.iter().any(|d| d.var_type.contains_option())),
            Self::Str
            | Self::Bool
            | Self::Int
            | Self::IntRange(_)
            | Self::IntEnum(_)
            | Self::Float
            | Self::FloatRange(_) => false,
        }
    }

    pub(crate) fn contains_float(&self) -> bool {
        match self {
            Self::Float | Self::FloatRange(_) => true,
            Self::Option(inner) => inner.contains_float(),
            Self::List(fields) | Self::Struct(fields) => {
                fields.iter().any(|d| d.var_type.contains_float())
            }
            Self::Enum(variants) => variants
                .iter()
                .any(|v| v.fields.iter().any(|d| d.var_type.contains_float())),
            Self::Str
            | Self::Bool
            | Self::Int
            | Self::IntRange(_)
            | Self::IntEnum(_)
            | Self::Tmpl(_) => false,
        }
    }

    /// Format this type as a canonical declaration string, rendering `str` leaves absent
    /// from `sanitize` (outside `tmpl(...)` signatures) as `"trusted str"`.
    #[must_use]
    pub(crate) fn format_with_sanitize(
        &self,
        prefix: &str,
        sanitize: &crate::compat::HashMap<String, SanitizeSpec>,
    ) -> String {
        fn join_path(prefix: &str, name: &str) -> String {
            if prefix.is_empty() {
                name.to_string()
            } else if name.is_empty() {
                prefix.to_string()
            } else {
                alloc::format!("{prefix}.{name}")
            }
        }
        fn fmt_decls(
            fields: &[VarDecl],
            prefix: &str,
            sanitize: &crate::compat::HashMap<String, SanitizeSpec>,
        ) -> String {
            fields
                .iter()
                .map(|decl| {
                    let sub = join_path(prefix, &decl.name);
                    let ty = decl.var_type.format_with_sanitize(&sub, sanitize);
                    if decl.name.is_empty() {
                        ty
                    } else {
                        alloc::format!("{} = {ty}", decl.name)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        }

        fn escape_string_lit(s: &str) -> String {
            s.replace('\\', "\\\\").replace('"', "\\\"")
        }
        fn format_str_spec(spec: Option<&SanitizeSpec>) -> String {
            match spec {
                None => alloc::format!(
                    "{} {}",
                    crate::consts::TYPE_TRUSTED,
                    crate::consts::TYPE_STR
                ),
                Some(SanitizeSpec::Inline) => crate::consts::TYPE_STR.to_string(),
                Some(SanitizeSpec::Block { tag, notice: None }) => {
                    alloc::format!(
                        "{} | sanitize(\"{}\")",
                        crate::consts::TYPE_STR,
                        escape_string_lit(tag)
                    )
                }
                Some(SanitizeSpec::Block {
                    tag,
                    notice: Some(n),
                }) => alloc::format!(
                    "{} | sanitize(\"{}\", \"{}\")",
                    crate::consts::TYPE_STR,
                    escape_string_lit(tag),
                    escape_string_lit(n)
                ),
            }
        }

        match self {
            Self::Str => format_str_spec(sanitize.get(prefix)),
            Self::Bool
            | Self::Int
            | Self::IntRange(_)
            | Self::IntEnum(_)
            | Self::Float
            | Self::FloatRange(_)
            | Self::Tmpl(_) => self.to_string(),
            Self::List(fields) => alloc::format!(
                "{}{})",
                crate::consts::TYPE_LIST_PREFIX,
                fmt_decls(fields, prefix, sanitize)
            ),
            Self::Struct(fields) => alloc::format!(
                "{}{})",
                crate::consts::TYPE_STRUCT_PREFIX,
                fmt_decls(fields, prefix, sanitize)
            ),
            Self::Enum(variants) => {
                let parts: Vec<String> = variants
                    .iter()
                    .map(|var| {
                        if var.fields.is_empty() {
                            var.name.clone()
                        } else {
                            alloc::format!(
                                "{}({})",
                                var.name,
                                fmt_decls(&var.fields, prefix, sanitize)
                            )
                        }
                    })
                    .collect();
                alloc::format!("{}{})", crate::consts::TYPE_ENUM_PREFIX, parts.join(", "))
            }
            Self::Option(inner) => alloc::format!(
                "{}{})",
                crate::consts::TYPE_OPTION_PREFIX,
                inner.format_with_sanitize(prefix, sanitize)
            ),
        }
    }

    /// If this type is `option(T)`, returns the inner `T` type.
    #[must_use]
    pub fn option_inner_type(&self) -> Option<&VarType> {
        match self {
            VarType::Option(inner) => Some(inner),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Built-in type names
// ---------------------------------------------------------------------------

/// Names of all built-in types. Used for shadowing checks in validation.
pub const BUILTIN_TYPE_NAMES: &[&str] = &[
    crate::consts::TYPE_STR,
    crate::consts::TYPE_BOOL,
    crate::consts::TYPE_INT,
    crate::consts::TYPE_FLOAT,
    crate::consts::TYPE_LIST,
    crate::consts::TYPE_STRUCT,
    crate::consts::TYPE_ENUM,
    crate::consts::TYPE_TMPL,
    crate::consts::TYPE_OPTION,
    crate::consts::TYPE_NONE,
];

// ---------------------------------------------------------------------------
// PascalCase conversion
// ---------------------------------------------------------------------------

/// Convert a `snake_case`, `kebab-case`, or other string to `PascalCase`.
///
/// Splits on `_` and `-`, capitalises the first character of each segment,
/// and preserves the remaining characters.
///
/// # Examples
///
/// ```
/// use md_tmpl_core::to_pascal_case;
/// assert_eq!(to_pascal_case("code_review"), "CodeReview");
/// assert_eq!(to_pascal_case("task-report"), "TaskReport");
/// ```
#[must_use]
pub fn to_pascal_case(s: &str) -> String {
    s.split(['_', '-', '.'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    format!("{upper}{}", chars.as_str())
                }
                None => String::new(),
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(all(test, feature = "std"))]
mod tests;
