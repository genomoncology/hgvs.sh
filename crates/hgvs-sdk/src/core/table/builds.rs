//! Which genome build a title, a heading or the name of a sheet names.
//!
//! Only whole words count, as they are written. Nothing is joined across a space or a sign but the
//! spellings listed here: "3 months-38 years" and "Supplement 2 Table 4" name no build, although
//! `hs38` and `t2t` are in them once the spaces are gone.

use super::{genes::is_gene, hidden::readings};

const GRCH36: &str = "GRCh36";
const GRCH37: &str = "GRCh37";
const GRCH38: &str = "GRCh38";
const T2T: &str = "T2T-CHM13";

/// Names that nothing else has, in small letters. They count in small and capital letters.
const NAMES: [(&str, &str); 13] = [
    ("hg18", GRCH36),
    ("grch36", GRCH36),
    ("ncbi36", GRCH36),
    ("build36", GRCH36),
    ("hg19", GRCH37),
    ("grch37", GRCH37),
    ("ncbi37", GRCH37),
    ("build37", GRCH37),
    ("hg38", GRCH38),
    ("grch38", GRCH38),
    ("ncbi38", GRCH38),
    ("build38", GRCH38),
    ("chm13", T2T),
];

/// Short names that count only as they stand here. A sample can be called B37 or HS38, and B38 is a
/// tissue type.
const EXACT: [(&str, &str); 8] = [
    ("b36", GRCH36),
    ("hs36", GRCH36),
    ("b37", GRCH37),
    ("hs37", GRCH37),
    ("hs37d5", GRCH37),
    ("b38", GRCH38),
    ("hs38", GRCH38),
    ("T2T", T2T),
];

/// The words that a name can be written in two with, as in "GRCh 37", "hg-19" and "build: 37".
const HALVES: [&str; 4] = ["hg", "grch", "ncbi", "build"];

/// What can follow a name in small letters, as in `hg19pos` and `CHM13v2`.
const ENDINGS: [&str; 12] = [
    "pos",
    "position",
    "chr",
    "chrom",
    "start",
    "end",
    "coord",
    "coords",
    "loc",
    "coordinate",
    "coordinates",
    "v2",
];

/// More words that a short name can be glued to, before or behind it.
const BESIDE: [&str; 12] = [
    "var", "variant", "variants", "mutation", "change", "hgvs", "hgvsg", "genomic", "genome",
    "location", "snp", "snv",
];

/// A word, and the signs between it and the word before.
struct Word<'t> {
    between: &'t str,
    text: &'t str,
}

fn words(text: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(char::is_alphanumeric) {
        let (between, from) = rest.split_at(start);
        let end = from.find(|sign: char| !sign.is_alphanumeric());
        let (text, after) = from.split_at(end.unwrap_or(from.len()));
        words.push(Word { between, text });
        rest = after;
    }
    words
}

/// Whether a name of a build ends where this follows it in the same word.
fn is_end(rest: &str) -> bool {
    let is_patch = || {
        let number = rest.strip_prefix(['p', 'P']).unwrap_or_default();
        !number.is_empty() && number.bytes().all(|sign| sign.is_ascii_digit())
    };
    rest.is_empty()
        || rest.starts_with(char::is_uppercase)
        || ENDINGS.contains(&rest.to_lowercase().as_str())
        || is_patch()
}

/// The build that begins a word.
fn at_start(word: &str) -> Option<&'static str> {
    let find = |(name, build): &(&str, &'static str)| {
        let (start, rest) = word.split_at_checked(name.len())?;
        (start.eq_ignore_ascii_case(name) && is_end(rest)).then_some(*build)
    };
    NAMES.iter().find_map(find)
}

/// The build that a word names: the whole word, or the part from a capital behind a small letter,
/// as in `posHg19`.
fn in_word(word: &str) -> Option<&'static str> {
    if let Some((_, build)) = EXACT.iter().find(|(name, _)| *name == word) {
        return Some(build);
    }
    let mut was_small = true;
    word.char_indices().find_map(|(at, sign)| {
        let begins = at == 0 || was_small && sign.is_uppercase();
        was_small = sign.is_lowercase();
        begins.then(|| at_start(word.get(at..)?)).flatten()
    })
}

/// The build that a word begins or ends with, glued to other letters, as in `POShg19` and
/// `hg19coords`. `SNHG19` is a gene, and `hg190` has another number.
fn glued_to(word: &str) -> Option<&'static str> {
    if is_gene(word) {
        return None;
    }
    let small = word.to_ascii_lowercase();
    let is_ending = |rest: &str| ENDINGS.contains(&rest);
    let long = NAMES.iter().find(|(name, _)| {
        let is_start = |rest: &str| !rest.starts_with(|sign: char| sign.is_ascii_digit());
        small.ends_with(name)
            || small.strip_prefix(name).is_some_and(is_start)
            || small
                .split_once(name)
                .is_some_and(|(_, rest)| is_ending(rest))
    });
    // `CMT2T` is a disease, `T2Tumor` a tumor and `Lab37` a laboratory, so a short name needs a
    // word that we know. Only `t2t` can stand in small letters, because no sample is called so.
    let is_word = |rest: &str| is_ending(rest) || BESIDE.contains(&rest);
    let short = || {
        EXACT.iter().find(|(name, build)| {
            let (word, name) = if *build == T2T {
                (small.as_str(), name.to_ascii_lowercase())
            } else {
                (word, (*name).to_owned())
            };
            let rest = word
                .strip_prefix(&*name)
                .or_else(|| word.strip_suffix(&*name));
            rest.is_some_and(|rest| {
                *build == T2T && rest.is_empty() || is_word(&rest.to_ascii_lowercase())
            })
        })
    };
    long.or_else(short).map(|(_, build)| *build)
}

/// The genome build that a heading seems to name in one word with something else, if it is only
/// one. That is enough to doubt that the column is on another build.
pub(super) fn glued(text: &str) -> Option<&'static str> {
    let in_text = |text: &String| {
        // What whole words say goes first, also if they name two builds.
        if !named(text).is_empty() {
            return None;
        }
        let words = words(text);
        let two = words.iter().zip(words.iter().skip(1)).enumerate();
        let two = two.filter(|(at, (word, next))| {
            // As in `POSGRCh 37`, `hg.19` and `build #37`. A building can be rebuilt, and mercury is
            // measured in mm Hg.
            let small = word.text.to_ascii_lowercase();
            let before = at.checked_sub(1).and_then(|at| words.get(at));
            let is_mercury = small.ends_with("mmhg")
                || small == "hg" && before.is_some_and(|word| word.text == "mm");
            let is_half = HALVES.contains(&small.as_str())
                || small.ends_with("grch")
                || small.ends_with("ncbi")
                || word.text.ends_with("hg");
            let is_near = next.between.chars().count() <= 3 && !next.between.contains([',', ';']);
            is_half && !is_mercury && is_near
        });
        let two = two
            .map(|(_, pair)| pair)
            .map(|(word, next)| format!("{}{}", word.text, next.text));
        let all = words.iter().map(|word| word.text.to_owned()).chain(two);
        let said: Vec<_> = all.filter_map(|word| glued_to(&word)).collect();
        let first = *said.first()?;
        said.iter().all(|build| *build == first).then_some(first)
    };
    readings(text).iter().find_map(in_text)
}

/// The genome build that a text names, if it names only one.
pub(super) fn build_of(text: &str) -> Option<&'static str> {
    readings(text).iter().find_map(|text| {
        let said = named(text);
        let first = said.first()?;
        said.iter().all(|build| build == first).then_some(*first)
    })
}

/// The build that only a number names.
fn by_number(number: &str) -> Option<&'static str> {
    match number {
        "36" | "18" => Some(GRCH36),
        "37" | "19" => Some(GRCH37),
        "38" => Some(GRCH38),
        _ => None,
    }
}

/// The build that a cell names in a column about builds, where a number is enough, also as `37.0`.
pub(super) fn build_in_cell(cell: &str) -> Option<&'static str> {
    by_number(cell.strip_suffix(".0").unwrap_or(cell)).or_else(|| build_of(cell))
}

/// Heading in lowercase with only letters and digits, and one known build name taken off the end.
pub(super) fn without_build(heading: &str) -> String {
    let only = heading.chars().filter(|sign| sign.is_alphanumeric());
    let key: String = only.map(|sign| sign.to_ascii_lowercase()).collect();
    let mut names = NAMES.iter().chain(&EXACT);
    let cut = build_of(heading)
        .or_else(|| glued(heading))
        .and_then(|_| names.find_map(|(name, _)| key.strip_suffix(&name.to_ascii_lowercase())));
    cut.map_or(key.clone(), str::to_owned)
}

/// Whether a name can be written in two words with this between them.
fn is_joint(between: &str) -> bool {
    matches!(between, " " | "\u{a0}" | "-" | "_" | ": ")
}

/// Every build that a text names with a whole word.
fn named(text: &str) -> Vec<&'static str> {
    let words = words(text);
    let mut said: Vec<&'static str> = Vec::new();
    let mut before = "";
    for (at, word) in words.iter().enumerate() {
        let next = words.get(at + 1);
        let half = word.text.to_lowercase();
        let whole = next.filter(|next| {
            // The height of mercury isn't a build, as in "120 mm Hg".
            HALVES.contains(&half.as_str())
                && !(half == "hg" && before == "mm")
                && is_joint(next.between)
        });
        let whole = whole.and_then(|next| at_start(&format!("{half}{}", next.text)));
        if let Some(build) = whole.or_else(|| in_word(word.text)) {
            said.push(build);
            // The other of two builds is often only its number, as in "GRCh37/38".
            let after = words.get(at + if whole.is_some() { 2 } else { 1 });
            let after = after.filter(|after| after.between == "/");
            said.extend(after.and_then(|after| by_number(after.text)));
        }
        before = word.text;
    }
    said
}
