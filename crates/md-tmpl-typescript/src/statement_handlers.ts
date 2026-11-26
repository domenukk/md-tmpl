/**
 * Statement tag handlers (`{% if %}`, `{% for %}`, `{% match %}`, etc.) for md-tmpl.
 */

import {
  type LineMapSource,
  type Node,
  type IfBranch,
  type MatchArm,
} from "./ast.js";
import { TemplateSyntaxError } from "./errors.js";
import {
  EQUALS,
  PIPE,
  QUOTE_DOUBLE,
  QUOTE_SINGLE,
  BRACKET_OPEN,
  PAREN_OPEN,
  PAREN_CLOSE,
  KW_FOR,
  KW_IF,
  KW_MATCH,
  KW_TMPL,
  KW_PANIC,
  KW_ASSERT,
  KW_ELSE,
  KW_CASE,
  KW_ELIF,
  KW_END_FOR,
  KW_END_IF,
  KW_END_MATCH,
  KW_END_TMPL,
  TAG_FOR_PREFIX,
  TAG_IF_PREFIX,
  TAG_MATCH_PREFIX,
  TAG_INCLUDE_PREFIX,
  TAG_TMPL_PREFIX,
  TAG_PANIC_PREFIX,
  TAG_PANIC_PAREN_PREFIX,
  TAG_ASSERT_PREFIX,
  TAG_ASSERT_PAREN_PREFIX,
  TAG_RAW_ASSIGN_PREFIX,
  TAG_ELIF_PREFIX,
  TAG_CASE_PREFIX,
  TAG_WITH_PREFIX,
  ERR_TMPL_REQUIRES_NAME,
  KW_RAW,
  KW_END_RAW,
  STMT_END,
  NODE_FOR,
  NODE_IF,
  NODE_MATCH,
  NODE_RAW,
  NODE_INCLUDE,
  NODE_TMPL,
  NODE_PANIC,
  NODE_ASSERT,
} from "./consts.js";
import { isValidPathPrefix } from "./frontmatter.js";
import { validateConditionSyntax } from "./condition_validate.js";
import {
  findBlockEnd,
  findRawClose,
  getLoc,
  rawCloseKeyword,
  validateFilters,
} from "./parser_utils.js";
export interface StatementParserCallbacks {
  readonly parseBody: (
    body: string,
    skipPreprocess?: boolean,
    startLineNo?: number,
  ) => Node[];
  readonly parseBlock: (
    input: string,
    start: number,
    closingTags: string[],
    lineMap?: LineMapSource,
    openTag?: { keyword: string; tagStart?: number },
  ) => [Node[], number];
  readonly parseBlockWithClosing: (
    input: string,
    start: number,
    closingTags: string[],
    lineMap?: LineMapSource,
    openTag?: { keyword: string; tagStart?: number },
  ) => [Node[], number, string | undefined, string | undefined];
}

export function handleStatement(
  tag: string,
  input: string,
  afterTag: number,
  trimAfter: boolean,
  callbacks: StatementParserCallbacks,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  let bodyStart = afterTag;
  if (trimAfter) {
    // -%} strips all whitespace after the tag (through next newline)
    while (bodyStart < input.length && /\s/.test(input.charAt(bodyStart))) {
      bodyStart++;
    }
  }

  // For loop
  if (tag.startsWith(TAG_FOR_PREFIX)) {
    return handleFor(tag, input, bodyStart, callbacks, lineMap, tagStart);
  }

  // If/elif/else
  if (tag.startsWith(TAG_IF_PREFIX)) {
    return handleIf(tag, input, bodyStart, callbacks, lineMap, tagStart);
  }

  // Match
  if (tag.startsWith(TAG_MATCH_PREFIX)) {
    return handleMatch(tag, input, bodyStart, callbacks, lineMap, tagStart);
  }

  // Raw block
  if (tag === KW_RAW || tag.startsWith(TAG_RAW_ASSIGN_PREFIX)) {
    return handleRaw(tag, input, bodyStart, lineMap, tagStart);
  }

  // Include
  if (tag.startsWith(TAG_INCLUDE_PREFIX)) {
    return handleInclude(tag, bodyStart, lineMap, tagStart);
  }

  // Inline template definition
  if (tag === KW_TMPL || tag.startsWith(TAG_TMPL_PREFIX)) {
    return handleTmpl(tag, input, bodyStart, callbacks, lineMap, tagStart);
  }

  // Panic statement
  if (
    tag.startsWith(TAG_PANIC_PAREN_PREFIX) ||
    tag.startsWith(TAG_PANIC_PREFIX) ||
    tag === KW_PANIC
  ) {
    return handlePanic(tag, bodyStart, callbacks, lineMap, tagStart);
  }

  // Assert statement
  if (
    tag.startsWith(TAG_ASSERT_PAREN_PREFIX) ||
    tag.startsWith(TAG_ASSERT_PREFIX) ||
    tag === KW_ASSERT
  ) {
    return handleAssert(tag, bodyStart, callbacks, lineMap, tagStart);
  }

  if (
    tag === KW_ELSE ||
    tag.startsWith(TAG_ELIF_PREFIX) ||
    tag === KW_END_IF ||
    tag === KW_END_FOR ||
    tag === KW_END_RAW ||
    tag === KW_END_MATCH ||
    tag === KW_END_TMPL ||
    tag.startsWith(TAG_CASE_PREFIX) ||
    tag === KW_CASE
  ) {
    throw new TemplateSyntaxError(
      `unexpected '{% ${tag} %}' without matching opening tag`,
    );
  }
  throw new TemplateSyntaxError(`unknown statement: '${tag}'`);
}

// ---------------------------------------------------------------------------
// Statement handlers
// ---------------------------------------------------------------------------

function handleFor(
  tag: string,
  input: string,
  afterTag: number,
  callbacks: StatementParserCallbacks,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  const match = /^for\s+(\w+)\s+in\s+(.+)$/.exec(tag);
  if (!match?.[1] || !match[2]) {
    throw new TemplateSyntaxError(`invalid for loop: '${tag}'`);
  }

  const [body, endPos, closingTag] = callbacks.parseBlockWithClosing(
    input,
    afterTag,
    [KW_END_FOR, KW_ELSE],
    lineMap,
    { keyword: KW_FOR, tagStart },
  );

  if (!closingTag || (closingTag !== KW_END_FOR && closingTag !== KW_ELSE)) {
    const loc = getLoc(tagStart, lineMap);
    throw new TemplateSyntaxError(
      "unclosed '{% for %}' block",
      loc?.line,
      loc?.column,
      loc?.snippet,
    );
  }

  let elseBody: Node[] | undefined;
  let finalPos = endPos;

  if (closingTag === KW_ELSE) {
    const [elBody, elEndPos] = callbacks.parseBlock(
      input,
      endPos,
      [KW_END_FOR],
      lineMap,
      {
        keyword: KW_FOR,
        tagStart,
      },
    );
    elseBody = elBody;
    finalPos = elEndPos;
  }

  return [
    [
      {
        kind: NODE_FOR,
        binding: match[1],
        iterExpr: match[2].trim(),
        body,
        elseBody,
        pos: tagStart,
        lineMap,
      },
    ],
    finalPos,
  ];
}

function handleIf(
  tag: string,
  input: string,
  afterTag: number,
  callbacks: StatementParserCallbacks,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  const condition = tag.slice(3).trim();
  const branches: IfBranch[] = [];
  let elseBody: Node[] | undefined;

  let pos = afterTag;
  let currentCondition = condition;

  for (;;) {
    const [body, endPos, closingTag, closingContent] =
      callbacks.parseBlockWithClosing(
        input,
        pos,
        [KW_END_IF, KW_ELIF, KW_ELSE],
        lineMap,
        { keyword: KW_IF, tagStart },
      );

    if (
      !closingTag ||
      (closingTag !== KW_END_IF &&
        closingTag !== KW_ELIF &&
        closingTag !== KW_ELSE)
    ) {
      const loc = getLoc(tagStart, lineMap);
      throw new TemplateSyntaxError(
        "unclosed '{% if %}' block",
        loc?.line,
        loc?.column,
        loc?.snippet,
      );
    }

    if (closingTag === KW_ELIF) {
      branches.push({ condition: currentCondition, body });
      // The condition is in closingContent (everything after "elif ")
      currentCondition = (closingContent ?? "").trim();
      pos = endPos;
    } else if (closingTag === KW_ELSE) {
      branches.push({ condition: currentCondition, body });
      const [elBody, elEndPos, elClosingTag] = callbacks.parseBlockWithClosing(
        input,
        endPos,
        [KW_END_IF],
        lineMap,
        { keyword: KW_IF, tagStart },
      );
      if (elClosingTag !== KW_END_IF) {
        const loc = getLoc(tagStart, lineMap);
        throw new TemplateSyntaxError(
          "unclosed '{% if %}' block",
          loc?.line,
          loc?.column,
          loc?.snippet,
        );
      }
      elseBody = elBody;
      pos = elEndPos;
      break;
    } else {
      // /if
      branches.push({ condition: currentCondition, body });
      pos = endPos;
      break;
    }
  }

  return [[{ kind: NODE_IF, branches, elseBody, pos: tagStart, lineMap }], pos];
}

function splitCaseClause(caseStr: string): {
  variants: string[];
  guard: string | undefined;
} {
  let inQuote: string | undefined;
  let escaped = false;
  let guardIdx = -1;
  for (let i = 0; i < caseStr.length; i++) {
    const ch = caseStr[i];
    if (inQuote !== undefined) {
      if (escaped) {
        escaped = false;
        continue;
      }
      if (ch === "\\") {
        escaped = true;
        continue;
      }
      if (ch === inQuote) {
        inQuote = undefined;
      }
      continue;
    }
    if (ch === QUOTE_DOUBLE || ch === QUOTE_SINGLE) {
      inQuote = ch;
      continue;
    }
    if (ch === "&" && caseStr[i + 1] === "&") {
      guardIdx = i;
      break;
    }
  }
  const variantPart =
    guardIdx !== -1 ? caseStr.slice(0, guardIdx).trim() : caseStr;
  const guard =
    guardIdx !== -1 ? caseStr.slice(guardIdx + 2).trim() : undefined;

  const variants: string[] = [];
  let start = 0;
  inQuote = undefined;
  escaped = false;
  for (let i = 0; i < variantPart.length; i++) {
    const ch = variantPart[i];
    if (inQuote !== undefined) {
      if (escaped) {
        escaped = false;
        continue;
      }
      if (ch === "\\") {
        escaped = true;
        continue;
      }
      if (ch === inQuote) {
        inQuote = undefined;
      }
      continue;
    }
    if (ch === QUOTE_DOUBLE || ch === QUOTE_SINGLE) {
      inQuote = ch;
      continue;
    }
    if (ch === PIPE) {
      const part = variantPart.slice(start, i).trim();
      if (part.length > 0) variants.push(part);
      start = i + 1;
    }
  }
  const tail = variantPart.slice(start).trim();
  if (tail.length > 0) variants.push(tail);
  return { variants, guard };
}

function handleMatch(
  tag: string,
  input: string,
  afterTag: number,
  callbacks: StatementParserCallbacks,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  const tagContent = tag.slice(6).trim();
  if (!tagContent) {
    throw new TemplateSyntaxError("missing expression in {% match %}");
  }

  // Check for inline match: `match expr case Variant [| Variant] [&& guard]`
  const inlineMatch = /^(\S+)\s+case\s+(.+)$/.exec(tagContent);
  if (inlineMatch?.[1] && inlineMatch[2]) {
    const { variants, guard: guardExpr } = splitCaseClause(
      inlineMatch[2].trim(),
    );
    const firstVariant = variants[0];
    if (firstVariant === undefined) {
      throw new TemplateSyntaxError(
        "match: empty variant name in inline match case",
      );
    }
    if (variants.includes("_")) {
      throw new TemplateSyntaxError(
        "match: wildcard '_' in {% case %} is not supported — use {% else %} for fallback",
      );
    }

    // Parse body, stopping at /match or else.
    const [body, endPos, closingTag] = callbacks.parseBlockWithClosing(
      input,
      afterTag,
      [KW_END_MATCH, KW_ELSE],
      lineMap,
      { keyword: KW_MATCH, tagStart },
    );
    if (
      !closingTag ||
      (closingTag !== KW_END_MATCH && closingTag !== KW_ELSE)
    ) {
      const loc = getLoc(tagStart, lineMap);
      throw new TemplateSyntaxError(
        "unclosed '{% match %}' block",
        loc?.line,
        loc?.column,
        loc?.snippet,
      );
    }
    let elseArm: Node[] | undefined;
    let finalPos = endPos;
    if (closingTag === KW_ELSE) {
      const [elseBody, elseEndPos, elClosingTag] =
        callbacks.parseBlockWithClosing(
          input,
          endPos,
          [KW_END_MATCH],
          lineMap,
          { keyword: KW_MATCH, tagStart },
        );
      if (elClosingTag !== KW_END_MATCH) {
        const loc = getLoc(tagStart, lineMap);
        throw new TemplateSyntaxError(
          "unclosed '{% match %}' block",
          loc?.line,
          loc?.column,
          loc?.snippet,
        );
      }
      elseArm = elseBody;
      finalPos = elseEndPos;
    }
    return [
      [
        {
          kind: NODE_MATCH,
          expr: inlineMatch[1],
          arms:
            guardExpr !== undefined
              ? [{ variants, body, guard: guardExpr }]
              : [],
          elseArm,
          inlineGuard:
            guardExpr === undefined
              ? { variant: firstVariant, body }
              : undefined,

          pos: tagStart,
          lineMap,
        },
      ],
      finalPos,
    ];
  }

  const expr = tagContent;
  const arms: MatchArm[] = [];
  let elseArm: Node[] | undefined;
  let pos = afterTag;

  // Parse case arms
  for (;;) {
    const [body, endPos, closingTag, closingContent] =
      callbacks.parseBlockWithClosing(
        input,
        pos,
        [KW_END_MATCH, KW_CASE, KW_ELSE],
        lineMap,
        { keyword: KW_MATCH, tagStart },
      );

    if (
      !closingTag ||
      (closingTag !== KW_END_MATCH &&
        closingTag !== KW_CASE &&
        closingTag !== KW_ELSE)
    ) {
      const loc = getLoc(tagStart, lineMap);
      throw new TemplateSyntaxError(
        "unclosed '{% match %}' block",
        loc?.line,
        loc?.column,
        loc?.snippet,
      );
    }

    if (closingTag === KW_CASE) {
      if (body.length > 0 || arms.length === 0) {
        // This is the body of the previous arm, or we're at the first arm
        if (arms.length > 0) {
          const lastArm = arms[arms.length - 1];
          if (lastArm !== undefined) {
            lastArm.body = body;
          }
        }
      }
      // Parse the case variants and optional guard
      const { variants, guard: caseGuard } = splitCaseClause(
        (closingContent ?? "").trim(),
      );
      if (variants.length === 0) {
        throw new TemplateSyntaxError(
          "match: empty variant name in {% case %}",
        );
      }
      if (variants.includes("_")) {
        throw new TemplateSyntaxError(
          "match: wildcard '_' in {% case %} is not supported — use {% else %} for fallback",
        );
      }
      arms.push({ variants, body: [], guard: caseGuard });
      pos = endPos;
    } else if (closingTag === KW_ELSE) {
      const lastArm = arms[arms.length - 1];
      if (lastArm !== undefined) {
        lastArm.body = body;
      }
      const [elseBody, elseEndPos, elClosingTag] =
        callbacks.parseBlockWithClosing(
          input,
          endPos,
          [KW_END_MATCH],
          lineMap,
          { keyword: KW_MATCH, tagStart },
        );
      if (elClosingTag !== KW_END_MATCH) {
        const loc = getLoc(tagStart, lineMap);
        throw new TemplateSyntaxError(
          "unclosed '{% match %}' block",
          loc?.line,
          loc?.column,
          loc?.snippet,
        );
      }
      elseArm = elseBody;
      pos = elseEndPos;
      break;
    } else {
      // /match
      const lastArm = arms[arms.length - 1];
      if (lastArm !== undefined) {
        lastArm.body = body;
      }
      pos = endPos;
      break;
    }
  }

  if (arms.length === 0) {
    throw new TemplateSyntaxError("match: no {% case %} arms found");
  }

  return [
    [{ kind: NODE_MATCH, expr, arms, elseArm, pos: tagStart, lineMap }],
    pos,
  ];
}

function handleRaw(
  tag: string,
  input: string,
  afterTag: number,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  const closeKeyword = rawCloseKeyword(tag) ?? KW_END_RAW;
  const endIdx = findRawClose(input, afterTag, closeKeyword);

  if (endIdx === -1) {
    const loc = getLoc(tagStart, lineMap);
    throw new TemplateSyntaxError(
      `unclosed '{% ${tag} %}' block`,
      loc?.line,
      loc?.column,
      loc?.snippet,
    );
  }

  const rawText = input.slice(afterTag, endIdx);
  // Find end of closing tag
  const closeEnd = input.indexOf(STMT_END, endIdx);
  const finalEnd = closeEnd === -1 ? endIdx : closeEnd + STMT_END.length;

  return [[{ kind: NODE_RAW, text: rawText }], finalEnd];
}

function parseIncludeMarkdownLink(
  rest: string,
): [string, string, string] | undefined {
  if (!rest.startsWith(BRACKET_OPEN)) return undefined;
  const closeBracket = rest.indexOf("]", 1);
  if (closeBracket <= 1) return undefined;
  const name = rest.slice(1, closeBracket);
  const afterClose = rest.slice(closeBracket + 1).trimStart();
  if (!afterClose.startsWith(PAREN_OPEN)) return undefined;
  let depth = 1;
  let closeParen = -1;
  for (let i = 1; i < afterClose.length; i++) {
    const ch = afterClose.charAt(i);
    if (ch === PAREN_OPEN) {
      depth++;
    } else if (ch === PAREN_CLOSE) {
      depth--;
      if (depth === 0) {
        closeParen = i;
        break;
      }
    }
  }
  if (closeParen <= 1) return undefined;
  const path = afterClose.slice(1, closeParen).trim();
  const remaining = afterClose.slice(closeParen + 1).trim();
  return [name, path, remaining];
}

function handleInclude(
  tag: string,
  afterTag: number,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  const rest = tag.slice(8).trim();

  // Parse: [name](path) with ... / for ...
  const linkMatch = parseIncludeMarkdownLink(rest);
  let name: string;
  let path: string | undefined;
  let remaining: string;

  if (linkMatch !== undefined) {
    [name, path, remaining] = linkMatch;
    if (!isValidPathPrefix(path)) {
      throw new TemplateSyntaxError(
        `include path must begin with './', '../', or '/': '${path}'`,
      );
    }
  } else {
    // Bare name include (inline template)
    if (rest.startsWith(BRACKET_OPEN)) {
      throw new TemplateSyntaxError(
        `malformed include link or path: '${rest}'`,
      );
    }
    const parts = rest.split(/\s+/);
    name = parts[0] ?? rest;
    remaining = parts.slice(1).join(" ").trim();
  }

  const withMappings = new Map<string, string>();
  let forBinding: string | undefined;
  let forExpr: string | undefined;

  // Parse `for binding in expr [with ...]`
  const forMatch = /^for\s+([A-Za-z_][A-Za-z0-9_-]*)\s+in\s+([\s\S]+)$/.exec(
    remaining,
  );
  if (forMatch?.[1] && forMatch[2]) {
    forBinding = forMatch[1];
    const afterIn = forMatch[2];
    const withIdx = findTopLevelWithKeyword(afterIn);
    if (withIdx >= 0) {
      forExpr = afterIn.slice(0, withIdx).trim();
      remaining = afterIn.slice(withIdx).trim();
    } else {
      forExpr = afterIn.trim();
      remaining = "";
    }
  }

  // Parse `with key=val, key=val` (quote- and paren-aware comma splitting)
  if (remaining.startsWith(TAG_WITH_PREFIX)) {
    remaining = remaining.slice(5).trim();
  }
  if (remaining.length > 0) {
    const pairs = splitTopLevelComma(remaining);
    for (const pair of pairs) {
      const trimmedPair = pair.trim();
      if (trimmedPair.length === 0) continue;
      const eqIdx = trimmedPair.indexOf(EQUALS);
      if (eqIdx === -1) {
        const loc = getLoc(tagStart, lineMap);
        throw new TemplateSyntaxError(
          `invalid with: got '${trimmedPair}'`,
          loc?.line,
          loc?.column,
          loc?.snippet,
        );
      }
      const key = trimmedPair.slice(0, eqIdx).trim();
      const val = trimmedPair.slice(eqIdx + 1).trim();
      validateFilters(val);
      withMappings.set(key, val);
    }
  }
  if (forExpr !== undefined) {
    validateFilters(forExpr);
  }

  return [
    [
      {
        kind: NODE_INCLUDE,
        name,
        path,
        withMappings,
        forBinding,
        forExpr,
        pos: tagStart,
        lineMap,
      },
    ],
    afterTag,
  ];
}

/** Find top-level `" with "` outside quotes and parentheses. */
function findTopLevelWithKeyword(input: string): number {
  let depth = 0;
  let inQuote = 0;
  let escaped = false;
  for (let i = 0; i < input.length; i++) {
    const ch = input.charCodeAt(i);
    if (inQuote !== 0) {
      if (escaped) {
        escaped = false;
        continue;
      }
      if (ch === 92 /* \ */) {
        escaped = true;
        continue;
      }
      if (ch === inQuote) {
        inQuote = 0;
      }
      continue;
    }
    if (ch === 34 /* " */ || ch === 39 /* ' */) {
      inQuote = ch;
    } else if (ch === 40 /* ( */) {
      depth++;
    } else if (ch === 41 /* ) */ && depth > 0) {
      depth--;
    } else if (depth === 0 && input.startsWith(" with ", i)) {
      return i;
    }
  }
  return -1;
}

/** Split `with` assignments at top-level `,` outside quotes and parentheses. */
function splitTopLevelComma(input: string): string[] {
  const result: string[] = [];
  let start = 0;
  let depth = 0;
  let inQuote = 0;
  let escaped = false;
  for (let i = 0; i < input.length; i++) {
    const ch = input.charCodeAt(i);
    if (inQuote !== 0) {
      if (escaped) {
        escaped = false;
        continue;
      }
      if (ch === 92 /* \ */) {
        escaped = true;
        continue;
      }
      if (ch === inQuote) {
        inQuote = 0;
      }
      continue;
    }
    if (ch === 34 /* " */ || ch === 39 /* ' */) {
      inQuote = ch;
    } else if (ch === 40 /* ( */) {
      depth++;
    } else if (ch === 41 /* ) */ && depth > 0) {
      depth--;
    } else if (ch === 44 /* , */ && depth === 0) {
      result.push(input.slice(start, i));
      start = i + 1;
    }
  }
  result.push(input.slice(start));
  return result;
}

function handleTmpl(
  tag: string,
  input: string,
  afterTag: number,
  callbacks: StatementParserCallbacks,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  const name = tag === KW_TMPL ? "" : tag.slice(TAG_TMPL_PREFIX.length).trim();
  const [, endPos, closingTag] = callbacks.parseBlockWithClosing(
    input,
    afterTag,
    [KW_END_TMPL],
    lineMap,
    { keyword: KW_TMPL, tagStart },
  );
  if (closingTag !== KW_END_TMPL) {
    const loc = getLoc(tagStart, lineMap);
    throw new TemplateSyntaxError(
      "unclosed '{% tmpl %}' block",
      loc?.line,
      loc?.column,
      loc?.snippet,
    );
  }
  if (!name) {
    const loc = getLoc(tagStart, lineMap);
    throw new TemplateSyntaxError(
      ERR_TMPL_REQUIRES_NAME,
      loc?.line,
      loc?.column,
      loc?.snippet,
    );
  }
  const source = input.slice(
    afterTag,
    findBlockEnd(input, afterTag, KW_END_TMPL),
  );
  return [
    [
      {
        kind: NODE_TMPL,
        name,
        source,
        sourcePos: afterTag,
        pos: tagStart,
        lineMap,
      },
    ],
    endPos,
  ];
}

function handlePanic(
  tag: string,
  afterTag: number,
  callbacks: StatementParserCallbacks,
  _lineMap?: LineMapSource,
  _tagStart?: number,
): [Node[], number] {
  let arg = tag.slice(5).trim();
  if (arg.startsWith(PAREN_OPEN)) {
    if (!arg.endsWith(PAREN_CLOSE)) {
      throw new TemplateSyntaxError("unclosed parenthesis in panic statement");
    }
    arg = arg.slice(1, -1).trim();
  }
  if (!arg) {
    throw new TemplateSyntaxError("panic statement requires an argument");
  }
  let bodySrc: string;
  if (
    (arg.startsWith(QUOTE_DOUBLE) && arg.endsWith(QUOTE_DOUBLE)) ||
    (arg.startsWith(QUOTE_SINGLE) && arg.endsWith(QUOTE_SINGLE))
  ) {
    bodySrc = arg.slice(1, -1);
  } else {
    bodySrc = `{{ ${arg} }}`;
  }
  const body = callbacks.parseBody(bodySrc);
  return [[{ kind: NODE_PANIC, body }], afterTag];
}

function handleAssert(
  tag: string,
  afterTag: number,
  callbacks: StatementParserCallbacks,
  lineMap?: LineMapSource,
  tagStart?: number,
): [Node[], number] {
  if (tag.startsWith(TAG_ASSERT_PAREN_PREFIX)) {
    throw new TemplateSyntaxError(
      "invalid assert syntax: use '{% assert COND : \"message\" %}' instead of function-call syntax",
    );
  }
  if (!tag.startsWith(TAG_ASSERT_PREFIX)) {
    throw new TemplateSyntaxError(
      "assert statement requires a condition and message: '{% assert COND : \"message\" %}'",
    );
  }
  const rest = tag.slice(TAG_ASSERT_PREFIX.length).trim();
  const colonIdx = findTopLevelColon(rest);
  if (colonIdx === -1) {
    throw new TemplateSyntaxError(
      "assert statement requires ': \"message\"': '{% assert COND : \"message\" %}'",
    );
  }
  const condition = rest.slice(0, colonIdx).trim();
  const msgRaw = rest.slice(colonIdx + 1).trim();
  if (condition.length === 0) {
    throw new TemplateSyntaxError("assert condition must not be empty");
  }
  const innerRaw = stripExactQuotedLiteral(msgRaw);
  if (innerRaw === undefined) {
    throw new TemplateSyntaxError(
      "assert message must be a quoted string literal (e.g. '{% assert COND : \"reason\" %}')",
    );
  }
  const unescaped = innerRaw.replace(/\\(["'\\])/g, "$1");
  if (unescaped.trim().length === 0) {
    throw new TemplateSyntaxError("assert message must not be empty");
  }
  validateConditionSyntax(condition);
  const body = callbacks.parseBody(unescaped);
  return [
    [
      {
        kind: NODE_ASSERT,
        condition,
        body,
        pos: tagStart,
        lineMap,
      },
    ],
    afterTag,
  ];
}

function stripExactQuotedLiteral(s: string): string | undefined {
  if (s.length < 2) return undefined;
  const q = s[0];
  if (q !== QUOTE_DOUBLE && q !== QUOTE_SINGLE) return undefined;
  for (let i = 1; i < s.length; i++) {
    const ch = s[i];
    if (ch === "\\") {
      if (i + 1 >= s.length) return undefined;
      i++;
      continue;
    }
    if (ch === q) {
      return i + 1 === s.length ? s.slice(1, i) : undefined;
    }
  }
  return undefined;
}

function findTopLevelColon(s: string): number {
  let depth = 0;
  let i = 0;
  while (i < s.length) {
    const ch = s[i];
    if (ch === QUOTE_DOUBLE || ch === QUOTE_SINGLE) {
      const q = ch;
      i++;
      while (i < s.length && s[i] !== q) {
        if (s[i] === "\\" && i + 1 < s.length) i += 2;
        else i++;
      }
      if (i < s.length) i++;
      continue;
    }
    if (ch === PAREN_OPEN) depth++;
    else if (ch === PAREN_CLOSE) depth = Math.max(0, depth - 1);
    else if (ch === ":" && depth === 0) return i;
    i++;
  }
  return -1;
}
