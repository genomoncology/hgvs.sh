//! Signs in a cell that nobody sees.
//!
//! Most of them only say where a line can break, and are dropped. But many a PDF gives a soft hyphen
//! for a minus, and then `c.529-8C>T` looks like `c.5298C>T`, which is another variant. Where a sign
//! can be such a loss it stays, no grammar reads it, and the row says so. The service refuses a soft
//! hyphen and an invisible plus in the same way. The other signs below it drops, so here they count
//! for more.
//!
//! | Sign | What it can hide |
//! |---|---|
//! | Soft hyphen | A lost minus |
//! | Invisible plus, times and separator | A lost `+`, `*` or `,`, as formulas have them |
//! | Right-to-left override, Arabic letter mark | Digits that are shown in another order |
//! | Zero-width spaces and joiners, other marks of direction, variation selectors, byte order mark | Nothing: they never stand for a sign, and the digits around them are shown as they are read |

/// The most signs before and behind a hidden one that a note repeats.
const AROUND: usize = 24;
/// How each note about a hidden sign begins.
const BEGIN: &str = "A hidden sign stands in this name";

/// What a hidden sign can stand for.
fn meant(sign: char) -> Option<char> {
    match sign {
        '\u{ad}' => Some('-'),
        '\u{2062}' => Some('*'),
        '\u{2063}' => Some(','),
        '\u{2064}' => Some('+'),
        _ => None,
    }
}

/// Whether numbers behind this sign are shown in another order than they are stored in.
fn turns(sign: char) -> bool {
    matches!(sign, '\u{61c}' | '\u{202e}')
}

/// Whether nobody sees this sign, and it can still change what a name means.
pub(super) fn is_hidden(sign: char) -> bool {
    meant(sign).is_some() || turns(sign)
}

fn is_unseen(sign: char) -> bool {
    matches!(
        sign,
        '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202d}'
            | '\u{2060}' | '\u{2061}'
            | '\u{2065}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
    )
}

/// Whether everybody sees this sign.
pub(super) fn is_seen(sign: char) -> bool {
    !is_unseen(sign) && !is_hidden(sign)
}

/// Whether a sign that stands before a number only shows where a line can break: inside a word, as
/// in `NM_|012213` or `Val|600Glu`, or behind a sign that everybody sees. `529|8C>T` and `c.|8C>T`
/// can have lost a minus, and so can `T|87C` and `Met1ext|5`.
fn only_breaks(seen: &[char]) -> bool {
    if seen.ends_with(&['e', 'x', 't']) {
        return false;
    }
    let mut back = seen.iter().rev().copied();
    let last = back.next();
    let ends_word = |sign: Option<char>| sign.is_some_and(char::is_alphabetic);
    match last {
        Some('-' | '+' | '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2212}') => true,
        Some('_') => ends_word(back.next()),
        // The version in `NM_012213.|3`.
        Some('.') => back.next().is_some_and(|sign| sign.is_ascii_digit()),
        Some(sign) if "ACGTacgt".contains(sign) => ends_word(back.next()),
        last => ends_word(last),
    }
}

/// The text without the signs that nobody sees. One that can change the meaning stays.
pub(super) fn visible(cell: &str) -> Vec<char> {
    let signs = cell.chars().filter(|sign| !is_unseen(*sign));
    let signs: Vec<char> = signs.collect();
    if !signs.iter().any(|sign| is_hidden(*sign)) {
        return signs;
    }
    // Whether a number follows, also behind a space, and whether a letter or digit follows at once.
    let mut follows = Vec::with_capacity(signs.len());
    let (mut is_number, mut is_attached) = (false, false);
    for sign in signs.iter().rev().copied() {
        follows.push((is_number, is_attached));
        if !is_hidden(sign) {
            is_attached = sign.is_alphanumeric();
            if !sign.is_whitespace() {
                is_number = sign.is_ascii_digit() || matches!(sign, '(' | '?');
            }
        }
    }
    let mut seen = Vec::with_capacity(signs.len());
    for (sign, (is_number, is_attached)) in signs.into_iter().zip(follows.into_iter().rev()) {
        // `c.- 529C>T` is one name, with a hidden minus too.
        if sign.is_whitespace() && seen.last().is_some_and(|sign| is_hidden(*sign)) {
            continue;
        }
        let stays = if turns(sign) {
            is_attached && seen.last().is_some_and(|sign: &char| !sign.is_whitespace())
        } else {
            meant(sign).is_none() || is_number && !only_breaks(&seen)
        };
        if stays {
            seen.push(sign);
        }
    }
    seen
}

/// The same as a text, for a heading or a word.
pub(super) fn plain(text: &str) -> String {
    visible(text).into_iter().collect()
}

/// A heading or a title in each way that a person can see it: with its hidden signs, and without.
pub(super) fn readings(text: &str) -> [String; 2] {
    let seen = |sign: &char| !is_unseen(*sign) && !turns(*sign);
    let signs = || text.chars().filter(seen);
    [
        signs()
            .map(|sign| meant(sign).unwrap_or(sign))
            .collect::<String>(),
        signs().filter(|sign| meant(*sign).is_none()).collect(),
    ]
}

/// A part of a cell for a note, where a person has to see each sign.
pub(super) fn marked(text: &str) -> String {
    text.replace(is_hidden, "<hidden sign>")
}

/// What to say about a name with a hidden sign, with both ways to read it.
pub(super) fn note(name: &str) -> Option<String> {
    let at = name.chars().position(is_hidden)?;
    let from = at.saturating_sub(AROUND);
    let mut part: String = name.chars().skip(from).take(at - from + AROUND).collect();
    if from > 0 {
        part.insert(0, '\u{2026}');
    }
    if name.chars().count() > at + AROUND {
        part.push('\u{2026}');
    }
    if part.contains(turns) {
        return Some(format!(
            "{BEGIN}, and it changes the order in which other signs are shown. Type {} again as it should be.",
            marked(&part)
        ));
    }
    let lost = if part.contains('\u{ad}') {
        "minus"
    } else {
        "sign"
    };
    let [with, without] = readings(&part);
    Some(format!(
        "{BEGIN}, and it can be a lost {lost}. Write {with} or {without}, whichever is meant."
    ))
}

/// The same for the first word of a cell with such a sign.
pub(super) fn note_of(cell: &str) -> Option<String> {
    let text = plain(cell);
    let is_between = |sign: char| sign.is_whitespace() || matches!(sign, ';' | ',');
    text.split(is_between).find_map(note)
}

/// Whether a text says already that a sign is hidden.
pub(super) fn is_said(text: &str) -> bool {
    text.starts_with(BEGIN)
}
