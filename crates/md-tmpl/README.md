# md-tmpl

Typed prompt templates for LLMs.

```rust
use md_tmpl::include_template;

// Parses and validates the template at build time, generates typed structs + enums.
include_template!("prompts/task_report.tmpl.md");

// Generated types:
//   task_report::Params                  — typed struct
//   task_report::Priority                — enum(Critical, High, Medium, Low)
//   task_report::ParamsPriority          — pub type alias for task_report::Priority
//   task_report::ParamsTasksItem         — struct { name, urgency }
//   task_report::ParamsTasksItemUrgency  — enum(Critical, High, Medium, Low)

let params = task_report::Params::builder()
    .title("Deploy v2.0")
    .priority(task_report::Priority::Critical)
    .tasks([
        task_report::ParamsTasksItem::builder()
            .name("run migrations")
            .urgency(task_report::ParamsTasksItemUrgency::High)
            .build(),
        task_report::ParamsTasksItem::builder()
            .name("update load balancer")
            .urgency(task_report::ParamsTasksItemUrgency::Medium)
            .build(),
    ])
    .build();

let output = params.render().unwrap();
assert!(output.contains("# Task Report: Deploy v2.0"));
assert!(output.contains("Priority: Critical"));
assert!(output.contains("run migrations (High)"));
```

The template behind it — a plain `.tmpl.md` markdown file:

```markdown
---
name: task_report
description: A task report template with types
types:
  - Priority = enum(Critical, High, Medium, Low)

params:
  - title = str
  - priority = Priority
  - tasks = list(name = str, urgency = Priority)
---

# Task Report: {{ title }}

Priority: {{ kind(priority) }}

> {% for task in tasks %}

- {{ task.name }} ({{ kind(task.urgency) }})

> {% /for %}
```

## Installation

Available on crates.io: <https://crates.io/crates/md-tmpl> (plus <https://crates.io/crates/tmpl-core>, <https://crates.io/crates/md-tmpl-core>, and <https://crates.io/crates/md-tmpl-macros>)

```bash
cargo add md-tmpl
# macros are included by default — no extra dependency needed!
# (md-tmpl re-exports include_template! and template! macros)
```

**MSRV:** 1.85 (Rust 2024 edition) · **`no_std`** compatible (disable default `std` feature)

## Template Syntax & Features

| Feature                        | Syntax / Example                                                                                                                                                                                                                                                           |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Typed parameters**           | `str` (untrusted by default), `trusted str`, `int`, `int(lo..=hi)`, `int enum(...)`, `float`, `float(lo..=hi)`, `bool`, `list(…)`, `struct(…)`, `enum(…)`, `option(…)`, `tmpl(…)`                                                                                          |
| **Compile-time verification**  | Checked const & condition arithmetic, `{% assert COND : "msg" %}` with `has()` narrowing, frontmatter `test-defaults:` / `test-matrix:`, and finite-domain unreachable-branch checking                                                                                     |
| **Prompt-injection hardening** | `str` values are sanitized wherever they are emitted (control tokens, invisible characters, enclosing-tag breakouts); trust follows the value through includes; `trusted str` and `unsafe_trust(…)` opt out explicitly; `sanitize` / `quarantine` filters                  |
| **Type aliases**               | `types:` block defines reusable named types (`Priority = enum(High, Low)`)                                                                                                                                                                                                 |
| **Cross-template imports**     | `imports:` pulls types via dotted paths (`stem.TypeName`)                                                                                                                                                                                                                  |
| **Constants**                  | `consts:` block for file-scoped immutable values                                                                                                                                                                                                                           |
| **Environment variables**      | `env:` block for compile-time injection from the build environment                                                                                                                                                                                                         |
| **String interpolation**       | `{{ expr }}` inside all quoted strings — conditions, includes, panic messages                                                                                                                                                                                              |
| **For loops & else**           | `> {% for task in tasks %} … > {% else %} empty > {% /for %}`                                                                                                                                                                                                              |
| **Conditionals**               | `> {% if count > 0 %} … > {% elif active %} … > {% else %} … > {% /if %}`                                                                                                                                                                                                  |
| **Enum dispatch**              | `> {% match status %} > {% case Approved %} … > {% case Rejected %} … > {% /match %}`                                                                                                                                                                                      |
| **Includes as links**          | `> {% include [widget](widget.tmpl.md) with title = "Hello" %}`                                                                                                                                                                                                            |
| **Inline templates**           | `> {% tmpl header %} … > {% /tmpl %}` (call with `{% include header %}`)                                                                                                                                                                                                   |
| **Built-in functions**         | `idx(b)`, `len(x)`, `kind(x)`, `kinds(Type)`, `has(x)`, `unsafe_trust(x)`                                                                                                                                                                                                  |
| **Filters**                    | `upper`, `lower`, `trim`, `fixed(N)`, `join(sep)`, `limit(N)`, `truncate(N, [marker])`, `add(N)`, `sub(N)`, `escape_xml` (`xml`), `escape_json`, `json([N])`, `sanitize([tag], [notice])`, `sanitize_tokens([tags])`, `quarantine([tag])`, `fence([lang])`, `unsafe_trust` |

## Build-Time Typed Structs

### `include_template!`

Reads a `.tmpl.md` file at build time, validates it, and generates a typed
module:

```rust
use md_tmpl::include_template;

// Generates: pub mod simple_greeting { pub struct Params { pub name: String } }
include_template!("prompts/simple_greeting.tmpl.md");

let output = simple_greeting::Params { name: "world".into() }.render().unwrap();
assert_eq!(output, "\nHello world!\n");
```

### `template!`

Inline template strings — same validation, no file needed:

```rust
md_tmpl::template!(r#"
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

## Built-in Typestate Builder & Constraints

Every generated param struct ships with a built-in, zero-dependency
compile-time typestate builder (no external builder crate required, and
`.build()` cannot panic). Frontmatter `:=` defaults make those setters
optional on the builder:

```rust
# md_tmpl::include_template!("prompts/greeting.tmpl.md");
let params = greeting::Params::builder()
    .name("Alice")       // accepts &str or String (Into<String>)
    .count(42)
    .build();            // `items` defaults to vec![]

let output = params.render().unwrap();
```

| Field type                              | Builder behaviour                                                               |
| --------------------------------------- | ------------------------------------------------------------------------------- |
| Any field with frontmatter `:=` default | Optional — omit the setter to use the frontmatter default                       |
| `String`                                | Accepts `&str`, `String`, or anything `Into<String>`                            |
| `Vec<…>`                                | Optional — defaults to an empty `Vec`, accepts `IntoIterator`                   |
| `Option<T>`                             | Optional — defaults to `None`                                                   |
| `int(lo..=hi)` / `float(lo..=hi)`       | Emits `bounds::*_MIN` / `*_MAX` / `*_MAX_INCLUSIVE` + `validate()`/`is_valid()` |
| `int enum(8, 16, 32)`                   | Generates a `#[repr(i64)]` enum (`V8`, `V16`, `V32`, `ALL`, `VALUES`, `get()`)  |
| Scalars (`i64`, `f64`, `bool`)          | Required unless a frontmatter `:=` default is declared                          |

Sub-structs generate the same typestate builder:

```rust
# md_tmpl::include_template!("prompts/greeting.tmpl.md");
let item = greeting::ParamsItemsItem::builder()
    .label("write docs")
    .build();

let params = greeting::Params::builder()
    .name("Alice")
    .count(1)
    .items(vec![item])
    .build();
```

Bounded numeric parameters, closed integer enums, `{% assert %}`, and
`test-matrix:` work directly with the generated module:

```rust
md_tmpl::template!(r#"---
types:
  - Width = int enum(8, 16, 32)

params:
  - bits = Width := 16
  - count = int(1..=10) := 4

test-matrix:
  - { bits = 8, count = 2 }
  - { bits = 32, count = 10 }
---
> {% assert bits * count >= 16 : "total too small" %}

{{ bits }}x{{ count }}"# => bounded);

assert_eq!(bounded::bounds::COUNT_MIN, 1);
assert_eq!(bounded::bounds::COUNT_MAX, 10);
assert_eq!(bounded::TEST_MATRIX_LEN, 2);
assert_eq!(bounded::render_test_point(0).unwrap().trim(), "8x2");

let p = bounded::Params::builder().build();
assert!(p.is_valid());
assert_eq!(p.render().unwrap().trim(), "16x4");
```

## serde Integration

Render directly from any `Serialize` struct:

```bash
cargo add md-tmpl --features serde
```

```rust
use md_tmpl::Template;
use serde::Serialize;

#[derive(Serialize)]
struct ReviewParams {
    file_path: String,
    severity: String,
    findings: Vec<Finding>,
}

#[derive(Serialize)]
struct Finding { line: i64, message: String }

let tmpl = Template::from_source("\
---
params:
  - file_path = str
  - severity = str
  - findings = list(line = int, message = str)
---

# Code Review: {{ file_path }}

Severity: {{ severity }}

> {% for finding in findings %}

- Line {{ finding.line }}: {{ finding.message }}

> {% /for %}"
).unwrap();

let output = tmpl.render(&ReviewParams {
    file_path: "main.rs".into(),
    severity: "high".into(),
    findings: vec![
        Finding { line: 42, message: "unused variable".into() },
    ],
}).unwrap();
```

## Binary Deserialization (CBOR & `FlexBuffers`)

Build a `Context` straight from a binary buffer — useful for language bindings
and zero-copy pipelines. Each format lives behind its own feature, so you only
compile the codecs you actually use (both are enabled by default):

- `cbor` — `Context::from_cbor` (works in `no_std`, via `ciborium`)
- `flexbuffers` — `Context::from_flexbuffers` and `Value::from_flexbuffers`
  (requires `std`)

Opt out of the defaults to trim dependencies down to exactly what you need:

```bash
# serde + CBOR only, no FlexBuffers (and its transitive deps)
cargo add md-tmpl --no-default-features --features std,serde,cbor
```

## Runtime API

For dynamic or scripting use cases, parse templates at runtime.

### `ctx!` Macro

Context construction with nested structs and lists:

```rust
use md_tmpl::{ctx, Template};

let tmpl = Template::from_source("
---
params:
  - tasks = list(title = str, priority = str)
---

> {% for task in tasks %}

- **{{ task.title }}** ({{ task.priority }})

> {% /for %}"
).unwrap();

let output = tmpl.render_ctx(&ctx! {
    tasks: [
        { title: "Write documentation", priority: "High" },
        { title: "Add unit tests",      priority: "Medium" },
    ]
}).unwrap();

assert_eq!(output, "- **Write documentation** (High)\n- **Add unit tests** (Medium)\n");
```

### Runtime Loading

```rust
use md_tmpl::load_template;

let tmpl = load_template(std::path::Path::new("prompts"), "simple_greeting").unwrap();

let mut ctx = md_tmpl::Context::new();
ctx.set("name", "world");
let output = tmpl.render_ctx(&ctx).unwrap();
assert!(output.contains("Hello world!"));
```

### Environment Variables

Inject values at compile time from the build environment:

```rust
use md_tmpl::{ctx, Template, CompileOptions, Value};

let (tmpl, _fm) = Template::compile("\
---
params:
  - name = str

env:
  - MODEL = str
  - MAX_TOKENS = int := 4096
---
Hello {{ name }}! Using {{ MODEL }} (max {{ MAX_TOKENS }} tokens).",
    CompileOptions::default().env(&[("MODEL", Value::Str("gemini-2.0-flash".into()))]),
).unwrap();

let output = tmpl.render_ctx(&ctx! { name: "Alice" }).unwrap();
assert!(output.contains("gemini-2.0-flash"));
assert!(output.contains("4096")); // default used
```

## Hot-Reload

Load templates from disk at runtime while keeping type safety —
iterate on prompt wording without recompiling:

```rust
# md_tmpl::include_template!("prompts/greeting.tmpl.md");
let tmpl = md_tmpl::Template::from_file(
    std::path::Path::new("prompts/greeting.tmpl.md")
).unwrap();
greeting::Params::validate_template(&tmpl).unwrap();

let output = greeting::Params {
    name: "Bob".into(),
    count: 1,
    items: vec![],
}.render_reloaded(&tmpl).unwrap();
```

## Caching

`TemplateCache` combines `tmpl_core::stamp::FileStamp` (`mtime`, `len`, `dev`,
`ino`) freshness checks with content hashing — unchanged files return cached
compilations without re-reading disk, while atomic renames and edits invalidate
immediately. `render_ctx_cached()` extends this to included templates:

```rust
use md_tmpl::TemplateCache;

let dir = tempfile::tempdir().unwrap();
let path = dir.path().join("greeting.tmpl.md");
std::fs::write(&path, "\
---
params:
  - name = str
---
Hello {{ name }}!"
).unwrap();

let cache = TemplateCache::new();
let tmpl = cache.load(&path).unwrap();

let mut ctx = md_tmpl::Context::new();
ctx.set("name", "world");
let output = tmpl.render_ctx_cached(&ctx, &cache).unwrap();
assert_eq!(output, "Hello world!");
```

## Defaults & Extra Params

### `render_allowing_extra()`

Extra context keys not declared in frontmatter are silently ignored:

```rust
use md_tmpl::{ctx, Template};

let tmpl = Template::from_source("\
---
params:
  - name = str
---
Hello {{ name }}!"
).unwrap();
let ctx = ctx! { name: "world", extra_key: "ignored" };
assert_eq!(tmpl.render_ctx_allowing_extra(&ctx).unwrap(), "Hello world!");
```

### `defaults_context()`

Returns a `Context` pre-filled with default values:

```rust
use md_tmpl::Template;

let tmpl = Template::from_source("\
---
params:
  - name = str
  - count = int := 5
---
{{ name }} ({{ count }})"
).unwrap();
let mut ctx = tmpl.defaults_context();
ctx.set("name", "Alice"); // count already has default 5
assert_eq!(tmpl.render_ctx(&ctx).unwrap(), "Alice (5)");
```

## Performance

### vs Competitors

Criterion benchmarks comparing pre-parsed render time as well as full end-to-end (serde struct serialization + context validation + render) time.
([source](../../benchmarks/benches/comparison/main.rs))

#### Render Only (Pre-built Context / Typed Params)

| Scenario        | md-tmpl (macro) | md-tmpl |     Tera | `MiniJinja` | Handlebars |
| --------------- | --------------: | ------: | -------: | ----------: | ---------: |
| **simple**      |    **21 ns** 🏆 |  178 ns |   244 ns |      621 ns |     717 ns |
| **loop**        |    **35 ns** 🏆 |  476 ns |   640 ns |     1.80 µs |    3.12 µs |
| **conditional** |    **21 ns** 🏆 |  223 ns |   377 ns |      673 ns |    1.23 µs |
| **hero**        |   **178 ns** 🏆 | 1.83 µs |  2.69 µs |     7.82 µs |   23.63 µs |
| **mega**        |   **769 ns** 🏆 | 7.45 µs | 10.96 µs |    29.91 µs |   87.36 µs |

#### End-to-End (`_e2e`: Struct → Context → Render → String)

| Scenario (E2E) | md-tmpl (macro) |  md-tmpl |     Tera | `MiniJinja` | Handlebars |
| -------------- | --------------: | -------: | -------: | ----------: | ---------: |
| **hero (e2e)** |   **559 ns** 🏆 |  5.48 µs |  6.14 µs |     7.77 µs |   29.46 µs |
| **mega (e2e)** |  **4.48 µs** 🏆 | 25.06 µs | 26.83 µs |    35.12 µs |  129.75 µs |

- **md-tmpl (macro)** (`include_template!` / `template!`) compiles the template body directly into native Rust statements on the generated `Params` struct — zero `Context` construction, zero `HashMap` lookups, and zero runtime AST interpretation. In the `_e2e` table, `md-tmpl (macro)` also includes constructing `Params` (`String` and `Vec` allocations) from the domain model inside the hot loop.
- **md-tmpl** uses `Template::render_ctx` in the pre-built `Context` table and `Template::render(&struct)` in the `_e2e` table, performing full runtime frontmatter schema validation on every call.

```bash
just bench-rust          # run Criterion benchmarks
just bench-update-rust   # run + update this table
```

## Full Reference

See **[SPEC.md](../../SPEC.md)** for the complete syntax — control-flow
tags, filters, built-in functions, whitespace control, and error
diagnostics.

## License

Apache-2.0 OR MIT
