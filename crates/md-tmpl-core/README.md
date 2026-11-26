# md-tmpl-core

Core runtime template engine for [md-tmpl](https://github.com/domenukk/md-tmpl) — frontmatter parsing, static type/reachability/sanitization analysis, pre-compiled segment rendering, hot-reload caching (`TemplateCache`), and binary context deserialization (`cbor`, `flexbuffers`).

Built on the zero-dependency `#![no_std]` foundation crate [tmpl-core](https://crates.io/crates/tmpl-core).

> **Tip:** Most Rust applications should depend on [`md-tmpl`](https://crates.io/crates/md-tmpl), which re-exports `md-tmpl-core` alongside the compile-time `include_template!` and `template!` proc macros. Depend on `md-tmpl-core` directly when you only need the runtime engine (including `#![no_std]` + `alloc` targets).

## Features

- `std` (default) — filesystem loading, includes, imports, and `TemplateCache` hot-reload.
- `serde` (default) — render directly from any `serde::Serialize` struct or deserialize `Value`.
- `cbor` (default) — `Context::from_cbor` (`no_std`-compatible via `ciborium`).
- `flexbuffers` (default) — `Context::from_flexbuffers` (requires `std`).

## License

Licensed under either of [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](https://opensource.org/licenses/MIT) at your option.
