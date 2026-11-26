#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod builder_gen;
mod codegen;
mod compile;
mod const_refs;
mod native_codegen;
mod struct_gen;
mod type_gen;

use std::cell::RefCell;

use codegen::{codegen_compiled_inline_template, codegen_value, codegen_var_decl};
use compile::{CompiledTemplateAst, load_and_compile, stem_from_path};
use proc_macro::TokenStream;
use quote::{format_ident, quote};
use struct_gen::{StructGenSource, generate_struct_tokens};
use syn::{
    Ident, LitStr, Token,
    parse::{Parse, ParseStream},
    parse_macro_input,
};
use type_gen::generate_type_alias_tokens;

/// Convert absolute dependency paths into owned strings for `include_str!`
/// emission, so Cargo tracks imported / `{% include %}`d files as build inputs.
fn dep_paths_to_strings(paths: &[std::path::PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

thread_local! {
    /// The crate path to use in generated code.
    ///
    /// Defaults to `::md_tmpl` but can be overridden via the
    /// `crate = path` argument in `include_template!` / `template!`.
    /// Using a thread-local avoids threading the value through every
    /// codegen helper.
    static CRATE_PATH: RefCell<proc_macro2::TokenStream> = RefCell::new(quote! { ::md_tmpl });
}

/// Read the current crate path from the thread-local.
pub(crate) fn crate_path() -> proc_macro2::TokenStream {
    CRATE_PATH.with(|cp| cp.borrow().clone())
}

/// Set the crate path for the duration of the closure, then restore it.
fn with_crate_path<F: FnOnce() -> R, R>(path: proc_macro2::TokenStream, f: F) -> R {
    CRATE_PATH.with(|cp| {
        let old = cp.replace(path);
        let result = f();
        cp.replace(old);
        result
    })
}

/// Parsed input for `include_template!("path")`,
/// `include_template!("path" => custom_mod_name)`,
/// `include_template!("path" as StructName)`,
/// `include_template!("path" as StructName => custom_mod_name)`,
/// `include_template!("path", crate = ::my_crate::reexport)`, or
/// `include_template!("path", env = { KEY: "value", KEY2: 42 })`.
struct IncludeTemplateInput {
    path: LitStr,
    struct_name: Option<Ident>,
    custom_name: Option<Ident>,
    crate_path: Option<syn::Path>,
    env: Vec<(String, syn::Expr)>,
    import_paths: Vec<(String, syn::Path)>,
}

impl Parse for IncludeTemplateInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let path: LitStr = input.parse()?;

        // Optional: `as StructName`
        let struct_name = if input.peek(Token![as]) {
            let _as: Token![as] = input.parse()?;
            Some(input.parse()?)
        } else {
            None
        };

        // Optional: `=> custom_mod_name`
        let custom_name = if input.peek(Token![=>]) {
            let _arrow: Token![=>] = input.parse()?;
            Some(input.parse()?)
        } else {
            None
        };

        // Optional trailing arguments: `, crate = ...`, `, env = { ... }`, or
        // `, imports = { stem = ::rust::path, ... }`.
        let mut crate_path = None;
        let mut env = Vec::new();
        let mut import_paths = Vec::new();
        while input.peek(Token![,]) {
            let _comma: Token![,] = input.parse()?;
            if input.is_empty() {
                break;
            }
            if input.peek(Token![crate]) {
                let _kw: Token![crate] = input.parse()?;
                let _eq: Token![=] = input.parse()?;
                crate_path = Some(input.parse()?);
            } else {
                let kw: Ident = input.parse()?;
                if kw == "env" {
                    let _eq: Token![=] = input.parse()?;
                    env = parse_env_block(input)?;
                } else if kw == "imports" {
                    let _eq: Token![=] = input.parse()?;
                    import_paths = parse_imports_block(input)?;
                } else {
                    return Err(syn::Error::new(
                        kw.span(),
                        format!("unknown option '{kw}', expected 'crate', 'env', or 'imports'"),
                    ));
                }
            }
        }

        Ok(Self {
            path,
            struct_name,
            custom_name,
            crate_path,
            env,
            import_paths,
        })
    }
}

/// Parsed input for `template!(r#"source"# => mod_name)`.
///
/// The `=> name` is **required** because inline templates have no file path
/// from which to derive a module name.
struct InlineTemplateInput {
    source: LitStr,
    struct_name: Option<Ident>,
    name: Ident,
    crate_path: Option<syn::Path>,
    env: Vec<(String, syn::Expr)>,
    import_paths: Vec<(String, syn::Path)>,
}

impl Parse for InlineTemplateInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let source: LitStr = input.parse()?;
        let struct_name = if input.peek(Token![as]) {
            let _as: Token![as] = input.parse()?;
            Some(input.parse()?)
        } else {
            None
        };
        let _: Token![=>] = input.parse()?;
        let name: Ident = input.parse()?;
        let mut crate_path = None;
        let mut env = Vec::new();
        let mut import_paths = Vec::new();
        while input.peek(Token![,]) {
            let _comma: Token![,] = input.parse()?;
            if input.is_empty() {
                break;
            }
            if input.peek(Token![crate]) {
                let _kw: Token![crate] = input.parse()?;
                let _eq: Token![=] = input.parse()?;
                crate_path = Some(input.parse()?);
            } else {
                let kw: Ident = input.parse()?;
                if kw == "env" {
                    let _eq: Token![=] = input.parse()?;
                    env = parse_env_block(input)?;
                } else if kw == "imports" {
                    let _eq: Token![=] = input.parse()?;
                    import_paths = parse_imports_block(input)?;
                } else {
                    return Err(syn::Error::new(
                        kw.span(),
                        format!("unknown option '{kw}', expected 'crate', 'env', or 'imports'"),
                    ));
                }
            }
        }
        Ok(Self {
            source,
            struct_name,
            name,
            crate_path,
            env,
            import_paths,
        })
    }
}

/// Strict, reserved, and weak keywords in Rust that require `r#` when used
/// as identifiers.  Sourced from the Rust Reference.
const RUST_KEYWORDS: &[&str] = &[
    // Strict keywords
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where",
    "while", "async", "await", "dyn", // Reserved keywords
    "abstract", "become", "box", "do", "final", "macro", "override", "priv", "typeof", "unsized",
    "virtual", "yield", "try", // Weak keyword used in specific contexts
    "union",
];

/// Keywords that cannot be used as raw identifiers (`r#self` is a compile
/// error).  For these we prefix with `__` and emit `#[serde(rename = "…")]`.
const UNESCAPABLE_KEYWORDS: &[&str] = &["self", "Self", "super", "crate"];

/// Create an identifier, normalizing hyphens to underscores (`my-var` → `my_var`)
/// and using raw syntax (`r#name`) when `name` is a Rust keyword. For the four
/// keywords that cannot be raw identifiers (`self`, `Self`, `super`, `crate`),
/// we prefix with `__` instead (e.g. `__self`).
///
/// Works for module names, field names, and any user-provided identifier that
/// might contain hyphens or collide with a keyword.
pub(crate) fn make_ident(name: &str) -> Ident {
    let normalized = if name.contains('-') {
        std::borrow::Cow::Owned(name.replace('-', "_"))
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    let s = normalized.as_ref();
    if UNESCAPABLE_KEYWORDS.contains(&s) {
        format_ident!("__{}", s)
    } else if RUST_KEYWORDS.contains(&s) {
        format_ident!("r#{}", s)
    } else {
        Ident::new(s, proc_macro2::Span::call_site())
    }
}

/// Returns a `#[serde(rename = "original")]` attribute token stream when the
/// name was mangled by [`make_ident`] (un-escapable keywords or hyphenated names).
/// Returns an empty token stream otherwise — safe to interpolate unconditionally.
pub(crate) fn serde_rename_attr(name: &str) -> proc_macro2::TokenStream {
    let normalized = if name.contains('-') {
        std::borrow::Cow::Owned(name.replace('-', "_"))
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    if UNESCAPABLE_KEYWORDS.contains(&normalized.as_ref()) || name.contains('-') {
        quote! { #[serde(rename = #name)] }
    } else {
        quote! {}
    }
}

/// Returns visibility tokens for a generated struct field (`pub(super)` for
/// un-escapable keywords mangled with a leading `__` so `clippy::pub_underscore_fields`
/// does not fire on `pub __self`, and `pub` for all other fields).
pub(crate) fn field_vis(name: &str) -> proc_macro2::TokenStream {
    let normalized = if name.contains('-') {
        std::borrow::Cow::Owned(name.replace('-', "_"))
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    if UNESCAPABLE_KEYWORDS.contains(&normalized.as_ref()) {
        quote! { pub(super) }
    } else {
        quote! { pub }
    }
}

/// Parse an env block: `{ KEY: expr, KEY2: expr, ... }`.
///
/// Each key is an identifier and each value is a literal expression
/// (string, int, float, or bool).
fn parse_env_block(input: ParseStream) -> syn::Result<Vec<(String, syn::Expr)>> {
    let content;
    syn::braced!(content in input);
    let mut entries = Vec::new();
    while !content.is_empty() {
        let key: Ident = content.parse()?;
        let _colon: Token![:] = content.parse()?;
        let expr: syn::Expr = content.parse()?;
        entries.push((key.to_string(), expr));
        if content.peek(Token![,]) {
            let _comma: Token![,] = content.parse()?;
        }
    }
    Ok(entries)
}

/// Parse an imports block: `{ stem = ::rust::path, stem2 = crate::mod }`.
///
/// Maps each import stem (as declared in the template's `imports:` block) to
/// the Rust module path where that imported template's generated types live.
/// Used to reference imported enum types directly instead of emitting a
/// duplicate per-template copy.
fn parse_imports_block(input: ParseStream) -> syn::Result<Vec<(String, syn::Path)>> {
    let content;
    syn::braced!(content in input);
    let mut entries = Vec::new();
    while !content.is_empty() {
        let stem: Ident = content.parse()?;
        let _eq: Token![=] = content.parse()?;
        let path: syn::Path = content.parse()?;
        entries.push((stem.to_string(), path));
        if content.peek(Token![,]) {
            let _comma: Token![,] = content.parse()?;
        }
    }
    Ok(entries)
}

/// Resolve each nominal-type param to the full Rust path of its target type.
///
/// Handles both local `types:` aliases (`stem.is_empty()` → `#ty`) and imported
/// types (`stem` mapped in `imports = { stem = path }` → `#base::#ty`).
/// Imported params whose stem was not mapped in `imports = { ... }` are omitted
/// so codegen falls back to emitting a fresh per-template type.
fn build_imported_type_paths(
    fm: &md_tmpl_core::Frontmatter,
    import_paths: &[(String, syn::Path)],
) -> std::collections::HashMap<String, proc_macro2::TokenStream> {
    let mut out = std::collections::HashMap::new();
    for (param, (stem, type_name)) in &fm.imported_type_params {
        let ty = make_ident(type_name);
        if stem.is_empty() {
            out.insert(param.clone(), quote! { #ty });
        } else if let Some((_, base)) = import_paths.iter().find(|(s, _)| s == stem) {
            out.insert(param.clone(), quote! { #base::#ty });
        }
    }
    out
}

/// Evaluate an env expression at proc-macro expansion time.
///
/// Supports:
/// - String literals: `"value"` → `Value::Str("value")`
/// - Integer literals: `42` → `Value::Int(42)`
/// - Float literals: `3.14` → `Value::Float(3.14)`
/// - Bool literals: `true`/`false` → `Value::Bool(true/false)`
fn eval_env_expr(expr: &syn::Expr) -> Result<md_tmpl_core::Value, String> {
    match expr {
        syn::Expr::Lit(lit) => match &lit.lit {
            syn::Lit::Str(s) => Ok(md_tmpl_core::Value::Str(s.value())),
            syn::Lit::Int(i) => {
                let n: i64 = i
                    .base10_parse()
                    .map_err(|e| format!("invalid integer: {e}"))?;
                Ok(md_tmpl_core::Value::Int(n))
            }
            syn::Lit::Float(f) => {
                let n: f64 = f
                    .base10_parse()
                    .map_err(|e| format!("invalid float: {e}"))?;
                Ok(md_tmpl_core::Value::Float(n))
            }
            syn::Lit::Bool(b) => Ok(md_tmpl_core::Value::Bool(b.value)),
            _ => Err("env value must be a string, int, float, or bool literal".to_string()),
        },
        // Handle `true` and `false` as path expressions (syn parses
        // bare `true`/`false` as Expr::Path, not Expr::Lit, in some contexts).
        syn::Expr::Path(p) => {
            if p.path.is_ident("true") {
                Ok(md_tmpl_core::Value::Bool(true))
            } else if p.path.is_ident("false") {
                Ok(md_tmpl_core::Value::Bool(false))
            } else {
                Err(format!(
                    "env value must be a literal, got path: {}",
                    quote! { #expr }
                ))
            }
        }
        _ => Err(format!(
            "env value must be a literal, got: {}",
            quote! { #expr }
        )),
    }
}

/// Helper: convert a `load_and_compile` error into a compile error token stream.
fn err_tokens(span: proc_macro2::Span, rel_path: &str, e: &str) -> TokenStream {
    let msg = format!("template '{rel_path}': {e}");
    syn::Error::new(span, msg).to_compile_error().into()
}

/// Pre-parse and validate a `.tmpl.md` template at compile time and emit a
/// complete module.
///
/// # Syntax
///
/// ```text
/// include_template!("path/to/template.tmpl.md");
/// include_template!("path/to/template.tmpl.md" => custom_mod);
/// ```
///
/// When no custom name is given the module name is derived from the file stem
/// (e.g. `greeting` from `greeting.tmpl.md`).
///
/// # Generated module contents
///
/// * `pub fn template() -> &'static Template` — the pre-compiled template
///   singleton.
/// * `pub struct Params { … }` — typed parameter struct with:
///   - `render()` — zero-arg render using the embedded template.
///   - `render_reloaded(tmpl)` — render with a hot-reloaded template
///     from disk.
///   - `validate_template(tmpl)` — check template compatibility.
///   - `to_context()` — convert to a `Context`.
/// * Sub-structs for compound types.
/// * Constants from the `consts:` block.
/// * Type aliases from the `types:` block.
///
/// # Examples
///
/// ```rust
/// extern crate md_tmpl_core as md_tmpl;
/// md_tmpl_macros::include_template!("prompts/simple_greeting.tmpl.md");
///
/// let output = simple_greeting::Params {
///     name: "World".into(),
/// }
/// .render()
/// .unwrap();
/// assert_eq!(output, "\nHello World!\n");
/// ```
///
/// # Panics
///
/// Panics if an `env` expression cannot be evaluated at macro expansion time.
#[proc_macro]
pub fn include_template(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as IncludeTemplateInput);
    let rel_path = parsed.path.value();

    // Evaluate env expressions at macro expansion time.
    let env_values: Vec<(String, md_tmpl_core::Value)> = parsed
        .env
        .iter()
        .map(|(k, expr)| {
            let val = eval_env_expr(expr).unwrap_or_else(|e| panic!("env '{k}': {e}"));
            (k.clone(), val)
        })
        .collect();
    let env_refs: Vec<(&str, md_tmpl_core::Value)> = env_values
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect();

    let (full_path, ast) = match load_and_compile(&rel_path, &env_refs) {
        Ok(v) => v,
        Err(e) => return err_tokens(parsed.path.span(), &rel_path, &e),
    };
    let mod_ident = match parsed.custom_name {
        Some(ident) => ident,
        None => make_ident(&stem_from_path(&rel_path)),
    };
    let path_str = full_path.to_string_lossy().to_string();

    emit_template_module(
        ast,
        &mod_ident,
        &rel_path,
        Some(&path_str),
        parsed.struct_name,
        parsed.crate_path,
        &parsed.import_paths,
    )
}

fn build_test_matrix_tokens(
    fm: &md_tmpl_core::Frontmatter,
    crate_path: &proc_macro2::TokenStream,
) -> (Vec<proc_macro2::TokenStream>, proc_macro2::TokenStream) {
    let merged: Vec<Vec<(String, md_tmpl_core::Value)>> =
        if fm.test_matrix.is_empty() && fm.test_defaults.is_empty() {
            Vec::new()
        } else if fm.test_matrix.is_empty() {
            vec![fm.test_defaults.clone()]
        } else {
            fm.test_matrix
                .iter()
                .map(|row| {
                    let mut row_merged = fm.test_defaults.clone();
                    for (k, v) in row {
                        if let Some(slot) = row_merged.iter_mut().find(|(ek, _)| ek == k) {
                            slot.1 = v.clone();
                        } else {
                            row_merged.push((k.clone(), v.clone()));
                        }
                    }
                    row_merged
                })
                .collect()
        };
    let len = merged.len();
    let rows: Vec<proc_macro2::TokenStream> = merged
        .iter()
        .map(|row| {
            let entries = row.iter().map(|(k, v)| {
                let vt = codegen_value(v);
                quote! { (#k, #vt) }
            });
            quote! { &[#(#entries),*] }
        })
        .collect();
    let helpers = if len > 0 {
        quote! {
            /// Number of compile-time verified `test-matrix:` / `test-defaults:` points.
            pub const TEST_MATRIX_LEN: usize = #len;

            /// Render the `index`-th verification point declared in frontmatter.
            ///
            /// # Errors
            ///
            /// Returns [`TemplateError`] if `index >= TEST_MATRIX_LEN` or rendering fails.
            pub fn render_test_point(
                index: usize,
            ) -> ::core::result::Result<#crate_path::__private::String, #crate_path::TemplateError> {
                template().render_test_point(index)
            }
        }
    } else {
        quote! {}
    };
    (rows, helpers)
}

/// Shared module token emitter for [`include_template!`] and [`template!`].
fn emit_template_module(
    ast: CompiledTemplateAst,
    mod_ident: &syn::Ident,
    doc_path: &str,
    primary_file_path: Option<&str>,
    struct_name: Option<syn::Ident>,
    crate_path: Option<syn::Path>,
    import_paths: &[(String, syn::Path)],
) -> TokenStream {
    let CompiledTemplateAst {
        frontmatter: fm,
        segments,
        inline_templates,
        source_hash,
        dependency_paths,
    } = ast;
    let dep_paths_str = dep_paths_to_strings(&dependency_paths);
    let primary_include = primary_file_path.map(|p| quote! { const _: &str = include_str!(#p); });
    let crate_path = crate_path.map_or_else(|| quote! { ::md_tmpl }, |p| quote! { #p });

    with_crate_path(crate_path.clone(), || {
        let mut referenced_keys = codegen::collect_referenced_const_keys(&segments);
        for inline_tmpl in inline_templates.values() {
            codegen::collect_keys_from_segments(&inline_tmpl.segments, &mut referenced_keys);
        }
        let segments_vec_tokens = codegen::codegen_segment_vec(&segments);
        let decls_tokens = fm.declarations.iter().map(codegen_var_decl);
        let inline_templates_tokens = inline_templates.iter().map(|(k, v)| {
            let v_tokens = codegen_compiled_inline_template(v);
            quote! { (#k, #v_tokens) }
        });
        let consts_tokens = fm
            .consts
            .iter()
            .chain(fm.env.iter())
            .filter(|d| referenced_keys.contains(d.name.as_str()))
            .filter_map(|d| {
                d.default_value.as_ref().map(|v| {
                    let name = &d.name;
                    let val_tokens = codegen_value(v);
                    quote! { (#name, #val_tokens) }
                })
            });
        let imported_consts_tokens = fm
            .imported_consts
            .iter()
            .filter(|(k, _)| referenced_keys.contains(k.as_str()))
            .map(|(k, v)| {
                let val_tokens = codegen_value(v);
                quote! { (#k, #val_tokens) }
            });
        let declared_sanitize_tokens = codegen::codegen_declared_sanitize_entries(
            &md_tmpl_core::compiled::declared_sanitize(
                &fm.param_sanitize,
                fm.sanitize_notice.as_deref(),
            ),
            false,
        );

        let struct_name = struct_name.unwrap_or_else(|| format_ident!("Params"));
        let source = StructGenSource::Module { doc_path };
        let imported_type_paths = build_imported_type_paths(&fm, import_paths);
        let struct_tokens =
            generate_struct_tokens(&fm, &segments, &struct_name, &source, &imported_type_paths);
        let type_alias_tokens = generate_type_alias_tokens(&fm.type_aliases);
        let bounds_mod = type_gen::int_enum_gen::generate_bounds_mod(&fm.declarations);
        let (test_points_tokens, test_matrix_helpers) = build_test_matrix_tokens(&fm, &crate_path);

        let name_token = fm
            .name
            .as_ref()
            .map_or_else(|| quote! { None }, |n| quote! { Some(#n) });
        let desc_token = fm
            .description
            .as_ref()
            .map_or_else(|| quote! { None }, |d| quote! { Some(#d) });

        let mod_doc = format!("Auto-generated template module for `{doc_path}`.");

        quote! {
            #[doc = #mod_doc]
            pub mod #mod_ident {
                #primary_include
                #(const _: &str = include_str!(#dep_paths_str);)*

                #[cold]
                #[inline(never)]
                fn __init_template() -> #crate_path::Template {
                    let __segments = #segments_vec_tokens;
                    #crate_path::Template::from_precompiled(&#crate_path::PrecompiledTemplateData {
                        segments: &__segments,
                        declared_variables: &[#(#decls_tokens),*],
                        inline_templates: &[#(#inline_templates_tokens),*],
                        source_hash: #source_hash,
                        consts: &[#(#consts_tokens),*],
                        imported_consts: &[#(#imported_consts_tokens),*],
                        name: #name_token,
                        description: #desc_token,
                        declared_sanitize: &[#(#declared_sanitize_tokens),*],
                        test_points: &[#(#test_points_tokens),*],
                    })
                }
                static __TEMPLATE: #crate_path::__private::LazyLock<#crate_path::Template> =
                    #crate_path::__private::LazyLock::new(__init_template);

                /// Get a reference to the compile-time validated, pre-compiled template.
                pub fn template() -> &'static #crate_path::Template {
                    &*__TEMPLATE
                }

                #test_matrix_helpers
                #bounds_mod
                #struct_tokens
                #(#type_alias_tokens)*
            }
        }
        .into()
    })
}

/// Parse and validate an inline template string at compile time and emit a
/// complete module.
///
/// Unlike [`include_template!`] which reads from a file, this macro takes a
/// string literal containing the full template source (including frontmatter).
/// The `=> module_name` is **required** because there is no file path from
/// which to derive a name.
///
/// The generated module has the same shape as [`include_template!`] — see its
/// docs for details.
///
/// # Examples
///
/// ```rust
/// extern crate md_tmpl_core as md_tmpl;
/// md_tmpl_macros::template!(
///     r#"
/// ---
/// params:
///   - name = str
/// ---
/// Hello {{ name }}!
/// "# => greeting
/// );
///
/// let output = greeting::Params { name: "World".into() }
///     .render()
///     .unwrap();
/// assert_eq!(output, "Hello World!\n");
/// ```
///
/// # Panics
///
/// Panics if an `env` expression cannot be evaluated at macro expansion time.
#[proc_macro]
pub fn template(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as InlineTemplateInput);
    let source = parsed.source.value();
    let mod_ident = parsed.name;

    let manifest_dir = match compile::cargo_manifest_dir() {
        Ok(dir) => dir,
        Err(e) => {
            return syn::Error::new(parsed.source.span(), e)
                .to_compile_error()
                .into();
        }
    };
    let base_dir = manifest_dir.as_path();

    // Evaluate env expressions at macro expansion time.
    let env_values: Vec<(String, md_tmpl_core::Value)> = parsed
        .env
        .iter()
        .map(|(k, expr)| {
            let val = eval_env_expr(expr).unwrap_or_else(|e| panic!("env '{k}': {e}"));
            (k.clone(), val)
        })
        .collect();
    let env_refs: Vec<(&str, md_tmpl_core::Value)> = env_values
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect();

    let ast = match compile::compile_template_to_ast(&source, base_dir, &env_refs) {
        Ok(v) => v,
        Err(e) => {
            let msg = format!("inline template: {e}");
            return syn::Error::new(parsed.source.span(), msg)
                .to_compile_error()
                .into();
        }
    };

    emit_template_module(
        ast,
        &mod_ident,
        "<inline>",
        None,
        parsed.struct_name,
        parsed.crate_path,
        &parsed.import_paths,
    )
}
