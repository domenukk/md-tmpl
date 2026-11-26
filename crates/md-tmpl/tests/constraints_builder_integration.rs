//! Integration tests for zero-dependency typestate builders with frontmatter
//! defaults, closed-domain `#[repr(i64)]` integer enums, numeric range `bounds`,
//! `validate()` / `is_valid()`, `{% assert %}`, inline condition arithmetic,
//! and `TEST_MATRIX_LEN` / `render_test_point`.

use md_tmpl::{ErrorKind, template};

template!(
    r#"---
types:
  - Width = int enum(8, 16, 32)

consts:
  - BASE = int := 4
  - DOUBLE = int := BASE * 2

params:
  - title = str := "Default Title"
  - bits = Width := 16
  - dir = int enum(-1, 0, 1) := 0
  - count = int(1..=10) := DOUBLE
  - ratio = float(0.0..1.0) := 0.5
  - note = option(str)

test-defaults:
  - note = "ok"

test-matrix:
  - { bits = 8, count = 4 }
  - { bits = 32, count = 10, ratio = 0.25 }
---
> {% assert count * 2 >= DOUBLE : "count {{ count }} too small for {{ DOUBLE }}" %}
> {% assert has(note) : "note is required" %}

{{ title }}|{{ bits }}|{{ dir }}|{{ count }}|{{ ratio }}|{{ note }}"# => bounded_spec
);

#[test]
fn zero_dep_builder_honors_frontmatter_defaults() {
    // Only `note` has no non-None default; all other fields have frontmatter `:=` defaults.
    let params = bounded_spec::Params::builder()
        .note(Some("hello".to_string()))
        .build();
    assert_eq!(params.title, "Default Title");
    assert_eq!(params.bits, bounded_spec::Width::V16);
    assert_eq!(params.dir, bounded_spec::ParamsDir::V0);
    assert_eq!(params.count, 8);
    assert!((params.ratio - 0.5).abs() < f64::EPSILON);
    assert_eq!(params.note.as_deref(), Some("hello"));
    assert!(params.is_valid());
    assert!(params.validate().is_ok());

    let rendered = params.render().expect("valid params render cleanly");
    assert_eq!(rendered.trim(), "Default Title|16|0|8|0.5|hello");
}

#[test]
fn int_enum_repr_i64_methods_and_conversions() {
    assert_eq!(
        bounded_spec::Width::ALL,
        &[
            bounded_spec::Width::V8,
            bounded_spec::Width::V16,
            bounded_spec::Width::V32,
        ]
    );
    assert_eq!(bounded_spec::Width::VALUES, &[8, 16, 32]);
    assert_eq!(bounded_spec::Width::V16.get(), 16);
    assert_eq!(bounded_spec::Width::V16.as_str(), "16");
    assert_eq!(format!("{}", bounded_spec::Width::V32), "32");
    assert_eq!(i64::from(bounded_spec::Width::V8), 8);
    assert_eq!(
        bounded_spec::Width::try_from(32),
        Ok(bounded_spec::Width::V32)
    );
    assert!(bounded_spec::Width::try_from(24).is_err());
    assert_eq!(
        "16".parse::<bounded_spec::Width>(),
        Ok(bounded_spec::Width::V16)
    );
    assert!("99".parse::<bounded_spec::Width>().is_err());

    // Negative member naming: `-1` -> `Neg1`.
    assert_eq!(bounded_spec::ParamsDir::Neg1.get(), -1);
    assert_eq!(bounded_spec::ParamsDir::Neg1.as_str(), "-1");
    assert_eq!(
        bounded_spec::ParamsDir::try_from(-1),
        Ok(bounded_spec::ParamsDir::Neg1)
    );
}

#[cfg(feature = "serde")]
#[test]
fn int_enum_serde_uses_integer_wire_format() {
    let encoded = serde_yaml::to_string(&bounded_spec::Width::V32).expect("serialize int enum");
    assert_eq!(encoded.trim(), "32");
    let decoded: bounded_spec::Width =
        serde_yaml::from_str(&encoded).expect("deserialize valid int enum");
    assert_eq!(decoded, bounded_spec::Width::V32);
    assert!(serde_yaml::from_str::<bounded_spec::Width>("64").is_err());
}

#[test]
fn bounds_constants_and_struct_validation_catch_out_of_range() {
    assert_eq!(bounded_spec::bounds::COUNT_MIN, 1);
    assert_eq!(bounded_spec::bounds::COUNT_MAX, 10);
    assert!((bounded_spec::bounds::RATIO_MIN - 0.0).abs() < f64::EPSILON);
    assert!((bounded_spec::bounds::RATIO_MAX - 1.0).abs() < f64::EPSILON);

    let mut bad_count = bounded_spec::Params::builder()
        .note(Some("ok".to_string()))
        .build();
    bad_count.count = 11;
    assert!(!bad_count.is_valid());
    let err = bad_count.render().expect_err("count=11 must fail");
    assert_eq!(err.kind(), ErrorKind::TypeMismatch);

    let mut bad_ratio = bounded_spec::Params::builder()
        .note(Some("ok".to_string()))
        .build();
    bad_ratio.ratio = 1.0; // half-open 0.0..1.0 rejects 1.0
    assert!(!bad_ratio.is_valid());
    let err = bad_ratio.render().expect_err("ratio=1.0 must fail");
    assert_eq!(err.kind(), ErrorKind::TypeMismatch);

    let mut nan_ratio = bounded_spec::Params::builder()
        .note(Some("ok".to_string()))
        .build();
    nan_ratio.ratio = f64::NAN;
    assert!(!nan_ratio.is_valid());
    assert!(nan_ratio.validate().is_err());
}

#[test]
fn assert_failure_and_test_matrix_apis() {
    let failing = bounded_spec::Params::builder()
        .count(1)
        .note(Some("ok".to_string()))
        .build();
    let err = failing.render().expect_err("count*2 < 8 must fail assert");
    assert_eq!(err.kind(), ErrorKind::AssertionFailed);
    let msg = err.to_string();
    assert!(msg.contains("count 1 too small for 8"), "got: {msg}");

    assert_eq!(bounded_spec::TEST_MATRIX_LEN, 2);
    let p0 = bounded_spec::render_test_point(0).expect("matrix point 0 renders");
    assert_eq!(p0.trim(), "Default Title|8|0|4|0.5|ok");
    let p1 = bounded_spec::render_test_point(1).expect("matrix point 1 renders");
    assert_eq!(p1.trim(), "Default Title|32|0|10|0.25|ok");
    assert!(bounded_spec::render_test_point(2).is_err());
}

template!(
    r"---
params:
  - num = int
  - denom = int
---
> {% if num / denom > 0 %}pos{% else %}nonpos{% /if %}" => div_tmpl
);

#[test]
fn native_codegen_condition_arithmetic_div_zero_returns_typed_error() {
    let ok = div_tmpl::Params::builder()
        .num(10)
        .denom(2)
        .build()
        .render()
        .expect("10/2 renders");
    assert_eq!(ok, "pos");

    let err = div_tmpl::Params::builder()
        .num(10)
        .denom(0)
        .build()
        .render()
        .expect_err("div by zero must return ArithmeticError");
    assert_eq!(err.kind(), ErrorKind::ArithmeticError);
}

#[deny(missing_docs, clippy::all, clippy::pedantic)]
mod strict_lint_codegen {
    //! Verifies generated modules pass strict `missing_docs` and `clippy::pedantic`
    //! lints, handle kebab-case `bounds::*`, validate nested enum variant ranges,
    //! and avoid builder `.build()` collisions when a param is named `build`.

    use md_tmpl::template;

    template!(
        r#"---
params:
  - max-items = int(1..=10) := 5
  - build = str := "v1"
  - status = enum(Ok(code = int(200..=299)), Fail)
  - opt_n = option(int(1..=5))
---
{{ max-items }}|{{ build }}|{% match status %}{% case Ok %}ok:{{ status.code }}{% case Fail %}fail{% /match %}{% if has(opt_n) %}|{{ opt_n }}{% /if %}"# => strict_mod
    );
}

#[test]
fn strict_codegen_kebab_bounds_build_collision_and_enum_range_validation() {
    use strict_lint_codegen::strict_mod;

    assert_eq!(strict_mod::bounds::MAX_ITEMS_MIN, 1);
    assert_eq!(strict_mod::bounds::MAX_ITEMS_MAX, 10);

    // Parameter named `build` exposes setter `set_build` without shadowing `.build()`.
    let ok_params = strict_mod::Params::builder()
        .set_build("v2")
        .status(strict_mod::ParamsStatus::Ok { code: 204 })
        .opt_n(Some(3))
        .build();
    assert!(ok_params.is_valid());
    let rendered = ok_params.render().expect("valid strict params render");
    assert_eq!(rendered, "5|v2|ok:204|3");

    // Nested enum variant range violation is caught by `validate()` and `render()`.
    let bad_enum = strict_mod::Params::builder()
        .status(strict_mod::ParamsStatus::Ok { code: 500 })
        .opt_n(None)
        .build();
    assert!(!bad_enum.is_valid());
    let err = bad_enum
        .render()
        .expect_err("code=500 must fail range check");
    assert_eq!(err.kind(), ErrorKind::TypeMismatch);

    // Option inner range violation is caught too.
    let bad_opt = strict_mod::Params::builder()
        .status(strict_mod::ParamsStatus::Fail)
        .opt_n(Some(99))
        .build();
    assert!(!bad_opt.is_valid());
    assert_eq!(
        bad_opt.validate().expect_err("opt_n=99 must fail").kind(),
        ErrorKind::TypeMismatch
    );
}
