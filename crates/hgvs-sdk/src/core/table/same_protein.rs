//! Whether two names can mean the same protein. This is the only place that says so. Both changes are
//! written into the protein as far as the names give it, and they are different only if some place of
//! it can't be the same. What the names leave out is no proof.

use super::grammar;
use std::collections::BTreeMap;

/// More places than the longest repeat of a protein has.
const MOST: usize = 10_000;

/// What stands at one place of the changed protein.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// This amino acid, or `*` for the end.
    Is(char),
    /// The one that this place has without the change.
    From(usize),
    /// Any but that one.
    Not(usize),
    Any,
}

#[derive(Debug, PartialEq, Eq)]
enum What {
    /// The parts stand there instead, and the rest follows as before.
    Frame,
    /// All that follows is new, for this many places if the name says it.
    Shift(Option<usize>),
    /// The end is lost, and this many places follow.
    Longer(Option<usize>),
}

/// A protein change with the places that it replaces.
#[derive(Debug)]
struct Effect {
    from: usize,
    to: usize,
    /// The amino acids that the name gives for them.
    known: Vec<(usize, char)>,
    parts: Vec<Part>,
    what: What,
}

/// A place at the start of a text, such as `V600`, with what follows.
fn site(text: &str) -> Option<(Option<char>, usize, &str)> {
    let letter = text.chars().next().filter(|sign| !sign.is_ascii_digit());
    let rest = letter.map_or(Some(text), |letter| text.strip_prefix(letter))?;
    let end = rest.find(|sign: char| !sign.is_ascii_digit());
    let (number, rest) = rest.split_at_checked(end.unwrap_or(rest.len()))?;
    // An X at a place is a stop in older papers.
    let letter = letter.map(|letter| if letter == 'X' { '*' } else { letter });
    Some((letter, number.parse().ok()?, rest))
}

/// The number behind the last of these words, such as 5 in `Leu111TyrfsTer5`.
fn length(text: &str, word: &str) -> Option<usize> {
    let (_, rest) = text.trim_end_matches(')').split_once(word)?;
    let number = rest.trim_start_matches(|sign: char| !sign.is_ascii_digit());
    number.parse().ok()
}

fn is_letter(edit: &str) -> bool {
    let mut signs = edit.chars();
    signs
        .next()
        .is_some_and(|sign| sign == '*' || sign.is_ascii_uppercase())
        && signs.next().is_none()
}

fn letters(text: &str) -> impl Iterator<Item = Part> {
    text.chars().map(|letter| match letter {
        'X' => Part::Any,
        letter => Part::Is(letter),
    })
}

impl Effect {
    fn of(found: &grammar::Protein) -> Option<Self> {
        let (first, from, rest) = site(&found.key)?;
        let (last, to, edit) = match rest.strip_prefix('_') {
            Some(rest) => site(rest)?,
            None => (first, from, rest),
        };
        if to < from || to - from > MOST || edit.contains(['?', '/']) {
            return None;
        }
        let places = || (from..=to).map(Part::From);
        let (parts, what) = if edit == "fs" {
            // Only the text has the first new amino acid.
            let new = found.text.split_once("fs")?.0.trim_start_matches('(');
            let new = grammar::protein(new).and_then(|found| found.key.chars().last());
            let length = length(&found.text, "fs");
            (Self::shifted(from, new, length)?, What::Shift(length))
        } else if first == Some('*') && (edit.ends_with("ext") || is_letter(edit)) {
            let new = edit.strip_suffix("ext").unwrap_or(edit).chars().next();
            let new = new.map_or(Part::Not(from), Part::Is);
            (vec![new], What::Longer(length(&found.text, "ext")))
        } else if edit == "=" {
            (places().collect(), What::Frame)
        } else if edit == "del" {
            (Vec::new(), What::Frame)
        } else if edit == "dup" {
            (places().chain(places()).collect(), What::Frame)
        } else if let Some(new) = edit.strip_prefix("delins") {
            (letters(new).collect(), What::Frame)
        } else if let Some(new) = edit.strip_prefix("ins").filter(|_| to == from + 1) {
            let before = std::iter::once(Part::From(from));
            let new = before.chain(letters(new)).chain([Part::From(to)]);
            (new.collect(), What::Frame)
        } else if from == to && is_letter(edit) {
            (edit.chars().map(Part::Is).collect(), What::Frame)
        } else {
            return None;
        };
        let known = [(from, first), (to, last)].into_iter();
        Some(Self {
            from,
            to,
            known: known.filter_map(|(at, one)| Some((at, one?))).collect(),
            parts,
            what,
        })
    }

    /// A frameshift from a place on. Its length counts the first new amino acid and the end.
    fn shifted(from: usize, new: Option<char>, length: Option<usize>) -> Option<Vec<Part>> {
        let first = new.map_or(Part::Not(from), Part::Is);
        match length {
            None => Some(vec![first]),
            Some(1) => Some(vec![Part::Is('*')]),
            Some(length) => {
                let between = std::iter::repeat_n(Part::Any, length.checked_sub(2)?);
                let parts = std::iter::once(first).chain(between);
                Some(parts.chain([Part::Is('*')]).collect())
            }
        }
    }

    /// The protein from a place on. It never ends here.
    fn protein(&self, start: usize) -> impl Iterator<Item = Part> {
        let is_frame = self.what == What::Frame;
        let rest = (self.to + 1..).map(move |at| if is_frame { Part::From(at) } else { Part::Any });
        let before = (start..self.from).map(Part::From);
        before.chain(self.parts.iter().copied()).chain(rest)
    }

    /// Where the new end stands, counted from a place, if the change makes one.
    fn end(&self, start: usize) -> Option<usize> {
        let at = self.parts.iter().position(|part| *part == Part::Is('*'))?;
        Some(at + self.from - start)
    }

    fn is_silent(&self) -> bool {
        self.parts == [Part::From(self.from)]
    }

    /// Whether one amino acid stands for another one, or for itself.
    fn is_of_one(&self) -> bool {
        self.what == What::Frame
            && self.from == self.to
            && (self.is_silent() || matches!(self.parts.as_slice(), [Part::Is(_)]))
    }
}

/// What the names say about the protein without a change.
#[derive(Default)]
struct Protein {
    known: BTreeMap<usize, char>,
    /// Places that have the same amino acid as an earlier one, if both names are of one protein.
    joined: BTreeMap<usize, usize>,
}

impl Protein {
    /// Returns whether the names agree on it.
    fn learn(&mut self, known: &[(usize, char)]) -> bool {
        known
            .iter()
            .all(|(at, letter)| *self.known.entry(*at).or_insert(*letter) == *letter)
    }

    fn first_of(&self, mut at: usize) -> usize {
        while let Some(earlier) = self.joined.get(&at) {
            at = *earlier;
        }
        at
    }

    fn is_before_the_end(&self, at: usize) -> bool {
        let mut known = self.known.iter();
        known.any(|(known, letter)| *letter != '*' && at < *known)
    }

    /// Whether two parts are the same. None if nobody can tell.
    fn is_same(&mut self, one: Part, other: Part) -> Option<bool> {
        match (one, other) {
            (Part::Any, _) | (_, Part::Any) | (Part::Not(_), Part::Not(_)) => None,
            (Part::Is(one), Part::Is(other)) => Some(one == other),
            (Part::Not(not), Part::From(at)) | (Part::From(at), Part::Not(not)) => {
                (not == at).then_some(false)
            }
            (Part::Not(not), Part::Is(letter)) | (Part::Is(letter), Part::Not(not)) => {
                (self.known.get(&not) == Some(&letter)).then_some(false)
            }
            (Part::From(at), Part::Is(letter)) | (Part::Is(letter), Part::From(at)) => {
                let first = self.first_of(at);
                match self.known.get(&first) {
                    Some(known) => Some(*known == letter),
                    None if letter == '*' => self.is_before_the_end(at).then_some(false),
                    None => {
                        self.known.insert(first, letter);
                        Some(true)
                    }
                }
            }
            (Part::From(one), Part::From(other)) => {
                if one == other {
                    return Some(true);
                }
                let (one, other) = (self.first_of(one), self.first_of(other));
                let (first, second) = (one.min(other), one.max(other));
                match (self.known.get(&first), self.known.get(&second)) {
                    // The same letter at another number is no proof that both are right.
                    _ if first == second => return None,
                    (Some(one), Some(other)) if one != other => return Some(false),
                    (None, Some(letter)) => {
                        let letter = *letter;
                        self.known.insert(first, letter);
                    }
                    (Some(_), Some(_) | None) | (None, None) => {}
                }
                self.joined.insert(second, first);
                None
            }
        }
    }
}

/// Whether two names, such as `p.V600E` and `NP_004324.2:p.(Val600Glu)`, mean the same protein. What
/// one of them leaves out contradicts nothing. None if the names alone can't tell.
pub(super) fn same_protein(one: &str, other: &str) -> Option<bool> {
    let read = |name: &str| {
        let name = name.rsplit(':').next()?;
        grammar::protein(name.trim_start_matches("p."))
    };
    if one == other {
        return Some(true);
    }
    let (one, other) = (read(one)?, read(other)?);
    let plain = |found: &grammar::Protein| found.text.replace(['(', ')'], "");
    if plain(&one) == plain(&other) {
        return Some(true);
    }
    let (one, other) = (Effect::of(&one)?, Effect::of(&other)?);
    let mut protein = Protein::default();
    if !protein.learn(&one.known) || !protein.learn(&other.known) {
        return Some(false);
    }
    let agree = |one: Option<usize>, other: Option<usize>| {
        one.zip(other).is_none_or(|(one, other)| one == other)
    };
    let start = one.from.min(other.from);
    let ends = [one.end(start), other.end(start)];
    let has_end = ends.iter().any(Option::is_some);
    let is_different = match (&one.what, &other.what) {
        (What::Shift(length), What::Shift(their_length))
        | (What::Longer(length), What::Longer(their_length)) => {
            let first = |effect: &Effect| effect.parts.first().copied().unwrap_or(Part::Any);
            let is_same = one.from == other.from && agree(*length, *their_length);
            return Some(is_same && protein.is_same(first(&one), first(&other)) != Some(false));
        }
        (What::Frame, What::Frame) => {
            let size = |one: &Effect, other: &Effect| one.parts.len() + (other.to - other.from);
            one.is_of_one() && other.is_of_one() && one.from != other.from
                || !has_end && size(&one, &other) != size(&other, &one)
                || one.from.abs_diff(other.from) > MOST
        }
        // A frame that shifts reaches no end that was there before.
        (What::Shift(_), What::Frame) => ends[1].is_none(),
        (What::Frame, What::Shift(_)) => ends[0].is_none(),
        _ => one.from.abs_diff(other.from) > MOST,
    };
    if is_different {
        return Some(false);
    }
    let count = |effect: &Effect| effect.from - start + effect.parts.len();
    let whole = count(&one)
        .max(count(&other))
        .max(one.to.max(other.to) + 1 - start);
    let count = ends
        .into_iter()
        .flatten()
        .min()
        .map_or(whole, |end| end + 1);
    let mut is_known = true;
    for (own, theirs) in one.protein(start).zip(other.protein(start)).take(count) {
        match protein.is_same(own, theirs) {
            Some(false) => return Some(false),
            Some(true) => {}
            None => is_known = false,
        }
    }
    is_known.then_some(true)
}

#[cfg(test)]
mod tests {
    use super::same_protein;

    const YES: Option<bool> = Some(true);
    const NO: Option<bool> = Some(false);

    fn check(names: &[(&str, &str, Option<bool>)]) {
        for (one, other, is_same) in names {
            assert_eq!(same_protein(one, other), *is_same, "{one} and {other}");
            assert_eq!(same_protein(other, one), *is_same, "{other} and {one}");
        }
    }

    #[test]
    fn a_name_has_many_spellings() {
        check(&[
            ("V600E", "NP_004324.2:p.(Val600Glu)", YES),
            ("p.R495X", "p.(Arg495Ter)", YES),
            ("p.Arg495*", "p.(Arg495Ter)", YES),
            ("p.(Phe508del)", "p.F508del", YES),
            ("p.Arg213Arg", "p.(Arg213=)", YES),
            ("p.Met1?", "p.(Met1?)", YES),
            ("p.Gly12Val", "p.?", None),
        ]);
    }

    #[test]
    fn a_plain_difference_is_one() {
        check(&[
            ("p.Val600Lys", "p.(Val600Glu)", NO),
            ("p.Val601Glu", "p.(Val600Glu)", NO),
            ("p.Gly600Glu", "p.(Val600Glu)", NO),
            ("p.Leu3Arg", "p.(Val30000Glu)", NO),
            ("p.Arg214Arg", "p.(Arg213=)", NO),
            ("p.Arg213Leu", "p.(Arg213=)", NO),
            ("p.Arg213Ter", "p.(Arg213=)", NO),
            ("p.Arg213Ter", "p.(Arg213Leu)", NO),
            ("p.Gln100Ter", "p.(Arg213Ter)", NO),
            ("p.Gln700Ter", "p.(Val600Glu)", NO),
            ("p.Gln600Ter", "p.(Phe508del)", NO),
            ("p.Ile507del", "p.(Phe508del)", NO),
            ("p.Phe508del", "p.(Phe508dup)", NO),
            ("p.Gly12dup", "p.(Gly12_Gly13dup)", NO),
            ("p.Glu746_Ala750del", "p.(Leu747_Thr751del)", NO),
            ("p.Leu747_Pro753delinsSer", "p.(Leu747_Pro753delinsGln)", NO),
            ("p.Leu747_Pro753del", "p.(Leu747_Pro753delinsGln)", NO),
            ("p.Leu747_Pro753delinsSer", "p.(Leu747_Ala752del)", NO),
        ]);
    }

    #[test]
    fn an_insertion_can_be_a_copy() {
        check(&[
            ("p.Trp392_Lys393insTrp", "p.(Trp392dup)", YES),
            ("W392_K393insW", "p.(Trp392dup)", YES),
            ("p.Leu391_Trp392insTrp", "p.(Trp392dup)", YES),
            ("p.Trp392_Lys393insGly", "p.(Trp392dup)", NO),
            ("p.Trp392_Lys393insTrpTrp", "p.(Trp392dup)", NO),
            (
                "p.Ala775_Gly776insTyrValMetAla",
                "p.(Tyr772_Ala775dup)",
                YES,
            ),
            (
                "p.Glu771_Tyr772insTyrValMetAla",
                "p.(Tyr772_Ala775dup)",
                YES,
            ),
            ("p.V769_D770insASV", "p.(Ala767_Val769dup)", YES),
            ("p.V769_D770insGSV", "p.(Ala767_Val769dup)", NO),
            ("p.V769_D770insASG", "p.(Ala767_Val769dup)", NO),
            ("p.V769_D770insAV", "p.(Ala767_Val769dup)", NO),
            ("p.V769_D770delinsASV", "p.(Ala767_Val769dup)", NO),
        ]);
    }

    /// In a repeat, the same change can be named at another place.
    #[test]
    fn a_repeat_is_no_proof() {
        check(&[
            ("p.Gln56del", "p.(Gln79del)", None),
            ("p.Gln56dup", "p.(Gln79dup)", None),
            ("p.Gln56dup", "p.(Ala79dup)", NO),
            ("p.Gln56_Gln57insGln", "p.(Gln79dup)", None),
            ("p.Gly100_Ser101del", "p.(Ser101_Gly102del)", None),
            ("p.Phe507del", "p.(Phe508del)", None),
            ("p.Ala221_Ala225dup", "p.(Ala230_Ala234dup)", None),
        ]);
    }

    #[test]
    fn a_new_end_is_compared_as_far_as_it_is_named() {
        check(&[
            ("p.Leu111fs", "p.(Leu111TyrfsTer5)", YES),
            ("L111YfsX5", "p.(Leu111TyrfsTer5)", YES),
            ("p.L111fs*6", "p.(Leu111TyrfsTer5)", NO),
            ("p.Leu111Glyfs", "p.(Leu111TyrfsTer5)", NO),
            ("p.Leu11fs", "p.(Leu111TyrfsTer5)", NO),
            ("p.Leu111Tyr", "p.(Leu111TyrfsTer5)", NO),
            ("p.Leu111del", "p.(Leu111TyrfsTer5)", NO),
            ("p.Gly12Val", "p.(Gly12ValfsTer2)", NO),
            ("p.Phe508fs", "p.(Phe508del)", NO),
            ("p.Val37Ile", "p.(Gly12ValfsTer2)", NO),
            ("p.Gly542del", "p.(Arg408Trp)", NO),
            ("p.Leu111TyrfsTer5", "p.(Leu111TyrfsTer?)", YES),
            ("p.Leu111Tyrfs", "p.(Leu111Ter)", NO),
            ("p.Leu110fs", "p.(Leu111Ter)", NO),
            ("p.Leu111fs", "p.(Leu111Ter)", None),
            ("p.Leu111fs*1", "p.(Leu111Ter)", YES),
            ("p.Cys28_Gly29delinsTrpTer", "p.(Cys28TrpfsTer2)", YES),
            ("p.Ter226Arg", "p.(Ter226ArgextTer12)", YES),
            ("p.X226R", "p.(Ter226ArgextTer12)", YES),
            ("p.Ter226Gly", "p.(Ter226ArgextTer12)", NO),
            ("p.Ter226ArgextTer13", "p.(Ter226ArgextTer12)", NO),
            ("p.Gly100Arg", "p.(Ter226ArgextTer12)", NO),
            ("p.Asn635_Cys636insTer", "p.(Cys636Ter)", YES),
            ("p.Cys636_Arg637delinsTer", "p.(Cys636Ter)", YES),
            ("p.Asn635_Cys636delinsTer", "p.(Cys636Ter)", NO),
            // The last amino acid is gone in both.
            ("p.Arg142del", "p.(Arg142Ter)", None),
        ]);
    }
}
