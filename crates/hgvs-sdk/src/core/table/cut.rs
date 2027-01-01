//! Finding the names of variants in the text of a cell. We only cut: the service reads the spelling.
//! A cut never leaves out something that can belong to a change, because that could change its
//! meaning. The cell then has a problem that a person has to solve, and nothing of it is sent.

use super::{
    genes::is_gene,
    grammar,
    hidden::{self, is_hidden, visible},
};
use std::{borrow::Cow, ops::Range};

/// A DNA change in a cell, with what the cell says about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Found {
    /// The accession in front of it, or in front of an earlier one in the cell.
    pub(super) reference: Option<String>,
    /// A whole printed row, already complete without a gene or transcript.
    pub(super) address: Option<super::place::Address>,
    /// The word in front of it, which is a gene, a person or anything else.
    pub(super) before: Option<String>,
    /// Written anew by the grammar, or as it stands in the cell if there is a problem.
    pub(super) change: String,
    pub(super) protein: Option<String>,
    /// Whether the change names bases of the reference.
    pub(super) has_bases: bool,
    /// Why the change can't be asked for.
    pub(super) problem: Option<String>,
    /// Whether the cell had no `g.` and `short` put it in. Such a change doesn't choose a column.
    pub(super) rewritten: bool,
}

impl Found {
    /// A protein change alone.
    pub(super) fn only(protein: String) -> Self {
        Self {
            protein: Some(protein),
            ..Self::default()
        }
    }
}

/// The most signs of a cell that a note repeats.
const SHOWN: usize = 40;

/// A text for a note with all of its signs.
pub(super) fn whole(text: &str) -> String {
    hidden::marked(&one_space(text))
}

/// A text of the table for a note.
pub(super) fn shown(text: &str) -> String {
    let text = whole(text);
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}\u{2026}", text.get(..end).unwrap_or_default()),
        None => text,
    }
}

/// Words that look like genes and aren't.
const NO_GENE: &[&str] = &[
    "NA", "ND", "NO", "NONE", "NOT", "YES", "LP", "LB", "VUS", "HET", "HOM", "HEMI", "WT", "NEW",
    "NR", "NM", "NP", "NC", "DNA", "CDNA", "RNA", "GENE", "EXON", "SNV", "SNP", "INDEL", "AD",
    "AR", "XL", "XLR", "XLD",
];
/// Genes whose names say something else outside of the column of genes: mutant, insertion, a frequency,
/// a hazard ratio and a genotype. In front of a change they are still genes.
const OTHER_MEANING: [&str; 5] = ["MUT", "INS", "MAF", "HR", "GC"];
const KEYWORDS: [&str; 5] = ["del", "dup", "ins", "inv", "con"];
/// Signs that point to a footnote.
const MARKS: [char; 7] = ['*', '†', '‡', '§', '#', '¶', '^'];

struct Text<'a>(&'a [char]);

fn is_dash(sign: char) -> bool {
    matches!(
        sign,
        '-' | '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2212}'
    )
}

/// A hidden sign that can be a lost minus counts too, so that a cut never ends before it.
fn is_place(sign: char) -> bool {
    sign.is_ascii_digit()
        || is_dash(sign)
        || matches!(sign, '_' | '+' | '*' | '?')
        || is_hidden(sign)
}

fn is_base(sign: char) -> bool {
    matches!(sign.to_ascii_uppercase(), 'A' | 'C' | 'G' | 'T' | 'U' | 'N')
}

impl Text<'_> {
    fn at(&self, at: usize) -> Option<char> {
        self.0.get(at).copied()
    }

    fn before(&self, at: usize) -> Option<char> {
        at.checked_sub(1).and_then(|at| self.at(at))
    }

    fn part(&self, from: usize, to: usize) -> String {
        self.0.get(from..to).unwrap_or_default().iter().collect()
    }

    fn while_(&self, mut at: usize, is: impl Fn(char) -> bool) -> usize {
        while self.at(at).is_some_and(&is) {
            at += 1;
        }
        at
    }

    fn after_space(&self, at: usize) -> usize {
        self.while_(at, char::is_whitespace)
    }

    /// The end of a run of bases, all in capitals or all in small letters.
    fn bases(&self, at: usize) -> usize {
        let small = self.at(at).is_some_and(|sign| sign.is_ascii_lowercase());
        self.while_(at, |sign| {
            is_base(sign) && sign.is_ascii_lowercase() == small
        })
    }

    fn arrow(&self, at: usize) -> Option<usize> {
        match (self.at(at)?, self.at(at + 1)) {
            ('>' | '\u{2192}', _) => Some(at + 1),
            ('-', Some('>')) => Some(at + 2),
            _ => None,
        }
    }

    fn keyword(&self, at: usize) -> Option<usize> {
        let word = self.part(at, at + 3).to_ascii_lowercase();
        KEYWORDS.contains(&word.as_str()).then_some(at + 3)
    }

    /// Whether a word ends here.
    fn ends(&self, at: usize) -> bool {
        self.at(at).is_none_or(|sign| !sign.is_alphanumeric())
    }

    /// Where a DNA change begins: behind `c.` and its like, if a place or a bracket follows.
    fn begins(&self, at: usize) -> Option<usize> {
        if !matches!(self.at(at)?, 'c' | 'C' | 'g' | 'n' | 'm')
            || self.at(at + 1) != Some('.')
            || self.before(at).is_some_and(char::is_alphanumeric)
        {
            return None;
        }
        let start = self.after_space(at + 2);
        let first = self.at(start)?;
        (is_place(first) || matches!(first, '(' | '[')).then_some(start)
    }

    fn place(&self, mut at: usize) -> usize {
        let mut open = 0_usize;
        while let Some(sign) = self.at(at) {
            match sign {
                '(' if self.at(at + 1).is_some_and(is_place) => open += 1,
                ')' if open > 0 => open -= 1,
                // An arrow of two signs belongs to the bases.
                '-' if self.at(at + 1) == Some('>') => break,
                _ if is_place(sign) => {}
                _ => break,
            }
            at += 1;
        }
        at
    }

    /// The end of a change from its place on, if it is whole.
    fn change(&self, start: usize) -> Option<usize> {
        let place = self.place(start);
        let mut at = self.after_space(place);
        if place == start {
            return None;
        }
        if self.at(at) == Some('=') {
            return Some(at + 1);
        }
        let from = self.bases(at);
        if from > at {
            let arrow = self.arrow(self.after_space(from))?;
            let to = self.after_space(arrow);
            let end = self.bases(to);
            return (end > to).then_some(end);
        }
        let mut end = None;
        while let Some(after) = self.keyword(at) {
            let attached = self
                .bases(after)
                .max(self.while_(after, |sign| sign.is_ascii_digit()));
            let spaced = self.after_space(after);
            let far = self.bases(spaced);
            let is_capital = self
                .at(spaced)
                .is_some_and(|sign| sign.is_ascii_uppercase());
            let is_end = self.ends(far) || self.keyword(far).is_some();
            // The `c` of a `c.` that follows without a space is no base.
            let is_next = self.at(attached) == Some('.')
                && self
                    .before(attached)
                    .is_some_and(|sign| sign.is_ascii_lowercase());
            let attached = if is_next { attached - 1 } else { attached };
            let stop = if attached > after {
                attached
            } else if is_capital && far > spaced && is_end {
                far
            } else {
                after
            };
            end = Some(stop);
            at = self.after_space(stop);
        }
        end
    }

    /// Whether something at `at` still belongs to the word before it.
    fn goes_on(&self, at: usize) -> bool {
        let Some(sign) = self.at(at) else {
            return false;
        };
        let next = self.at(at + 1);
        match sign {
            'p' if next == Some('.') => false,
            _ if sign.is_alphanumeric() || is_hidden(sign) => true,
            '>' | '_' | '+' | '=' | '[' | '\u{2192}' | '?' => true,
            '/' | '|' => {
                let end = self.bases(at + 1);
                // The `c` of a next `c.` isn't a base.
                end > at + 1 && self.ends(end) && self.at(end) != Some('.')
            }
            '(' => {
                let end = self.bases(at + 1);
                next.is_some_and(is_place) || end > at + 1 && self.at(end) == Some(')')
            }
            _ => is_dash(sign) && next.is_some_and(char::is_alphanumeric),
        }
    }

    fn word_end(&self, at: usize) -> usize {
        self.while_(at, |sign| {
            !sign.is_whitespace() && !matches!(sign, ';' | ',')
        })
    }

    /// The end of the change that starts here, cut or as a whole word.
    fn end(&self, start: usize) -> usize {
        match self.change(start) {
            Some(end) if !self.goes_on(end) => end,
            found => self.word_end(found.unwrap_or(start)),
        }
    }

    /// What follows a change and may belong to it: a size, more bases or another base.
    fn hanging(&self, start: usize, end: usize) -> Option<String> {
        let change = self.part(start, end);
        let next = self.after_space(end);
        let word_end = self.while_(next, |sign| {
            !sign.is_whitespace() && !matches!(sign, ';' | ',')
        });
        let word = self.part(next, word_end);
        let size = size(&change);
        let bare = change.to_ascii_lowercase();
        if ["del", "dup", "ins", "inv"]
            .iter()
            .any(|key| bare.ends_with(key))
        {
            let number = word.trim_start_matches('(');
            let digits = number.trim_start_matches(|sign: char| sign.is_ascii_digit());
            let count = number
                .get(..number.len() - digits.len())
                .unwrap_or_default();
            if !count.is_empty() {
                return (count.parse().ok() != size).then_some(word);
            }
            let bases = word.trim_matches(['(', ')']);
            let is_bases = bases.len() > 2 && bases.chars().all(is_base);
            return (is_bases && Some(bases.len()) != size).then_some(word);
        }
        if let Some(bases) = deleted(&without_spaces(&change))
            && size.is_some_and(|size| size != bases)
        {
            return Some(change);
        }
        if !change.contains(['>', '\u{2192}']) {
            return None;
        }
        let mut other = next;
        if matches!(self.at(next), Some('/' | '|' | ',' | ';' | '&' | '+')) {
            other = next + 1;
        } else if ["or", "and"].contains(&word.to_ascii_lowercase().as_str()) {
            other = word_end;
        }
        let other = self.after_space(other);
        let far = self.bases(other);
        let is_base = other > next && far > other && self.ends(far) && self.at(far) != Some('.');
        is_base.then(|| self.part(next, far))
    }

    /// Changes without a `c.` in front between two places, such as `35G>T` in `c.34G>A;35G>T`.
    fn bare_changes(&self, from: usize, to: usize) -> Vec<Range<usize>> {
        let (mut found, mut at) = (Vec::new(), from);
        while at < to {
            let is_start = at == 0
                || self.before(at).is_some_and(|sign| {
                    sign.is_whitespace() || matches!(sign, ';' | ',' | '/' | '(' | '[' | '&' | '+')
                });
            let place = self.place(at);
            let has_digit = self
                .part(at, place)
                .contains(|sign: char| sign.is_ascii_digit());
            // A longer number is a place on a chromosome.
            let is_short =
                place - at <= 20 && self.while_(at, |sign| sign.is_ascii_digit()) - at <= 6;
            let is_attached = self.at(place).is_some_and(|sign| !sign.is_whitespace());
            let end = self
                .change(at)
                .filter(|end| *end > place && self.ends(*end));
            match end.filter(|_| is_start && has_digit && is_short && is_attached) {
                Some(end) => {
                    found.push(at..end);
                    at = end;
                }
                None => at += 1,
            }
        }
        found
    }

    /// The parts of `[34G>A];[35G>A]` or `[34G>A;35G>A]`, and the end of all of them.
    fn alleles(&self, mut at: usize) -> Option<(Vec<String>, usize)> {
        let mut parts = Vec::new();
        let mut end = at;
        while self.at(at) == Some('[') {
            let close = self.while_(at + 1, |sign| !matches!(sign, '[' | ']'));
            if self.at(close) != Some(']') {
                return None;
            }
            let inside = self.part(at + 1, close).replace("(;)", ";");
            parts.extend(inside.split(';').map(|part| part.trim().to_owned()));
            end = close + 1;
            at = self.while_(end, |sign| {
                sign.is_whitespace() || matches!(sign, ';' | '+' | '(' | ')')
            });
        }
        Some((parts, end))
    }

    /// Where a protein change begins and ends, from `at` up to `stop`.
    fn protein(&self, at: usize, stop: usize) -> Option<(String, Range<usize>)> {
        let begins = |at: &usize| {
            matches!(self.at(*at), Some('p' | 'P'))
                && self.at(at + 1) == Some('.')
                && self.before(*at).is_none_or(|sign| !sign.is_alphabetic())
        };
        let start = (at..stop).find(begins)?;
        let from = self.after_space(start + 2);
        let mut open = 0_usize;
        let mut end = from;
        while let Some(sign) = self.at(end) {
            match sign {
                '(' | '[' => open += 1,
                ')' | ']' if open > 0 => open -= 1,
                _ if sign.is_alphanumeric() || is_hidden(sign) => {}
                '*' | '=' | '?' | '_' | '>' => {}
                _ => break,
            }
            end += 1;
        }
        // `p.12G/S` and `p.(12-13insSer)` are one word, but a `c.` or `p.` behind a slash is new.
        let goes_on = match self.at(end) {
            Some('/') => self.at(end + 2) != Some('.'),
            Some(sign) => is_dash(sign),
            None => false,
        };
        if goes_on && self.at(end + 1).is_some_and(char::is_alphanumeric) {
            end = self.word_end(end);
        }
        Some((self.part(from, end), start..end))
    }
}

fn has_number(text: &str) -> bool {
    text.contains(|sign: char| sign.is_ascii_digit())
}

fn one_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How many bases lie from the first place of a change to its last, if both are in one exon.
fn size(change: &str) -> Option<usize> {
    let is_place = |sign: char| sign.is_ascii_digit() || sign == '_';
    let end = change.find(|sign| !is_place(sign))?;
    let place = change.get(..end)?;
    let (first, last) = place.split_once('_').unwrap_or((place, place));
    let (first, last) = (first.parse::<usize>().ok()?, last.parse::<usize>().ok()?);
    last.checked_sub(first).map(|size| size + 1)
}

/// How many bases a change says are deleted or doubled, by their number or written out.
fn deleted(change: &str) -> Option<usize> {
    let at = change.find("del").or_else(|| change.find("dup"))?;
    let rest = change.get(at + 3..)?;
    let number = rest.trim_start_matches('(');
    let end = number.find(|sign: char| !sign.is_ascii_digit());
    if let Ok(count) = number.get(..end.unwrap_or(number.len()))?.parse() {
        return Some(count);
    }
    let end = rest.find(|sign| !is_base(sign)).unwrap_or(rest.len());
    (end > 0).then_some(end)
}

/// A change without the spaces that some papers put into it.
fn without_spaces(text: &str) -> String {
    text.split_whitespace().collect()
}

/// Why a part of a cell can't be sent, if it can't.
fn problem(kind: &str, change: &str, hanging: Option<&str>, is_read: bool) -> Option<String> {
    let written = format!("{kind}.{change}");
    if let Some(note) = hidden::note(&written) {
        return Some(note);
    }
    if let Some(rest) = hanging {
        let rest = shown(rest);
        return Some(if rest == *change {
            format!(
                "{} names another number of bases than its places do, so it wasn't sent.",
                shown(&written)
            )
        } else {
            format!(
                "'{rest}' follows {} and may belong to it, so nothing was sent. Write the whole change in one piece.",
                shown(&written)
            )
        });
    }
    (!is_read).then(|| {
        format!(
            "'{}' has signs that we don't know in a DNA change, so it wasn't sent.",
            shown(&written)
        )
    })
}

/// The changes of a part of a cell that have no `c.` in front.
fn bare(text: &Text<'_>, from: usize, to: usize, read: &mut Vec<Range<usize>>) -> Vec<Found> {
    let places = text.bare_changes(from, to);
    read.extend(places.iter().cloned());
    let changes = places.into_iter().map(|at| text.part(at.start, at.end));
    let found = changes.map(|change| Found {
        problem: Some(no_letter(&change, "c", "a change on the transcript")),
        change,
        ..Found::default()
    });
    found.collect()
}

fn no_letter(change: &str, letter: &str, what: &str) -> String {
    if let Some(note) = hidden::note(&format!("{letter}.{change}")) {
        return note;
    }
    let change = shown(change);
    format!(
        "'{change}' has no {letter}. in front, so it wasn't sent. Write {letter}.{change} if it's {what}."
    )
}

/// Why a cell without a change that we read holds none, if it holds something close to one.
pub(super) fn nearly(cell: &str) -> Option<String> {
    let signs = visible(cell);
    let text = Text(&signs);
    // The end of `IVS2+1G>A` isn't a change of its own.
    let is_whole = |at: &Range<usize>| text.before(at.start) != Some('+');
    let mut changes = text
        .bare_changes(0, signs.len())
        .into_iter()
        .filter(is_whole);
    let found = changes.next().map(|at| text.part(at.start, at.end));
    let found = found.map(|change| no_letter(&change, "c", "a change on the transcript"));
    let protein = || {
        let word = bare_proteins(&signs).into_iter().next()?;
        let word: String = signs.get(word)?.iter().collect();
        Some(no_letter(&word, "p", "a protein change"))
    };
    found.or_else(protein)
}

/// Words that can stand beside a change without changing what it means.
const USUAL: &[&str] = &[
    "het",
    "hom",
    "hemi",
    "heterozygous",
    "homozygous",
    "hemizygous",
    "heterozygote",
    "homozygote",
    "heterozygosity",
    "homozygosity",
    "compound",
    "novel",
    "new",
    "known",
    "de",
    "novo",
    "and",
    "or",
    "allele",
    "mutation",
    "variant",
    "exon",
    "intron",
    "ex",
    "int",
    "splice",
    "splicing",
    "site",
    "donor",
    "acceptor",
    "intronic",
    "exonic",
    "noncoding",
    "missense",
    "nonsense",
    "frameshift",
    "in-frame",
    "inframe",
    "synonymous",
    "silent",
    "truncating",
    "stop",
    "gained",
    "start",
    "lost",
    "loss",
    "deletion",
    "duplication",
    "insertion",
    "indel",
    "maternal",
    "paternal",
    "germline",
    "somatic",
    "pathogenic",
    "likely",
    "benign",
    "vus",
    "unknown",
    "none",
    "na",
    "n.a.",
    "nd",
    "wt",
    "dna",
    "cdna",
    "protein",
    "no",
    "p.",
    "c.",
    "r.",
    "r.spl",
    "p",
    "c",
    "r",
    "spl",
    "0",
];

/// Words that a number can follow.
const PARTS: [&str; 4] = ["exon", "intron", "ex", "int"];

/// Whether a sign ends a word that can be an rs number. In `ref_rs334_x` and `rs33.4` there is none.
fn ends_number(sign: char) -> bool {
    sign.is_whitespace() || ",;/()[]{}".contains(sign)
}

/// A number on its own must be legible without removing hidden signs.
pub(super) fn lone_number(cell: &str) -> Option<String> {
    let word = cell.trim();
    if !(3..=12).contains(&word.len())
        || !word.is_ascii()
        || !word.get(..2)?.eq_ignore_ascii_case("rs")
    {
        return None;
    }
    rs_number(word)
}

/// The rs number that a whole word is, in small letters. `RS1` is a gene.
fn rs_number(word: &str) -> Option<String> {
    let word: String = visible(word).into_iter().collect();
    let small = word.to_lowercase();
    let digits = small.strip_prefix("rs")?;
    let is_number =
        (1..=10).contains(&digits.len()) && digits.bytes().all(|sign| sign.is_ascii_digit());
    (is_number && !is_gene(&word)).then_some(small)
}

/// Whether the cell has an rs number with `rs` in small letters, as dbSNP writes it.
pub(super) fn has_small(cell: &str) -> bool {
    let is_small = |word: &str| visible(word).starts_with(&['r', 's']) && rs_number(word).is_some();
    cell.split(ends_number).any(is_small)
}

/// Whether a word begins like an rs number with a zero in front, such as `RS001`. dbSNP has none.
pub(super) fn has_code(cell: &str) -> bool {
    let cell: String = visible(cell).into_iter().collect();
    let mut words = cell.split(ends_number).filter_map(|word| word.get(..3));
    words.any(|word| word.eq_ignore_ascii_case("rs0"))
}

/// The cell as if no rs number had ever stood there. Each goes into `found`, once.
pub(super) fn take_numbers<'c>(cell: &'c str, found: &mut Vec<String>) -> Cow<'c, str> {
    // No cell of a long table is cut into words for nothing.
    if !cell.contains(['s', 'S'])
        || !cell
            .split(ends_number)
            .any(|word| rs_number(word).is_some())
    {
        return cell.into();
    }
    let mut rest = String::new();
    // The signs between two words that stay, and whether a number stood among them.
    let (mut between, mut is_cut) = (String::new(), false);
    let mut put = |between: &mut String, is_cut: bool, word: &str| {
        if is_cut {
            between.replace_range(.., &without_gap(between, rest.is_empty(), word.is_empty()));
        }
        rest.push_str(between);
        rest.push_str(word);
        between.clear();
    };
    for part in cell.split_inclusive(ends_number) {
        let word = part.trim_end_matches(ends_number);
        if let Some(number) = rs_number(word) {
            is_cut = true;
            if !found.contains(&number) {
                found.push(number);
            }
        } else if !word.is_empty() {
            put(&mut between, is_cut, word);
            is_cut = false;
        }
        between.push_str(part.split_at(word.len()).1);
    }
    put(&mut between, is_cut, "");
    rest.into()
}

/// The signs around a number that was cut out, without those that stood there only for it.
fn without_gap(signs: &str, is_start: bool, is_end: bool) -> String {
    const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
    let is_mark = |sign: char| matches!(sign, ',' | ';' | '/');
    let mut left = String::new();
    for sign in signs.chars() {
        let last = left.trim_end().chars().last();
        if sign.is_whitespace() {
            left.push(sign);
        } else if is_mark(sign) {
            // One mark is enough between two words.
            if last.map_or(!is_start, |last| !is_mark(last) && !"([{".contains(last)) {
                left.truncate(left.trim_end().len());
                left.push(sign);
            }
        } else if let Some((open, _)) = PAIRS.iter().find(|(_, close)| *close == sign) {
            left.truncate(left.trim_end().trim_end_matches(is_mark).trim_end().len());
            let last = left.chars().last();
            if last == Some(*open) {
                left.pop();
                left.push(' ');
            } else {
                left.push(sign);
            }
        } else {
            left.push(sign);
        }
    }
    if is_end {
        left.truncate(left.trim_end().trim_end_matches(is_mark).len());
    } else if left.is_empty() && !is_start {
        left.push(' ');
    }
    left
}

fn is_usual(word: &str, before: &str) -> bool {
    let small = word.to_lowercase();
    let is_number = |text: &str| {
        (1..=3).contains(&text.len()) && text.bytes().all(|sign| sign.is_ascii_digit())
    };
    let is_product = word.starts_with("NP_") || word.starts_with("XP_") || word.starts_with("ENSP");
    USUAL.contains(&small.as_str())
        || is_gene(word)
        || is_product && word.bytes().filter(u8::is_ascii_digit).count() <= 13
        || is_number(word) && PARTS.contains(&before)
        || PARTS
            .iter()
            .any(|part| small.strip_prefix(part).is_some_and(is_number))
        || small.strip_suffix("bp").is_some_and(is_number)
        || word == "bp" && is_number(before)
}

/// The first text of a cell that nobody read, without the places that were.
fn unread(signs: &[char], read: &[Range<usize>]) -> Option<String> {
    let is_open = |at: usize| !read.iter().any(|range| range.contains(&at));
    let left = signs.iter().enumerate();
    let left: String = left
        .map(|(at, sign)| if is_open(at) { *sign } else { ' ' })
        .collect();
    let is_between = |sign: char| {
        sign.is_whitespace()
            || is_dash(sign)
            || MARKS.contains(&sign)
            || ";,:/|&+()[]{}=?'\"".contains(sign)
    };
    let mut before = String::new();
    // A dash inside a word belongs to it.
    let words = left.split(|sign: char| is_between(sign) && !is_dash(sign));
    for word in words {
        let word = word.trim_matches(|sign: char| is_between(sign) || sign == '.');
        if word.is_empty() {
            continue;
        }
        if !is_usual(word, &before) {
            return Some(word.to_owned());
        }
        before = word.to_lowercase();
    }
    None
}

/// The last word of a text.
fn last_word(text: &str) -> Option<String> {
    let text = text.trim_end().trim_end_matches(':').trim_end();
    let mut words = text
        .rsplit(|sign: char| sign.is_whitespace() || matches!(sign, ',' | ';' | '/' | ')' | '('));
    words.find(|word| !word.is_empty()).map(str::to_owned)
}

/// What a cell holds.
pub(super) struct Read<T> {
    pub(super) found: Vec<T>,
    /// The first text in it that wasn't read.
    pub(super) unread: Option<String>,
}

/// Every DNA change in a cell, in its order.
pub(super) fn changes(cell: &str) -> Vec<Found> {
    read_changes(cell).found
}

/// Keep the chromosome when a transcript follows it in parentheses.
fn reference_before(text: &str) -> Option<String> {
    let mut names = accessions(text);
    let last = names.pop()?;
    if let Some(outer) = names.last()
        && outer.starts_with("NC_")
        && text.ends_with(&format!("{outer}({last}):"))
    {
        return Some(format!("{outer}({last})"));
    }
    Some(last)
}

/// The signs to read, and whether only `short::with_g` made a change of them. A cell with a change on
/// a transcript stays as it is.
fn signs_of(cell: &str) -> (Vec<char>, bool) {
    let signs = visible(cell);
    let with_g = super::short::with_g(cell);
    let begins = |at: &usize| Text(&signs).begins(*at).is_some();
    let labels: String = (0..signs.len())
        .filter(begins)
        .filter_map(|at| signs.get(at))
        .collect();
    if with_g == cell || labels.contains(['c', 'C', 'n']) {
        return (signs, false);
    }
    (visible(&with_g), labels.is_empty())
}

/// The same, with what else the cell holds.
pub(super) fn read_changes(cell: &str) -> Read<Found> {
    if let Some(address) = super::address(cell) {
        return Read {
            found: vec![Found {
                address: Some(address),
                change: cell.trim().to_owned(),
                has_bases: true,
                ..Found::default()
            }],
            unread: None,
        };
    }
    let (signs, rewritten) = signs_of(cell);
    let text = Text(&signs);
    let mut found: Vec<Found> = Vec::new();
    let mut read = known_accessions(&signs);
    let (mut at, mut last, mut reference) = (0, 0, None);
    while at < signs.len() {
        let Some(start) = text.begins(at) else {
            at += 1;
            continue;
        };
        if found.is_empty() {
            found.extend(bare(&text, 0, at, &mut read));
        }
        let kind = text.part(at, at + 1).to_ascii_lowercase();
        let before = text.part(last, at);
        reference = reference_before(&before).or(reference);
        let before = last_word(&before);
        let (parts, end, hanging) = match text.alleles(start).filter(|(parts, _)| !parts.is_empty())
        {
            Some((parts, end)) => (parts, end, None),
            None => {
                let end = text.end(start);
                (vec![text.part(start, end)], end, text.hanging(start, end))
            }
        };
        let next = (end..signs.len()).find(|at| text.begins(*at).is_some());
        let next = next.unwrap_or(signs.len());
        let protein = text.protein(end, next);
        read.push(at..end);
        read.extend(protein.iter().map(|(_, at)| at.clone()));
        let only = parts.len() == 1;
        for part in parts {
            let part = without_spaces(part.strip_prefix("c.").unwrap_or(&part));
            if matches!(part.as_str(), "" | "=" | "?" | "0") {
                continue;
            }
            let dna = grammar::dna(kind.chars().next().unwrap_or_default(), &part);
            found.push(Found {
                reference: reference.clone(),
                before: before.clone(),
                problem: problem(&kind, &part, hanging.as_deref(), dna.is_some()),
                has_bases: dna.as_ref().is_some_and(|dna| dna.has_bases),
                change: format!("{kind}.{}", dna.map_or(part, |dna| dna.text)),
                protein: protein
                    .as_ref()
                    .filter(|(name, _)| only && has_number(name))
                    .map(|(name, _)| format!("p.{name}")),
                ..Found::default()
            });
        }
        if hanging.is_none() {
            // What a protein change says about places isn't another DNA change.
            let from = protein.as_ref().map_or(end, |(_, at)| at.end);
            let until = text.while_(end, |sign| sign != 'p' && sign != 'P');
            found.extend(bare(&text, end, until.min(from).min(next), &mut read));
            found.extend(bare(&text, from, next, &mut read));
        }
        last = end;
        at = end.max(at + 1);
        while text.at(at).is_some_and(|sign| MARKS.contains(&sign)) {
            at += 1;
        }
    }
    for one in &mut found {
        one.rewritten = rewritten;
    }
    Read {
        unread: unread(&signs, &read),
        found,
    }
}

/// Whether a word is a protein change without its `p.`, such as `G12S` or `Gly12Ser`.
fn is_bare_protein(word: &str) -> bool {
    if star_name(word).is_some() || is_star_pair(word) {
        return false;
    }
    let letters = word.find(|sign: char| !sign.is_ascii_alphabetic() && sign != '*');
    let Some((first, rest)) = letters.and_then(|at| word.split_at_checked(at)) else {
        return false;
    };
    let is_name = match first.len() {
        1 => first == "*" || first.starts_with(|sign: char| sign.is_ascii_uppercase()),
        3 => first.starts_with(|sign: char| sign.is_ascii_uppercase()),
        _ => false,
    };
    let after = rest.trim_start_matches(|sign: char| sign.is_ascii_digit());
    // A short form such as *4A could be a star allele. Keep stop changes such as *143Q.
    if first == "*" && after.len() == 1 && after.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let position = rest.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        if position.trim_start_matches('0').len() < 3 {
            return false;
        }
    }
    is_name
        && after.len() < rest.len()
        && after
            .starts_with(|sign: char| sign.is_ascii_alphabetic() || matches!(sign, '*' | '=' | '_'))
}

/// Every protein change in a cell with a number in it. Without `p.` only where `bare` allows it.
pub(super) fn proteins(cell: &str, bare: bool) -> Vec<String> {
    read_proteins(cell, bare).found
}

/// The words of a cell that are protein changes without `p.`.
fn bare_proteins(signs: &[char]) -> Vec<Range<usize>> {
    let text = Text(signs);
    let is_end = |sign: char| sign.is_whitespace() || matches!(sign, ';' | ',' | '/');
    let (mut found, mut at) = (Vec::new(), 0);
    while at < signs.len() {
        let mut end = text.while_(at, |sign| !is_end(sign));
        let next = end + 1;
        let is_bracket = |at: usize| matches!(text.at(at), Some('(' | ')'));
        while at < end && is_bracket(at) {
            at += 1;
        }
        // `F508del(KLEIN)` keeps its bracket, so that the grammar refuses the whole word.
        while end > at && is_bracket(end - 1) && !text.part(at, end - 1).contains('(') {
            end -= 1;
        }
        if is_bare_protein(&text.part(at, end)) {
            found.push(at..end);
        }
        at = next;
    }
    found
}

/// The same, with what else the cell holds.
pub(super) fn read_proteins(cell: &str, bare: bool) -> Read<String> {
    let signs = visible(cell);
    let text = Text(&signs);
    let (mut found, mut at) = (Vec::new(), 0);
    let mut read = known_accessions(&signs);
    while let Some((name, place)) = text.protein(at, signs.len()) {
        let end = place.end;
        read.push(place);
        if let Some(alleles) = name.strip_prefix('[') {
            // The brackets around each allele were cut with the first one.
            let rest = text.part(end, signs.len());
            let parts = alleles
                .split([']', '[', ';'])
                .chain(rest.split([']', '[', ';']));
            let parts = parts
                .map(str::trim)
                .filter(|part| is_bare_protein(part.trim_matches(['(', ')'])));
            found.extend(parts.map(|part| format!("p.{part}")));
            return Read {
                found,
                unread: None,
            };
        }
        if has_number(&name) {
            found.push(format!("p.{name}"));
        }
        at = end.max(at + 1);
    }
    if found.is_empty() && bare && cell_star_name(cell).is_none() {
        let words = bare_proteins(&signs);
        let texts = words.iter().map(|at| text.part(at.start, at.end));
        found.extend(texts.map(|word| format!("p.{word}")));
        read.extend(words);
    }
    Read {
        unread: unread(&signs, &read),
        found,
    }
}

/// The same for a cell without a DNA change. Several amino acids for one place are one name.
pub(super) fn read_only_proteins(cell: &str, bare: bool) -> Read<String> {
    match grammar::alternatives(cell).filter(|_| bare) {
        Some(list) => Read {
            found: vec![list],
            unread: None,
        },
        None => read_proteins(cell, bare),
    }
}

/// Whether a word can be the symbol of a gene.
pub(super) fn is_symbol(word: &str) -> bool {
    !NO_GENE.contains(&word) && looks_like_symbol(word)
}

/// Whether a word means something else than a gene in a column that isn't one of genes, such as `AR`
/// for autosomal recessive.
pub(super) fn has_other_meaning(word: &str) -> bool {
    NO_GENE.contains(&word) || OTHER_MEANING.contains(&word)
}

/// The same for a cell that holds nothing else, where `AR` isn't autosomal recessive.
pub(super) fn looks_like_symbol(word: &str) -> bool {
    let is_open_frame = word.starts_with('C') && word.contains("orf");
    let ok = |sign: char| {
        sign.is_ascii_uppercase()
            || sign.is_ascii_digit()
            || sign == '-'
            || is_open_frame && "orf".contains(sign)
    };
    (2..=20).contains(&word.len())
        && word.starts_with(|sign: char| sign.is_ascii_uppercase())
        && word.chars().all(ok)
        && !word.ends_with('-')
}

/// The symbols of genes in a cell, without its accessions.
pub(super) fn symbols(cell: &str) -> Vec<String> {
    let text = hidden::plain(cell);
    if is_gene(text.trim()) {
        return vec![text.trim().to_owned()];
    }
    gene_words(&text)
        .filter(|word| is_symbol(word))
        .map(str::to_owned)
        .collect()
}

pub(super) fn gene_words(text: &str) -> impl Iterator<Item = &str> + Clone {
    let words = text.split(|sign: char| {
        !sign.is_ascii_alphanumeric() && !matches!(sign, '-' | '_' | '.') && !is_hidden(sign)
    });
    words.filter(|word| !word.is_empty())
}

/// The accessions in a text: `NM_004333.6`, `ENST00000646891.2`, `NC_000007.14`, `chr7:`.
pub(super) fn accessions(text: &str) -> Vec<String> {
    let found = accessions_in(&visible(text)).into_iter();
    found.map(|(name, _)| name).collect()
}

/// Where a cell names one that exists in this form.
fn known_accessions(signs: &[char]) -> Vec<Range<usize>> {
    let found = accessions_in(signs).into_iter();
    let known = found.filter(|(name, _)| grammar::is_accession(name));
    known.map(|(_, at)| at).collect()
}

/// The same with where each of them stands.
fn accessions_in(signs: &[char]) -> Vec<(String, Range<usize>)> {
    let text = Text(signs);
    let (mut found, mut at) = (Vec::new(), 0);
    while at < signs.len() {
        let starts = text.before(at).is_none_or(|sign| !sign.is_alphanumeric());
        match accession(&text, at).filter(|_| starts) {
            Some((name, end)) => {
                found.push((name, at..end));
                at = end;
            }
            None => at += 1,
        }
    }
    found
}

fn accession(text: &Text<'_>, at: usize) -> Option<(String, usize)> {
    let is_digit = |sign: char| sign.is_ascii_digit();
    let lead = text.part(at, at + 3);
    let (prefix, digits) = if ["NM_", "NR_", "XM_", "XR_", "NC_", "NG_"].contains(&lead.as_str()) {
        (lead, text.after_space(at + 3))
    } else if text.part(at, at + 4) == "ENST" || text.part(at, at + 4) == "LRG_" {
        (text.part(at, at + 4), at + 4)
    } else if lead.eq_ignore_ascii_case("chr") {
        let end = text.while_(at + 3, char::is_alphanumeric);
        let is_name = end > at + 3 && end <= at + 5 && text.at(end) == Some(':');
        return is_name.then(|| (format!("chr{}", text.part(at + 3, end)), end));
    } else {
        return None;
    };
    let mut end = text.while_(digits, is_digit);
    if end == digits {
        return None;
    }
    let version = text.while_(end + 1, is_digit);
    if text.at(end) == Some('.') && version > end + 1 {
        end = version;
    } else if prefix == "LRG_" {
        end = text.while_(end, char::is_alphanumeric);
    }
    // One with a hidden sign in it is none that we know, and never the shorter one before the sign.
    if text.at(end).is_some_and(is_hidden) {
        end = text.while_(end, |sign| {
            sign.is_alphanumeric() || sign == '.' || is_hidden(sign)
        });
    }
    Some((format!("{prefix}{}", text.part(digits, end)), end))
}

/// Whether a cell is a date, as a spreadsheet makes of `SEPT2`.
pub(super) fn is_date(cell: &str) -> bool {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let is_number = |part: &str, sizes: std::ops::RangeInclusive<usize>| {
        sizes.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let is_month = |part: &str| MONTHS.contains(&part.to_ascii_lowercase().as_str());
    let day = cell.split(' ').next().unwrap_or_default();
    let parts: Vec<_> = day.split(['-', '/', '.']).collect();
    match parts.as_slice() {
        [first, second] => {
            is_number(first, 1..=4) && is_month(second)
                || is_month(first) && is_number(second, 1..=4)
        }
        [first, second, third] => {
            is_number(first, 1..=4)
                && (is_month(second) || is_number(second, 1..=2))
                && is_number(third, 1..=4)
        }
        _ => false,
    }
}

/// A star allele suffix such as `*3` or `*2A` (`*`, digits, and at most one ASCII letter),
/// normalized to uppercase.
pub(super) fn star_allele(word: &str) -> Option<String> {
    let word = word.trim();
    if !word.is_ascii() || !(2..=8).contains(&word.len()) {
        return None;
    }
    let rest = word.strip_prefix('*')?;
    let suffix = rest.trim_start_matches(|sign: char| sign.is_ascii_digit());
    let digits = rest.len() - suffix.len();
    if digits == 0 || digits > 6 {
        return None;
    }
    if suffix.len() <= 1 && suffix.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Some(format!(
            "*{}{}",
            rest.get(..digits)?,
            suffix.to_ascii_uppercase()
        ));
    }
    None
}

/// A full star name occupying the whole text, such as `CYP2C9*3`, `CYP2C9 *3`, `cyp2c9*3` or
/// `TPMT*3A`, normalized to `GENE*ALLELE`. Never matches a pair or a cell with hidden signs.
pub(super) fn star_name(cell: &str) -> Option<String> {
    let word = cell.trim();
    if !word.is_ascii() || !(4..=32).contains(&word.len()) || is_star_pair(word) {
        return None;
    }
    let (gene, rest) = word.split_once('*')?;
    let gene = gene.trim_end();
    if gene.is_empty() || gene.contains(char::is_whitespace) {
        return None;
    }
    let symbol = super::genes::gene_symbol(gene)?;
    let allele = star_allele(&format!("*{rest}"))?;
    Some(format!("{symbol}{allele}"))
}

/// Whether one side of `/` or `|` looks like a star allele (including copy-number or sub-allele
/// forms such as `*2xN` or `CYP2D6*4.001`), never an HGVS 3'UTR prefix such as `c.*76A>G`.
fn is_star_side(part: &str) -> bool {
    let part = part.trim().trim_matches(['(', ')', '[', ']']);
    let Some((before, after)) = part.split_once('*') else {
        return false;
    };
    if !after.starts_with(|sign: char| sign.is_ascii_digit()) {
        return false;
    }
    let rest = after.trim_start_matches(|sign: char| sign.is_ascii_digit());
    if rest.contains(['>', '<'])
        || !rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'_' | b'-'))
    {
        return false;
    }
    let before = before.trim_end();
    before.is_empty()
        || !before.contains(char::is_whitespace) && super::genes::gene_symbol(before).is_some()
}

/// Whether a cell names a pair of star alleles (a person's genotype, both copies of a gene),
/// such as `*1/*3`, `CYP2C9*1/*3`, `CYP2C9 *1 / *3`, `CYP2C9*1/CYP2C9*3` or `*1|*3`.
pub(super) fn is_star_pair(cell: &str) -> bool {
    if !cell.contains('*') || !cell.contains(['/', '|']) {
        return false;
    }
    let text = hidden::plain(cell);
    for (at, sep) in text
        .char_indices()
        .filter(|(_, sign)| matches!(sign, '/' | '|'))
    {
        let left = text.get(..at).unwrap_or_default().trim_end();
        let right = text
            .get(at + sep.len_utf8()..)
            .unwrap_or_default()
            .trim_start();
        let left_chunk = left
            .rsplit([';', ',', '\n', '\t'])
            .next()
            .unwrap_or_default()
            .trim();
        let left_tail = match left_chunk.rsplit_once('*') {
            Some((prefix, after)) => {
                let before_open = prefix.trim_end_matches(['(', '[']);
                let gene = before_open
                    .trim_end()
                    .rsplit(|sign: char| sign.is_whitespace() || matches!(sign, '(' | '['))
                    .next()
                    .unwrap_or_default();
                if super::genes::gene_symbol(gene).is_some() {
                    format!("{gene}*{after}")
                } else if before_open.is_empty() || before_open.ends_with(char::is_whitespace) {
                    format!("*{after}")
                } else {
                    String::new()
                }
            }
            None => String::new(),
        };
        let right_chunk = right
            .split([';', ',', '\n', '\t'])
            .next()
            .unwrap_or_default()
            .trim();
        let right_head = {
            let mut words = right_chunk.split_whitespace();
            match (words.next(), words.next()) {
                (Some(first), Some(second))
                    if !first.contains('*')
                        && super::genes::gene_symbol(first).is_some()
                        && second.starts_with('*') =>
                {
                    format!("{first}{second}")
                }
                (Some(first), _) => first.to_owned(),
                (None, _) => String::new(),
            }
        };
        let right_digits = !left_tail.starts_with('*')
            && !right_head.is_empty()
            && right_head.bytes().all(|b| b.is_ascii_digit());
        if is_star_side(&left_tail) && (is_star_side(&right_head) || right_digits) {
            return true;
        }
    }
    false
}

/// The star name in a cell after stripping any rs numbers from it, if the rest is a star name.
pub(super) fn cell_star_name(cell: &str) -> Option<String> {
    if is_star_pair(cell) {
        return None;
    }
    star_name(cell).or_else(|| {
        let mut numbers = Vec::new();
        let rest = take_numbers(cell, &mut numbers);
        (!numbers.is_empty()).then(|| star_name(&rest)).flatten()
    })
}

/// Whether `cell` is a bare list of stop-loss protein changes at the same codon (such as
/// `*143Q/*143S` or `*143Gln/*143Ser`), never a star-allele genotype pair (`*1/*3`, `*2A/*3C`).
pub(super) fn is_stop_loss_list(cell: &str) -> bool {
    if cell.contains('|') {
        return false;
    }
    let parts: Vec<_> = cell.split('/').map(str::trim).collect();
    if parts.len() < 2 {
        return false;
    }
    let mut codon: Option<u32> = None;
    let mut all_short = true;
    for part in &parts {
        let Some(rest) = part.strip_prefix('*') else {
            return false;
        };
        let suffix = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let Some(Ok(pos)) = rest.get(..rest.len() - suffix.len()).map(str::parse::<u32>) else {
            return false;
        };
        if suffix.is_empty() || grammar::protein(part).is_none() {
            return false;
        }
        all_short &= suffix.len() == 1;
        if *codon.get_or_insert(pos) != pos {
            return false;
        }
    }
    let distinct = parts
        .first()
        .is_some_and(|first| parts.iter().any(|p| p != first));
    distinct && (!all_short || codon.is_some_and(|pos| pos >= 20))
}

/// The bare star allele in a cell after stripping any rs numbers from it, if the rest is one.
/// Never reads a footnote `*1` that follows an rs number.
pub(super) fn cell_star_allele(cell: &str) -> Option<String> {
    if is_star_pair(cell) {
        return None;
    }
    let trimmed = cell.trim();
    star_allele(trimmed)
        .or_else(|| {
            if !trimmed.starts_with('*') {
                return None;
            }
            let mut numbers = Vec::new();
            let rest = take_numbers(trimmed, &mut numbers);
            (!numbers.is_empty()).then(|| star_allele(&rest)).flatten()
        })
        .filter(|word| !is_bare_protein(word))
}

/// A whole name from a change column. Only the service decides where a gene ends.
/// A word like Plate7B fits too, so the actual heading must allow it.
pub(super) fn whole_name(cell: &str) -> bool {
    let word = cell.trim();
    if !(4..=48).contains(&word.len())
        || !word.starts_with(|c: char| c.is_ascii_alphabetic())
        || is_star_pair(word)
    {
        return false;
    }
    if let Some((gene, number)) = word
        .split_once(" gene region ")
        .or_else(|| word.split_once(" region "))
    {
        return is_gene(gene) && lone_number(number).is_some();
    }
    if !word
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'*'))
    {
        return false;
    }
    let stem = word.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '*');
    let head = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let tail = word.get(stem.len()..).unwrap_or_default();
    head.len() >= 3
        && head.len() < stem.len()
        && head.ends_with(|c: char| c.is_ascii_alphabetic())
        && matches!(tail.len(), 1 | 3)
        && grammar::protein(word).is_none()
}
