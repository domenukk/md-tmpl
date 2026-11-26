//! Compile-time AST pass for unified `sanitize` filter resolution:
//! - Enclosing XML tag detection (`<outer>{{ x | sanitize }}</outer>`)
//! - Declarative frontmatter parameter sanitization (`params: - x = str | sanitize(...)`)
//! - Template-level `sanitize_notice:` propagation.

mod frontmatter;
use alloc::{
    borrow::Cow,
    string::{String, ToString},
    vec::Vec,
};

pub(in crate::compiled) use frontmatter::{
    canonical_path, propagate_frontmatter_sanitization_inner, propagate_param_sanitization,
};

use super::{FilterKind, FilterOrigin, ParsedFilter, Segment};
use crate::{
    compat::{HashMap, HashSet},
    error::TemplateError,
    filter::{
        is_ncname_continue_byte, is_ncname_start_byte, is_valid_ncname, parse_sanitize_filter_mode,
        skip_tag_whitespace,
    },
    types::SanitizeSpec,
};

/// Resolved execution mode for [`FilterKind::Sanitize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SanitizeFilterMode {
    /// In-place token + enclosing-XML-tag sanitization (`| sanitize`).
    Inline {
        /// Optional comma-separated enclosing XML tag names from surrounding static template text.
        enclosing_tags: Option<Cow<'static, str>>,
    },
    /// Boundary-wrapped block sanitization (`| sanitize("tag")` or `| sanitize("tag", "notice")`).
    Block {
        /// Validated tag specification (`primary_tag` first, followed by any comma-separated outer/enclosing tags).
        tag_spec: Cow<'static, str>,
        /// Optional custom notice template (`Some("")` omits the notice; `None` uses [`crate::filter::DEFAULT_SANITIZE_NOTICE`]).
        notice: Option<Cow<'static, str>>,
    },
}

impl ParsedFilter {
    /// Construct a [`ParsedFilter`] from a resolved [`FilterKind`] and optional raw argument string,
    /// validating `sanitize` filter arguments at compile time.
    ///
    /// # Errors
    /// Returns [`TemplateError::Syntax`] if `kind == FilterKind::Sanitize` and `args` has invalid
    /// arity or invalid XML `NCName` tag names.
    pub fn parse(kind: FilterKind, args: Option<&str>) -> Result<Self, TemplateError> {
        if kind == FilterKind::UnsafeTrust && args.is_some() {
            return Err(TemplateError::syntax(
                "'unsafe_trust' does not take arguments",
            ));
        }
        let parsed_num = args.and_then(|a| a.parse::<usize>().ok());
        let sanitize_mode = if kind == FilterKind::Sanitize {
            Some(parse_sanitize_filter_mode(args)?)
        } else {
            None
        };
        Ok(Self {
            kind,
            args: args.map(|a| Cow::Owned(a.to_string())),
            parsed_num,
            sanitize_mode,
            origin: FilterOrigin::Template,
        })
    }

    /// Construct a [`ParsedFilter`] from a declarative [`SanitizeSpec`] and optional template-level
    /// `sanitize_notice`.
    #[must_use]
    pub fn from_sanitize_spec(spec: &SanitizeSpec, fm_notice: Option<&str>) -> Self {
        let sanitize_mode = match spec {
            SanitizeSpec::Inline => SanitizeFilterMode::Inline {
                enclosing_tags: None,
            },
            SanitizeSpec::Block { tag, notice } => SanitizeFilterMode::Block {
                tag_spec: Cow::Owned(tag.clone()),
                notice: notice
                    .as_deref()
                    .or(fm_notice)
                    .map(|n| Cow::Owned(n.to_string())),
            },
        };
        Self {
            kind: FilterKind::Sanitize,
            args: None,
            parsed_num: None,
            sanitize_mode: Some(sanitize_mode),
            origin: FilterOrigin::Declaration,
        }
    }
}

/// Sentinel tag in `SanitizeFilterMode::Inline::enclosing_tags` indicating that the
/// expression is interpolated on a Markdown ATX heading line (`# ...` .. `###### ...`)
/// and must have line-break characters collapsed to spaces.
pub(crate) const INLINE_HEADING_SENTINEL: &str = "#heading";

#[derive(Clone)]
struct EnclosingScanState {
    open_tags: Vec<String>,
    pending_open_tags: Vec<(String, Option<u8>)>,
    in_atx_heading: bool,
    at_line_start: bool,
}

impl Default for EnclosingScanState {
    fn default() -> Self {
        Self {
            open_tags: Vec::new(),
            pending_open_tags: Vec::new(),
            in_atx_heading: false,
            at_line_start: true,
        }
    }
}

impl EnclosingScanState {
    fn run_branch(&self, segments: &mut [Segment], closing_tags: &HashSet<String>) -> Self {
        let mut branch_state = self.clone();
        propagate_enclosing_xml_tags(segments, closing_tags, &mut branch_state);
        branch_state
    }

    fn scan_isolated_branch(&self, segments: &mut [Segment], closing_tags: &HashSet<String>) {
        let mut branch_state = self.clone();
        propagate_enclosing_xml_tags(segments, closing_tags, &mut branch_state);
    }

    fn collect_repeated_branch_states(
        &self,
        segments: &mut [Segment],
        closing_tags: &HashSet<String>,
    ) -> Vec<Self> {
        let mut iter_state = self.clone();
        let mut out = Vec::with_capacity(3);
        loop {
            let post = iter_state.run_branch(segments, closing_tags);
            let mut grew = (post.in_atx_heading && !iter_state.in_atx_heading)
                || (post.at_line_start && !iter_state.at_line_start);
            iter_state.in_atx_heading |= post.in_atx_heading;
            iter_state.at_line_start |= post.at_line_start;
            for tag in &post.open_tags {
                if !iter_state
                    .open_tags
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(tag))
                {
                    iter_state.open_tags.push(tag.clone());
                    grew = true;
                }
            }
            for (p, q) in &post.pending_open_tags {
                if !iter_state
                    .pending_open_tags
                    .iter()
                    .any(|(ep, eq)| ep.eq_ignore_ascii_case(p) && eq == q)
                {
                    iter_state.pending_open_tags.push((p.clone(), *q));
                    grew = true;
                }
            }
            out.push(post);
            if !grew {
                break;
            }
        }
        out
    }

    fn joined_pending_open_tags(&self) -> Option<String> {
        if self.pending_open_tags.is_empty() {
            return None;
        }
        let mut names: Vec<&str> = Vec::with_capacity(self.pending_open_tags.len());
        for (name, _) in &self.pending_open_tags {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                names.push(name.as_str());
            }
        }
        Some(names.join(","))
    }

    fn merge_branches(&mut self, states: &[Self]) {
        if states.is_empty() {
            return;
        }
        let mut union_tags: Vec<String> = Vec::new();
        let mut union_pending: Vec<(String, Option<u8>)> = Vec::new();
        let mut any_heading = false;
        let mut any_line_start = false;
        for st in states {
            for tag in &st.open_tags {
                if !union_tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                    union_tags.push(tag.clone());
                }
            }
            for (p, q) in &st.pending_open_tags {
                if !union_pending
                    .iter()
                    .any(|(ep, eq)| ep.eq_ignore_ascii_case(p) && eq == q)
                {
                    union_pending.push((p.clone(), *q));
                }
            }
            any_heading |= st.in_atx_heading;
            any_line_start |= st.at_line_start;
        }
        self.open_tags = union_tags;
        self.pending_open_tags = union_pending;
        self.in_atx_heading = any_heading;
        self.at_line_start = any_line_start;
    }
}

/// Scan `segments` for enclosing XML tags and ATX Markdown heading contexts around
/// `FilterKind::Sanitize` / `FilterKind::SanitizeTokens` / `FilterKind::Quarantine`
/// expressions and merge them into each filter.
pub fn apply_enclosing_xml_tags(segments: &mut [Segment]) {
    apply_enclosing_xml_tags_from(segments, &[], false, true, None);
}

/// Like [`apply_enclosing_xml_tags`], but starts the scan from an include call site's
/// enclosing state (tags already open in the including template, heading/line state).
pub(super) fn apply_enclosing_xml_tags_from(
    segments: &mut [Segment],
    open_tags: &[String],
    in_atx_heading: bool,
    at_line_start: bool,
    pending_open_tag: Option<&str>,
) {
    if !needs_enclosing_pass(segments) {
        return;
    }
    let mut closing_tags = HashSet::new();
    collect_closing_xml_tags(segments, &mut closing_tags);
    let mut pending_open_tags = Vec::new();
    if let Some(pending_spec) = pending_open_tag {
        for part in pending_spec.split(',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                closing_tags.insert(trimmed.to_ascii_lowercase());
                pending_open_tags.push((trimmed.to_string(), None));
            }
        }
    }
    let mut state = EnclosingScanState {
        open_tags: open_tags.to_vec(),
        pending_open_tags,
        in_atx_heading,
        at_line_start,
    };
    propagate_enclosing_xml_tags(segments, &closing_tags, &mut state);
}

/// Propagate frontmatter `params:` declarative sanitization (`param_sanitize`) and template-level
/// `sanitize_notice:` onto `segments`, then resolve enclosing XML tags across the updated tree.
pub fn apply_frontmatter_sanitization(
    segments: &mut [Segment],
    param_sanitize: &HashMap<String, SanitizeSpec>,
    sanitize_notice: Option<&str>,
) {
    if !param_sanitize.is_empty() || sanitize_notice.is_some() {
        let mut loop_aliases = HashMap::new();
        propagate_frontmatter_sanitization_inner(
            segments,
            param_sanitize,
            sanitize_notice,
            &mut loop_aliases,
        );
    }
    apply_enclosing_xml_tags(segments);
}

/// Returns `true` if `segments` contain a `sanitize`, `sanitize_tokens`, `quarantine`, or `fence`
/// filter, or an include resolved at render time (whose call-site enclosing state must be recorded).
pub(super) fn needs_enclosing_pass(segments: &[Segment]) -> bool {
    for seg in segments {
        match seg {
            Segment::Expr { filters, .. } => {
                if filters.iter().any(|f| {
                    matches!(
                        f.kind,
                        FilterKind::Sanitize
                            | FilterKind::SanitizeTokens
                            | FilterKind::Quarantine
                            | FilterKind::Fence
                    )
                }) {
                    return true;
                }
            }
            Segment::ForLoop {
                body, else_body, ..
            } => {
                if needs_enclosing_pass(body) || needs_enclosing_pass(else_body) {
                    return true;
                }
            }
            Segment::If {
                branches,
                else_body,
            } => {
                if branches.iter().any(|(_, b)| needs_enclosing_pass(b))
                    || needs_enclosing_pass(else_body)
                {
                    return true;
                }
            }
            Segment::Match { arms, .. } => {
                if arms.iter().any(|arm| needs_enclosing_pass(&arm.body)) {
                    return true;
                }
            }
            Segment::Panic(inner) | Segment::Assert { message: inner, .. } => {
                if needs_enclosing_pass(inner) {
                    return true;
                }
            }
            Segment::Include(inc) => match &inc.inline_compiled {
                Some(ic) => {
                    if needs_enclosing_pass(&ic.segments) {
                        return true;
                    }
                }
                None => return true,
            },
            Segment::Static(_) | Segment::Raw(_) | Segment::Comment(_) => {}
        }
    }
    false
}

fn collect_closing_xml_tags(segments: &[Segment], out: &mut HashSet<String>) {
    for seg in segments {
        match seg {
            Segment::Static(text) => scan_closing_tags_in_text(text, out),
            Segment::ForLoop {
                body, else_body, ..
            } => {
                collect_closing_xml_tags(body, out);
                collect_closing_xml_tags(else_body, out);
            }
            Segment::If {
                branches,
                else_body,
            } => {
                for (_, branch_body) in branches {
                    collect_closing_xml_tags(branch_body, out);
                }
                collect_closing_xml_tags(else_body, out);
            }
            Segment::Match { arms, .. } => {
                for arm in arms {
                    collect_closing_xml_tags(&arm.body, out);
                }
            }
            Segment::Panic(inner) | Segment::Assert { message: inner, .. } => {
                collect_closing_xml_tags(inner, out);
            }
            Segment::Include(inc) => {
                if let Some(ic) = &inc.inline_compiled {
                    collect_closing_xml_tags(&ic.segments, out);
                }
            }
            Segment::Expr { .. } | Segment::Raw(_) | Segment::Comment(_) => {}
        }
    }
}

fn scan_closing_tags_in_text(text: &str, out: &mut HashSet<String>) {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i + 3 < bytes.len() {
        if bytes[i] == b'<' {
            let mut pos = skip_tag_whitespace(text, i + 1);
            if pos < bytes.len() && bytes[pos] == b'/' {
                pos = skip_tag_whitespace(text, pos + 1);
                if pos < bytes.len() && is_ncname_start_byte(bytes[pos]) {
                    let start = pos;
                    pos += 1;
                    while pos < bytes.len() && is_ncname_continue_byte(bytes[pos]) {
                        pos += 1;
                    }
                    let name = &text[start..pos];
                    pos = skip_tag_whitespace(text, pos);
                    if pos < bytes.len() && bytes[pos] == b'>' {
                        out.insert(name.to_ascii_lowercase());
                        i = pos + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
}

/// Strip leading spaces/tabs and `CommonMark` blockquote (`>`) / list (`- `, `* `, `+ `, `1. `, `1) `)
/// container markers from a line prefix.
fn strip_markdown_container_prefixes(mut line: &str) -> &str {
    loop {
        let s = line.trim_start_matches([' ', '\t']);
        if let Some(after_gt) = s.strip_prefix('>') {
            line = after_gt;
            continue;
        }
        if let Some(after_bullet) = s.strip_prefix(['-', '*', '+'])
            && after_bullet.starts_with([' ', '\t'])
        {
            line = after_bullet;
            continue;
        }
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if (1..=9).contains(&digits)
            && let Some(after_delim) = s[digits..].strip_prefix(['.', ')'])
            && after_delim.starts_with([' ', '\t'])
        {
            line = after_delim;
            continue;
        }
        return s;
    }
}

fn is_atx_heading_prefix(line: &str) -> bool {
    let trimmed = strip_markdown_container_prefixes(line);
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes)
        && trimmed
            .as_bytes()
            .get(hashes)
            .is_some_and(|&b| b == b' ' || b == b'\t')
}

pub(super) fn update_heading_line_state(
    text: &str,
    in_atx_heading: &mut bool,
    at_line_start: &mut bool,
) {
    if text.is_empty() {
        return;
    }
    if let Some(last_nl) = text.rfind(['\n', '\r']) {
        let tail = &text[last_nl + 1..];
        *in_atx_heading = is_atx_heading_prefix(tail);
        *at_line_start = strip_markdown_container_prefixes(tail).is_empty();
    } else if *at_line_start {
        if is_atx_heading_prefix(text) {
            *in_atx_heading = true;
            *at_line_start = false;
        } else if !strip_markdown_container_prefixes(text).is_empty() {
            *at_line_start = false;
        }
    }
}

enum OpenTagTailOutcome {
    Closed {
        close_idx: usize,
        self_closing: bool,
    },
    Pending {
        quote: Option<u8>,
    },
    AbortedAtLt {
        lt_idx: usize,
    },
}

/// Scan the attribute tail of an opening XML tag starting at `start_idx`, ignoring `>`, `<`,
/// and `/` inside single- or double-quoted attribute values.
fn scan_open_tag_tail(
    bytes: &[u8],
    start_idx: usize,
    initial_quote: Option<u8>,
) -> OpenTagTailOutcome {
    let mut quote = initial_quote;
    let mut last_unquoted_non_ws: Option<u8> = None;
    let mut idx = start_idx;
    while idx < bytes.len() {
        let b = bytes[idx];
        if let Some(q) = quote {
            if b == q {
                quote = None;
                last_unquoted_non_ws = Some(b);
            }
            idx += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => {
                quote = Some(b);
            }
            b'>' => {
                return OpenTagTailOutcome::Closed {
                    close_idx: idx,
                    self_closing: last_unquoted_non_ws == Some(b'/'),
                };
            }
            b'<' => {
                return OpenTagTailOutcome::AbortedAtLt { lt_idx: idx };
            }
            _ => {
                if !matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
                    last_unquoted_non_ws = Some(b);
                }
            }
        }
        idx += 1;
    }
    OpenTagTailOutcome::Pending { quote }
}

fn drain_pending_open_tags(
    bytes: &[u8],
    closing_tags: &HashSet<String>,
    state: &mut EnclosingScanState,
) -> Option<usize> {
    let prev_pending = core::mem::take(&mut state.pending_open_tags);
    let mut still_pending = Vec::new();
    let mut pushed_batch: Vec<String> = Vec::new();
    let mut min_resume: Option<usize> = None;
    for (pending_name, prev_quote) in prev_pending {
        match scan_open_tag_tail(bytes, 0, prev_quote) {
            OpenTagTailOutcome::Closed {
                close_idx,
                self_closing,
            } => {
                if !self_closing
                    && closing_tags.contains(&pending_name.to_ascii_lowercase())
                    && !pushed_batch
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(&pending_name))
                {
                    pushed_batch.push(pending_name.clone());
                    state.open_tags.push(pending_name);
                }
                let next = close_idx + 1;
                min_resume = Some(min_resume.map_or(next, |m| m.min(next)));
            }
            OpenTagTailOutcome::Pending { quote } => {
                still_pending.push((pending_name, quote));
            }
            OpenTagTailOutcome::AbortedAtLt { lt_idx } => {
                min_resume = Some(min_resume.map_or(lt_idx, |m| m.min(lt_idx)));
            }
        }
    }
    state.pending_open_tags = still_pending;
    min_resume
}

fn update_open_xml_tags_from_text(
    text: &str,
    closing_tags: &HashSet<String>,
    state: &mut EnclosingScanState,
) {
    let bytes = text.as_bytes();
    let mut i = if state.pending_open_tags.is_empty() {
        0
    } else if let Some(resume_idx) = drain_pending_open_tags(bytes, closing_tags, state) {
        resume_idx
    } else {
        return;
    };

    while i + 1 < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let mut pos = skip_tag_whitespace(text, i + 1);
        if pos < bytes.len() && bytes[pos] == b'/' {
            pos = skip_tag_whitespace(text, pos + 1);
            if pos < bytes.len() && is_ncname_start_byte(bytes[pos]) {
                let start = pos;
                pos += 1;
                while pos < bytes.len() && is_ncname_continue_byte(bytes[pos]) {
                    pos += 1;
                }
                let name = &text[start..pos];
                pos = skip_tag_whitespace(text, pos);
                if pos < bytes.len() && bytes[pos] == b'>' {
                    if let Some(idx) = state
                        .open_tags
                        .iter()
                        .rposition(|t| t.eq_ignore_ascii_case(name))
                    {
                        state.open_tags.remove(idx);
                    }
                    i = pos + 1;
                    continue;
                }
            }
            i += 1;
            continue;
        }
        // Opening XML tag: `<` must be immediately followed by an NCName start byte.
        if i + 1 < bytes.len() && is_ncname_start_byte(bytes[i + 1]) {
            let start = i + 1;
            let mut end = start + 1;
            while end < bytes.len() && is_ncname_continue_byte(bytes[end]) {
                end += 1;
            }
            let name = &text[start..end];
            if end == bytes.len() {
                if closing_tags.contains(&name.to_ascii_lowercase()) {
                    state.pending_open_tags.push((name.to_string(), None));
                }
                return;
            }
            if bytes[end] == b'>' || bytes[end] == b'/' || skip_tag_whitespace(text, end) > end {
                match scan_open_tag_tail(bytes, end, None) {
                    OpenTagTailOutcome::Closed {
                        close_idx,
                        self_closing,
                    } => {
                        if !self_closing && closing_tags.contains(&name.to_ascii_lowercase()) {
                            state.open_tags.push(name.to_string());
                        }
                        i = close_idx + 1;
                        continue;
                    }
                    OpenTagTailOutcome::Pending { quote } => {
                        if closing_tags.contains(&name.to_ascii_lowercase()) {
                            state.pending_open_tags.push((name.to_string(), quote));
                        }
                        return;
                    }
                    OpenTagTailOutcome::AbortedAtLt { lt_idx } => {
                        i = lt_idx;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
}

fn merge_enclosing_tags_into_spec(
    existing: Option<&str>,
    open_tags: &[String],
    in_atx_heading: bool,
) -> Option<String> {
    if open_tags.is_empty() && !in_atx_heading {
        return existing.map(ToString::to_string);
    }
    let mut combined: Vec<&str> = Vec::new();
    if let Some(ex) = existing {
        for part in ex.split(',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() && !combined.iter().any(|c| c.eq_ignore_ascii_case(trimmed)) {
                combined.push(trimmed);
            }
        }
    }
    for tag in open_tags.iter().rev() {
        if !combined.iter().any(|c| c.eq_ignore_ascii_case(tag)) {
            combined.push(tag.as_str());
        }
    }
    if in_atx_heading && !combined.contains(&INLINE_HEADING_SENTINEL) {
        combined.push(INLINE_HEADING_SENTINEL);
    }
    if combined.is_empty() {
        None
    } else {
        Some(combined.join(","))
    }
}

fn ensure_sanitize_mode(f: &mut ParsedFilter) {
    if f.sanitize_mode.is_none() {
        match parse_sanitize_filter_mode(f.args.as_deref()) {
            Ok(mode) => f.sanitize_mode = Some(mode),
            Err(err) => debug_assert!(false, "unvalidated sanitize filter args: {err}"),
        }
    }
}

fn attach_open_tags_to_filters(
    filters: &mut [ParsedFilter],
    open_tags: &[String],
    in_atx_heading: bool,
) {
    if open_tags.is_empty() && !in_atx_heading {
        return;
    }
    let len = filters.len();
    for idx in 0..len {
        if filters[idx].kind == FilterKind::Quarantine {
            if !open_tags.is_empty() {
                let raw = filters[idx]
                    .args
                    .as_deref()
                    .map_or(crate::filter::DEFAULT_QUARANTINE_TAG, |a| {
                        a.trim().trim_matches(['"', '\''])
                    });
                if let Some(merged) = merge_enclosing_tags_into_spec(Some(raw), open_tags, false) {
                    filters[idx].args = Some(Cow::Owned(merged));
                }
            }
            continue;
        }
        if filters[idx].kind == FilterKind::SanitizeTokens {
            // Keep the compiler-inserted `[SanitizeTokens, Quarantine]` pair intact so
            // `try_apply_str_filters_into` fuses them into `quarantine_untrusted_into`
            // (`Quarantine` immediately following already receives `open_tags`).
            if filters[idx].args.is_none()
                && idx + 1 < len
                && filters[idx + 1].kind == FilterKind::Quarantine
            {
                continue;
            }
            let existing_valid: Option<String> = match filters[idx].args.as_deref() {
                None => Some(String::new()),
                Some(raw) => {
                    let unquoted = crate::consts::strip_string_literal(raw.trim()).map_or_else(
                        || raw.trim().to_string(),
                        crate::consts::unescape_string_literal,
                    );
                    let trimmed_spec = unquoted.trim();
                    if !trimmed_spec.is_empty()
                        && trimmed_spec
                            .split(',')
                            .all(|part| is_valid_ncname(part.trim()))
                    {
                        Some(trimmed_spec.to_string())
                    } else {
                        None
                    }
                }
            };
            if let Some(ex) = existing_valid {
                let ex_opt = if ex.is_empty() {
                    None
                } else {
                    Some(ex.as_str())
                };
                if let Some(merged) =
                    merge_enclosing_tags_into_spec(ex_opt, open_tags, in_atx_heading)
                {
                    filters[idx].kind = FilterKind::Sanitize;
                    filters[idx].args = None;
                    filters[idx].sanitize_mode = Some(SanitizeFilterMode::Inline {
                        enclosing_tags: Some(Cow::Owned(merged)),
                    });
                }
            }
            continue;
        }
        if filters[idx].kind != FilterKind::Sanitize {
            continue;
        }
        ensure_sanitize_mode(&mut filters[idx]);
        match &mut filters[idx].sanitize_mode {
            Some(SanitizeFilterMode::Inline { enclosing_tags }) => {
                if let Some(merged) = merge_enclosing_tags_into_spec(
                    enclosing_tags.as_deref(),
                    open_tags,
                    in_atx_heading,
                ) {
                    *enclosing_tags = Some(Cow::Owned(merged));
                }
            }
            Some(SanitizeFilterMode::Block { tag_spec, .. }) => {
                if let Some(merged) =
                    merge_enclosing_tags_into_spec(Some(tag_spec), open_tags, false)
                {
                    *tag_spec = Cow::Owned(merged);
                }
            }
            None => {}
        }
    }
}

fn propagate_enclosing_xml_tags(
    segments: &mut [Segment],
    closing_tags: &HashSet<String>,
    state: &mut EnclosingScanState,
) {
    for seg in segments {
        match seg {
            Segment::Static(text) => {
                if !closing_tags.is_empty() {
                    update_open_xml_tags_from_text(text, closing_tags, state);
                }
                update_heading_line_state(
                    text,
                    &mut state.in_atx_heading,
                    &mut state.at_line_start,
                );
            }
            Segment::Expr { filters, .. } => {
                attach_open_tags_to_filters(filters, &state.open_tags, state.in_atx_heading);
                state.at_line_start = false;
            }
            Segment::ForLoop {
                body, else_body, ..
            } => {
                let mut post_states = state.collect_repeated_branch_states(body, closing_tags);
                if else_body.is_empty() {
                    post_states.push(state.clone());
                } else {
                    post_states.push(state.run_branch(else_body, closing_tags));
                }
                state.merge_branches(&post_states);
            }
            Segment::If {
                branches,
                else_body,
            } => {
                let mut post_states = Vec::with_capacity(branches.len() + 1);
                for (_, branch_body) in branches {
                    post_states.push(state.run_branch(branch_body, closing_tags));
                }
                if else_body.is_empty() {
                    post_states.push(state.clone());
                } else {
                    post_states.push(state.run_branch(else_body, closing_tags));
                }
                state.merge_branches(&post_states);
            }
            Segment::Match { arms, .. } => {
                let mut post_states = Vec::with_capacity(arms.len());
                for arm in arms {
                    post_states.push(state.run_branch(&mut arm.body, closing_tags));
                }
                state.merge_branches(&post_states);
            }
            Segment::Panic(inner) | Segment::Assert { message: inner, .. } => {
                state.scan_isolated_branch(inner, closing_tags);
            }
            Segment::Include(inc) => {
                if let Some(ic) = &mut inc.inline_compiled {
                    let segs = alloc::sync::Arc::make_mut(&mut ic.segments);
                    if inc.for_each.is_some() {
                        let mut post_states =
                            state.collect_repeated_branch_states(segs, closing_tags);
                        post_states.push(state.clone());
                        state.merge_branches(&post_states);
                    } else {
                        *state = state.run_branch(segs, closing_tags);
                    }
                } else {
                    let pending_spec = state.joined_pending_open_tags();
                    super::include_sanitize::record_enclosing(
                        inc,
                        &state.open_tags,
                        state.in_atx_heading,
                        state.at_line_start,
                        pending_spec.as_deref(),
                    );
                    state.at_line_start = false;
                }
            }
            Segment::Raw(text) => {
                update_heading_line_state(
                    text,
                    &mut state.in_atx_heading,
                    &mut state.at_line_start,
                );
            }
            Segment::Comment(_) => {}
        }
    }
}
