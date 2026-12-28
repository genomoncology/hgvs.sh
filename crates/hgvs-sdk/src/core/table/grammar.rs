//! What a name can be made of. Whatever leaves the computer is written here, from the parts that were
//! read, and never the text that was typed. So no word about a person can go along.

/// The most digits of a place in a transcript (*TTN*, the longest, has 108,000 bases), of one on a
/// chromosome, and of a distance into an intron. A day of birth has eight.
const IN_TRANSCRIPT: usize = 6;
const ON_CHROMOSOME: usize = 9;
const INTO_INTRON: usize = 7;
/// The most digits of a number of bases, and of the place of an amino acid.
const COUNT: usize = 4;
const IN_PROTEIN: usize = 5;
/// The most digits of the length of a new end of a protein.
const LENGTH: usize = 3;
/// The most inserted amino acids that may be written with one letter each.
const INSERTED: usize = 20;

const AMINO_ACIDS: [(&str, char); 25] = [
    ("Ala", 'A'),
    ("Arg", 'R'),
    ("Asn", 'N'),
    ("Asp", 'D'),
    ("Cys", 'C'),
    ("Gln", 'Q'),
    ("Glu", 'E'),
    ("Gly", 'G'),
    ("His", 'H'),
    ("Ile", 'I'),
    ("Leu", 'L'),
    ("Lys", 'K'),
    ("Met", 'M'),
    ("Phe", 'F'),
    ("Pro", 'P'),
    ("Sec", 'U'),
    ("Ser", 'S'),
    // Before `Ter`, which is its start.
    ("Term", '*'),
    ("Stop", '*'),
    ("Ter", '*'),
    ("Thr", 'T'),
    ("Trp", 'W'),
    ("Tyr", 'Y'),
    ("Val", 'V'),
    ("Xaa", 'X'),
];

/// A place in a name: whether it is behind the end of the protein, its number, and its distance into
/// an intron.
pub(super) type Site = (bool, i64, i64);

/// What a name says happens, with the bases that it writes out in capitals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// Bases in place of as many others, with each of those that the name gives.
    Exchange(String, Vec<String>),
    Deletion,
    Duplication,
    Inversion,
    Insertion(String),
    /// A deletion with these bases in its place.
    Replacement(String),
}

/// A text while it is read from left to right, and what is written of it. Only what was read is
/// written, so nothing else can leave.
#[derive(Clone)]
struct Text<'a> {
    rest: &'a str,
    out: String,
    /// The places in it: whether one is behind the end of the protein, its number, and its
    /// distance into an intron. None for a question mark.
    places: Vec<Option<Site>>,
    /// What happens there.
    change: Option<Change>,
}

impl<'a> Text<'a> {
    fn new(rest: &'a str) -> Self {
        Self {
            rest,
            out: String::new(),
            places: Vec::new(),
            change: None,
        }
    }

    fn next(&self) -> Option<char> {
        self.rest.chars().next()
    }

    /// Go on without writing.
    fn skip(&mut self, count: usize) -> &'a str {
        let (read, rest) = self.rest.split_at_checked(count).unwrap_or((self.rest, ""));
        self.rest = rest;
        read
    }

    fn drop(&mut self, what: &str) -> bool {
        let start = self.rest.get(..what.len());
        let is_there = start.is_some_and(|start| start.eq_ignore_ascii_case(what));
        if is_there {
            self.skip(what.len());
        }
        is_there
    }

    fn eat(&mut self, what: &str) -> bool {
        let is_there = self.drop(what);
        if is_there {
            self.out.push_str(what);
        }
        is_there
    }

    fn number(&mut self, most: usize) -> Option<i64> {
        let end = self.rest.find(|sign: char| !sign.is_ascii_digit());
        let count = end.unwrap_or(self.rest.len());
        let is_number = (1..=most).contains(&count);
        is_number.then(|| self.skip(count).parse().ok()).flatten()
    }

    fn digits(&mut self, most: usize) -> Option<i64> {
        let number = self.number(most)?;
        self.out.push_str(&number.to_string());
        Some(number)
    }

    /// Try to read something, and go back if it isn't there.
    fn maybe(&mut self, read: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = self.clone();
        let is_there = read(self);
        if !is_there {
            *self = before;
        }
        is_there
    }

    fn dash(&mut self) -> bool {
        let signs = ['-', '\u{2010}', '\u{2011}', '\u{2013}', '\u{2212}'];
        let Some(sign) = self.next().filter(|sign| signs.contains(sign)) else {
            return false;
        };
        self.skip(sign.len_utf8());
        self.out.push('-');
        true
    }

    /// `76`, `*12`, `-5`, `88+1`, `?` or `76-?`.
    fn position(&mut self, most: usize) -> bool {
        if self.eat("?") {
            self.places.push(None);
            return true;
        }
        let is_behind = self.eat("*");
        let sign = if !is_behind && self.dash() { -1 } else { 1 };
        let Some(number) = self.digits(most) else {
            return false;
        };
        let mut place = Some((is_behind, sign * number, 0));
        self.maybe(|text| {
            let sign = if text.eat("+") { 1 } else { -1 };
            if sign < 0 && !text.dash() {
                return false;
            }
            if text.eat("?") {
                place = None;
                return true;
            }
            let far = text.digits(INTO_INTRON);
            place = far.map(|far| (is_behind, number, sign * far));
            far.is_some()
        });
        self.places.push(place);
        true
    }

    fn uncertain(&mut self, most: usize) -> bool {
        let in_brackets = |text: &mut Self| {
            text.eat("(")
                && text.position(most)
                && text.eat("_")
                && text.position(most)
                && text.eat(")")
        };
        self.maybe(in_brackets) || self.position(most)
    }

    /// How many bases lie from the first place to the last, if both are in one exon or beside the
    /// same one.
    fn size(&self) -> Option<i64> {
        match self.places.as_slice() {
            [Some(_)] => Some(1),
            [Some(first), Some(last)] if first.0 == last.0 => match (first, last) {
                ((_, a, 0), (_, b, 0)) => Some(b - a + 1),
                ((_, a, far), (_, b, near)) if a == b => Some(near - far + 1),
                _ => None,
            },
            _ => None,
        }
    }

    /// Bases, all in capitals or all in small letters. An N stands only among others, so that no
    /// name such as ANNA counts as bases.
    fn bases(&mut self) -> Option<i64> {
        let is_small = self.next().is_some_and(|sign| sign.is_ascii_lowercase());
        let is_base = |sign: char| {
            sign.is_ascii_lowercase() == is_small && "ACGTN".contains(sign.to_ascii_uppercase())
        };
        let end = self.rest.find(|sign| !is_base(sign));
        let end = end.unwrap_or(self.rest.len());
        let bases = self.rest.get(..end)?;
        let unknown = bases.to_ascii_uppercase().matches('N').count();
        if end == 0 || unknown > 0 && unknown < end {
            return None;
        }
        let bases = self.skip(end);
        self.out.push_str(bases);
        i64::try_from(end).ok()
    }

    fn arrow(&mut self) -> bool {
        let is_there = ["->", ">", "\u{2192}"].iter().any(|arrow| self.drop(arrow));
        if is_there {
            self.out.push('>');
        }
        is_there
    }

    /// So many bases, or any number of them, in capitals.
    fn written(&mut self, size: Option<i64>) -> Option<String> {
        let from = self.out.len();
        let count = self.bases()?;
        let bases = self.out.get(from..)?.to_ascii_uppercase();
        size.is_none_or(|size| size == count).then_some(bases)
    }

    /// `G>A`, `G/A`, or `G>A/T`, with as many bases in each part as the places say.
    fn substitution(&mut self) -> bool {
        let size = Some(self.size().unwrap_or(1));
        let Some(before) = self.written(size) else {
            return false;
        };
        if !self.arrow() && !self.eat("/") {
            return false;
        }
        let Some(first) = self.written(size) else {
            return false;
        };
        let mut after = vec![first];
        while self.maybe(|text| {
            let other = (text.eat("/") || text.eat("|")).then(|| text.written(size));
            let other = other.flatten();
            let is_there = other.is_some();
            after.extend(other);
            is_there
        }) {}
        self.change = Some(Change::Exchange(before, after));
        true
    }

    /// The bases that a deletion names, or their number. A number says nothing new if it is right,
    /// so it isn't written, and a wrong one was meant for something else.
    fn extent(&mut self) -> bool {
        let size = self.size();
        let is_right = |count: i64| size == Some(count);
        if self.next().is_some_and(|sign| sign.is_ascii_digit()) {
            return self.number(COUNT).is_some_and(is_right);
        }
        if self.rest.starts_with('(') {
            return self.drop("(") && self.number(COUNT).is_some_and(is_right) && self.drop(")");
        }
        // The `ins` of a `delins` begins with no base, and neither does the end.
        self.bases()
            .is_none_or(|count| size.is_none_or(|size| size == count))
    }

    /// `del`, `dupC`, `delinsTT`, `insTAT` or `del3`.
    fn keywords(&mut self) -> bool {
        let words = [
            ("del", Change::Deletion),
            ("dup", Change::Duplication),
            ("inv", Change::Inversion),
        ];
        let first = words.into_iter().find(|(word, _)| self.eat(word));
        let first = first.map(|(_, change)| change);
        if first.is_some() && !self.extent() {
            return false;
        }
        if self.eat("ins") {
            let Some(bases) = self.written(None) else {
                return false;
            };
            self.change = match first {
                None => Some(Change::Insertion(bases)),
                Some(Change::Deletion) => Some(Change::Replacement(bases)),
                Some(_) => None,
            };
            return true;
        }
        self.change = first;
        self.change.is_some()
    }

    fn dna(&mut self, most: usize) -> bool {
        if !self.uncertain(most) || self.eat("_") && !self.uncertain(most) {
            return false;
        }
        let edit = |text: &mut Self| {
            text.maybe(|text| text.eat("=") && (!text.eat("/") || text.substitution()))
                || text.maybe(Self::substitution)
                || text.maybe(Self::keywords)
        };
        edit(self) || self.maybe(|text| text.eat("(") && edit(text) && text.eat(")"))
    }

    /// An amino acid by its three letters or its one, written in the same way, as its one.
    fn amino_acid(&mut self) -> Option<char> {
        self.long_amino_acid().or_else(|| self.short_amino_acid())
    }

    fn long_amino_acid(&mut self) -> Option<char> {
        let found = AMINO_ACIDS.iter().find(|(name, _)| self.drop(name));
        let (name, letter) = found?;
        // `Term` and `Stop` are older words for `Ter`.
        self.out.push_str(if *letter == '*' { "Ter" } else { name });
        Some(*letter)
    }

    fn short_amino_acid(&mut self) -> Option<char> {
        let letter = self.next()?;
        let is_one = letter == '*' || AMINO_ACIDS.iter().any(|(_, one)| *one == letter);
        is_one.then(|| {
            self.skip(1);
            self.out.push(letter);
            letter
        })
    }

    fn starts_keyword(&self) -> bool {
        ["del", "dup", "ins", "ext", "fs"]
            .iter()
            .any(|word| self.rest.starts_with(word))
    }

    /// `Gly12` or `12`, as the letter and the number.
    fn site(&mut self) -> Option<(Option<char>, i64)> {
        let letter = (!self.starts_keyword())
            .then(|| self.amino_acid())
            .flatten();
        Some((letter, self.digits(IN_PROTEIN)?))
    }

    /// Several amino acids, all with three letters or all with one. A stop is the last of them.
    fn amino_acids(&mut self) -> String {
        let mut found = String::new();
        let is_long = self.is_long();
        let next = |text: &mut Self| {
            if text.starts_keyword() {
                None
            } else if is_long {
                text.long_amino_acid()
            } else {
                text.short_amino_acid()
            }
        };
        while !found.ends_with('*')
            && let Some(letter) = next(self)
        {
            found.push(letter);
        }
        found
    }

    fn is_long(&self) -> bool {
        self.clone().long_amino_acid().is_some()
    }

    /// The amino acids of an insertion. Nothing else in a name says what they should be, and most
    /// surnames are written with letters of amino acids. So one letter each is enough only behind
    /// places as papers write them, as in `D770_N771insSVD`, and for no more than a short insertion.
    fn inserted(&mut self, is_placed: bool) -> Option<String> {
        let is_long = self.is_long();
        let named = self.amino_acids();
        let is_known = is_long || is_placed && named.len() <= INSERTED;
        (is_known && !named.is_empty()).then_some(named)
    }

    /// The amino acids that a deletion or a duplication repeats, such as the F of `F508delF`. They
    /// say nothing new, so they aren't written, but they have to be those of its places.
    fn repeats(&mut self, first: Option<char>, last: Option<char>, size: i64) -> bool {
        let before = self.out.clone();
        let named = self.amino_acids();
        self.out = before;
        named.is_empty()
            || i64::try_from(named.len()) == Ok(size)
                && named.chars().next() == first
                && named.chars().last() == last
    }

    /// The length that follows an `fs` or `ext`: `*3`, `Ter3`, `X3`, `3` or `*?`.
    fn length(&mut self) {
        self.maybe(|text| {
            let is_word = ["Term", "Ter", "Stop"].iter().any(|word| text.drop(word));
            if is_word {
                text.out.push_str("Ter");
            }
            let is_stop = is_word || text.eat("*") || text.eat("X");
            text.digits(LENGTH).is_some() || text.eat("?") || is_stop
        });
    }

    /// What follows the last site, as letters that are the same for every way to write it.
    fn protein_edit(&mut self, first: Option<char>, last: Option<char>, size: i64) -> String {
        // The same as before, and an effect that nobody can predict, as in `Met1?`.
        for sign in ["=", "?"] {
            if self.eat(sign) {
                return sign.to_owned();
            }
        }
        let new = (!self.starts_keyword())
            .then(|| self.amino_acid())
            .flatten();
        if self.eat("fs") {
            // The first new amino acid and the length are often left out.
            self.length();
            return "fs".to_owned();
        }
        // An X at the end is a stop in older papers.
        let new = new.map(|letter| if letter == 'X' { '*' } else { letter });
        let mut key: String = new.into_iter().collect();
        if self.eat("ext") {
            self.maybe(|text| text.amino_acid().is_some_and(|letter| letter != '*'));
            if !self.maybe(|text| text.dash() && (text.digits(LENGTH).is_some() || text.eat("?"))) {
                self.length();
            }
            return key + "ext";
        }
        while self.maybe(|text| text.eat("/") && text.amino_acid().is_some()) {
            key.push('/');
        }
        if new.is_some() {
            return key;
        }
        for word in ["del", "dup"] {
            if self.eat(word) {
                if !self.repeats(first, last, size) {
                    return String::new();
                }
                key.push_str(word);
                break;
            }
        }
        if self.eat("ins") {
            // `ins` stands between two neighbours, and `delins` replaces any number.
            let is_placed = first.is_some() && last.is_some() && (key == "del" || size == 2);
            let Some(named) = self.inserted(is_placed) else {
                return String::new();
            };
            key.push_str("ins");
            key.push_str(&named);
        }
        key
    }
}

fn is_wrapped(text: &str) -> Option<&str> {
    text.strip_prefix('(')?.strip_suffix(')')
}

/// A DNA change that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Dna {
    /// Written anew.
    pub(super) text: String,
    /// Whether it names bases of the reference, so that the service can compare them.
    pub(super) has_bases: bool,
    /// The first and the last place, if both are exact.
    pub(super) span: Option<(Site, Site)>,
    /// What happens there, if the name says it.
    pub(super) change: Option<Change>,
}

fn whole(change: &str, most: usize) -> Option<Text<'_>> {
    let mut text = Text::new(change);
    (text.dna(most) && text.rest.is_empty()).then_some(text)
}

/// Read one DNA change, without its `c.` in front.
pub(super) fn dna(kind: char, change: &str) -> Option<Dna> {
    let most = if matches!(kind, 'c' | 'n') {
        IN_TRANSCRIPT
    } else {
        ON_CHROMOSOME
    };
    let (mut read, is_whole) = match whole(change, most) {
        Some(read) => (read, true),
        None => (whole(is_wrapped(change)?, most)?, false),
    };
    let text = std::mem::take(&mut read.out);
    let text = if is_whole { text } else { format!("({text})") };
    let before = text.split("ins").next().unwrap_or_default();
    let has_bases = before
        .split("del")
        .flat_map(|part| part.split("dup"))
        .flat_map(|part| part.split("inv"))
        .any(|part| part.contains(|sign: char| "ACGTacgt".contains(sign)));
    let span = match read.places.as_slice() {
        [Some(only)] => Some((*only, *only)),
        [Some(first), Some(last)] => Some((*first, *last)),
        _ => None,
    };
    Some(Dna {
        text,
        has_bases,
        span,
        change: read.change,
    })
}

/// A protein change that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Protein {
    /// Written anew.
    pub(super) text: String,
    /// The same letters for every way to write it.
    pub(super) key: String,
}

/// One whole protein cell such as Y537C/N/S or G12C, G12D. Keep the site once and
/// send every replacement together. Different sites stay separate.
pub(super) fn alternatives(cell: &str) -> Option<String> {
    if !cell.contains([',', '/']) {
        return None;
    }
    let mut parts = cell.split([',', '/']).map(str::trim);
    let mut first = Text::new(parts.next()?);
    first.drop("p.");
    let site = first.site()?;
    site.0?;
    first.amino_acid()?;
    if !first.rest.is_empty() {
        return None;
    }
    for part in parts {
        let mut next = Text::new(part);
        next.drop("p.");
        if next.maybe(|text| text.site() == Some(site)) {
            next.out.clear();
        }
        next.amino_acid()?;
        if !next.rest.is_empty() {
            return None;
        }
        first.out.push('/');
        first.out.push_str(&next.out);
    }
    Some(format!("p.{}", first.out))
}

/// Read one protein change, without its `p.` in front.
pub(super) fn protein(change: &str) -> Option<Protein> {
    let inner = change.strip_prefix('(');
    let mut text =
        Text::new(inner.map_or(change, |inner| inner.strip_suffix(')').unwrap_or(inner)));
    let (first, from) = text.site()?;
    let has_second = text.maybe(|text| text.eat("_") || text.dash());
    let (last, to) = if has_second {
        text.site()?
    } else {
        (first, from)
    };
    let edit = text.protein_edit(first, last, to - from + 1);
    if edit.is_empty() || !text.rest.is_empty() {
        return None;
    }
    let letter = |letter: Option<char>| letter.map(String::from).unwrap_or_default();
    let second = if has_second {
        format!("_{}{to}", letter(last))
    } else {
        String::new()
    };
    Some(Protein {
        key: format!("{}{from}{second}{edit}", letter(first)),
        text: match inner {
            Some(_) => format!("({})", text.out),
            None => text.out,
        },
    })
}

/// The protein change in a text about one variant, as it is written there. It is the last word that
/// reads as one, such as `p.V640E` in `chr7:g.140753336A>T (p.V640E)`.
pub(in super::super) fn typed_protein(text: &str) -> Option<&str> {
    text.split_whitespace().rev().find_map(|word| {
        let start = word.find("p.").unwrap_or_default();
        let word = word.get(start..)?.trim_start_matches(['(', '[']);
        let mut word = word.trim_end_matches([',', ';', ']']);
        while word.matches(')').count() > word.matches('(').count() {
            word = word.strip_suffix(')')?;
        }
        protein(word.trim_start_matches("p.")).map(|_| word)
    })
}

/// Whether a name is an accession as RefSeq, Ensembl and LRG give them out, or a chromosome.
pub(super) fn is_accession(name: &str) -> bool {
    if let Some(chromosome) = name.strip_prefix("chr") {
        let number = chromosome.parse::<u8>().ok();
        return matches!(chromosome, "X" | "Y" | "M" | "MT")
            || number.is_some_and(|number| {
                (1..=22).contains(&number) && number.to_string() == chromosome
            });
    }
    let (base, version) = name.split_once('.').unwrap_or((name, "1"));
    let is_number = |text: &str, sizes: &[usize]| {
        sizes.contains(&text.len()) && text.bytes().all(|sign| sign.is_ascii_digit())
    };
    if !is_number(version, &[1, 2]) {
        return false;
    }
    if let Some(number) = base.strip_prefix("ENST") {
        return is_number(number, &[11]);
    }
    let Some((kind, number)) = base.split_once('_') else {
        return false;
    };
    match kind {
        "NM" | "NR" | "XM" | "XR" => is_number(number, &[6, 9]),
        "NG" => is_number(number, &[6]),
        "NC" => is_number(number, &[6]) && (number.starts_with("0000") || number == "012920"),
        "LRG" => {
            let (gene, transcript) = number.split_once('t').unwrap_or((number, "1"));
            is_number(gene, &[1, 2, 3, 4]) && is_number(transcript, &[1, 2])
        }
        _ => false,
    }
}
