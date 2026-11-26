//! Zero-dependency `#![no_std]` + `alloc` foundation shared by `md-tmpl` and `wgsl-tmpl`.
//!
//! Unifies frontmatter YAML comment/quote handling, scalar range and integer-enum constraints,
//! checked compile-time constant expression evaluation, finite-domain branch reachability search,
//! identifier & derive codegen helpers, Damerau-Levenshtein typo suggestions, deterministic
//! 64/128-bit FNV-1a hashing, and (with `std`) `(mtime, len[, dev, ino])` hot-reload file stamps.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod constraint;
pub mod expr;
pub mod hash;
pub mod ident;
pub mod reachability;
#[cfg(feature = "std")]
pub mod stamp;
pub mod suggest;
pub mod yaml;

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeMap, string::String, vec, vec::Vec};

    use crate::{
        constraint::{
            int_enum_variant_ident, parse_f64_literal, parse_float_range, parse_i64_literal,
            parse_int_enum, parse_int_range,
        },
        expr::{
            ConstEnv, ConstType, ConstVal, collect_expr_ref_stems, eval_const_expr,
            looks_like_const_expr,
        },
        hash::{fnv1a_64, fnv1a_128},
        ident::{
            RUST_KEYWORDS, format_filtered_derive_suffix, is_rust_keyword,
            split_cross_template_ref, to_rust_pascal_case, to_screaming_snake_case, to_snake_case,
        },
        reachability::{SatVerdict, search_finite_product},
        suggest::{closest_match, did_you_mean_csv, edit_distance_bounded},
        yaml::{normalize_crlf, split_frontmatter_line_comment, strip_list_item_comment},
    };

    struct MapEnv(BTreeMap<String, ConstVal>);

    impl ConstEnv for MapEnv {
        fn is_local_name(&self, ident: &str) -> bool {
            self.0.contains_key(ident)
        }

        fn resolve(&mut self, token: &str) -> Result<ConstVal, String> {
            self.0
                .get(token)
                .cloned()
                .ok_or_else(|| alloc::format!("unknown constant `{token}`"))
        }
    }

    #[test]
    fn fnv1a_vectors_and_keyword_table_sorted() {
        assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
        assert_ne!(fnv1a_64(b"abc"), fnv1a_64(b"abd"));
        assert_ne!(fnv1a_128(b"abc"), fnv1a_128(b"abd"));
        assert!(RUST_KEYWORDS.windows(2).all(|w| w[0] < w[1]));
        assert!(is_rust_keyword("match") && is_rust_keyword("gen") && !is_rust_keyword("params"));
    }

    #[test]
    fn damerau_levenshtein_handles_transpositions_and_skips_numbers() {
        assert_eq!(edit_distance_bounded("u23", "u32", 1), 1);
        assert_eq!(edit_distance_bounded("endfi", "endif", 1), 1);
        assert_eq!(
            closest_match("u23", ["u32", "i32", "f32", "bool"]),
            Some("u32")
        );
        assert_eq!(
            closest_match("itn", ["str", "int", "float", "bool"]),
            Some("int")
        );
        assert_eq!(
            closest_match("parmas", ["params", "consts", "types"]),
            Some("params")
        );
        assert_eq!(did_you_mean_csv("24", "16, 32, 64"), "");
    }

    #[test]
    fn yaml_comment_and_identifier_conversions() {
        assert_eq!(normalize_crlf("a\r\nb\n").as_ref(), "a\nb\n");
        assert_eq!(
            strip_list_item_comment("x = int := 5 # inline"),
            "x = int := 5"
        );
        assert_eq!(
            split_frontmatter_line_comment("description: \"a # b\" # tail"),
            ("description: \"a # b\"", Some("# tail"))
        );
        assert_eq!(
            split_frontmatter_line_comment("description: don't break # tail"),
            ("description: don't break", Some("# tail"))
        );
        assert_eq!(to_snake_case("LinearRGB"), "linear_rgb");
        assert_eq!(to_rust_pascal_case("SRGBTransfer"), "SrgbTransfer");
        assert_eq!(to_screaming_snake_case("BlendMode"), "BLEND_MODE");
        assert_eq!(
            split_cross_template_ref("../shared/my-lib.Mode"),
            Some(("../shared/my-lib", "Mode"))
        );
        assert_eq!(
            split_cross_template_ref("3d_lut.SIZE"),
            Some(("3d_lut", "SIZE"))
        );
        assert_eq!(split_cross_template_ref("1.5"), None);
        assert_eq!(
            format_filtered_derive_suffix(
                &[
                    "PartialOrd",
                    "Ord",
                    "::core::cmp::Eq",
                    "serde::Serialize",
                    "serde::Serialize"
                ],
                &["Debug", "PartialEq", "Eq", "Ord"],
            ),
            ", PartialOrd, serde::Serialize"
        );
    }

    #[test]
    fn constraints_and_yaml_parsing() {
        let ir = parse_int_range("1..=64").unwrap();
        assert!(ir.contains(1) && ir.contains(64) && !ir.contains(0) && !ir.contains(65));
        assert_eq!(ir.enumerate_bounded(64).unwrap().len(), 64);
        assert!(parse_int_range("5..5").is_err());

        let fr = parse_float_range("-1.0..1.0").unwrap();
        assert!(
            fr.contains(-1.0) && fr.contains(0.5) && !fr.contains(1.0) && !fr.contains(f64::NAN)
        );

        let ie = parse_int_enum("-1, 8, 16").unwrap();
        assert_eq!(ie, vec![-1, 8, 16]);
        assert!(parse_int_enum("8, 16, 8").is_err());
        assert!(parse_i64_literal("+5").is_err());
        assert!(parse_i64_literal("0x-10").is_err());
        assert!(parse_i64_literal("0_x10").is_err());
        assert!(parse_f64_literal("+1.0").is_err());
        assert!(parse_f64_literal("1._5").is_err());
        assert!(parse_f64_literal("1e_5").is_err());
        assert_eq!(int_enum_variant_ident(-1), "Neg1");
        assert_eq!(int_enum_variant_ident(64), "V64");

        // YAML 1.2 plain-scalar apostrophes/quotes + UTF-8 escapes
        assert_eq!(
            split_frontmatter_line_comment("description: rock 'n roll # trailing"),
            ("description: rock 'n roll", Some("# trailing"))
        );
        assert_eq!(
            split_frontmatter_line_comment("description: foo \"bar # baz\" # real"),
            ("description: foo \"bar", Some("# baz\" # real"))
        );
        assert_eq!(
            split_frontmatter_line_comment("description: \"\\é # kept\" # trailing"),
            ("description: \"\\é # kept\"", Some("# trailing"))
        );
        assert_eq!(to_screaming_snake_case("max-items"), "MAX_ITEMS");
    }

    #[test]
    fn checked_const_expressions_and_reachability() {
        assert!(looks_like_const_expr("TILE-1"));
        assert!(!looks_like_const_expr("-1.5e-4"));

        let mut map = BTreeMap::new();
        map.insert("TOTAL".into(), ConstVal::Int(64));
        map.insert("DENOM".into(), ConstVal::Int(0));
        map.insert("common.TILE".into(), ConstVal::Int(16));
        map.insert("common.NORM".into(), ConstVal::Float(4.0));
        map.insert(
            "MODE".into(),
            ConstVal::Enum {
                type_name: Some("Mode".into()),
                variant: "Fast".into(),
                domain: vec!["Fast".into(), "Exact".into()],
            },
        );
        map.insert("3d_lut.SIZE".into(), ConstVal::Int(32));
        let mut env = MapEnv(map);
        assert_eq!(
            eval_const_expr("-3d_lut.SIZE", ConstType::Int, &mut env).unwrap(),
            ConstVal::Int(-32)
        );
        assert_eq!(
            eval_const_expr("TOTAL + 0.5", ConstType::Float, &mut env).unwrap(),
            ConstVal::Float(64.5)
        );
        assert!(eval_const_expr("4.0 % 2.0", ConstType::Float, &mut env).is_err());
        assert!(eval_const_expr("!1 == 2", ConstType::Bool, &mut env).is_err());
        assert!(eval_const_expr("true == false == false", ConstType::Bool, &mut env).is_err());
        assert_eq!(
            eval_const_expr("1 + TOTAL/common.TILE", ConstType::Int, &mut env).unwrap(),
            ConstVal::Int(5)
        );
        assert_eq!(
            eval_const_expr("TOTAL-common.TILE", ConstType::Int, &mut env).unwrap(),
            ConstVal::Int(48)
        );
        assert_eq!(
            eval_const_expr("1.0 / common.NORM + 0.25", ConstType::Float, &mut env).unwrap(),
            ConstVal::Float(0.5)
        );
        assert_eq!(
            eval_const_expr(
                "DENOM != 0 && TOTAL / DENOM > 2 || (MODE == Fast && 0x10 == common.TILE)",
                ConstType::Bool,
                &mut env,
            )
            .unwrap(),
            ConstVal::Bool(true)
        );
        assert!(eval_const_expr("9223372036854775807 + 1", ConstType::Int, &mut env).is_err());
        assert!(eval_const_expr("(-9223372036854775808) / -1", ConstType::Int, &mut env).is_err());
        assert!(eval_const_expr("16 / 0", ConstType::Int, &mut env).is_err());
        assert!(eval_const_expr("1.0 / 0.0", ConstType::Float, &mut env).is_err());
        assert!(eval_const_expr("1e300 * 1e300", ConstType::Float, &mut env).is_err());

        let mut stems = Vec::new();
        collect_expr_ref_stems(
            "TOTAL/common.TILE + sibling.N/2 - 16-other.K",
            &[".tmpl.md"],
            &mut stems,
        );
        assert_eq!(stems, vec!["common", "sibling", "other"]);
        assert_eq!(
            search_finite_product(&[2, 3], 64, |idx| idx[0] == 1 && idx[1] == 2),
            SatVerdict::Satisfiable
        );
        assert_eq!(
            search_finite_product(&[2, 3], 64, |idx| idx[0] == 5),
            SatVerdict::Unsatisfiable
        );
    }

    #[cfg(feature = "std")]
    #[test]
    fn file_stamp_detects_same_size_atomic_rename() {
        let dir =
            std::env::temp_dir().join(alloc::format!("tmpl_core_stamp_{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("a.tmpl.md");
        let tmp = dir.join("b.tmpl.md");
        std::fs::write(&target, "hello1").unwrap();
        let s1 = crate::stamp::FileStamp::capture(&target).unwrap();
        assert!(s1.is_fresh());
        std::fs::write(&tmp, "hello2").unwrap();
        std::fs::rename(&tmp, &target).unwrap();
        assert!(
            !s1.is_fresh(),
            "atomic rename with equal length must invalidate stamp"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
