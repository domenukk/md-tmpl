"""Tests for the md_tmpl exception hierarchy."""

import textwrap
from pathlib import Path

import pytest

from md_tmpl import (
    Template,
    TemplatePanicError,
    TemplateError,
    TemplateSyntaxError,
    MissingParamsError,
    TypeMismatchError,
    ExtraParamsError,
    UndefinedVariableError,
    UnknownFilterError,
    IncludeNotFoundError,
    DeclarationsMutatedError,
)

# ---------------------------------------------------------------------------
# Exception hierarchy
# ---------------------------------------------------------------------------


class TestExceptionHierarchy:
    """Tests for exception subclass catchability, kinds, and structured fields."""

    def test_syntax_error_catchable(self) -> None:
        with pytest.raises(TemplateSyntaxError) as excinfo:
            Template.from_source("no frontmatter at all")
        assert excinfo.value.kind == "syntax"

    def test_syntax_error_is_value_error(self) -> None:
        """Backward compatibility: still catchable as ValueError."""
        with pytest.raises(ValueError):
            Template.from_source("no frontmatter at all")

    def test_syntax_error_message_preserved(self) -> None:
        """str(exc) must still equal the human-readable message."""
        with pytest.raises(TemplateSyntaxError) as excinfo:
            Template.from_source("no frontmatter at all")
        assert "frontmatter" in str(excinfo.value)

    def test_missing_params_error(self) -> None:
        tmpl = Template.from_source("""---
params: [name = str, age = int]
---
{{ name }} {{ age }}""")
        with pytest.raises(MissingParamsError) as excinfo:
            tmpl.render(name="Alice")
        assert excinfo.value.kind == "missing_params"
        assert excinfo.value.missing == ["age"]

    def test_type_mismatch_error(self) -> None:
        tmpl = Template.from_source(textwrap.dedent("""\
            ---
            params: [flag = bool]
            ---
            {{ flag }}"""))
        with pytest.raises(TypeMismatchError) as excinfo:
            tmpl.render(flag="not a bool")
        assert excinfo.value.kind == "type_mismatch"
        assert excinfo.value.path == "flag"
        assert excinfo.value.expected == "bool"
        assert excinfo.value.actual == "str"

    def test_type_mismatch_is_type_error(self) -> None:
        """TypeMismatchError also inherits TypeError."""
        tmpl = Template.from_source(textwrap.dedent("""\
            ---
            params: [flag = bool]
            ---
            {{ flag }}"""))
        with pytest.raises(TypeError):
            tmpl.render(flag="not a bool")

    def test_extra_params_error(self) -> None:
        tmpl = Template.from_source(textwrap.dedent("""\
            ---
            params: [name = str]
            ---
            Hello {{ name }}!"""))
        with pytest.raises(ExtraParamsError) as excinfo:
            tmpl.render(name="world", bogus="unexpected")
        assert excinfo.value.kind == "extra_params"
        assert excinfo.value.extra == ["bogus"]

    def test_panic_error(self) -> None:
        tmpl = Template.from_source("""---
params: []
---
> {% panic("halt") %}""")
        with pytest.raises(TemplatePanicError) as excinfo:
            tmpl.render()
        assert excinfo.value.kind == "panic"
        assert "halt" in str(excinfo.value)

    def test_io_error_maps_to_base_with_kind(self) -> None:
        """Missing files surface as the base TemplateError tagged kind='io'."""
        with pytest.raises(TemplateError) as excinfo:
            Template.from_file("/nonexistent/path.tmpl.md")
        assert excinfo.value.kind == "io"
        # Must not be a more specific subclass.
        assert type(excinfo.value) is TemplateError

    def test_include_not_found_error(self, tmp_path: Path) -> None:
        tmpl = Template.from_source_with_base_dir(
            """---
params: []
---
> {% include [x](./nope.tmpl.md) %}""",
            str(tmp_path),
        )
        with pytest.raises(IncludeNotFoundError) as excinfo:
            tmpl.render()
        assert excinfo.value.kind == "include_not_found"
        assert "nope.tmpl.md" in excinfo.value.include

    def test_declarations_mutated_error(self) -> None:
        tmpl = Template.from_source(textwrap.dedent("""\
            ---
            params: [name = str]
            ---
            {{ name }}"""))
        with pytest.raises(DeclarationsMutatedError) as excinfo:
            tmpl.validate_declarations_against([("different", "int")])
        assert excinfo.value.kind == "declarations_mutated"
        assert "different" in excinfo.value.details

    def test_template_error_base_class(self) -> None:
        """All specific errors are catchable as TemplateError."""
        with pytest.raises(TemplateError):
            Template.from_source("no frontmatter")

    def test_specific_errors_catchable_as_value_error(self) -> None:
        """Back-compat: every specific error is still a ValueError."""
        tmpl = Template.from_source("""---
params: [name = str, age = int]
---
{{ name }} {{ age }}""")
        with pytest.raises(ValueError):
            tmpl.render(name="Alice")

    # -- Classes for variants the Rust core currently reports at compile
    #    time as a Syntax error (so they aren't produced by the engine from
    #    Python yet). We still verify the dedicated Python classes exist and
    #    expose the right kind/fields, matching the Go/TS parity contract.

    def test_undefined_variable_error_class(self) -> None:
        err = UndefinedVariableError("undefined variable: x", variable="x")
        assert err.kind == "undefined_variable"
        assert err.variable == "x"
        assert isinstance(err, TemplateError)
        assert isinstance(err, ValueError)
        assert str(err) == "undefined variable: x"

    def test_unknown_filter_error_class(self) -> None:
        err = UnknownFilterError("unknown filter: bogus", filter="bogus")
        assert err.kind == "unknown_filter"
        assert err.filter == "bogus"
        assert isinstance(err, TemplateError)
        assert str(err) == "unknown filter: bogus"

    def test_base_template_error_unknown_kind_sentinel(self) -> None:
        """The base class uses the empty-string 'unknown' sentinel."""
        assert TemplateError.kind == ""
        assert TemplateError("boom").kind == ""
        assert TemplateError("boom", kind="io").kind == "io"

    def test_every_kind_id_is_stable(self) -> None:
        """Pin the machine-readable kind ids (they cross the FFI boundary)."""
        assert TemplateSyntaxError.kind == "syntax"
        assert UndefinedVariableError.kind == "undefined_variable"
        assert MissingParamsError.kind == "missing_params"
        assert TypeMismatchError.kind == "type_mismatch"
        assert UnknownFilterError.kind == "unknown_filter"
        assert IncludeNotFoundError.kind == "include_not_found"
        assert DeclarationsMutatedError.kind == "declarations_mutated"
        assert ExtraParamsError.kind == "extra_params"
        assert TemplatePanicError.kind == "panic"


# ---------------------------------------------------------------------------
# Exception hierarchy — additional error types
# ---------------------------------------------------------------------------


class TestExceptionHierarchyExtended:
    """Tests for specific error mappings in errors.rs."""

    def test_undefined_variable_is_syntax_error(self) -> None:
        """UndefinedVariable should map to TemplateSyntaxError."""
        from md_tmpl import TemplateSyntaxError

        with pytest.raises(TemplateSyntaxError):
            Template.from_source(textwrap.dedent("""\
                ---
                params: [name = str]
                ---
                {{ undefined_var }}"""))

    def test_include_not_found_is_syntax_error(self) -> None:
        """IncludeNotFound should map to TemplateSyntaxError."""
        from md_tmpl import TemplateSyntaxError, TemplateError

        tmpl = Template.from_source(textwrap.dedent("""\
            ---
            params: [title = str]
            ---
            > {% include [missing](./does_not_exist.tmpl.md) with title=title %}"""))
        # Render should fail with include not found
        with pytest.raises((TemplateSyntaxError, TemplateError)):
            tmpl.render(title="Test")

    def test_unknown_filter_raises(self) -> None:
        """UnknownFilter should map to TemplateSyntaxError."""
        from md_tmpl import TemplateSyntaxError

        with pytest.raises(TemplateSyntaxError):
            Template.from_source("""---
params: [name = str]
---
{{ name | nonexistent_filter }}""")


class TestTypedErrorPayloads:
    """Typed exception attributes match the Go, WASM, and TypeScript payloads."""

    def test_syntax_error_has_file_absolute_line_and_snippet(self) -> None:
        """Lines count from the top of the file, frontmatter included."""
        from md_tmpl import TemplateSyntaxError

        src = textwrap.dedent("""\
            ---
            params:
              - name = str
            ---
            intro
            {{ name | bogus }}""")
        with pytest.raises(TemplateSyntaxError) as exc_info:
            Template.from_source(src)
        assert exc_info.value.kind == "syntax"
        assert exc_info.value.line == 6
        assert exc_info.value.snippet == "{{ name | bogus }}"

    def test_type_mismatch_has_path_expected_actual(self) -> None:
        """TypeMismatchError exposes the offending path and both types."""
        from md_tmpl import TypeMismatchError

        tmpl = Template.from_source(textwrap.dedent("""\
            ---
            params:
              - n = int
            ---
            {{ n }}"""))
        with pytest.raises(TypeMismatchError) as exc_info:
            tmpl.render(n="nope")
        err = exc_info.value
        assert (err.kind, err.path, err.expected, err.actual) == (
            "type_mismatch",
            "n",
            "int",
            "str",
        )

    def test_assertion_arithmetic_and_test_matrix(self) -> None:
        """AssertionFailedError, TemplateArithmeticError, and test_matrix APIs."""
        from md_tmpl import AssertionFailedError, TemplateArithmeticError

        tmpl = Template.from_source(textwrap.dedent("""\
            ---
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

            {{ x }}:{{ denom }}"""))

        assert tmpl.test_matrix_len() == 2
        assert tmpl.render_test_point(0) == "4:2"
        assert tmpl.render_test_point(1) == "8:4"
        with pytest.raises(TemplateError):
            tmpl.render_test_point(2)

        with pytest.raises(AssertionFailedError) as assert_exc:
            tmpl.render(x=2, denom=2)
        assert assert_exc.value.kind == "assertion_failed"
        assert assert_exc.value.condition == "x / denom >= 2"
        assert assert_exc.value.assertion_message == "ratio too small for 2/2"

        with pytest.raises(TemplateArithmeticError) as arith_exc:
            tmpl.render(x=4, denom=0)
        assert arith_exc.value.kind == "arithmetic_error"

    def test_template_helper_exposes_test_matrix_methods(self, tmp_path: Path) -> None:
        """The md_tmpl.template() convenience wrapper exposes test_matrix APIs."""
        import md_tmpl

        tmpl_file = tmp_path / "matrix.tmpl.md"
        tmpl_file.write_text(
            textwrap.dedent("""\
                ---
                params:
                  - bits = int enum(8, 16)

                test-matrix:
                  - { bits = 8 }
                  - { bits = 16 }
                ---
                bits={{ bits }}"""),
            encoding="utf-8",
        )
        helper = md_tmpl.template(tmpl_file)
        assert helper.test_matrix_len() == 2
        assert helper.render_test_point(0) == "bits=8"
        assert helper.render_test_point(1) == "bits=16"
