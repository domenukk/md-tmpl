import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  AssertionFailedError,
  Template,
  TemplateArithmeticError,
  TemplateError,
  TemplateSyntaxError,
  TypeMismatchError,
} from "../index.js";

describe("Constraints, Assert, Arithmetic & Test Matrix (TypeScript)", () => {
  it("throws TemplateAssertionError with condition and assertionMessage", () => {
    const tmpl = Template.fromSource(`---
params:
  - x = int(1..=10)
  - denom = int

test-defaults:
  - denom = 2

test-matrix:
  - { x = 4 }
  - { x = 8, denom = 4 }
---
> {% assert x / denom >= 2 : "ratio too small for {{ x }}/{{ denom }}" %}

{{ x }}:{{ denom }}`);

    assert.equal(tmpl.testMatrixLen(), 2);
    assert.equal(tmpl.renderTestPoint(0), "4:2");
    assert.equal(tmpl.renderTestPoint(1), "8:4");
    assert.throws(() => tmpl.renderTestPoint(2), TemplateError);

    assert.throws(
      () => tmpl.render({ x: 2, denom: 2 }),
      (err: unknown) => {
        if (!(err instanceof AssertionFailedError)) return false;
        assert.equal(err.kind, "assertion_failed");
        assert.equal(err.condition, "x / denom >= 2");
        assert.equal(err.assertionMessage, "ratio too small for 2/2");
        return true;
      },
    );

    assert.throws(
      () => tmpl.render({ x: 4, denom: 0 }),
      (err: unknown) => {
        if (!(err instanceof TemplateArithmeticError)) return false;
        assert.equal(err.kind, "arithmetic_error");
        return true;
      },
    );
  });

  it("validates env-coerced values against int range and int enum domains", () => {
    const srcRange = `---
env:
  - WORK_SIZE = int(1..=10)

params: []
---
{{ WORK_SIZE }}`;
    assert.equal(
      Template.fromSourceWithOptions(srcRange, {
        env: { WORK_SIZE: "4" },
      }).render({}),
      "4",
    );
    assert.throws(
      () =>
        Template.fromSourceWithOptions(srcRange, {
          env: { WORK_SIZE: "99" },
        }),
      TemplateSyntaxError,
    );

    const srcEnum = `---
env:
  - BITS = int enum(8, 16)

params: []
---
{{ BITS }}`;
    assert.equal(
      Template.fromSourceWithOptions(srcEnum, {
        env: { BITS: "16" },
      }).render({}),
      "16",
    );
    assert.throws(
      () =>
        Template.fromSourceWithOptions(srcEnum, {
          env: { BITS: "32" },
        }),
      TemplateSyntaxError,
    );
  });

  it("handles i64::MIN literal in const_expr and float whole-number arithmetic", () => {
    const tmpl = Template.fromSource(`---
consts:
  - FLOOR = int := -9223372036854775808

params:
  - a = float
  - b = float
---
> {% if a / b == 0.5 && FLOOR < 0 %}ok{% else %}bad{% /if %}`);
    assert.equal(tmpl.render({ a: 1, b: 2 }), "ok");
  });

  it("rejects out-of-range numeric params with TypeMismatchError", () => {
    const tmpl = Template.fromSource(`---
params:
  - count = int(1..=10)
  - ratio = float(0.0..1.0)
  - bits = int enum(8, 16)
---
{{ count }}|{{ ratio }}|{{ bits }}`);

    assert.throws(
      () => tmpl.render({ count: 11, ratio: 0.5, bits: 8 }),
      TypeMismatchError,
    );
    assert.throws(
      () => tmpl.render({ count: 5, ratio: 1.0, bits: 8 }),
      TypeMismatchError,
    );
    assert.throws(
      () => tmpl.render({ count: 5, ratio: 0.5, bits: 24 }),
      TypeMismatchError,
    );
  });
});
