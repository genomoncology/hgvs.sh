//! Places in the genome that a table gives beside the change that is looked up, and whether two
//! names can mean the same change.
//!
//! Such a place is only compared with the answer, and nothing of it is sent. What happens there is
//! read by the grammar that reads every change.

use super::{
    builds::build_of,
    cut::{accessions, shown},
    grammar::{self, Change, Site},
    hidden::plain,
};

/// How far a repeat can move an insertion, a deletion or a copy. Among 279,251 of them in ClinVar of
/// May 2026, the two usual ways to write one are at most 215 bases apart.
const REPEAT: u64 = 500;
/// How far apart two names can be that replace bases by a different number of them.
const NEAR: u64 = 50;
/// The least number that is taken for a place where no `chr` stands before it.
const LEAST: i64 = 10_000;
/// The ends of X that Y has too, up to and from these places on both genome builds.
const SHARED: [i64; 2] = [2_800_000, 154_900_000];
/// The signs between a chromosome, a number and the bases.
const BETWEEN: [char; 9] = [':', '-', '_', ' ', '|', '(', ',', ';', '/'];

/// Where something happens, and what, as far as it is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    first: Site,
    last: Site,
    change: Option<Change>,
}

/// The bases of the other strand, in its direction.
fn turned(bases: &str) -> String {
    let paired = |base| match base {
        'A' => 'T',
        'C' => 'G',
        'G' => 'C',
        'T' => 'A',
        other => other,
    };
    bases.chars().rev().map(paired).collect()
}

/// How many bases there are from one place to a later one.
fn distance(from: Site, to: Site) -> u64 {
    if from.0 != to.0 {
        return u64::MAX;
    }
    if from.1 == to.1 {
        return from.2.abs_diff(to.2);
    }
    let between = from.1.abs_diff(to.1);
    between
        .saturating_add(from.2.unsigned_abs())
        .saturating_add(to.2.unsigned_abs())
}

impl Edit {
    /// Read one change of the given kind, without its `c.` in front.
    pub(super) fn of(kind: char, change: &str) -> Option<Self> {
        let read = grammar::dna(kind, change)?;
        let (first, last) = read.span?;
        Some(Self {
            first,
            last,
            change: read.change,
        })
    }

    fn on_genome(first: i64, last: i64, change: Option<Change>) -> Self {
        Self {
            first: (false, first, 0),
            last: (false, last, 0),
            change,
        }
    }

    /// From bases before and after, as a VCF has them, without those that stay: `ATCT` and `A` is a
    /// deletion of `TCT` one base further on.
    fn of_bases(start: i64, before: &str, after: &str) -> Self {
        let (offset, old, new) = super::super::vcf::changed_bases(before, after);
        let start = start.saturating_add(i64::try_from(offset).unwrap_or(i64::MAX));
        let text = |bases: &[u8]| String::from_utf8_lossy(bases).into_owned();
        let size = i64::try_from(old.len()).unwrap_or(i64::MAX);
        let last = start.saturating_add(size - 1);
        match (old, new) {
            // The same bases say only where it is.
            ([], []) => Self::on_genome(start, start, None),
            ([], _) => Self::on_genome(start - 1, start, Some(Change::Insertion(text(new)))),
            (_, []) => Self::on_genome(start, last, Some(Change::Deletion)),
            _ if old.len() == new.len() => {
                let change = Change::Exchange(text(old), vec![text(new)]);
                Self::on_genome(start, last, Some(change))
            }
            _ => Self::on_genome(start, last, Some(Change::Replacement(text(new)))),
        }
    }

    /// How many bases lie there. None if a part of an intron lies between.
    fn size(&self) -> Option<i64> {
        let (first, last) = (self.first, self.last);
        if first.0 != last.0 || first.1 != last.1 && (first.2, last.2) != (0, 0) {
            return None;
        }
        Some(last.1 - first.1 + last.2 - first.2 + 1)
    }

    /// How much longer the sequence is behind it. However an insertion or a deletion is written,
    /// this is the same.
    fn growth(&self) -> Option<i64> {
        let count = |bases: &String| i64::try_from(bases.len()).ok();
        match self.change.as_ref()? {
            Change::Exchange(..) | Change::Inversion => Some(0),
            Change::Deletion => self.size().map(|size| -size),
            Change::Duplication => self.size(),
            Change::Insertion(bases) => count(bases),
            Change::Replacement(bases) => Some(count(bases)? - self.size()?),
        }
    }

    /// Whether both exchange bases at one place, and not for the same ones. `turns` tells whether the
    /// other strand's bases count too.
    fn is_other_exchange(&self, other: &Self, turns: bool) -> bool {
        let new = |edit: &Self| match &edit.change {
            Some(Change::Exchange(_, bases)) => bases.clone(),
            Some(Change::Replacement(bases)) => vec![bases.clone()],
            _ => Vec::new(),
        };
        if let (Some(Change::Exchange(old, _)), Some(Change::Exchange(theirs, _))) =
            (&self.change, &other.change)
            && old.len() == theirs.len()
        {
            let is_same = |turn: fn(&str) -> String| {
                turn(old) == *theirs && new(self).iter().any(|own| new(other).contains(&turn(own)))
            };
            return !(is_same(str::to_owned) || turns && is_same(turned));
        }
        let (own, theirs) = (new(self), new(other));
        let is_same = |own: &String| theirs.contains(own) || turns && theirs.contains(&turned(own));
        !own.is_empty() && !theirs.is_empty() && !own.iter().any(is_same)
    }

    fn replaces(&self) -> bool {
        matches!(self.change, Some(Change::Replacement(_)))
    }

    fn is_exchange_of_one(&self) -> bool {
        matches!(&self.change, Some(Change::Exchange(old, _)) if old.len() == 1)
    }

    /// Whether this can be the change of an answer. It can't if the sequence gets longer by another
    /// number of bases, if other bases are exchanged, or if it lies elsewhere. In a repeat, the same
    /// insertion or deletion can be written a few bases away.
    pub(super) fn can_be(&self, answer: &Self) -> bool {
        self.can_be_it(answer, false)
    }

    /// Whether it is written as the same change at the same place, as far as both say it.
    pub(super) fn is_as(&self, other: &Self) -> bool {
        (self.first, self.last) == (other.first, other.last) && self.can_be(other)
    }

    fn can_be_it(&self, answer: &Self, turns: bool) -> bool {
        if let (Some(own), Some(theirs)) = (self.growth(), answer.growth())
            && own != theirs
        {
            return false;
        }
        let is_at_once = (self.first, self.last) == (answer.first, answer.last);
        if is_at_once && self.is_other_exchange(answer, turns) {
            return false;
        }
        if self.is_exchange_of_one() && answer.is_exchange_of_one() {
            return is_at_once;
        }
        let gap = if self.last < answer.first {
            distance(self.last, answer.first)
        } else if answer.last < self.first {
            distance(answer.last, self.first)
        } else {
            return true;
        };
        let reach = if self.replaces() || answer.replaces() {
            NEAR
        } else {
            REPEAT
        };
        gap <= reach && answer.growth() != Some(0)
    }

    /// The same for a place in the genome. Some files count from 0, and papers often give the place on
    /// the chromosome with the bases of the gene, which can be on the other strand.
    fn can_be_on_genome(&self, answer: &Self) -> bool {
        let from_zero = || {
            let next = (self.first.0, self.first.1 + 1, self.first.2);
            Self {
                first: next,
                last: self.last.max(next),
                change: None,
            }
        };
        self.can_be_it(answer, true) || self.change.is_none() && from_zero().can_be(answer)
    }
}

/// What names the genome build of a place beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Named {
    Build(&'static str),
    /// The version of the chromosome's accession. Each genome build has its own.
    Version(u32),
}

/// A place as it stands in a table or in an answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Place {
    /// As the table has it, for a note.
    pub(super) text: String,
    /// `7`, `X` or `MT`. None if only the number is there.
    pub(super) chromosome: Option<String>,
    pub(super) named: Option<Named>,
    /// None if only the chromosome is there.
    pub(super) edit: Option<Edit>,
    /// Whether it says what happens there: its bases or, for a longer piece, how many copies there are.
    pub(super) is_change: bool,
}

/// What a cell says about places.
#[derive(Clone, Debug, Default)]
pub(super) struct Read {
    pub(super) places: Vec<Place>,
    /// Whether it names one that can't be read.
    pub(super) is_unread: bool,
}

/// A complete printed row. The service checks its position and alleles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub(crate) build: Option<&'static str>,
}

pub(super) const DASHES: [char; 8] = ['-', '‐', '‑', '‒', '–', '—', '―', '−'];

// RefSeq versions in chromosome order 1 through 22, X, Y.
// NC_012920.1 is shared and cannot identify a build.
const CHROMOSOME_VERSIONS: [(&str, &str); 24] = [
    ("10", "11"),
    ("11", "12"),
    ("11", "12"),
    ("11", "12"),
    ("9", "10"),
    ("11", "12"),
    ("13", "14"),
    ("10", "11"),
    ("11", "12"),
    ("10", "11"),
    ("9", "10"),
    ("11", "12"),
    ("10", "11"),
    ("8", "9"),
    ("9", "10"),
    ("9", "10"),
    ("10", "11"),
    ("9", "10"),
    ("9", "10"),
    ("10", "11"),
    ("8", "9"),
    ("10", "11"),
    ("10", "11"),
    ("9", "10"),
];

impl Address {
    /// The build belongs to the request even if the service will refuse the rest of the row.
    pub(crate) fn label(text: &str) -> Option<&'static str> {
        if let Some(build) = Self::printed(text) {
            return Some(build);
        }
        Self::reference(text.split_once(':')?.0)
    }

    pub(super) fn reference(reference: &str) -> Option<&'static str> {
        // A gene can precede the chromosome and a transcript can stand in parentheses.
        let name = reference
            .split_whitespace()
            .next_back()?
            .split('(')
            .next()?;
        let (number, version) = name.strip_prefix("NC_0000")?.split_once('.')?;
        if number.len() != 2 || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (old, new) = *CHROMOSOME_VERSIONS.get(number.parse::<usize>().ok()?.checked_sub(1)?)?;
        if version == old {
            Some("GRCh37")
        } else if version == new {
            Some(super::super::defaults::ASSEMBLY)
        } else {
            None
        }
    }

    fn printed(text: &str) -> Option<&'static str> {
        let (label, _) = text.trim_start().split_once(DASHES)?;
        match label.to_ascii_lowercase().as_str() {
            "grch37" | "hg19" | "b37" | "ncbi37" => Some("GRCh37"),
            "grch38" | "hg38" | "b38" | "ncbi38" => Some(super::super::defaults::ASSEMBLY),
            _ => None,
        }
    }
}

/// Recognize a whole cell without rewriting it. Without a label the spelling has to
/// distinguish a row from dates, ranges and names.
pub fn address(text: &str) -> Option<Address> {
    if text.is_ascii() && !text.contains('-') {
        return None;
    }
    let build = Address::printed(text);
    let mut parts = text.trim().split(DASHES);
    let first = parts.next()?;
    if build.is_some() {
        // Require four whole fields, leaving their contents to the service.
        let field = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_graphic());
        return ((0..4).all(|_| parts.next().is_some_and(field)) && parts.next().is_none())
            .then_some(Address { build });
    }
    let pos = parts.next()?;
    let (before, after) = (parts.next()?, parts.next()?);
    let chrom = first.to_ascii_uppercase();
    let chrom = chrom.strip_prefix("CHR").unwrap_or(&chrom);
    let bases = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b"ACGTN".contains(&b.to_ascii_uppercase()))
    };
    (parts.next().is_none()
        && super::grammar::is_accession(&format!("chr{chrom}"))
        && !pos.is_empty()
        && pos.bytes().all(|b| b.is_ascii_digit())
        && bases(before)
        && bases(after))
    .then_some(Address { build })
}

/// The number at the start of a text, also with commas in it, and what follows.
pub(super) fn number(text: &str) -> Option<(i64, &str)> {
    let is_digit = |sign: &u8| sign.is_ascii_digit();
    let bytes = text.as_bytes();
    let mut end = bytes.iter().take_while(|sign| is_digit(sign)).count();
    while let Some([b',', a, b, c, rest @ ..]) = bytes.get(end..)
        && [a, b, c].into_iter().all(is_digit)
        && !rest.first().is_some_and(is_digit)
        && end > 0
    {
        end += 4;
    }
    let (digits, rest) = text.split_at_checked(end)?;
    Some((digits.replace(',', "").parse().ok()?, rest))
}

/// What follows `chr` or `chromosome`.
fn after_chr(text: &str) -> Option<&str> {
    ["chromosome", "chr"].into_iter().find_map(|name| {
        let (start, rest) = text.split_at_checked(name.len())?;
        let rest = rest.trim_start_matches(['.', ' ', '_']);
        start.eq_ignore_ascii_case(name).then_some(rest)
    })
}

/// `7`, `chr7` or `X`, and what follows. Some files count X and Y on as 23 and 24.
fn chromosome(text: &str) -> Option<(String, &str)> {
    let text = after_chr(text).unwrap_or(text);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        let (number, rest) = text.split_at_checked(digits)?;
        let name = match number.parse().ok()? {
            23_u8 => "X".to_owned(),
            24 => "Y".to_owned(),
            number @ 1..=22 => number.to_string(),
            _ => return None,
        };
        return Some((name, rest));
    }
    let first = text.chars().next()?.to_ascii_uppercase();
    let rest = text.get(1..)?;
    match first {
        'X' | 'Y' => Some((first.to_string(), rest)),
        'M' => Some((
            "MT".to_owned(),
            rest.strip_prefix(['T', 't']).unwrap_or(rest),
        )),
        _ => None,
    }
}

/// What follows a band such as `q34.1`.
fn after_band(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(['p', 'q'])?;
    let is_band = |sign: char| sign.is_ascii_digit() || sign == '.';
    Some(rest.trim_start_matches(is_band))
}

/// The chromosome of an accession such as `NC_000007.14`, its version and what follows.
fn accession(text: &str) -> Option<(String, Option<Named>, &str)> {
    let rest = text.strip_prefix("NC_")?;
    let (number, rest) = number(rest)?;
    let name = match number {
        23 => "X".to_owned(),
        24 => "Y".to_owned(),
        12_920 => "MT".to_owned(),
        1..=22 => number.to_string(),
        _ => return None,
    };
    let version = rest.strip_prefix('.').and_then(self::number);
    let named = version.and_then(|(version, _)| u32::try_from(version).ok());
    let rest = version.map_or(rest, |(_, rest)| rest);
    Some((name, named.map(Named::Version), rest))
}

/// The chromosome that a cell names, and nothing else.
pub(super) fn only_chromosome(cell: &str) -> Option<Place> {
    let text = plain(cell);
    let (name, rest) = chromosome(text.trim())?;
    let is_range = |rest: &str| rest.starts_with(['-', 'p', 'q']);
    let is_band = after_band(rest).is_some_and(|rest| rest.is_empty() || is_range(rest));
    (rest.is_empty() || is_band).then(|| Place {
        text: shown(cell.trim()),
        chromosome: Some(name),
        ..Place::default()
    })
}

/// Whether a cell names a chromosome and nothing else. Below another heading, `7` can count anything
/// and `chr7` or `7q34` can't.
pub(super) fn is_chromosome(cell: &str, is_said: bool) -> bool {
    let text = cell.trim();
    let is_clear = || {
        let band = chromosome(text).map(|(_, rest)| rest);
        after_chr(text).is_some()
            || band.is_some_and(|band| after_band(band).is_some() && band.len() > 1)
    };
    (is_said || is_clear()) && only_chromosome(cell).is_some()
}

/// A cell that has only the number of a place, as in a column of positions, or two for a range. The
/// bases can stand behind it.
pub(super) fn only_number(cell: &str) -> Option<Edit> {
    let text = plain(cell);
    let (edit, _, rest) = placed(text.trim())?;
    rest.trim().is_empty().then_some(edit)
}

/// The bases at the start of a text, or a dash for none, and what follows.
fn bases(text: &str) -> Option<(&str, &str)> {
    if let Some(rest) = text.strip_prefix('-') {
        return Some(("", rest));
    }
    let end = text
        .find(|sign| !"ACGT".contains(sign))
        .unwrap_or(text.len());
    text.split_at_checked(end).filter(|_| end > 0)
}

/// Bases before and after, such as `A>T`, `A:T` or `A T`. None in their place if they are there and
/// don't say which was there before, as in the alleles `A/T`.
fn pair(text: &str) -> Option<(Option<(&str, &str)>, &str)> {
    let (before, next) = bases(text)?;
    let rest = next.trim_start();
    let arrow = ["->", ">", "\u{2192}"];
    let mut between = arrow.iter().filter_map(|arrow| rest.strip_prefix(arrow));
    let behind = match between.next() {
        Some(rest) => rest,
        None if before.is_empty() => rest.strip_prefix([':', '/', '|'])?,
        None => match rest.strip_prefix([':', '-', '_', '|', '/']) {
            Some(rest) => rest,
            None if rest.len() < next.len() => rest,
            None => return None,
        },
    };
    let (after, end) = bases(behind.trim_start())?;
    if end.starts_with(char::is_alphanumeric) || before.is_empty() && after.is_empty() {
        return None;
    }
    let has_more = end
        .strip_prefix([',', '/'])
        .is_some_and(|more| bases(more).is_some());
    let is_open = has_more || rest.starts_with('/');
    Some(((!is_open).then_some((before, after)), end))
}

/// The number where a range from this one ends, and what follows.
fn range_end(start: i64, rest: &str) -> Option<(i64, &str)> {
    let next = rest.trim_start();
    let signs = ["-", "_", "\u{2013}", "\u{2014}", "..", "to "];
    let behind = signs.iter().find_map(|sign| next.strip_prefix(sign));
    // As in `7 140753336 140753336 A T`. Behind a smaller number it can be anything.
    let column = || {
        let next = next.strip_prefix([':', '|']).unwrap_or(next);
        (start >= LEAST && next.len() < rest.len()).then_some(next)
    };
    let (end, rest) = number(behind.or_else(column)?.trim_start())?;
    (end >= start).then_some((end, rest))
}

/// Whether a number goes on with a point or a unit, as in `140.4 Mb`.
fn is_rounded(rest: &str) -> bool {
    let small = rest.get(..4).unwrap_or(rest).trim_start().to_lowercase();
    let is_part = small
        .strip_prefix('.')
        .is_some_and(|rest| rest.starts_with(|sign: char| sign.is_ascii_digit()));
    is_part || small.starts_with(['m', 'k'])
}

/// What stands behind a chromosome: a number or two, and what happens there. A place that isn't
/// given in this way is none.
fn placed(text: &str) -> Option<(Edit, bool, &str)> {
    let (start, rest) = number(text)?;
    let (end, after) = range_end(start, rest).unwrap_or((start, rest));
    if start == 0 || is_rounded(rest) || is_rounded(after) {
        return None;
    }
    let rest = after;
    let next = rest.trim_start_matches(BETWEEN);
    let is_as_long = |bases: &str| i64::try_from(bases.len()) == Ok(end - start + 1);
    // The dash behind a sign can stand for no bases, as in `:-:A`.
    let pairs = [rest.trim_start_matches([':', ' ', '|', '_']), next];
    if let Some((found, rest)) = pairs.into_iter().find_map(pair) {
        let edit = match found {
            Some(("", after)) => {
                let change = Change::Insertion(after.to_owned());
                Edit::on_genome(start, start + 1, Some(change))
            }
            // Two numbers with other bases between them can count from 0 or name a longer range.
            Some((before, _)) if end != start && !is_as_long(before) => {
                Edit::on_genome(start, end, None)
            }
            Some((before, after)) => Edit::of_bases(start, before, after),
            None => Edit::on_genome(start, end, None),
        };
        return Some((edit, true, rest));
    }
    let is_end = |sign: char| sign.is_whitespace() || matches!(sign, ';' | ',' | ')');
    let (word, after) = next.split_at(next.find(is_end).unwrap_or(next.len()));
    let whole = if end == start {
        format!("{start}{word}")
    } else {
        format!("{start}_{end}{word}")
    };
    match Edit::of('g', &whole) {
        Some(edit) => Some((edit, true, after)),
        None => Some((Edit::on_genome(start, end, None), false, rest)),
    }
}

/// `140753335:A:T`, as an SPDI has it behind the accession. It counts from 0, and the bases before
/// can be their number.
fn spdi(text: &str) -> Option<(Edit, &str)> {
    let (start, rest) = number(text)?;
    let (before, rest) = rest.strip_prefix(':')?.split_once(':')?;
    let is_base = |sign: char| "ACGT".contains(sign);
    let end = rest.find(|sign| !is_base(sign)).unwrap_or(rest.len());
    let (after, rest) = rest.split_at_checked(end)?;
    if rest.starts_with(char::is_alphanumeric) {
        return None;
    }
    if before.chars().all(is_base) {
        return Some((Edit::of_bases(start + 1, before, after), rest));
    }
    let count: i64 = before.parse().ok()?;
    let change = if after.is_empty() {
        Change::Deletion
    } else {
        Change::Replacement(after.to_owned())
    };
    Some((
        Edit::on_genome(start + 1, start.checked_add(count)?, Some(change)),
        rest,
    ))
}

/// Whether a number of copies stands behind a place, as in `(chr10:127371251-131978075)×1`.
fn has_copies(after: &str) -> bool {
    let rest = after.trim_start_matches([')', ' ']);
    let count = rest.strip_prefix(['\u{d7}', 'x', 'X']);
    count.is_some_and(|rest| {
        let rest = rest.trim_start();
        rest.starts_with(|sign: char| sign.is_ascii_digit())
    })
}

/// The place at the start of a text, and what follows.
fn one(text: &str) -> Option<(Place, &str)> {
    let (name, mut named, rest) = match accession(text) {
        Some(found) => found,
        None => chromosome(text).map(|(name, rest)| (name, None, rest))?,
    };
    let is_accession = text.starts_with("NC_");
    let place = |edit, named, is_change| Place {
        chromosome: Some(name.clone()),
        named,
        edit: Some(edit),
        is_change,
        ..Place::default()
    };
    let band = after_band(rest).filter(|_| !is_accession);
    let is_named = is_accession || band.is_some() || after_chr(text).is_some();
    let whole = band.unwrap_or(rest);
    let mut rest = whole.trim_start();
    let has_colon = rest.starts_with(':');
    let is_apart = rest.starts_with(BETWEEN) || rest.len() < whole.len();
    if let Some((inside, after)) = rest.strip_prefix('(').and_then(|rest| rest.split_once(')'))
        && number(inside).is_none()
    {
        named = named.or(build_of(inside).map(Named::Build));
        rest = after;
    } else if is_accession && let Some((edit, after)) = rest.strip_prefix(':').and_then(spdi) {
        return Some((place(edit, named, true), after));
    }
    let begin = rest.trim_start_matches(BETWEEN);
    let behind = begin.strip_prefix("g.").or(begin.strip_prefix("m."));
    // `[hg19]` stands between them too, as in `chr7(hg19)140453136`.
    if !is_apart && behind.is_none() {
        return None;
    }
    let (edit, is_said, after) = placed(behind.unwrap_or(begin).trim_start())?;
    // Without `chr` or a colon it can be the number of a sample, such as X-12345, and a small one
    // can count anything, as in `chr7 (25 patients)`.
    let is_marked = has_colon || is_said;
    let is_large = edit.first.1 >= LEAST;
    let clues = [is_named, is_marked, is_large];
    let is_sure = clues.into_iter().filter(|clue| *clue).count() > 1;
    (behind.is_some() || is_sure).then(|| {
        let is_change = is_said || has_copies(after);
        (place(edit, named, is_change), after)
    })
}

/// Whether a text has a number that is as long as those of places are.
fn has_long_number(text: &str) -> bool {
    let mut digits = 0;
    text.bytes().any(|sign| {
        digits = if sign.is_ascii_digit() { digits + 1 } else { 0 };
        digits == 5
    })
}

/// Whether a text names a sequence of the genome and a number on it, in whatever way.
fn names_one(text: &str) -> bool {
    let small = text.to_ascii_lowercase();
    let names = ["chr", "nc_", "ng_", "nw_", "nt_", "g."];
    names.iter().any(|name| small.contains(name)) && has_long_number(text)
}

/// The chromosome that a cell begins with, if the rest of it can't be read, such as
/// `chr7:140.4-141.2 Mb`.
fn begins_with_chromosome(cell: &str, text: &str) -> Read {
    // A change on a transcript is compared as one, as in `NC_000013.10(NM_000321.3):c.137+15C>T`.
    let is_on_transcript = [":c.", ":n."].iter().any(|kind| text.contains(kind));
    let is_unread = !is_on_transcript && names_one(text);
    let found = accession(text).map(|(name, _, rest)| (name, rest));
    let found = found.or_else(|| after_chr(text).and_then(|_| chromosome(text)));
    let found = found.map(|(name, rest)| (name, after_band(rest).unwrap_or(rest).trim_start()));
    let is_end = |rest: &str| !rest.starts_with(char::is_alphanumeric);
    let Some((name, rest)) = found.filter(|(_, rest)| is_end(rest)) else {
        return Read {
            is_unread,
            ..Read::default()
        };
    };
    let place = Place {
        text: shown(cell.trim()),
        chromosome: Some(name),
        is_change: text
            .match_indices(['\u{d7}', 'x', 'X'])
            .any(|(at, _)| has_copies(text.get(at..).unwrap_or_default())),
        ..Place::default()
    };
    Read {
        places: vec![place],
        is_unread: is_unread
            || rest.starts_with(':') && rest.contains(|sign: char| sign.is_ascii_digit()),
    }
}

/// The places in a cell, in their order.
pub(super) fn read(cell: &str) -> Read {
    let text = plain(cell);
    let text = text.trim();
    if cell.bytes().filter(u8::is_ascii_digit).count() < 4 {
        return begins_with_chromosome(cell, text);
    }
    let mut found = Vec::new();
    let (mut from, mut before, mut is_unread) = (0, None, false);
    let (mut between, mut was_digit) = (String::new(), false);
    for (at, sign) in text.char_indices() {
        let last = before.replace(sign);
        let is_start = last.is_none_or(|sign: char| !sign.is_alphanumeric());
        // The version of an accession is no chromosome, as in `NG_007524.2:g.10570G>A`.
        let is_version = last == Some('.') && was_digit && sign.is_ascii_digit();
        was_digit = sign.is_ascii_digit() || sign == '.' && was_digit;
        if at < from || !is_start || is_version {
            continue;
        }
        let rest = text.get(at..).unwrap_or_default();
        // As in `hg38_chr7_140753336`.
        if last == Some('_') && after_chr(rest).is_none() {
            continue;
        }
        let bare = || {
            let is_mitochondrial = rest.starts_with("m.");
            let behind = rest.strip_prefix("g.").or(rest.strip_prefix("m."))?;
            let (edit, is_change, after) = placed(behind.trim_start())?;
            let place = Place {
                is_change,
                chromosome: is_mitochondrial.then(|| "MT".to_owned()),
                edit: Some(edit),
                ..Place::default()
            };
            Some((place, after))
        };
        let Some((place, after)) = one(rest).or_else(bare) else {
            continue;
        };
        // On another sequence, such as `NG_007524.2` or a gene, the number is another place.
        let start = text.get(from..at).unwrap_or_default();
        between += start;
        from = text.len() - after.len();
        let is_named = start.trim_end().ends_with(':') && build_of(start).is_none();
        if place.chromosome.is_none() && (is_named || !accessions(start).is_empty()) {
            is_unread = true;
            continue;
        }
        let whole = text.get(at..from).unwrap_or_default().trim();
        found.push(Place {
            text: shown(whole),
            ..place
        });
    }
    if found.is_empty() {
        let read = begins_with_chromosome(cell, text);
        return Read {
            is_unread: is_unread || read.is_unread,
            ..read
        };
    }
    // As in `chr7:140753336 (hg19: 140453136)`, the build can belong to another number.
    between += text.get(from..).unwrap_or_default();
    let said = build_of(text).filter(|_| !has_long_number(&between));
    let said = said.map(Named::Build);
    for place in &mut found {
        place.named = place.named.or(said);
    }
    if let [only] = found.as_mut_slice() {
        only.text = shown(cell.trim());
    }
    // One that was read is compared, whatever stands beside it.
    Read {
        places: found,
        is_unread: false,
    }
}

impl Place {
    /// The place of an answer.
    pub(super) fn of_answer(name: &str) -> Option<Self> {
        one(name).map(|(place, _)| Self {
            text: name.to_owned(),
            ..place
        })
    }

    pub(super) fn position(&self) -> Option<i64> {
        Some(self.edit.as_ref()?.first.1)
    }

    pub(super) fn exchange(&self) -> Option<[&str; 2]> {
        match self.edit.as_ref()?.change.as_ref()? {
            Change::Exchange(old, new) if new.len() == 1 => Some([old, new.first()?]),
            _ => None,
        }
    }

    /// The mitochondrial sequence is the same on both builds.
    pub(super) fn is_on_both(&self) -> bool {
        self.edit.is_none() || self.chromosome.as_deref() == Some("MT")
    }

    /// Whether it is on the chromosome of an answer, or doesn't name one.
    pub(super) fn is_on_chromosome_of(&self, answer: &Self) -> bool {
        self.chromosome.is_none() || self.chromosome == answer.chromosome || self.is_on_y_of(answer)
    }

    /// Whether it is on Y and the answer at an end of X that both have. Nobody can tell then.
    fn is_on_y_of(&self, answer: &Self) -> bool {
        let [first, last] = SHARED;
        let on = |place: &Self, name: &str| place.chromosome.as_deref() == Some(name);
        let edit = answer.edit.as_ref();
        let is_shared = edit.is_some_and(|edit| edit.first.1 < first || edit.first.1 > last);
        on(self, "Y") && on(answer, "X") && is_shared
    }

    /// Whether its number is as large as those on a chromosome are, but for the first bases.
    pub(super) fn can_be_a_place(&self) -> bool {
        let edit = self.edit.as_ref();
        edit.is_some_and(|edit| edit.first.1 >= LEAST)
    }

    /// Whether it can be the place and the change of an answer on the same genome build.
    pub(super) fn can_be(&self, answer: &Self) -> bool {
        let is_there = match (&self.edit, &answer.edit) {
            (Some(own), Some(theirs)) => own.can_be_on_genome(theirs),
            _ => true,
        };
        self.is_on_y_of(answer) || self.is_on_chromosome_of(answer) && is_there
    }

    /// A chromosome with a place from another column, and the number where it ends from a third.
    pub(super) fn with_numbers(&self, cell: &str, first: Edit, last: Option<Edit>) -> Self {
        let last = last.map(|last| last.last);
        let last = last.filter(|last| first.change.is_none() && *last > first.last);
        let to = last.map(|last| format!("-{}", last.1));
        let cell = shown(cell.trim());
        Self {
            text: format!("{}:{cell}{}", self.text, to.unwrap_or_default()),
            is_change: first.change.is_some(),
            edit: Some(Edit {
                last: last.unwrap_or(first.last),
                ..first
            }),
            ..self.clone()
        }
    }

    /// Whether it says more than the chromosome.
    pub(super) fn has_number(&self) -> bool {
        self.edit.is_some()
    }
}
