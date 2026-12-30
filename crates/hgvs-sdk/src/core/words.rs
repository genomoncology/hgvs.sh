//! Showing a person what they typed, and guessing what they meant.

use std::path::Path;

const EXCERPT_CHARS: usize = 80;

/// Someone's text cut to 80 characters, with control characters as spaces, for a message.
pub fn excerpt(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(EXCERPT_CHARS + 3));
    let mut chars = raw.chars();
    for ch in chars.by_ref().take(EXCERPT_CHARS) {
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    if chars.next().is_some() {
        out.push_str("...");
    }
    out
}

/// The whole path of a file for a message. Each sign that could change what a terminal shows, or that
/// nobody sees, is a space: escape codes, line breaks, signs that turn the text and unseen ones.
pub fn shown_path(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.chars()
        .map(|sign| if is_harmful(sign) { ' ' } else { sign })
        .collect()
}

/// A control or hidden sign that must not pass through a displayed name.
pub fn is_harmful(sign: char) -> bool {
    sign.is_control()
        || matches!(
            sign,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{17b4}'
                | '\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

fn osa_distance(a: &str, b: &str) -> usize {
    let left: Vec<char> = a.chars().collect();
    let right: Vec<char> = b.chars().collect();
    let m = left.len();
    let n = right.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let width = n + 1;
    let mut dp = vec![0usize; (m + 1) * width];
    for i in 0..=m {
        if let Some(cell) = dp.get_mut(i * width) {
            *cell = i;
        }
    }
    for j in 0..=n {
        if let Some(cell) = dp.get_mut(j) {
            *cell = j;
        }
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(left.get(i - 1) != right.get(j - 1));
            let del = dp.get((i - 1) * width + j).copied().unwrap_or(usize::MAX) + 1;
            let ins = dp.get(i * width + (j - 1)).copied().unwrap_or(usize::MAX) + 1;
            let sub = dp
                .get((i - 1) * width + (j - 1))
                .copied()
                .unwrap_or(usize::MAX)
                + cost;
            let mut best = del.min(ins).min(sub);
            if i > 1
                && j > 1
                && left.get(i - 1) == right.get(j - 2)
                && left.get(i - 2) == right.get(j - 1)
            {
                let trans = dp
                    .get((i - 2) * width + (j - 2))
                    .copied()
                    .unwrap_or(usize::MAX)
                    + 1;
                best = best.min(trans);
            }
            if let Some(cell) = dp.get_mut(i * width + j) {
                *cell = best;
            }
        }
    }
    dp.get(m * width + n).copied().unwrap_or(usize::MAX)
}

/// The candidate closest to what was typed, if one is close enough.
pub(crate) fn nearest_match<'a>(input: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let needle = input.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    let mut best: Option<(&'a str, usize)> = None;
    for &cand in candidates {
        let lower = cand.to_ascii_lowercase();
        if let Some((_, suffix)) = lower.rsplit_once('.')
            && suffix == needle
        {
            return Some(cand);
        }
        // With two of its three letters changed, `mid` is no better a guess than any other word.
        let max_dist = match cand.len() {
            ..=3 => 1,
            length => (length / 3).clamp(2, 4),
        };
        // A service can advertise long paths. Don't build a distance matrix for
        // a name that cannot be close or would take unbounded space.
        if needle.len().max(lower.len()) > 256 {
            continue;
        }
        let dist = osa_distance(&needle, &lower);
        if dist <= max_dist && dist <= needle.len() {
            let better = match best {
                None => true,
                Some((_, prev)) => dist < prev,
            };
            if better {
                best = Some((cand, dist));
            }
        }
    }
    best.map(|(cand, _)| cand)
}
