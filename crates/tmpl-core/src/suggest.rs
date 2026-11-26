//! Bounded optimal-string-alignment Damerau-Levenshtein similarity for `"did you mean"` hints.
//!
//! Counts adjacent character transpositions (e.g. `endfi` <-> `endif`, `itn` <-> `int`,
//! `u23` <-> `u32`) as edit distance `1` and matches case-insensitively first with exact-case
//! tie-breaking.

use alloc::{format, string::String, vec, vec::Vec};

/// Computes the bounded Damerau-Levenshtein (optimal string alignment) distance between `a` and
/// `b`, returning `max_dist + 1` as soon as the true distance is proven to exceed `max_dist`.
#[must_use]
pub fn edit_distance_bounded(a: &str, b: &str, max_dist: usize) -> usize {
    let cutoff = max_dist.saturating_add(1);
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m.abs_diff(n) > max_dist {
        return cutoff;
    }
    let row_len = n.saturating_add(1);
    let mut prev2: Vec<usize> = vec![0; row_len];
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr: Vec<usize> = vec![0; row_len];
    for (i, &ca) in a_chars.iter().enumerate() {
        let i1 = i.saturating_add(1);
        if let Some(first) = curr.first_mut() {
            *first = i1;
        }
        let mut row_min = i1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let j1 = j.saturating_add(1);
            let cost = usize::from(ca != cb);
            let del = prev.get(j1).copied().unwrap_or(max_dist).saturating_add(1);
            let ins = curr.get(j).copied().unwrap_or(max_dist).saturating_add(1);
            let sub = prev
                .get(j)
                .copied()
                .unwrap_or(max_dist)
                .saturating_add(cost);
            let mut val = del.min(ins).min(sub);
            if i > 0 && j > 0 && a_chars.get(i - 1) == Some(&cb) && b_chars.get(j - 1) == Some(&ca)
            {
                let trans = prev2
                    .get(j - 1)
                    .copied()
                    .unwrap_or(max_dist)
                    .saturating_add(1);
                val = val.min(trans);
            }
            if let Some(slot) = curr.get_mut(j1) {
                *slot = val;
            }
            row_min = row_min.min(val);
        }
        if row_min > max_dist {
            return cutoff;
        }
        core::mem::swap(&mut prev2, &mut prev);
        core::mem::swap(&mut prev, &mut curr);
    }
    prev.get(n).copied().unwrap_or(cutoff)
}

/// Returns the closest candidate in `candidates` within edit distance `<= 2` (or `<= 1` for short
/// 2–3 character inputs), skipping empty, identical, and `"<none>"` entries.
///
/// Matches case-insensitively first and breaks ties using exact-case edit distance.
#[must_use]
pub fn closest_match<'a, I>(input: &str, candidates: I) -> Option<&'a str>
where
    I: IntoIterator<Item = &'a str>,
{
    let trimmed = input.trim();
    let len = trimmed.chars().count();
    if len < 2 {
        return None;
    }
    let max_dist: usize = if len <= 3 { 1 } else { 2 };
    let input_lower = trimmed.to_ascii_lowercase();
    let mut best: Option<(&'a str, usize, usize)> = None;
    for raw_cand in candidates {
        let cand = raw_cand.trim();
        if cand.is_empty() || cand == trimmed || cand == "<none>" {
            continue;
        }
        let cand_lower = cand.to_ascii_lowercase();
        let lower_dist = edit_distance_bounded(&input_lower, &cand_lower, max_dist);
        if lower_dist > max_dist {
            continue;
        }
        let exact_dist = edit_distance_bounded(trimmed, cand, max_dist.saturating_add(len));
        let replace = match best {
            None => true,
            Some((_prev, best_lo, best_ex)) => (lower_dist, exact_dist) < (best_lo, best_ex),
        };
        if replace {
            best = Some((cand, lower_dist, exact_dist));
        }
    }
    best.map(|(cand, _, _)| cand)
}

/// Returns the closest candidate using strict exact-case Damerau-Levenshtein distance `<= max_dist`.
#[must_use]
pub fn closest_exact<'a, I>(input: &str, candidates: I, max_dist: usize) -> Option<&'a str>
where
    I: IntoIterator<Item = &'a str>,
{
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut best: Option<(&'a str, usize)> = None;
    for raw in candidates {
        let cand = raw.trim();
        if cand.is_empty() || cand == trimmed {
            continue;
        }
        let d = edit_distance_bounded(trimmed, cand, max_dist);
        if d <= max_dist && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((cand, d));
        }
    }
    best.map(|(c, _)| c)
}

/// Formats `"; did you mean `X`?"` when non-numeric `input` closely matches an item in `csv`.
#[must_use]
pub fn did_you_mean_csv(input: &str, csv: &str) -> String {
    let trimmed = input.trim();
    if trimmed
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_digit() || b == b'-' || b == b'+')
    {
        return String::new();
    }
    let candidates = csv
        .split(',')
        .map(|s| s.trim().trim_matches('`').trim_matches('"'));
    match closest_match(trimmed, candidates) {
        Some(best) => format!("; did you mean `{best}`?"),
        None => String::new(),
    }
}
