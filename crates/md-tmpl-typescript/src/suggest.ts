/**
 * "Did you mean …?" suggestions shared by compile-time diagnostics.
 */

/** Largest edit distance at which a declared name is offered as a suggestion. */
export const MAX_SUGGESTION_DISTANCE = 2;

/** Split a string into Unicode scalar value strings without spread syntax. */
function toCodePoints(s: string): string[] {
  const out: string[] = [];
  for (const ch of s) {
    out.push(ch);
  }
  return out;
}

/**
 * Compute the Optimal String Alignment (Damerau-Levenshtein) edit distance
 * between two strings, counting single-character insertions, deletions,
 * substitutions, and adjacent transpositions (`"naem"` ↔ `"name"` = 1).
 * Mirrors `tmpl_core::suggest::edit_distance_bounded` in the Rust core.
 */
export function levenshteinDistance(a: string, b: string): number {
  const aChars = toCodePoints(a);
  const bChars = toCodePoints(b);
  const aLen = aChars.length;
  const bLen = bChars.length;
  if (aLen === 0) return bLen;
  if (bLen === 0) return aLen;
  let prev2: number[] = new Array<number>(bLen + 1).fill(0);
  let prev: number[] = Array.from({ length: bLen + 1 }, (_, i) => i);
  let curr: number[] = new Array<number>(bLen + 1).fill(0);
  for (let i = 0; i < aLen; i++) {
    curr[0] = i + 1;
    const ca = aChars[i];
    for (let j = 0; j < bLen; j++) {
      const cb = bChars[j];
      const cost = ca === cb ? 0 : 1;
      let cell = Math.min(
        (prev[j] ?? 0) + cost,
        (prev[j + 1] ?? 0) + 1,
        (curr[j] ?? 0) + 1,
      );
      if (i > 0 && j > 0 && ca === bChars[j - 1] && aChars[i - 1] === cb) {
        cell = Math.min(cell, (prev2[j - 1] ?? 0) + 1);
      }
      curr[j + 1] = cell;
    }
    const tmp = prev2;
    prev2 = prev;
    prev = curr;
    curr = tmp;
  }
  return prev[bLen] ?? 0;
}

/**
 * The first candidate (in iteration order) with the smallest non-zero edit
 * distance to `name` that is at most {@link MAX_SUGGESTION_DISTANCE}.
 * Mirrors the Rust core's suggestion loop.
 */
export function closestName(
  name: string,
  candidates: Iterable<string>,
): string | undefined {
  let best: { candidate: string; dist: number } | undefined;
  for (const candidate of candidates) {
    const dist = levenshteinDistance(name, candidate);
    if (
      dist > 0 &&
      dist <= MAX_SUGGESTION_DISTANCE &&
      (best === undefined || dist < best.dist)
    ) {
      best = { candidate, dist };
    }
  }
  return best?.candidate;
}
