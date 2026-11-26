//! Zero-dependency typestate builder codegen for generated parameter and
//! sub-struct types.
//!
//! Replaces `typed-builder` with a compile-time typestate builder that:
//! - Tracks every required field via a type parameter (`__MdTmplSlot0 = ()` -> `(#ty,)`)
//!   so `build(self)` is **100% panic-free** with zero `Option` / `.expect()` overhead
//!   (passing `#![deny(missing_docs, clippy::all, clippy::pedantic, clippy::expect_used)]`)
//! - Automatically initializes fields that declare a frontmatter `:= default`
//! - Defaults `Vec<T>` fields to empty `Vec::new()` and `Option<T>` fields to `None`
//! - Accepts `impl Into<String>` for `str` fields and `impl Into<Vec<T>>` for `list(...)` fields
//! - Compiles cleanly under `#![no_std]` + `alloc` with zero extra proc-macro dependencies.

use md_tmpl_core::VarType;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{codegen::codegen_value_as_rust_literal, crate_path};

/// Metadata for one field of a generated struct used by [`generate_builder_tokens`].
pub(crate) struct BuilderFieldSpec<'a> {
    pub(crate) raw_name: &'a str,
    pub(crate) ident: syn::Ident,
    pub(crate) var_type: &'a VarType,
    pub(crate) rust_type: TokenStream,
    pub(crate) default_value: Option<&'a md_tmpl_core::Value>,
    pub(crate) parent_struct: &'a str,
}

fn default_init_expr(field: &BuilderFieldSpec<'_>) -> Option<TokenStream> {
    let cp = crate_path();
    if let Some(val) = field.default_value {
        return Some(codegen_value_as_rust_literal(
            val,
            field.var_type,
            field.parent_struct,
            field.raw_name,
        ));
    }
    match field.var_type {
        VarType::List(_) => Some(quote! { #cp::__private::Vec::new() }),
        VarType::Option(_) => Some(quote! { ::core::option::Option::None }),
        VarType::Enum(_) if field.var_type.is_option() => {
            Some(quote! { ::core::option::Option::None })
        }
        _ => None,
    }
}

struct BuilderTypeParams {
    slot_idents: Vec<syn::Ident>,
    struct_generics: TokenStream,
    impl_generics: TokenStream,
    builder_args: TokenStream,
    all_unset: TokenStream,
    all_set: TokenStream,
}

fn build_type_params(fields: &[BuilderFieldSpec<'_>], req_indices: &[usize]) -> BuilderTypeParams {
    let slot_idents: Vec<syn::Ident> = (0..req_indices.len())
        .map(|k| format_ident!("__MdTmplSlot{k}"))
        .collect();
    if req_indices.is_empty() {
        return BuilderTypeParams {
            slot_idents,
            struct_generics: quote! {},
            impl_generics: quote! {},
            builder_args: quote! {},
            all_unset: quote! {},
            all_set: quote! {},
        };
    }
    let unsets = core::iter::repeat_n(quote! { () }, req_indices.len());
    let sets: Vec<TokenStream> = req_indices
        .iter()
        .map(|&idx| {
            let ty = &fields[idx].rust_type;
            quote! { (#ty,) }
        })
        .collect();
    BuilderTypeParams {
        struct_generics: quote! { <#(#slot_idents = ()),*> },
        impl_generics: quote! { <#(#slot_idents),*> },
        builder_args: quote! { <#(#slot_idents),*> },
        all_unset: quote! { <#(#unsets),*> },
        all_set: quote! { <#(#sets),*> },
        slot_idents,
    }
}

struct BuilderFieldSlots {
    decls: Vec<TokenStream>,
    inits: Vec<TokenStream>,
    builds: Vec<TokenStream>,
}

fn build_field_slots(
    fields: &[BuilderFieldSpec<'_>],
    default_exprs: &[Option<TokenStream>],
    req_indices: &[usize],
    slot_idents: &[syn::Ident],
) -> BuilderFieldSlots {
    let mut decls = Vec::with_capacity(fields.len());
    let mut inits = Vec::with_capacity(fields.len());
    let mut builds = Vec::with_capacity(fields.len());
    for (idx, field) in fields.iter().enumerate() {
        let ident = &field.ident;
        let ty = &field.rust_type;
        if let Some(ref def_expr) = default_exprs[idx] {
            decls.push(quote! { #ident: #ty });
            inits.push(quote! { #ident: #def_expr });
            builds.push(quote! { #ident: self.#ident });
        } else {
            let slot_pos = req_indices.iter().position(|&r| r == idx).unwrap_or(0);
            let slot_ty = &slot_idents[slot_pos];
            decls.push(quote! { #ident: #slot_ty });
            inits.push(quote! { #ident: () });
            builds.push(quote! { #ident: self.#ident.0 });
        }
    }
    BuilderFieldSlots {
        decls,
        inits,
        builds,
    }
}

/// Choose the builder setter method name for `field`, avoiding a duplicate-method
/// collision (`E0592`) if a parameter is literally named `build`.
fn setter_method_ident(
    field: &BuilderFieldSpec<'_>,
    fields: &[BuilderFieldSpec<'_>],
) -> syn::Ident {
    if field.ident == "build" {
        let mut candidate = format_ident!("set_build");
        let mut suffix = 0_usize;
        while fields.iter().any(|f| f.ident == candidate) {
            suffix += 1;
            candidate = format_ident!("set_build_{suffix}");
        }
        candidate
    } else {
        field.ident.clone()
    }
}

/// Generate `pub struct <Name>Builder<...>`, `impl <Name> { pub fn builder() }`,
/// all field setters, and `pub fn build(self) -> <Name>`.
pub(crate) fn generate_builder_tokens(
    struct_name: &syn::Ident,
    fields: &[BuilderFieldSpec<'_>],
) -> TokenStream {
    let cp = crate_path();
    let builder_ident = format_ident!("{struct_name}Builder");

    let mut req_indices: Vec<usize> = Vec::new();
    let mut default_exprs: Vec<Option<TokenStream>> = Vec::with_capacity(fields.len());
    for (idx, field) in fields.iter().enumerate() {
        let def = default_init_expr(field);
        if def.is_none() {
            req_indices.push(idx);
        }
        default_exprs.push(def);
    }

    let BuilderTypeParams {
        slot_idents,
        struct_generics,
        impl_generics,
        builder_args,
        all_unset,
        all_set,
    } = build_type_params(fields, &req_indices);

    let BuilderFieldSlots {
        decls: builder_struct_fields,
        inits: init_fields,
        builds: build_fields,
    } = build_field_slots(fields, &default_exprs, &req_indices, &slot_idents);

    let mut setter_impls = Vec::new();
    let mut defaulted_setters = Vec::new();

    for (idx, field) in fields.iter().enumerate() {
        let (param_ty, convert_expr) = setter_param_and_convert(field, &cp);
        let setter_doc = format!("Set `{}`.", field.raw_name);
        let method_ident = setter_method_ident(field, fields);
        if let Some(req_slot) = req_indices.iter().position(|&i| i == idx) {
            setter_impls.push(emit_required_setter(RequiredSetterSpec {
                builder_ident: &builder_ident,
                fields,
                idx,
                req_slot,
                slot_idents: &slot_idents,
                method_ident: &method_ident,
                param_ty: &param_ty,
                convert_expr: &convert_expr,
                setter_doc: &setter_doc,
            }));
        } else {
            let ident = &field.ident;
            defaulted_setters.push(quote! {
                #[doc = #setter_doc]
                #[must_use]
                pub fn #method_ident(mut self, value: #param_ty) -> Self {
                    self.#ident = #convert_expr;
                    self
                }
            });
        }
    }

    let defaulted_impl = if defaulted_setters.is_empty() {
        quote! {}
    } else {
        quote! {
            impl #impl_generics #builder_ident #builder_args {
                #(#defaulted_setters)*
            }
        }
    };

    let builder_doc = format!("Compile-time checked builder for [`{struct_name}`].");
    let build_doc = format!("Finish building [`{struct_name}`].");
    let ctor_doc = format!("Create a compile-time checked builder for [`{struct_name}`].");

    quote! {
        #[doc = #builder_doc]
        #[derive(Debug, Clone)]
        pub struct #builder_ident #struct_generics {
            #(#builder_struct_fields),*
        }

        impl #struct_name {
            #[doc = #ctor_doc]
            #[must_use]
            pub fn builder() -> #builder_ident #all_unset {
                #builder_ident {
                    #(#init_fields),*
                }
            }
        }

        #(#setter_impls)*
        #defaulted_impl

        impl #builder_ident #all_set {
            #[doc = #build_doc]
            #[must_use]
            pub fn build(self) -> #struct_name {
                #struct_name {
                    #(#build_fields),*
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct RequiredSetterSpec<'a> {
    builder_ident: &'a syn::Ident,
    fields: &'a [BuilderFieldSpec<'a>],
    idx: usize,
    req_slot: usize,
    slot_idents: &'a [syn::Ident],
    method_ident: &'a syn::Ident,
    param_ty: &'a TokenStream,
    convert_expr: &'a TokenStream,
    setter_doc: &'a str,
}

fn setter_param_and_convert(
    field: &BuilderFieldSpec<'_>,
    cp: &TokenStream,
) -> (TokenStream, TokenStream) {
    let ty = &field.rust_type;
    match field.var_type {
        VarType::Str => (
            quote! { impl ::core::convert::Into<#cp::__private::String> },
            quote! { ::core::convert::Into::into(value) },
        ),
        VarType::List(_) => (
            quote! { impl ::core::convert::Into<#ty> },
            quote! { ::core::convert::Into::into(value) },
        ),
        _ => (quote! { #ty }, quote! { value }),
    }
}

fn emit_required_setter(spec: RequiredSetterSpec<'_>) -> TokenStream {
    let RequiredSetterSpec {
        builder_ident,
        fields,
        idx,
        req_slot,
        slot_idents,
        method_ident,
        param_ty,
        convert_expr,
        setter_doc,
    } = spec;
    let ty = &fields[idx].rust_type;
    let impl_generics: Vec<&syn::Ident> = slot_idents
        .iter()
        .enumerate()
        .filter_map(|(k, id)| (k != req_slot).then_some(id))
        .collect();
    let self_args: Vec<TokenStream> = slot_idents
        .iter()
        .enumerate()
        .map(|(k, id)| {
            if k == req_slot {
                quote! { () }
            } else {
                quote! { #id }
            }
        })
        .collect();
    let ret_args: Vec<TokenStream> = slot_idents
        .iter()
        .enumerate()
        .map(|(k, id)| {
            if k == req_slot {
                quote! { (#ty,) }
            } else {
                quote! { #id }
            }
        })
        .collect();
    let impl_gen_tokens = if impl_generics.is_empty() {
        quote! {}
    } else {
        quote! { <#(#impl_generics),*> }
    };
    let forward_fields: Vec<TokenStream> = fields
        .iter()
        .enumerate()
        .map(|(j, f)| {
            let f_id = &f.ident;
            if j == idx {
                quote! { #f_id: (#convert_expr,) }
            } else {
                quote! { #f_id: self.#f_id }
            }
        })
        .collect();
    quote! {
        impl #impl_gen_tokens #builder_ident<#(#self_args),*> {
            #[doc = #setter_doc]
            #[must_use]
            pub fn #method_ident(self, value: #param_ty) -> #builder_ident<#(#ret_args),*> {
                #builder_ident {
                    #(#forward_fields),*
                }
            }
        }
    }
}
