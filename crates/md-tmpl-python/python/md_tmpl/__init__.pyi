"""Type stubs for the md_tmpl package.

Provides type information for the native Rust extension module and
pure-Python helpers. These stubs enable IDE autocompletion and type
checking via mypy/pyright when the ``py.typed`` marker is present.
"""

import os
import sys
import types as _types
from typing import (
    Any,
    Protocol,
    Sequence,
    TypeVar,
    runtime_checkable,
)

if sys.version_info >= (3, 11):
    from typing import dataclass_transform
else:
    from typing_extensions import dataclass_transform

_T = TypeVar("_T")

# -- Variant protocol -------------------------------------------------------

@runtime_checkable
class VariantProtocol(Protocol):
    """Protocol implemented by all variant types.

    Both ``@variant``-decorated classes and ``Variants`` subclass
    members carry these attributes for converter compatibility.
    """

    _md_tmpl_tag: str
    _md_tmpl_fields: dict[str, Any]
    __match_args__: tuple[str, ...]

# -- Exception hierarchy -------------------------------------------------

from md_tmpl._exceptions import (
    AssertionFailedError as AssertionFailedError,
    DeclarationsMutatedError as DeclarationsMutatedError,
    ExtraParamsError as ExtraParamsError,
    IncludeNotFoundError as IncludeNotFoundError,
    MissingParamsError as MissingParamsError,
    TemplateArithmeticError as TemplateArithmeticError,
    TemplateError as TemplateError,
    TemplatePanicError as TemplatePanicError,
    TemplateSyntaxError as TemplateSyntaxError,
    TypeMismatchError as TypeMismatchError,
    UndefinedVariableError as UndefinedVariableError,
    UnknownFilterError as UnknownFilterError,
)

# -- Core classes --------------------------------------------------------

class Template:
    """A parsed, validated template ready for rendering."""

    @staticmethod
    def from_file(path: str | os.PathLike[str]) -> "Template": ...
    @staticmethod
    def from_source(source: str) -> "Template": ...
    @staticmethod
    def from_source_allowing_unused(source: str) -> "Template": ...
    @staticmethod
    def from_source_with_base_dir(
        source: str, base_dir: str | os.PathLike[str]
    ) -> "Template": ...
    @staticmethod
    def from_source_with_env(source: str, env: dict[str, Any]) -> "Template": ...
    @staticmethod
    def from_source_with_options(
        source: str,
        *,
        base_dir: str | os.PathLike[str] | None = None,
        env: dict[str, Any] | None = None,
        allow_unused: bool = False,
    ) -> "Template": ...
    def render(self, *, allow_extra: bool = False, **kwargs: Any) -> str: ...
    def render_dict(
        self, params: dict[str, Any], *, allow_extra: bool = False
    ) -> str: ...
    def render_cached(
        self, cache: "TemplateCache", *, allow_extra: bool = False, **kwargs: Any
    ) -> str: ...
    def render_cached_dict(
        self,
        params: dict[str, Any],
        cache: "TemplateCache",
        *,
        allow_extra: bool = False,
    ) -> str: ...
    def render_flexbuffers(
        self, buffer: bytes, *, allow_extra: bool = False
    ) -> str: ...
    def render_cached_flexbuffers(
        self,
        buffer: bytes,
        cache: "TemplateCache",
        *,
        allow_extra: bool = False,
    ) -> str: ...
    def render_json(self, json_str: str, *, allow_extra: bool = False) -> str: ...
    def render_cached_json(
        self,
        json_str: str,
        cache: "TemplateCache",
        *,
        allow_extra: bool = False,
    ) -> str: ...
    def render_empty(self) -> str: ...
    def test_matrix_len(self) -> int: ...
    def render_test_point(self, index: int) -> str: ...
    def declarations(self) -> list[tuple[str, str]]: ...
    def source_hash(self) -> int: ...
    def defaults(self) -> dict[str, Any]: ...
    def consts(self) -> dict[str, Any]: ...
    def imported_consts(self) -> dict[str, Any]: ...
    def validate_declarations_against(
        self, expected: list[tuple[str, str]]
    ) -> None: ...
    def validate_against_template(self, expected: "Template") -> None: ...
    def body(self) -> str: ...
    def name(self) -> str | None: ...
    def description(self) -> str | None: ...
    def set_max_include_depth(self, depth: int) -> None: ...
    def __enter__(self) -> "Template":
        """Return ``self`` unchanged (intentional no-op).

        A ``Template`` holds no OS resources, so entering the context
        manager acquires nothing. Provided so ``Template`` works with
        ``with``.
        """
        ...

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc_val: BaseException | None,
        exc_tb: Any,
    ) -> bool:
        """Release nothing and never suppress exceptions (intentional no-op)."""
        ...

    def __repr__(self) -> str: ...

class TemplateCache:
    """Content-hashed template cache for hot-reload scenarios."""

    def __init__(self, *, max_entries: int | None = None) -> None: ...
    def load(self, path: str | os.PathLike[str]) -> Template: ...
    def clear(self) -> None: ...
    def template_count(self) -> int: ...
    def include_count(self) -> int: ...
    def __len__(self) -> int: ...
    def __enter__(self) -> "TemplateCache":
        """Return ``self`` unchanged (intentional no-op).

        A ``TemplateCache`` holds no OS resources, so entering the context
        manager acquires nothing. Provided so ``TemplateCache`` works with
        ``with``. Call ``clear()`` explicitly to drop cached entries.
        """
        ...

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc_val: BaseException | None,
        exc_tb: Any,
    ) -> bool:
        """Release nothing and never suppress exceptions (intentional no-op)."""
        ...

# -- Template with generated types ---------------------------------------

class TemplateWithTypes:
    """A template object with generated types as attributes.

    Returned by :func:`template`. Generated enum, model, and
    params classes are available as attributes.
    """

    def render(self, **kwargs: Any) -> str: ...
    def render_dict(self, params: dict[str, Any]) -> str: ...
    def render_empty(self) -> str: ...
    def test_matrix_len(self) -> int: ...
    def render_test_point(self, index: int) -> str: ...
    def declarations(self) -> list[tuple[str, str]]: ...
    def __repr__(self) -> str: ...
    def __getattr__(self, name: str) -> Any: ...

# -- Helper functions ----------------------------------------------------

def template(path: str | os.PathLike[str]) -> TemplateWithTypes: ...
def load_template(path: str | os.PathLike[str]) -> Template: ...
def load_types(
    path: str | os.PathLike[str],
    pick: Sequence[str] | None = None,
) -> _types.SimpleNamespace: ...
def md_tmpl_import_hook(
    *, search_paths: Sequence[str | os.PathLike[str]] | None = None
) -> None: ...
def generate_types_source(path: str | os.PathLike[str]) -> str:
    """Generate Python source code with typed classes for a template.

    Write the output to a ``.py`` file for static type checking support
    with mypy/pyright.

    Args:
        path: Path to a ``.tmpl.md`` template file.

    Returns:
        Python source code string with ``@dataclass`` classes and
        ``Variants`` subclasses.
    """
    ...

@dataclass_transform()
def variant(cls: Any) -> Any:
    """Transform a class with annotations into a matchable variant.

    The returned class has:

    - ``__match_args__`` for positional pattern matching
    - ``__slots__`` for memory efficiency
    - ``_md_tmpl_tag: str`` class attribute
    - ``_md_tmpl_fields: dict[str, Any]`` property
    - ``__init__``, ``__repr__``, ``__eq__``, ``__hash__``
    """
    ...

@dataclass_transform()
class Variants:
    """Base class for defining variant enums.

    Unit variants: ``Approved = ()``
    Struct variants: ``NeedsChanges = {"reason": str}``
    """

    def __class_getitem__(cls, item: Any) -> type: ...

# -- Security & sanitization primitives ----------------------------------

DEFAULT_QUARANTINE_TAG: str
TOKEN_DELIMITERS: list[tuple[str, str]]
ROLE_TOKEN_DELIMITERS: list[tuple[str, str]]

def escape_xml(s: str) -> str: ...
def escape_json(s: str) -> str: ...
def has_invisible_chars(s: str) -> bool: ...
def strip_invisible(s: str) -> str: ...
def has_control_tokens(s: str) -> bool: ...
def has_role_control_tokens(s: str) -> bool: ...
def sanitize_tokens(s: str) -> str: ...
def sanitize_role_tokens(s: str) -> str: ...
def fence(s: str, lang: str | None = None) -> str: ...
def has_quarantine_tag_breakout(
    s: str, tag_spec: str = DEFAULT_QUARANTINE_TAG
) -> bool: ...
def has_untrusted_breakout(s: str, tag_spec: str = DEFAULT_QUARANTINE_TAG) -> bool: ...
def sanitize_quarantine_payload(
    s: str, tag_spec: str = DEFAULT_QUARANTINE_TAG
) -> str: ...
def sanitize_untrusted(s: str, tag_spec: str = DEFAULT_QUARANTINE_TAG) -> str: ...
def quarantine(s: str, tag_spec: str | None = None) -> str: ...
def quarantine_untrusted(s: str, tag_spec: str | None = None) -> str: ...
def is_quarantined(s: str, tag_spec: str | None = None) -> bool: ...

DEFAULT_SANITIZE_TAG: str
DEFAULT_SANITIZE_NOTICE: str

def sanitize(s: str, tag_spec: str | None = None) -> str: ...
def sanitize_block(
    s: str, tag_spec: str | None = None, custom_notice: str | None = None
) -> str: ...
def is_sanitized_block(
    s: str, tag_spec: str | None = None, custom_notice: str | None = None
) -> bool: ...
def unsanitize_block(
    s: str, tag_spec: str | None = None, custom_notice: str | None = None
) -> str | None: ...

SANITIZE_NOTICE_TAG_PLACEHOLDER: str
TOOL_OUTPUT_QUARANTINE_TAG: str
TOOL_OUTPUT_QUARANTINE_OPEN_TAG: str
TOOL_OUTPUT_QUARANTINE_CLOSE_TAG: str
UNTRUSTED_TOOL_OUTPUT_TAG: str
UNTRUSTED_QUARANTINE_OPEN_TAG: str
UNTRUSTED_QUARANTINE_CLOSE_TAG: str
DEFAULT_TRUNCATE_MARKER: str
DEFAULT_TRUNCATE_MARKER_COMPACT: str
DEFAULT_LIST_TRUNCATE_MARKER: str
TRUNCATE_PLACEHOLDER_SKIPPED: str
TRUNCATE_PLACEHOLDER_COUNT: str
XML_DECODE_PAIRS: list[tuple[str, str]]

def format_sanitize_notice(
    primary_tag: str, custom_notice: str | None = None
) -> str: ...
def decode_xml(s: str) -> str: ...
def escape_xml_attr(s: str) -> str: ...
def escape_xml_body(s: str) -> str: ...
def strip_outer_quarantine_tag(s: str, tag_name: str) -> str | None: ...
def unquarantine(s: str, tag_spec: str | None = None) -> str | None: ...
def quarantine_untrusted_idempotent(s: str, tag_spec: str | None = None) -> str: ...
def sanitize_block_idempotent(
    s: str, tag_spec: str | None = None, custom_notice: str | None = None
) -> str: ...
def truncate_middle(s: str, limit: int, marker: str | None = None) -> str: ...
def truncate_middle_list(
    items: list[Any], limit: int, marker: str | None = None
) -> list[Any]: ...
