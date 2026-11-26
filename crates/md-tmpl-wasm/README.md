# md-tmpl-wasm

WebAssembly bindings for the
[md-tmpl](https://github.com/domenukk/md-tmpl) engine.
Wraps the full Rust engine via `wasm-bindgen` for use in Node.js and
browser environments.

Implements the same `ITemplate` interface as the pure-TypeScript
`md-tmpl` package — swap backends without changing application
code.

## Building

```bash
wasm-pack build --target nodejs --out-dir pkg

# For browser:
wasm-pack build --target web --out-dir pkg
```

## Quick Start

```ts
import { Template } from "./pkg/md_tmpl_wasm";

const tmpl = Template.fromSource(`---
params:
  - name = str
  - role = str
---
You are {{ role }}. Hello {{ name }}!`);

console.log(tmpl.render({ name: "Alice", role: "an AI assistant" }));
// → "You are an AI assistant. Hello Alice!"
```

By default, `str` parameters are sanitized against control tokens, invisible characters, and XML/heading breakouts. Declare `trusted str` in frontmatter or apply `{{ expr | unsafe_trust }}` / `{{ unsafe_trust(expr) }}` at an interpolation site to emit trusted strings verbatim.

## Environment Variables

Inject values at compile time from the build environment using `env:`
declarations. Env vars are resolved once when the template is compiled and
behave like constants at render time.

```ts
import { Template } from "./pkg/md_tmpl_wasm";

const tmpl = Template.fromSourceWithEnv(
  `---
params:
  - name = str
env:
  - MODEL = str
  - MAX_TOKENS = int := 4096
---
Hello {{ name }}! Using {{ MODEL }} (max {{ MAX_TOKENS }} tokens).`,
  { MODEL: "gemini-2.0-flash" },
);

console.log(tmpl.render({ name: "Alice" }));
// → "Hello Alice! Using gemini-2.0-flash (max 4096 tokens)."
```

## API

### Constructors

```ts
Template.fromSource(source: string): Template
Template.fromSourceWithBaseDir(source: string, baseDir: string): Template
Template.fromSourceWithEnv(source: string, env: Record<string, unknown>): Template
Template.fromSourceWithOptions(source: string, options?: CompileOptions): Template
```

### Rendering

```ts
tmpl.render(params: object): string              // type-validated
tmpl.renderEmpty(): string                        // render with defaults only (no params)
tmpl.renderAllowingExtra(params: object): string  // allow undeclared extra params
tmpl.renderJson(jsonStr: string): string          // avoids per-field WASM crossings
tmpl.renderAllowingExtraJson(jsonStr: string): string
tmpl.renderFlexbuffers(buffer: Uint8Array): string        // zero-copy binary
tmpl.renderAllowingExtraFlexbuffers(buffer: Uint8Array): string
```

### Metadata

```ts
tmpl.name(): string | undefined
tmpl.description(): string | undefined
tmpl.body(): string
tmpl.defaults(): object
tmpl.consts(): object
tmpl.importedConsts(): object
tmpl.declarations(): [string, string][]
tmpl.sourceHash(): number
tmpl.testMatrixLen(): number
tmpl.renderTestPoint(index: number): string
tmpl.validateDeclarationsAgainst(expected: [string, string][]): void
tmpl.validateAgainstTemplate(expected: Template): void
```

### Host Sanitization Primitives

Standalone sanitization, escaping, quarantine, and truncation functions are exported alongside `Template`:

```ts
hasInvisibleChars(s: string): boolean
stripInvisibleString(s: string): string
escapeXmlString(s: string): string
escapeJsonString(s: string): string
sanitizeTokensString(s: string): string
sanitizeRoleTokensString(s: string): string
sanitizeString(s: string, tagSpec?: string): string
sanitizeBlockString(s: string, tagSpec?: string, customNotice?: string): string
quarantineUntrustedString(s: string, tagSpec?: string): string
truncateMiddleString(s: string, limit: number, marker?: string): string
truncateMiddleList(items: unknown[], limit: number, marker?: string): unknown[]
```

See **[SPEC.md](../../SPEC.md#host-sanitization-primitives)** for the full host primitive reference.

### Errors

Every thrown value is an `Error` typed as `MdTmplError` (exported type) with a
stable `kind` (also used as `name`) and the typed payload of that kind — the
same property names as the pure-TypeScript engine's error classes:

```ts
import { Template, isMdTmplError } from "./pkg/md_tmpl_wasm";

try {
  Template.fromSource(src);
} catch (err) {
  if (isMdTmplError(err) && err.kind === "syntax") {
    console.error(`line ${err.line}: ${err.snippet}`); // file-absolute line
  }
}
```

| `kind`                 | Payload properties              |
| ---------------------- | ------------------------------- |
| `syntax`               | `line`, `snippet`               |
| `undefined_variable`   | `variable`                      |
| `missing_params`       | `missing`                       |
| `extra_params`         | `extra`                         |
| `type_mismatch`        | `path`, `expected`, `actual`    |
| `unknown_filter`       | `filter`                        |
| `include_not_found`    | `include`                       |
| `declarations_mutated` | `details`                       |
| `panic`                | `message`                       |
| `assertion_failed`     | `condition`, `assertionMessage` |
| `arithmetic_error`     | `details`                       |

## Serialization Tiers

| Method                | Input        | Overhead                         |
| --------------------- | ------------ | -------------------------------- |
| `render()`            | JS object    | serde-wasm-bindgen per field     |
| `renderJson()`        | JSON string  | One string copy, JSON parse      |
| `renderFlexbuffers()` | `Uint8Array` | Zero-copy binary deserialization |

For small templates, `render()` is simplest. For high-throughput
scenarios, `renderFlexbuffers()` eliminates serialization overhead.

## ITemplate Compatibility

```ts
import type { ITemplate } from "md-tmpl";

function renderGreeting(tmpl: ITemplate, name: string): string {
  return tmpl.render({ name });
}

import { Template as WasmTemplate } from "md-tmpl-wasm";
import { Template as TsTemplate } from "md-tmpl";

renderGreeting(WasmTemplate.fromSource(src), "Alice");
renderGreeting(TsTemplate.fromSource(src), "Alice");
```

## Performance

### WASM vs Pure-TypeScript

([source](benchmarks/bench.ts))

| Scenario                                | WASM (Rust) |      TypeScript |  speedup |
| --------------------------------------- | ----------: | --------------: | -------: |
| parse simple                            |     8.62 µs |  **3.32 µs** 🏆 |  2.6× TS |
| render simple (1 param)                 |     2.37 µs |    **69 ns** 🏆 | 34.5× TS |
| render list/for (20 items)              |    43.99 µs |  **2.60 µs** 🏆 | 16.9× TS |
| render complex (nested+list+filter)     |    11.95 µs |  **1.25 µs** 🏆 |  9.6× TS |
| render hero (nested + fixed)            |    33.97 µs |  **3.10 µs** 🏆 | 10.9× TS |
| render mega (3 teams, 15 members)       |   107.17 µs | **12.04 µs** 🏆 |  8.9× TS |
| declarations()                          |       26 ns |     **8 ns** 🏆 |  3.2× TS |
| renderJson complex (nested+list+filter) |     6.07 µs |  **1.23 µs** 🏆 |  4.9× TS |
| renderJson mega (3 teams, 15 members)   |    57.48 µs | **11.98 µs** 🏆 |  4.8× TS |

Pure-TS is faster across rendering and metadata access due to JS↔WASM
boundary overhead (even when WASM uses pre-serialized `renderJson`). Use WASM
when you need exact Rust-engine binary codecs (e.g. `renderFlexbuffers`).

## Full Reference

See **[SPEC.md](../../SPEC.md)** for the complete syntax reference.

## License

Apache-2.0 OR MIT
