# md-tmpl-macros

Build-time macros for [md-tmpl](https://github.com/domenukk/md-tmpl).

## Installation

Available on crates.io: <https://crates.io/crates/md-tmpl-macros> (and <https://crates.io/crates/md-tmpl>)

```bash
cargo add md-tmpl
```

> **Tip:** `md-tmpl` re-exports `include_template!` and `template!` from this
> crate, so most users only need `md-tmpl`. Add `md-tmpl-macros` directly only
> if you need the proc macros without the runtime engine.

## Macros

### `include_template!`

Reads, parses, and validates a `.tmpl.md` file at build time. Emits a
module with the pre-parsed template, typed parameter struct, sub-structs,
constants, and type aliases.

```rust
extern crate md_tmpl_core as md_tmpl;
use md_tmpl_macros::include_template;

include_template!("prompts/simple_greeting.tmpl.md");

let output = simple_greeting::Params { name: "World".into() }
    .render()
    .unwrap();
assert_eq!(output, "\nHello World!\n");
```

Override the module name:

```rust
extern crate md_tmpl_core as md_tmpl;
use md_tmpl_macros::include_template;

include_template!("prompts/simple_greeting.tmpl.md" => my_greet);

let output = my_greet::Params { name: "Alice".into() }
    .render()
    .unwrap();
assert_eq!(output, "\nHello Alice!\n");
```

#### Generated module contents

- **`pub fn template() -> &'static Template`** — pre-parsed template singleton.
- **`pub struct Params { ... }`** — typed parameter struct with:
  - `builder()` — zero-dependency compile-time typestate builder honoring frontmatter `:=` defaults.
  - `validate()` / `is_valid()` — check declared numeric range and finiteness constraints (also enforced automatically in `render()`).
  - `render()` — render using the embedded template.
  - `render_reloaded(tmpl)` — render with an externally-loaded template (hot-reload).
  - `validate_template(tmpl)` — check template compatibility.
  - `to_context()` — convert to a `Context`.
- **`pub mod bounds`** — `*_MIN`, `*_MAX`, `*_MAX_INCLUSIVE` constants for bounded numeric parameters.
- **`TEST_MATRIX_LEN` & `render_test_point(index)`** — compile-time verified `test-defaults:` / `test-matrix:` helpers.
- Sub-structs for compound types (e.g. `ParamsItemsItem`).
- Constants from the `consts:` block.
- Type aliases, `#[repr(i64)]` closed integer enums (`int enum(...)`), and tagged enums from the `types:` block.

### `template!`

Like `include_template!`, but for inline template strings. The
`=> module_name` is required.

```rust
extern crate md_tmpl_core as md_tmpl;
md_tmpl_macros::template!(r#"
---
params:
  - name = str
---
Hello {{ name }}!
"# => greeting);

let output = greeting::Params { name: "World".into() }
    .render()
    .unwrap();
assert_eq!(output, "Hello World!\n");
```

## Hot-Reload with Type Safety

Combine build-time types with runtime loading — iterate on prompt
wording without recompiling, while keeping your type guarantees:

```rust
extern crate md_tmpl_core as md_tmpl;
use md_tmpl::Template;

md_tmpl_macros::include_template!("prompts/greeting.tmpl.md");

// Load from disk at runtime:
let tmpl = Template::from_file(std::path::Path::new("prompts/greeting.tmpl.md")).unwrap();

// Validate the reloaded file hasn't diverged:
greeting::Params::validate_template(&tmpl).unwrap();

// Render with the disk-loaded template:
let output = greeting::Params {
    name: "Bob".to_string(),
    count: 1,
    items: vec![],
}.render_reloaded(&tmpl).unwrap();
```

## Type Mapping

| Frontmatter Type                   | Rust Type                                            |
| :--------------------------------- | :--------------------------------------------------- |
| `str`                              | `String` (sanitized by default)                      |
| `trusted str`                      | `String` (emitted verbatim)                          |
| `int`                              | `i64`                                                |
| `int(lo..=hi)` / `int(lo..hi)`     | `i64` (range-checked + `bounds::*` constants)        |
| `int enum(8, 16, ...)`             | `#[repr(i64)]` generated enum (`V8`, `V16`, `Neg1`)  |
| `float`                            | `f64`                                                |
| `float(lo..=hi)` / `float(lo..hi)` | `f64` (finite & range-checked + `bounds::*`)         |
| `bool`                             | `bool`                                               |
| `list(field = type, ...)`          | `Vec<Params{Field}Item>` (auto-generated sub-struct) |
| `list(type)`                       | `Vec<RustType>` (e.g. `Vec<String>`)                 |
| `struct(field = type, ...)`        | `Params{Field}` (auto-generated sub-struct)          |
| `enum(Variant, ...)`               | `Params{Field}` (auto-generated enum)                |
| `option(T)`                        | `Option<RustType>`                                   |
| `tmpl(field = type, ...)`          | `Params{Field}` (template callable)                  |
| `tmpl()`                           | `Params{Field}` (template callable without args)     |

## License

Apache-2.0 OR MIT
