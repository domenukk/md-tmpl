package md_tmpl

import (
	"errors"
	"reflect"
	"testing"
)

// asTemplateError unwraps err into a *TemplateError or fails the test.
func asTemplateError(t *testing.T, err error) *TemplateError {
	t.Helper()
	if err == nil {
		t.Fatal("expected an error, got nil")
	}
	var te *TemplateError
	if !errors.As(err, &te) {
		t.Fatalf("expected *TemplateError, got %T: %v", err, err)
	}
	return te
}

func TestTypedErrorPayloadParsed(t *testing.T) {
	te := asTemplateError(t, parseError("type_mismatch"+errKindSep+"type mismatch"+errKindSep+
		`{"path":"user.age","expected":"int","actual":"str"}`))
	if te.Kind != KindTypeMismatch || te.Message != "type mismatch" {
		t.Fatalf("Kind/Message = %q/%q", te.Kind, te.Message)
	}
	if te.Path != "user.age" || te.Expected != "int" || te.Actual != "str" {
		t.Errorf("payload = %q %q %q", te.Path, te.Expected, te.Actual)
	}
}

func TestTypedErrorMalformedPayloadKeepsKind(t *testing.T) {
	te := asTemplateError(t, parseError("syntax"+errKindSep+"bad"+errKindSep+"{not json"))
	if te.Kind != KindSyntax {
		t.Errorf("Kind = %q, want %q", te.Kind, KindSyntax)
	}
}

func TestTypedSyntaxErrorHasFileAbsoluteLine(t *testing.T) {
	_, err := FromSource(`---
params:
  - name = str
---
intro
{{ name | bogus }}`)
	te := asTemplateError(t, err)
	if te.Kind != KindSyntax {
		t.Errorf("Kind = %q, want %q", te.Kind, KindSyntax)
	}
	if te.Line != 6 {
		t.Errorf("Line = %d, want 6 (file-absolute, frontmatter included)", te.Line)
	}
	if te.Snippet != "{{ name | bogus }}" {
		t.Errorf("Snippet = %q", te.Snippet)
	}
}

func TestTypedMissingAndExtraParams(t *testing.T) {
	tmpl, err := FromSource(`---
params:
  - a = str
  - b = str
---
{{ a }}{{ b }}`)
	if err != nil {
		t.Fatalf("FromSource: %v", err)
	}
	defer tmpl.Close()

	_, err = tmpl.RenderEmpty()
	te := asTemplateError(t, err)
	if te.Kind != KindMissingParams || !reflect.DeepEqual(te.Missing, []string{"a", "b"}) {
		t.Errorf("Kind/Missing = %q/%v", te.Kind, te.Missing)
	}

	_, err = tmpl.RenderMap(map[string]any{"a": "x", "b": "y", "zz": "extra"})
	te = asTemplateError(t, err)
	if te.Kind != KindExtraParams || !reflect.DeepEqual(te.Extra, []string{"zz"}) {
		t.Errorf("Kind/Extra = %q/%v", te.Kind, te.Extra)
	}
}

func TestTypedTypeMismatch(t *testing.T) {
	tmpl, err := FromSource(`---
params:
  - n = int
---
{{ n }}`)
	if err != nil {
		t.Fatalf("FromSource: %v", err)
	}
	defer tmpl.Close()
	_, err = tmpl.RenderMap(map[string]any{"n": "not a number"})
	te := asTemplateError(t, err)
	if te.Kind != KindTypeMismatch || te.Path != "n" || te.Expected != "int" || te.Actual != "str" {
		t.Errorf("got Kind=%q Path=%q Expected=%q Actual=%q", te.Kind, te.Path, te.Expected, te.Actual)
	}
}

func TestTypedAssertionArithmeticAndTestMatrix(t *testing.T) {
	tmpl, err := FromSource(`---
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

{{ x }}:{{ denom }}`)
	if err != nil {
		t.Fatalf("FromSource: %v", err)
	}
	defer tmpl.Close()

	if got := tmpl.TestMatrixLen(); got != 2 {
		t.Fatalf("TestMatrixLen = %d, want 2", got)
	}
	p0, err := tmpl.RenderTestPoint(0)
	if err != nil || p0 != "4:2" {
		t.Fatalf("RenderTestPoint(0) = (%q, %v), want (\"4:2\", nil)", p0, err)
	}
	p1, err := tmpl.RenderTestPoint(1)
	if err != nil || p1 != "8:4" {
		t.Fatalf("RenderTestPoint(1) = (%q, %v), want (\"8:4\", nil)", p1, err)
	}
	if _, err := tmpl.RenderTestPoint(2); err == nil {
		t.Fatalf("expected out-of-range test point error")
	}

	_, err = tmpl.RenderMap(map[string]any{"x": 2, "denom": 2})
	if !errors.Is(err, ErrAssertionFailed) {
		t.Fatalf("expected ErrAssertionFailed, got %v", err)
	}
	te := asTemplateError(t, err)
	if te.Kind != KindAssertionFailed || te.Condition != "x / denom >= 2" || te.AssertionMessage != "ratio too small for 2/2" {
		t.Errorf("got Kind=%q Cond=%q Msg=%q", te.Kind, te.Condition, te.AssertionMessage)
	}

	_, err = tmpl.RenderMap(map[string]any{"x": 4, "denom": 0})
	if !errors.Is(err, ErrArithmeticError) {
		t.Fatalf("expected ErrArithmeticError, got %v", err)
	}
	te = asTemplateError(t, err)
	if te.Kind != KindArithmeticError {
		t.Errorf("got Kind=%q, want %q", te.Kind, KindArithmeticError)
	}
}
