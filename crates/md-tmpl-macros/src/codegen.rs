use quote::{format_ident, quote};

use crate::{crate_path, type_gen::string_to_variant_ident};

/// Maximum number of `Segment` pushes emitted inline in a single block before
/// outlining into cold helper functions so `rustc` never builds a large stack frame.
const MAX_INLINE_SEGMENT_PUSHES: usize = 32;

/// Generate a `Vec<Segment>` construction expression without intermediate `[Segment; N]`
/// stack array literals (avoiding `clippy::large_stack_arrays` on large templates).
pub(crate) fn codegen_segment_vec(
    segs: &[md_tmpl_core::compiled::Segment],
) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let len = segs.len();
    if len == 0 {
        return quote! { #cp::__private::Vec::new() };
    }
    if len <= MAX_INLINE_SEGMENT_PUSHES {
        let pushes = segs.iter().map(|s| {
            let tok = codegen_segment(s);
            quote! { __segs.push(#tok); }
        });
        return quote! {
            {
                let mut __segs = #cp::__private::Vec::with_capacity(#len);
                #(#pushes)*
                __segs
            }
        };
    }
    let mut chunk_fns = Vec::new();
    let mut chunk_calls = Vec::new();
    for (idx, chunk) in segs.chunks(MAX_INLINE_SEGMENT_PUSHES).enumerate() {
        let fn_ident = format_ident!("__push_segment_chunk_{}", idx);
        let pushes = chunk.iter().map(|s| {
            let tok = codegen_segment(s);
            quote! { __segs.push(#tok); }
        });
        chunk_fns.push(quote! {
            #[cold]
            #[inline(never)]
            fn #fn_ident(__segs: &mut #cp::__private::Vec<#cp::compiled::Segment>) {
                #(#pushes)*
            }
        });
        chunk_calls.push(quote! { #fn_ident(&mut __segs); });
    }
    quote! {
        {
            #(#chunk_fns)*
            let mut __segs = #cp::__private::Vec::with_capacity(#len);
            #(#chunk_calls)*
            __segs
        }
    }
}

pub(crate) fn codegen_segment(seg: &md_tmpl_core::compiled::Segment) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::Segment;
    let cp = crate_path();
    match seg {
        Segment::Static(s) => quote! {
            #cp::compiled::Segment::Static(#cp::__private::Cow::Borrowed(#s))
        },
        Segment::Expr { expr, filters } => {
            let filters_tokens = filters.iter().map(codegen_parsed_filter);
            let expr_tokens = codegen_compiled_expr(expr);
            quote! {
                #cp::compiled::Segment::Expr {
                    expr: #expr_tokens,
                    filters: #cp::__private::vec![#(#filters_tokens),*],
                }
            }
        }
        Segment::ForLoop {
            binding,
            list_expr,
            filters,
            body,
            else_body,
        } => {
            let filters_tokens = filters.iter().map(codegen_parsed_filter);
            let body_vec = codegen_segment_vec(body);
            let else_body_vec = codegen_segment_vec(else_body);
            let list_expr_tokens = codegen_compiled_expr(list_expr);
            quote! {
                #cp::compiled::Segment::ForLoop {
                    binding: #cp::__private::Cow::Borrowed(#binding),
                    list_expr: #list_expr_tokens,
                    filters: #cp::__private::vec![#(#filters_tokens),*],
                    body: #body_vec,
                    else_body: #else_body_vec,
                }
            }
        }
        Segment::If {
            branches,
            else_body,
        } => {
            let branch_tokens = branches.iter().map(|(cond, body)| {
                let cond_tokens = codegen_condition(cond);
                let body_vec = codegen_segment_vec(body);
                quote! {
                    (#cond_tokens, #body_vec)
                }
            });
            let else_vec = codegen_segment_vec(else_body);
            quote! {
                #cp::compiled::Segment::If {
                    branches: #cp::__private::vec![#(#branch_tokens),*],
                    else_body: #else_vec,
                }
            }
        }
        Segment::Raw(s) => quote! {
            #cp::compiled::Segment::Raw(#cp::__private::Cow::Borrowed(#s))
        },
        Segment::Comment(refs) => {
            quote! {
                #cp::compiled::Segment::Comment(#cp::__private::vec![#(#cp::__private::Cow::Borrowed(#refs)),*])
            }
        }
        Segment::Include(inc) => codegen_segment_include(inc),
        Segment::Match {
            expr,
            arms,
            is_option,
        } => codegen_segment_match(expr, arms, *is_option),
        Segment::Panic(segs) => {
            let segs_vec = codegen_segment_vec(segs);
            quote! {
                #cp::compiled::Segment::Panic(#segs_vec)
            }
        }
        Segment::Assert {
            condition,
            raw_condition,
            message,
        } => {
            let cond_tokens = codegen_condition(condition);
            let raw_str = raw_condition.as_ref();
            let msg_vec = codegen_segment_vec(message);
            quote! {
                #cp::compiled::Segment::Assert {
                    condition: #cond_tokens,
                    raw_condition: #cp::__private::Cow::Borrowed(#raw_str),
                    message: #msg_vec,
                }
            }
        }
    }
}

fn codegen_segment_include(
    inc: &md_tmpl_core::compiled::CompiledInclude,
) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let path = &inc.path;
    let with_vars = inc.with_vars.iter().map(|(k, v)| {
        quote! { (#cp::__private::Cow::Borrowed(#k), #cp::__private::Cow::Borrowed(#v)) }
    });
    let compiled_with_vars = inc.compiled_with_vars.iter().map(|(k, op)| {
        let op_tokens = codegen_condition_operand(op);
        quote! { (#cp::__private::Cow::Borrowed(#k), #op_tokens) }
    });
    let for_each = inc.for_each.as_ref().map_or_else(
        || quote! { ::core::option::Option::None },
        |(b, l)| quote! { ::core::option::Option::Some((#cp::__private::Cow::Borrowed(#b), #cp::__private::Cow::Borrowed(#l))) },
    );
    let compiled_for_each = inc.compiled_for_each.as_ref().map_or_else(
        || quote! { ::core::option::Option::None },
        |(b, op)| {
            let op_tokens = codegen_condition_operand(op);
            quote! { ::core::option::Option::Some((#cp::__private::Cow::Borrowed(#b), #op_tokens)) }
        },
    );
    let inline_compiled = inc.inline_compiled.as_ref().map_or_else(
        || quote! { ::core::option::Option::None },
        |ic| {
            let ic_tokens = codegen_compiled_inline_template(ic);
            quote! { ::core::option::Option::Some(#ic_tokens) }
        },
    );
    let sanitize_ctx = inc.sanitize_ctx.as_deref().map_or_else(
        || quote! { ::core::option::Option::None },
        |ctx| {
            let ctx_tokens = codegen_include_sanitize_ctx(ctx);
            quote! { ::core::option::Option::Some(#cp::__private::Arc::new(#ctx_tokens)) }
        },
    );
    quote! {
        #cp::compiled::Segment::Include(
            #cp::compiled::CompiledInclude {
                path: #cp::__private::Cow::Borrowed(#path),
                with_vars: #cp::__private::vec![#(#with_vars),*],
                compiled_with_vars: #cp::__private::vec![#(#compiled_with_vars),*],
                for_each: #for_each,
                compiled_for_each: #compiled_for_each,
                inline_compiled: #inline_compiled,
                sanitize_ctx: #sanitize_ctx,
                memo: ::core::default::Default::default(),
            }
        )
    }
}

/// Emit tokens reconstructing an include call-site [`IncludeSanitizeContext`].
///
/// [`IncludeSanitizeContext`]: md_tmpl_core::compiled::IncludeSanitizeContext
fn codegen_include_sanitize_ctx(
    ctx: &md_tmpl_core::compiled::IncludeSanitizeContext,
) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let tags = ctx
        .enclosing_tags
        .iter()
        .map(|t| quote! { #cp::__private::String::from(#t) });
    let untrusted = ctx.untrusted.iter().map(|(path, spec)| {
        let spec_tokens = codegen_sanitize_spec(spec);
        quote! { (#cp::__private::String::from(#path), #spec_tokens) }
    });
    let in_atx_heading = ctx.in_atx_heading;
    let at_line_start = ctx.at_line_start;
    let pending = codegen_opt_string(ctx.pending_open_tag.as_deref());
    let path_ref = codegen_opt_string(ctx.untrusted_path_ref.as_deref());
    quote! {
        #cp::compiled::IncludeSanitizeContext {
            enclosing_tags: #cp::__private::vec![#(#tags),*],
            in_atx_heading: #in_atx_heading,
            at_line_start: #at_line_start,
            pending_open_tag: #pending,
            untrusted: #cp::__private::vec![#(#untrusted),*],
            untrusted_path_ref: #path_ref,
        }
    }
}

/// Emit tokens for an owned `Option<String>`.
fn codegen_opt_string(v: Option<&str>) -> proc_macro2::TokenStream {
    let cp = crate_path();
    v.map_or_else(
        || quote! { ::core::option::Option::None },
        |s| quote! { ::core::option::Option::Some(#cp::__private::String::from(#s)) },
    )
}

/// Emit tokens reconstructing a declarative [`md_tmpl_core::SanitizeSpec`].
pub(crate) fn codegen_sanitize_spec(spec: &md_tmpl_core::SanitizeSpec) -> proc_macro2::TokenStream {
    let cp = crate_path();
    match spec {
        md_tmpl_core::SanitizeSpec::Inline => quote! { #cp::SanitizeSpec::Inline },
        md_tmpl_core::SanitizeSpec::Block { tag, notice } => {
            let notice_tokens = codegen_opt_string(notice.as_deref());
            quote! {
                #cp::SanitizeSpec::Block {
                    tag: #cp::__private::String::from(#tag),
                    notice: #notice_tokens,
                }
            }
        }
    }
}

/// Emit `(path, spec)` tuple tokens for a [`md_tmpl_core::compiled::DeclaredSanitize`] map,
/// sorted by path so the generated code is deterministic.
pub(crate) fn codegen_declared_sanitize_entries(
    declared: &md_tmpl_core::compiled::DeclaredSanitize,
    owned_keys: bool,
) -> Vec<proc_macro2::TokenStream> {
    let cp = crate_path();
    let mut entries: Vec<_> = declared.iter().collect();
    entries.sort_unstable_by_key(|(path, _)| *path);
    entries
        .into_iter()
        .map(|(path, spec)| {
            let spec_tokens = codegen_sanitize_spec(spec);
            if owned_keys {
                quote! { (#cp::__private::String::from(#path), #spec_tokens) }
            } else {
                quote! { (#path, #spec_tokens) }
            }
        })
        .collect()
}

fn codegen_compiled_case_label(
    label: &md_tmpl_core::compiled::CompiledCaseLabel,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::CompiledCaseLabel;
    let cp = crate_path();
    match label {
        CompiledCaseLabel::Default => quote! { #cp::compiled::CompiledCaseLabel::Default },
        CompiledCaseLabel::LiteralStr(lit) => {
            let s = lit.as_ref();
            quote! { #cp::compiled::CompiledCaseLabel::LiteralStr(#cp::__private::Cow::Borrowed(#s)) }
        }
        CompiledCaseLabel::InterpolatedStr(segs) => {
            let segs_vec = codegen_segment_vec(segs);
            quote! { #cp::compiled::CompiledCaseLabel::InterpolatedStr(#segs_vec) }
        }
        CompiledCaseLabel::Unquoted { raw, dotted_path } => {
            let r = raw.as_ref();
            let dotted_tokens = dotted_path.as_ref().map_or_else(
                || quote! { ::core::option::Option::None },
                |p| {
                    let pt = codegen_compiled_path(p);
                    quote! { ::core::option::Option::Some(#pt) }
                },
            );
            quote! {
                #cp::compiled::CompiledCaseLabel::Unquoted {
                    raw: #cp::__private::Cow::Borrowed(#r),
                    dotted_path: #dotted_tokens,
                }
            }
        }
    }
}

fn codegen_segment_match(
    expr: &md_tmpl_core::compiled::CompiledPath,
    arms: &[md_tmpl_core::compiled::MatchArm],
    is_option: bool,
) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let arm_tokens = arms.iter().map(|arm| {
        let body_vec = codegen_segment_vec(&arm.body);
        let variant_tokens = arm.variants.iter().map(|v| {
            quote! { #cp::__private::Cow::Borrowed(#v) }
        });
        let compiled_variant_tokens = arm
            .compiled_variants
            .iter()
            .map(codegen_compiled_case_label);
        let guard_tokens = arm.guard.as_ref().map_or_else(
            || quote! { ::core::option::Option::None },
            |g| {
                let g_tokens = codegen_condition(g);
                quote! { ::core::option::Option::Some(#g_tokens) }
            },
        );
        quote! {
            #cp::compiled::MatchArm {
                variants: #cp::__private::vec![#(#variant_tokens),*],
                compiled_variants: #cp::__private::vec![#(#compiled_variant_tokens),*],
                guard: #guard_tokens,
                body: #body_vec,
            }
        }
    });
    let expr_tokens = codegen_compiled_path(expr);
    quote! {
        #cp::compiled::Segment::Match {
            expr: #expr_tokens,
            arms: #cp::__private::vec![#(#arm_tokens),*],
            is_option: #is_option,
        }
    }
}

pub(crate) fn codegen_parsed_filter(
    f: &md_tmpl_core::compiled::ParsedFilter,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::SanitizeFilterMode;
    let cp = crate_path();
    let kind = codegen_filter_kind(f.kind);
    let args = f.args.as_ref().map_or_else(
        || quote! { ::core::option::Option::None },
        |a| quote! { ::core::option::Option::Some(#cp::__private::Cow::Borrowed(#a)) },
    );
    let parsed_num = f.parsed_num.map_or_else(
        || quote! { ::core::option::Option::None },
        |n| quote! { ::core::option::Option::Some(#n) },
    );
    let sanitize_mode = f.sanitize_mode.as_ref().map_or_else(
        || quote! { ::core::option::Option::None },
        |mode| match mode {
            SanitizeFilterMode::Inline { enclosing_tags } => {
                let extra = enclosing_tags.as_ref().map_or_else(
                    || quote! { ::core::option::Option::None },
                    |t| quote! { ::core::option::Option::Some(#cp::__private::Cow::Borrowed(#t)) },
                );
                quote! {
                    ::core::option::Option::Some(#cp::compiled::SanitizeFilterMode::Inline {
                        enclosing_tags: #extra,
                    })
                }
            }
            SanitizeFilterMode::Block { tag_spec, notice } => {
                let notice_tok = notice.as_ref().map_or_else(
                    || quote! { ::core::option::Option::None },
                    |n| quote! { ::core::option::Option::Some(#cp::__private::Cow::Borrowed(#n)) },
                );
                quote! {
                    ::core::option::Option::Some(#cp::compiled::SanitizeFilterMode::Block {
                        tag_spec: #cp::__private::Cow::Borrowed(#tag_spec),
                        notice: #notice_tok,
                    })
                }
            }
        },
    );
    let origin = match f.origin {
        md_tmpl_core::compiled::FilterOrigin::Template => {
            quote! { #cp::compiled::FilterOrigin::Template }
        }
        md_tmpl_core::compiled::FilterOrigin::Declaration => {
            quote! { #cp::compiled::FilterOrigin::Declaration }
        }
    };
    quote! {
        #cp::compiled::ParsedFilter {
            kind: #kind,
            args: #args,
            parsed_num: #parsed_num,
            sanitize_mode: #sanitize_mode,
            origin: #origin,
        }
    }
}

pub(crate) fn codegen_filter_kind(
    k: md_tmpl_core::compiled::FilterKind,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::FilterKind;
    let cp = crate_path();
    match k {
        FilterKind::Upper => quote! { #cp::compiled::FilterKind::Upper },
        FilterKind::Lower => quote! { #cp::compiled::FilterKind::Lower },
        FilterKind::Trim => quote! { #cp::compiled::FilterKind::Trim },
        FilterKind::Fixed => quote! { #cp::compiled::FilterKind::Fixed },
        FilterKind::Join => quote! { #cp::compiled::FilterKind::Join },
        FilterKind::Limit => quote! { #cp::compiled::FilterKind::Limit },
        FilterKind::Add => quote! { #cp::compiled::FilterKind::Add },
        FilterKind::Sub => quote! { #cp::compiled::FilterKind::Sub },
        FilterKind::EscapeXml => quote! { #cp::compiled::FilterKind::EscapeXml },
        FilterKind::EscapeJson => quote! { #cp::compiled::FilterKind::EscapeJson },
        FilterKind::ToJson => quote! { #cp::compiled::FilterKind::ToJson },
        FilterKind::SanitizeTokens => quote! { #cp::compiled::FilterKind::SanitizeTokens },
        FilterKind::Fence => quote! { #cp::compiled::FilterKind::Fence },
        FilterKind::Quarantine => quote! { #cp::compiled::FilterKind::Quarantine },
        FilterKind::Sanitize => quote! { #cp::compiled::FilterKind::Sanitize },
        FilterKind::UnsafeTrust => quote! { #cp::compiled::FilterKind::UnsafeTrust },
        FilterKind::Truncate => quote! { #cp::compiled::FilterKind::Truncate },
    }
}

pub(crate) fn codegen_condition(c: &md_tmpl_core::compiled::Condition) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::Condition;
    let cp = crate_path();
    match c {
        Condition::Truthy(v) => {
            let operand_tokens = codegen_condition_operand(v);
            quote! {
                #cp::compiled::Condition::Truthy(#operand_tokens)
            }
        }
        Condition::Not(inner) => {
            let inner_tokens = codegen_condition(inner);
            quote! {
                #cp::compiled::Condition::Not(#cp::__private::Box::new(#inner_tokens))
            }
        }
        Condition::And(left, right) => {
            let left_tokens = codegen_condition(left);
            let right_tokens = codegen_condition(right);
            quote! {
                #cp::compiled::Condition::And(
                    #cp::__private::Box::new(#left_tokens),
                    #cp::__private::Box::new(#right_tokens),
                )
            }
        }
        Condition::Or(left, right) => {
            let left_tokens = codegen_condition(left);
            let right_tokens = codegen_condition(right);
            quote! {
                #cp::compiled::Condition::Or(
                    #cp::__private::Box::new(#left_tokens),
                    #cp::__private::Box::new(#right_tokens),
                )
            }
        }
        Condition::Comparison { left, op, right } => {
            let op_tokens = codegen_comparison_op(*op);
            let left_tokens = codegen_condition_operand(left);
            let right_tokens = codegen_condition_operand(right);
            quote! {
                #cp::compiled::Condition::Comparison {
                    left: #left_tokens,
                    op: #op_tokens,
                    right: #right_tokens,
                }
            }
        }
        Condition::MatchVariant {
            expr,
            variants,
            is_option,
        } => {
            let expr_tokens = codegen_compiled_path(expr);
            let variant_tokens = variants.iter().map(|v| {
                quote! { #cp::__private::Cow::Borrowed(#v) }
            });
            quote! {
                #cp::compiled::Condition::MatchVariant {
                    expr: #expr_tokens,
                    variants: #cp::__private::vec![#(#variant_tokens),*],
                    is_option: #is_option,
                }
            }
        }
    }
}

fn codegen_compiled_path(path: &md_tmpl_core::compiled::CompiledPath) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let raw = path.as_str();
    let parts: Vec<&str> = path.parts().iter().map(String::as_str).collect();
    quote! { #cp::compiled::CompiledPath::from_static(#raw, &[#(#parts),*]) }
}

fn codegen_compiled_expr(expr: &md_tmpl_core::compiled::CompiledExpr) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::CompiledExpr;
    let cp = crate_path();
    match expr {
        CompiledExpr::Path(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::CompiledExpr::Path(#path_tokens) }
        }
        CompiledExpr::Idx(binding) => {
            let binding = binding.as_ref();
            quote! { #cp::compiled::CompiledExpr::Idx(#cp::__private::Cow::Borrowed(#binding)) }
        }
        CompiledExpr::Len(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::CompiledExpr::Len(#path_tokens) }
        }
        CompiledExpr::Kind(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::CompiledExpr::Kind(#path_tokens) }
        }
        CompiledExpr::Kinds(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::CompiledExpr::Kinds(#path_tokens) }
        }
        CompiledExpr::Has(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::CompiledExpr::Has(#path_tokens) }
        }
        CompiledExpr::Literal(val) => {
            let val_tokens = codegen_value(val);
            quote! { #cp::compiled::CompiledExpr::Literal(#val_tokens) }
        }
    }
}

fn codegen_condition_operand(
    op: &md_tmpl_core::compiled::ConditionOperand,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::ConditionOperand;
    let cp = crate_path();
    match op {
        ConditionOperand::Literal(val) => {
            let val_tokens = codegen_value(val);
            quote! { #cp::compiled::ConditionOperand::Literal(#val_tokens) }
        }
        ConditionOperand::Path { path, filters } => {
            let path_tokens = codegen_compiled_path(path);
            let filters_tokens = filters.iter().map(codegen_parsed_filter);
            quote! {
                #cp::compiled::ConditionOperand::Path {
                    path: #path_tokens,
                    filters: #cp::__private::vec![#(#filters_tokens),*],
                }
            }
        }
        ConditionOperand::Idx(binding) => {
            let binding = binding.as_ref();
            quote! { #cp::compiled::ConditionOperand::Idx(#cp::__private::Cow::Borrowed(#binding)) }
        }
        ConditionOperand::Len(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::ConditionOperand::Len(#path_tokens) }
        }
        ConditionOperand::Kind(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::ConditionOperand::Kind(#path_tokens) }
        }
        ConditionOperand::Kinds(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::ConditionOperand::Kinds(#path_tokens) }
        }
        ConditionOperand::Has(path) => {
            let path_tokens = codegen_compiled_path(path);
            quote! { #cp::compiled::ConditionOperand::Has(#path_tokens) }
        }
        ConditionOperand::InterpolatedStr(segs) => {
            let segs_vec = codegen_segment_vec(segs);
            quote! { #cp::compiled::ConditionOperand::InterpolatedStr(#segs_vec) }
        }
        ConditionOperand::Filtered { base, filters } => {
            let base_tokens = codegen_condition_operand(base);
            let filters_tokens = filters.iter().map(codegen_parsed_filter);
            quote! {
                #cp::compiled::ConditionOperand::Filtered {
                    base: #cp::__private::Box::new(#base_tokens),
                    filters: #cp::__private::vec![#(#filters_tokens),*],
                }
            }
        }
        ConditionOperand::Neg(inner) => {
            let inner_tokens = codegen_condition_operand(inner);
            quote! {
                #cp::compiled::ConditionOperand::Neg(#cp::__private::Box::new(#inner_tokens))
            }
        }
        ConditionOperand::BinOp { op, left, right } => {
            let op_tokens = match op {
                tmpl_core::expr::ArithOp::Add => {
                    quote! { #cp::__private::tmpl_core::expr::ArithOp::Add }
                }
                tmpl_core::expr::ArithOp::Sub => {
                    quote! { #cp::__private::tmpl_core::expr::ArithOp::Sub }
                }
                tmpl_core::expr::ArithOp::Mul => {
                    quote! { #cp::__private::tmpl_core::expr::ArithOp::Mul }
                }
                tmpl_core::expr::ArithOp::Div => {
                    quote! { #cp::__private::tmpl_core::expr::ArithOp::Div }
                }
                tmpl_core::expr::ArithOp::Rem => {
                    quote! { #cp::__private::tmpl_core::expr::ArithOp::Rem }
                }
            };
            let left_tokens = codegen_condition_operand(left);
            let right_tokens = codegen_condition_operand(right);
            quote! {
                #cp::compiled::ConditionOperand::BinOp {
                    op: #op_tokens,
                    left: #cp::__private::Box::new(#left_tokens),
                    right: #cp::__private::Box::new(#right_tokens),
                }
            }
        }
    }
}

pub(crate) fn codegen_comparison_op(
    op: md_tmpl_core::compiled::ComparisonOp,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::compiled::ComparisonOp;
    let cp = crate_path();
    match op {
        ComparisonOp::Eq => quote! { #cp::compiled::ComparisonOp::Eq },
        ComparisonOp::Ne => quote! { #cp::compiled::ComparisonOp::Ne },
        ComparisonOp::Le => quote! { #cp::compiled::ComparisonOp::Le },
        ComparisonOp::Ge => quote! { #cp::compiled::ComparisonOp::Ge },
        ComparisonOp::Lt => quote! { #cp::compiled::ComparisonOp::Lt },
        ComparisonOp::Gt => quote! { #cp::compiled::ComparisonOp::Gt },
        ComparisonOp::In => quote! { #cp::compiled::ComparisonOp::In },
    }
}

pub(crate) use crate::const_refs::{collect_keys_from_segments, collect_referenced_const_keys};

pub(crate) fn codegen_compiled_inline_template(
    t: &md_tmpl_core::compiled::CompiledInlineTemplate,
) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let referenced = collect_referenced_const_keys(&t.segments);
    let segments_vec = codegen_segment_vec(&t.segments);
    let decls_tokens = t.declarations.iter().map(codegen_var_decl);
    let const_entries = t
        .consts
        .iter()
        .filter(|(k, _)| referenced.contains(k.as_str()))
        .map(|(k, v)| {
            let v_tokens = codegen_value(v);
            quote! { (#cp::__private::String::from(#k), #v_tokens) }
        });
    let imported_const_entries = t
        .imported_consts
        .iter()
        .filter(|(k, _)| referenced.contains(k.as_str()))
        .map(|(k, v)| {
            let v_tokens = codegen_value(v);
            quote! { (#cp::__private::String::from(#k), #v_tokens) }
        });
    let declared_entries = codegen_declared_sanitize_entries(&t.declared_sanitize, true);
    quote! {
        {
            #[cold]
            #[inline(never)]
            fn __init_inline() -> #cp::compiled::CompiledInlineTemplate {
                #cp::compiled::CompiledInlineTemplate {
                    segments: #cp::__private::Arc::from(#segments_vec),
                    declarations: #cp::__private::Arc::from([#(#decls_tokens),*]),
                    consts: #cp::__private::Arc::new([#(#const_entries),*].into_iter().collect()),
                    imported_consts: #cp::__private::Arc::new([#(#imported_const_entries),*].into_iter().collect()),
                    declared_sanitize: #cp::__private::Arc::new([#(#declared_entries),*].into_iter().collect()),
                }
            }
            __init_inline()
        }
    }
}

pub(crate) fn codegen_var_decl(d: &md_tmpl_core::VarDecl) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let name = &d.name;
    let type_tokens = codegen_var_type(&d.var_type);
    let default_tokens = if let Some(v) = &d.default_value {
        let v_tokens = codegen_value(v);
        quote! { ::core::option::Option::Some(#v_tokens) }
    } else {
        quote! { ::core::option::Option::None }
    };
    quote! {
        #cp::VarDecl {
            name: #cp::__private::String::from(#name),
            var_type: #type_tokens,
            default_value: #default_tokens,
        }
    }
}

fn try_codegen_static_scalar(v: &md_tmpl_core::Value) -> Option<proc_macro2::TokenStream> {
    use md_tmpl_core::Value;
    let cp = crate_path();
    match v {
        Value::Str(s) => Some(quote! { #cp::__private::StaticScalar::Str(#s) }),
        Value::Int(i) => Some(quote! { #cp::__private::StaticScalar::Int(#i) }),
        Value::Float(f) => {
            let bits = f.to_bits();
            Some(quote! { #cp::__private::StaticScalar::Float(#bits) })
        }
        Value::Bool(b) => Some(quote! { #cp::__private::StaticScalar::Bool(#b) }),
        Value::None => Some(quote! { #cp::__private::StaticScalar::None }),
        Value::List(_) | Value::Struct(_) | Value::Tmpl(_) => None,
    }
}

fn try_codegen_scalar_struct_fields(
    d: &hashbrown::HashMap<String, md_tmpl_core::Value>,
) -> Option<Vec<proc_macro2::TokenStream>> {
    let mut fields = Vec::with_capacity(d.len());
    for (k, v) in d {
        let scalar = try_codegen_static_scalar(v)?;
        fields.push(quote! { (#k, #scalar) });
    }
    Some(fields)
}

fn try_codegen_enum_namespace(
    d: &hashbrown::HashMap<String, md_tmpl_core::Value>,
) -> Option<proc_macro2::TokenStream> {
    use md_tmpl_core::Value;
    let cp = crate_path();
    let Value::List(variants_list) = d.get(md_tmpl_core::consts::ENUM_VARIANTS_KEY)? else {
        return None;
    };
    let mut all_variants = Vec::with_capacity(variants_list.len());
    for item in variants_list.iter() {
        let Value::Str(s) = item else {
            return None;
        };
        all_variants.push(s.as_str());
    }
    let mut unit_variants = Vec::new();
    let mut data_variants = Vec::new();
    for (k, v) in d {
        if k == md_tmpl_core::consts::ENUM_VARIANTS_KEY {
            continue;
        }
        match v {
            Value::Str(s) if s == k => unit_variants.push(k.as_str()),
            Value::Struct(sub) if sub.len() == 1 => {
                let Value::Str(tag) = sub.get(md_tmpl_core::consts::ENUM_TAG_KEY)? else {
                    return None;
                };
                if tag != k {
                    return None;
                }
                data_variants.push(k.as_str());
            }
            _ => return None,
        }
    }
    Some(quote! {
        #cp::__private::make_enum_namespace_value(
            &[#(#unit_variants),*],
            &[#(#data_variants),*],
            &[#(#all_variants),*],
        )
    })
}

pub(crate) fn codegen_value(v: &md_tmpl_core::Value) -> proc_macro2::TokenStream {
    use md_tmpl_core::Value;
    let cp = crate_path();
    match v {
        Value::Str(s) => {
            quote! { #cp::__private::make_str_value(#s) }
        }
        Value::Int(i) => quote! { #cp::Value::Int(#i) },
        Value::Float(f) => {
            let bits = f.to_bits();
            quote! { #cp::Value::Float(::core::primitive::f64::from_bits(#bits)) }
        }
        Value::Bool(b) => quote! { #cp::Value::Bool(#b) },
        Value::List(l) => {
            if let Some(scalars) = l
                .iter()
                .map(try_codegen_static_scalar)
                .collect::<Option<Vec<_>>>()
            {
                return quote! { #cp::__private::make_scalar_list_value(&[#(#scalars),*]) };
            }
            if let Some(struct_slices) = l
                .iter()
                .map(|item| {
                    if let Value::Struct(d) = item {
                        let fields = try_codegen_scalar_struct_fields(d)?;
                        Some(quote! { &[#(#fields),*] as &[(&str, #cp::__private::StaticScalar<'_>)] })
                    } else {
                        None
                    }
                })
                .collect::<Option<Vec<_>>>()
            {
                return quote! { #cp::__private::make_scalar_struct_list_value(&[#(#struct_slices),*]) };
            }
            let items = l.iter().map(codegen_value);
            let len = l.len();
            quote! {
                #cp::Value::List(#cp::__private::Arc::new({
                    let mut __v = #cp::__private::Vec::with_capacity(#len);
                    #(__v.push(#items);)*
                    __v
                }))
            }
        }
        Value::Struct(d) => {
            if let Some(enum_ns) = try_codegen_enum_namespace(d) {
                return enum_ns;
            }
            if let Some(fields) = try_codegen_scalar_struct_fields(d) {
                return quote! { #cp::__private::make_scalar_struct_value(&[#(#fields),*]) };
            }
            let entries = d.iter().map(|(k, v)| {
                let v_tokens = codegen_value(v);
                quote! { __m.insert(#cp::__private::String::from(#k), #v_tokens); }
            });
            let len = d.len();
            quote! {
                #cp::Value::Struct(#cp::__private::Arc::new({
                    let mut __m = #cp::__private::HashMap::with_capacity(#len);
                    #(#entries)*
                    __m
                }))
            }
        }
        Value::Tmpl(_) => {
            quote! {
                compile_error!("Value::Tmpl cannot be used as a compile-time constant literal")
            }
        }
        Value::None => quote! { #cp::Value::None },
    }
}

pub(crate) fn codegen_var_type(t: &md_tmpl_core::VarType) -> proc_macro2::TokenStream {
    use md_tmpl_core::VarType;
    let cp = crate_path();
    match t {
        VarType::Str => quote! { #cp::VarType::Str },
        VarType::Bool => quote! { #cp::VarType::Bool },
        VarType::Int => quote! { #cp::VarType::Int },
        VarType::IntRange(r) => {
            let min_v = r.min;
            let max_v = r.max;
            let inc_v = r.inclusive_max;
            quote! {
                #cp::VarType::IntRange(#cp::IntRange {
                    min: #min_v,
                    max: #max_v,
                    inclusive_max: #inc_v,
                })
            }
        }
        VarType::IntEnum(values) => {
            quote! { #cp::VarType::IntEnum(#cp::__private::vec![#(#values),*]) }
        }
        VarType::Float => quote! { #cp::VarType::Float },
        VarType::FloatRange(r) => {
            let min_bits = r.min.to_bits();
            let max_bits = r.max.to_bits();
            let inc_v = r.inclusive_max;
            quote! {
                #cp::VarType::FloatRange(#cp::FloatRange {
                    min: ::core::primitive::f64::from_bits(#min_bits),
                    max: ::core::primitive::f64::from_bits(#max_bits),
                    inclusive_max: #inc_v,
                })
            }
        }
        VarType::List(fields) => {
            let fields_tokens = fields.iter().map(codegen_var_decl);
            quote! { #cp::VarType::List(#cp::__private::vec![#(#fields_tokens),*]) }
        }
        VarType::Struct(fields) => {
            let fields_tokens = fields.iter().map(codegen_var_decl);
            quote! { #cp::VarType::Struct(#cp::__private::vec![#(#fields_tokens),*]) }
        }
        VarType::Enum(variants) => {
            let variants_tokens = variants.iter().map(codegen_variant_decl);
            quote! { #cp::VarType::Enum(#cp::__private::vec![#(#variants_tokens),*]) }
        }
        VarType::Tmpl(fields) => {
            let fields_tokens = fields.iter().map(codegen_var_decl);
            quote! { #cp::VarType::Tmpl(#cp::__private::vec![#(#fields_tokens),*]) }
        }
        VarType::Option(inner) => {
            let inner_tokens = codegen_var_type(inner);
            quote! { #cp::VarType::Option(#cp::__private::Box::new(#inner_tokens)) }
        }
    }
}

pub(crate) fn codegen_variant_decl(v: &md_tmpl_core::VariantDecl) -> proc_macro2::TokenStream {
    let cp = crate_path();
    let name = &v.name;
    let fields_tokens = v.fields.iter().map(codegen_var_decl);
    quote! {
        #cp::VariantDecl {
            name: #cp::__private::String::from(#name),
            fields: #cp::__private::vec![#(#fields_tokens),*],
        }
    }
}

pub(crate) fn is_scalar(t: &md_tmpl_core::VarType) -> bool {
    use md_tmpl_core::VarType;
    matches!(
        t,
        VarType::Str
            | VarType::Int
            | VarType::IntRange(_)
            | VarType::IntEnum(_)
            | VarType::Float
            | VarType::FloatRange(_)
            | VarType::Bool
    )
}

/// Generate a Rust literal for a `List` value with typed fields.
///
/// Handles both single-anonymous-field lists and named-field struct lists.
pub(crate) fn codegen_list_literal(
    items: &[md_tmpl_core::Value],
    fields: &[md_tmpl_core::VarDecl],
    parent_struct: &str,
    field_name: &str,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::Value;
    let cp = crate_path();
    let len = items.len();

    if fields.len() == 1 && fields[0].name.is_empty() {
        let item_tokens = items.iter().map(|item| {
            codegen_value_as_rust_literal(item, &fields[0].var_type, parent_struct, field_name)
        });
        quote! {
            {
                let mut __v = #cp::__private::Vec::with_capacity(#len);
                #(__v.push(#item_tokens);)*
                __v
            }
        }
    } else {
        let capitalized = md_tmpl_core::to_pascal_case(field_name);
        let item_struct_name = format_ident!("{parent_struct}{capitalized}Item");
        let item_tokens = items.iter().map(|item| {
            if let Value::Struct(d) = item {
                let field_tokens = fields.iter().map(|f_decl| {
                    let f_name = crate::make_ident(&f_decl.name);
                    let f_tokens = if let Some(f_val) = d.get(&f_decl.name) {
                        codegen_value_as_rust_literal(
                            f_val,
                            &f_decl.var_type,
                            &format!("{parent_struct}{capitalized}Item"),
                            &f_decl.name,
                        )
                    } else {
                        let msg =
                            format!("missing field `{}` in constant list item dict", f_decl.name);
                        quote! { compile_error!(#msg) }
                    };
                    quote! { #f_name: #f_tokens }
                });
                quote! { #item_struct_name { #(#field_tokens),* } }
            } else {
                let msg = format!(
                    "type mismatch in constant: expected Struct for list item, got {item:?}"
                );
                quote! { compile_error!(#msg) }
            }
        });
        quote! {
            {
                let mut __v = #cp::__private::Vec::with_capacity(#len);
                #(__v.push(#item_tokens);)*
                __v
            }
        }
    }
}

pub(crate) fn codegen_value_as_rust_literal(
    v: &md_tmpl_core::Value,
    t: &md_tmpl_core::VarType,
    parent_struct: &str,
    field_name: &str,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::{Value, VarType};
    let cp = crate_path();

    match (v, t) {
        (Value::Str(s), VarType::Str) => quote! { #cp::__private::String::from(#s) },
        (Value::Int(i), VarType::Int | VarType::IntRange(_)) => quote! { #i },
        (Value::Int(i), VarType::IntEnum(_)) => {
            let capitalized = md_tmpl_core::to_pascal_case(field_name);
            let enum_name = format_ident!("{parent_struct}{capitalized}");
            let var_ident = format_ident!("{}", tmpl_core::constraint::int_enum_variant_ident(*i));
            quote! { #enum_name::#var_ident }
        }
        (Value::Float(f), VarType::Float | VarType::FloatRange(_)) => {
            let bits = f.to_bits();
            quote! { ::core::primitive::f64::from_bits(#bits) }
        }
        (Value::Int(i), VarType::Float | VarType::FloatRange(_)) => {
            let bits = md_tmpl_core::__private::i64_to_f64(*i).to_bits();
            quote! { ::core::primitive::f64::from_bits(#bits) }
        }
        (Value::Bool(b), VarType::Bool) => quote! { #b },
        (Value::None, VarType::Option(_)) => quote! { ::core::option::Option::None },
        (inner_val, VarType::Option(inner_vt)) => {
            let inner_tokens =
                codegen_value_as_rust_literal(inner_val, inner_vt, parent_struct, field_name);
            quote! { ::core::option::Option::Some(#inner_tokens) }
        }
        (Value::List(items), VarType::List(fields)) => {
            codegen_list_literal(items, fields, parent_struct, field_name)
        }
        (Value::Struct(d), VarType::Struct(fields)) => {
            codegen_struct_literal(d, fields, parent_struct, field_name)
        }
        // option(T): Value::Str("None") → Rust None
        (Value::Str(s), VarType::Enum(_)) if t.is_option() && s == "None" => {
            quote! { ::core::option::Option::None }
        }
        // option(T): Value::Struct({__kind__: "Some", val: v}) → Rust Some(inner)
        (Value::Struct(d), VarType::Enum(_)) if t.is_option() => {
            let inner_vt = t
                .option_inner_type()
                .expect("is_option() was true but option_inner_type() is None");
            let Some(inner_val) = d.get("val") else {
                let msg = format!("option constant for `{field_name}` is missing `val` field");
                return quote! { compile_error!(#msg) };
            };
            let inner_tokens =
                codegen_value_as_rust_literal(inner_val, inner_vt, parent_struct, field_name);
            quote! { ::core::option::Option::Some(#inner_tokens) }
        }
        (Value::Str(s), VarType::Enum(variants)) => {
            let Some(variant) = variants
                .iter()
                .find(|v| v.name == *s && v.fields.is_empty())
            else {
                let msg = format!("unknown or non-unit enum variant `{s}` in constant");
                return quote! { compile_error!(#msg) };
            };
            let capitalized = md_tmpl_core::to_pascal_case(field_name);
            let (var_ident, _) = string_to_variant_ident(&variant.name);
            let enum_name = format_ident!("{parent_struct}{capitalized}");
            quote! { #enum_name::#var_ident }
        }
        (Value::Struct(d), VarType::Enum(variants)) => {
            codegen_data_enum_literal(d, variants, parent_struct, field_name)
        }
        _ => {
            let msg =
                format!("type mismatch in constant: cannot generate literal for {v:?} as {t:?}");
            quote! { compile_error!(#msg) }
        }
    }
}

/// Generate a Rust struct literal from a constant `Value::Struct`.
fn codegen_struct_literal(
    d: &std::sync::Arc<hashbrown::HashMap<String, md_tmpl_core::Value>>,
    fields: &[md_tmpl_core::VarDecl],
    parent_struct: &str,
    field_name: &str,
) -> proc_macro2::TokenStream {
    let capitalized = md_tmpl_core::to_pascal_case(field_name);
    let struct_name = format_ident!("{parent_struct}{capitalized}");
    let field_tokens = fields.iter().map(|f_decl| {
        let f_name = crate::make_ident(&f_decl.name);
        let f_tokens = if let Some(f_val) = d.get(&f_decl.name) {
            codegen_value_as_rust_literal(
                f_val,
                &f_decl.var_type,
                &format!("{parent_struct}{capitalized}"),
                &f_decl.name,
            )
        } else {
            let msg = format!("missing field `{}` in constant dict", f_decl.name);
            quote! { compile_error!(#msg) }
        };
        quote! { #f_name: #f_tokens }
    });
    quote! { #struct_name { #(#field_tokens),* } }
}

/// Generate a Rust data-enum literal from a constant `Value::Struct` with `__kind__`.
fn codegen_data_enum_literal(
    d: &std::sync::Arc<hashbrown::HashMap<String, md_tmpl_core::Value>>,
    variants: &[md_tmpl_core::VariantDecl],
    parent_struct: &str,
    field_name: &str,
) -> proc_macro2::TokenStream {
    use md_tmpl_core::Value;

    let Some(kind) = d
        .get("__kind__")
        .and_then(|v| if let Value::Str(s) = v { Some(s) } else { None })
    else {
        let msg =
            format!("enum dict constant is missing `__kind__` string tag for field `{field_name}`");
        return quote! { compile_error!(#msg) };
    };

    let Some(variant) = variants.iter().find(|v| v.name == *kind) else {
        let msg = format!("unknown enum variant `{kind}` in constant for field `{field_name}`");
        return quote! { compile_error!(#msg) };
    };
    let capitalized = md_tmpl_core::to_pascal_case(field_name);
    let (var_ident, _) = string_to_variant_ident(&variant.name);
    let enum_name = format_ident!("{parent_struct}{capitalized}");

    if variant.fields.is_empty() {
        quote! { #enum_name::#var_ident }
    } else {
        let field_tokens = variant.fields.iter().map(|f_decl| {
            let f_name = crate::make_ident(&f_decl.name);
            let f_tokens = if let Some(f_val) = d.get(&f_decl.name) {
                codegen_value_as_rust_literal(
                    f_val,
                    &f_decl.var_type,
                    &format!("{parent_struct}{capitalized}{var_ident}"),
                    &f_decl.name,
                )
            } else {
                let msg = format!(
                    "missing field `{}` in enum variant `{kind}` constant",
                    f_decl.name
                );
                quote! { compile_error!(#msg) }
            };
            quote! { #f_name: #f_tokens }
        });
        quote! { #enum_name::#var_ident { #(#field_tokens),* } }
    }
}
