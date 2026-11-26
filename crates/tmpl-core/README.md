# tmpl-core

Zero-dependency `#![no_std]` + `alloc` foundation crate shared by `md-tmpl` and `wgsl-tmpl`.

Provides the target-agnostic building blocks common to both template engines without pulling
prompt-sanitization, filter, FFI, shader-lexing, or GPU-reflection dependencies into either:

- `hash` — deterministic 64-bit and 128-bit streaming FNV-1a content hashers.
- `suggest` — bounded optimal-string-alignment Damerau-Levenshtein `"did you mean"` matching.
- `yaml` — quote-aware YAML 1.2 frontmatter comment stripping, scalar unquoting, and CRLF normalization.
- `ident` — identifier validation, case conversion (`snake_case`, `SCREAMING_SNAKE_CASE`, Rust `UpperCamelCase`), cross-template `stem.Item` splitting, Rust keyword escaping, and built-in derive deduplication.
- `constraint` — numeric range bounds (`lo..hi`, `lo..=hi`) and closed-domain integer enum helpers.
- `expr` — checked compile-time arithmetic, comparison, and short-circuiting boolean expression evaluation plus cross-template stem extraction.
- `reachability` — bounded finite-domain satisfiability solver for dead-branch detection.
- `stamp` (`std` feature) — canonicalized `(mtime, len[, dev, ino])` file and directory stamp checks for hot-reload caches.

## License

Licensed under either of [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](https://opensource.org/licenses/MIT) at your option.
