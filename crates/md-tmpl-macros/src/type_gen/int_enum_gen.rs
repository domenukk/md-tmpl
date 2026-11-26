//! Code generation for closed-domain integer enums (`int enum(8, 16, 32)`),
//! numeric range `bounds` constants, and `Params::validate()` / `Params::is_valid()`.

use md_tmpl_core::{VarDecl, VarType};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{crate_path, struct_gen::SetterFn};

/// Generate a `#[repr(i64)]` Rust enum (or alias) and context setter for `int enum(...)`.
pub(crate) fn typed_int_enum_codegen(
    values: &[i64],
    parent_struct: &str,
    field_name: &str,
    sub_structs: &mut Vec<TokenStream>,
    alias_override: Option<&TokenStream>,
) -> (TokenStream, SetterFn) {
    let capitalized = md_tmpl_core::to_pascal_case(field_name);
    let enum_ident = format_ident!("{parent_struct}{capitalized}");
    if let Some(target_ty) = alias_override {
        sub_structs.push(quote! {
            /// Alias to a shared integer enum type.
            pub type #enum_ident = #target_ty;
        });
    } else {
        sub_structs.push(emit_int_enum_def(&enum_ident, values, field_name));
    }
    (
        quote! { #enum_ident },
        Box::new(move |val, name| {
            let name_lit = name.to_string();
            quote! { ctx.set(#name_lit, #val.get()); }
        }),
    )
}

/// Emit a top-level `#[repr(i64)]` enum for a `types:` alias `Name = int enum(...)`.
pub(crate) fn generate_toplevel_int_enum(name: &str, values: &[i64]) -> TokenStream {
    let enum_ident = crate::make_ident(name);
    emit_int_enum_def(&enum_ident, values, name)
}

fn emit_int_enum_serde(enum_ident: &syn::Ident) -> TokenStream {
    if !cfg!(feature = "serde") {
        return quote! {};
    }
    quote! {
        impl ::serde::Serialize for #enum_ident {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> ::core::result::Result<S::Ok, S::Error> {
                serializer.serialize_i64(self.get())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for #enum_ident {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> ::core::result::Result<Self, D::Error> {
                let raw = <i64 as ::serde::Deserialize>::deserialize(deserializer)?;
                <Self as ::core::convert::TryFrom<i64>>::try_from(raw)
                    .map_err(::serde::de::Error::custom)
            }
        }
    }
}

fn emit_int_enum_def(enum_ident: &syn::Ident, values: &[i64], source_name: &str) -> TokenStream {
    let cp = crate_path();
    let variant_idents: Vec<syn::Ident> = values
        .iter()
        .map(|&v| format_ident!("{}", tmpl_core::constraint::int_enum_variant_ident(v)))
        .collect();
    let variant_defs = variant_idents.iter().zip(values.iter()).map(|(id, &val)| {
        let doc = format!("Integer enum value `{val}`.");
        quote! {
            #[doc = #doc]
            #id = #val
        }
    });
    let as_str_arms = variant_idents.iter().zip(values.iter()).map(|(id, &val)| {
        let s = val.to_string();
        quote! { Self::#id => #s }
    });
    let try_from_arms = variant_idents
        .iter()
        .zip(values.iter())
        .map(|(id, &val)| quote! { #val => ::core::result::Result::Ok(Self::#id) });
    let from_str_arms = variant_idents.iter().zip(values.iter()).map(|(id, &val)| {
        let s = val.to_string();
        quote! { #s => ::core::result::Result::Ok(Self::#id) }
    });
    let values_csv = values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let enum_doc =
        format!("Closed-domain integer enum `{source_name}` (`int enum({values_csv})`).");
    let serde_impls = emit_int_enum_serde(enum_ident);

    quote! {
        #[doc = #enum_doc]
        #[repr(i64)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum #enum_ident {
            #(#variant_defs),*
        }

        impl #enum_ident {
            /// All allowed variants in declaration order.
            pub const ALL: &'static [Self] = &[#(Self::#variant_idents),*];

            /// All allowed integer values in declaration order.
            pub const VALUES: &'static [i64] = &[#(#values),*];

            /// Return the underlying `i64` value.
            #[must_use]
            #[inline]
            pub const fn get(self) -> i64 {
                self as i64
            }

            /// Return the canonical decimal string representation of this variant.
            #[must_use]
            #[inline]
            pub const fn as_str(self) -> &'static str {
                match self {
                    #(#as_str_arms),*
                }
            }
        }

        impl ::core::convert::From<#enum_ident> for i64 {
            #[inline]
            fn from(value: #enum_ident) -> Self {
                value.get()
            }
        }

        impl ::core::convert::TryFrom<i64> for #enum_ident {
            type Error = #cp::__private::String;

            fn try_from(value: i64) -> ::core::result::Result<Self, Self::Error> {
                match value {
                    #(#try_from_arms,)*
                    other => ::core::result::Result::Err(#cp::__private::format!(
                        "value {other} is not in int enum({})",
                        #values_csv
                    )),
                }
            }
        }

        impl ::core::fmt::Display for #enum_ident {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ::core::str::FromStr for #enum_ident {
            type Err = #cp::__private::String;

            fn from_str(s: &str) -> ::core::result::Result<Self, Self::Err> {
                match s.trim() {
                    #(#from_str_arms,)*
                    other => ::core::result::Result::Err(#cp::__private::format!(
                        "value '{other}' is not in int enum({})",
                        #values_csv
                    )),
                }
            }
        }

        #serde_impls
    }
}

/// Emit `pub mod bounds { ... }` for any top-level `IntRange` or `FloatRange` parameters.
pub(crate) fn generate_bounds_mod(declarations: &[VarDecl]) -> TokenStream {
    let mut consts = Vec::new();
    for decl in declarations {
        let stem = tmpl_core::ident::to_screaming_snake_case(&decl.name);
        let effective = match &decl.var_type {
            VarType::Option(inner) => inner.as_ref(),
            other => other,
        };
        match effective {
            VarType::IntRange(r) => {
                let min_id = format_ident!("{stem}_MIN");
                let max_id = format_ident!("{stem}_MAX");
                let inc_id = format_ident!("{stem}_MAX_INCLUSIVE");
                let min_v = r.min;
                let max_v = r.max;
                let inc_v = r.inclusive_max;
                let min_doc = format!("Inclusive lower bound for `{}` (`int({r})`).", decl.name);
                let max_doc = format!("Upper bound for `{}` (`int({r})`).", decl.name);
                let inc_doc = format!("Whether `{stem}_MAX` is inclusive (`..=`).");
                consts.push(quote! {
                    #[doc = #min_doc]
                    pub const #min_id: i64 = #min_v;
                    #[doc = #max_doc]
                    pub const #max_id: i64 = #max_v;
                    #[doc = #inc_doc]
                    pub const #inc_id: bool = #inc_v;
                });
            }
            VarType::FloatRange(r) => {
                let min_id = format_ident!("{stem}_MIN");
                let max_id = format_ident!("{stem}_MAX");
                let inc_id = format_ident!("{stem}_MAX_INCLUSIVE");
                let min_v = r.min;
                let max_v = r.max;
                let inc_v = r.inclusive_max;
                let min_doc = format!("Inclusive lower bound for `{}` (`float({r})`).", decl.name);
                let max_doc = format!("Upper bound for `{}` (`float({r})`).", decl.name);
                let inc_doc = format!("Whether `{stem}_MAX` is inclusive (`..=`).");
                consts.push(quote! {
                    #[doc = #min_doc]
                    pub const #min_id: f64 = #min_v;
                    #[doc = #max_doc]
                    pub const #max_id: f64 = #max_v;
                    #[doc = #inc_doc]
                    pub const #inc_id: bool = #inc_v;
                });
            }
            _ => {}
        }
    }
    if consts.is_empty() {
        return quote! {};
    }
    quote! {
        /// Declared numeric range bounds for template parameters.
        pub mod bounds {
            #(#consts)*
        }
    }
}

/// Returns `true` if `decls` (or any nested field/variant) contains an `IntRange` or `FloatRange`.
pub(crate) fn has_range_constraints(decls: &[VarDecl]) -> bool {
    decls.iter().any(|d| var_type_has_range(&d.var_type))
}

fn var_type_has_range(vt: &VarType) -> bool {
    match vt {
        VarType::IntRange(_) | VarType::FloatRange(_) => true,
        VarType::Option(inner) => var_type_has_range(inner),
        VarType::List(fields) | VarType::Struct(fields) => has_range_constraints(fields),
        VarType::Enum(variants) => variants.iter().any(|v| has_range_constraints(&v.fields)),
        _ => false,
    }
}

/// Generate `pub fn validate(&self) -> Result<&Self, TemplateError>` and `pub fn is_valid(&self) -> bool`.
pub(crate) fn generate_validation_methods(declarations: &[VarDecl]) -> TokenStream {
    let cp = crate_path();
    let checks: Vec<TokenStream> = declarations
        .iter()
        .filter_map(|decl| {
            let ident = crate::make_ident(&decl.name);
            gen_value_check(&quote! { self.#ident }, false, &decl.name, &decl.var_type)
        })
        .collect();
    quote! {
        /// Validate all declared parameter range and finiteness constraints.
        ///
        /// # Errors
        ///
        /// Returns [`TemplateError::TypeMismatch`] if any constrained numeric
        /// parameter is out of range or non-finite.
        pub fn validate(&self) -> ::core::result::Result<&Self, #cp::TemplateError> {
            #(#checks)*
            ::core::result::Result::Ok(self)
        }

        /// Return `true` if all declared parameter range and finiteness constraints hold.
        #[must_use]
        pub fn is_valid(&self) -> bool {
            matches!(self.validate(), ::core::result::Result::Ok(_))
        }
    }
}

fn gen_scalar_range_check(
    val_expr: &TokenStream,
    path_name: &str,
    vt: &VarType,
) -> Option<TokenStream> {
    let cp = crate_path();
    let expected = vt.to_string();
    match vt {
        VarType::IntRange(r) => {
            let (min_v, max_v) = (r.min, r.max);
            let cond = if r.inclusive_max {
                quote! { (#min_v..=#max_v).contains(&__v) }
            } else {
                quote! { (#min_v..#max_v).contains(&__v) }
            };
            Some(quote! {
                {
                    let __v: i64 = #val_expr;
                    if !#cond {
                        return ::core::result::Result::Err(#cp::TemplateError::TypeMismatch {
                            name: #cp::__private::String::from(#path_name),
                            expected: #cp::__private::String::from(#expected),
                            actual: #cp::__private::format!("int({__v})"),
                            actual_value: #cp::__private::format!("{__v}"),
                        });
                    }
                }
            })
        }
        VarType::FloatRange(r) => {
            let (min_v, max_v) = (r.min, r.max);
            let cond = if r.inclusive_max {
                quote! { __v.is_finite() && (#min_v..=#max_v).contains(&__v) }
            } else {
                quote! { __v.is_finite() && (#min_v..#max_v).contains(&__v) }
            };
            Some(quote! {
                {
                    let __v: f64 = #val_expr;
                    if !(#cond) {
                        return ::core::result::Result::Err(#cp::TemplateError::TypeMismatch {
                            name: #cp::__private::String::from(#path_name),
                            expected: #cp::__private::String::from(#expected),
                            actual: #cp::__private::format!("float({__v})"),
                            actual_value: #cp::__private::format!("{__v}"),
                        });
                    }
                }
            })
        }
        _ => None,
    }
}

fn gen_value_check(
    expr: &TokenStream,
    is_ref: bool,
    path_name: &str,
    vt: &VarType,
) -> Option<TokenStream> {
    let val_expr = if is_ref {
        quote! { *#expr }
    } else {
        expr.clone()
    };
    let ref_expr = if is_ref {
        expr.clone()
    } else {
        quote! { &#expr }
    };
    if let Some(check) = gen_scalar_range_check(&val_expr, path_name, vt) {
        return Some(check);
    }
    match vt {
        VarType::Option(inner) => {
            let inner_check = gen_value_check(&quote! { __opt_v }, true, path_name, inner)?;
            Some(quote! {
                if let ::core::option::Option::Some(__opt_v) = #ref_expr {
                    #inner_check
                }
            })
        }
        VarType::Struct(fields) => {
            let sub: Vec<TokenStream> = fields
                .iter()
                .filter_map(|f| {
                    let f_id = crate::make_ident(&f.name);
                    let f_path = format!("{path_name}.{}", f.name);
                    gen_value_check(&quote! { __s.#f_id }, false, &f_path, &f.var_type)
                })
                .collect();
            (!sub.is_empty()).then(|| quote! { { let __s = #ref_expr; #(#sub)* } })
        }
        VarType::List(fields) => {
            if fields.len() == 1 && fields[0].name.is_empty() {
                let inner_check =
                    gen_value_check(&quote! { __item }, true, path_name, &fields[0].var_type)?;
                return Some(quote! { for __item in #ref_expr { #inner_check } });
            }
            let sub: Vec<TokenStream> = fields
                .iter()
                .filter_map(|f| {
                    let f_id = crate::make_ident(&f.name);
                    let f_path = format!("{path_name}[].{}", f.name);
                    gen_value_check(&quote! { __item.#f_id }, false, &f_path, &f.var_type)
                })
                .collect();
            (!sub.is_empty()).then(|| quote! { for __item in #ref_expr { #(#sub)* } })
        }
        VarType::Enum(variants) => {
            let any_range = variants
                .iter()
                .any(|v| v.fields.iter().any(|f| var_type_has_range(&f.var_type)));
            any_range.then(|| quote! { #expr.__md_tmpl_validate_ranges()?; })
        }
        _ => None,
    }
}

/// Emit `#[doc(hidden)] pub fn __md_tmpl_validate_ranges(&self)` on a generated
/// `enum` whenever at least one of its struct-variant fields carries a numeric range constraint.
pub(crate) fn generate_enum_range_validator(
    enum_ident: &syn::Ident,
    variants: &[md_tmpl_core::VariantDecl],
) -> TokenStream {
    let any_range = variants
        .iter()
        .any(|v| v.fields.iter().any(|f| var_type_has_range(&f.var_type)));
    if !any_range {
        return quote! {};
    }
    let cp = crate_path();
    let raw_names: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
    let deduped = super::enum_gen::deduplicate_variant_idents(&raw_names);
    let mut arms = Vec::new();
    for (variant, (v_ident, _)) in variants.iter().zip(deduped.iter()) {
        if variant.fields.is_empty() {
            arms.push(quote! { Self::#v_ident => {} });
            continue;
        }
        let mut bindings = Vec::new();
        let mut checks = Vec::new();
        for f in &variant.fields {
            let f_id = crate::make_ident(&f.name);
            let bind_id = format_ident!("__md_tmpl_vf_{}", f.name.replace('-', "_"));
            let f_path = format!("{}.{}", variant.name, f.name);
            if let Some(chk) = gen_value_check(&quote! { #bind_id }, true, &f_path, &f.var_type) {
                bindings.push(quote! { #f_id: #bind_id });
                checks.push(chk);
            }
        }
        if checks.is_empty() {
            arms.push(quote! { Self::#v_ident { .. } => {} });
        } else {
            arms.push(quote! {
                Self::#v_ident { #(#bindings,)* .. } => { #(#checks)* }
            });
        }
    }
    quote! {
        impl #enum_ident {
            /// Validate any numeric range constraints nested inside enum variant fields.
            ///
            /// # Errors
            ///
            /// Returns an error if any bounded numeric field is out of range or non-finite.
            #[doc(hidden)]
            pub fn __md_tmpl_validate_ranges(
                &self,
            ) -> ::core::result::Result<(), #cp::TemplateError> {
                match self {
                    #(#arms)*
                }
                ::core::result::Result::Ok(())
            }
        }
    }
}
