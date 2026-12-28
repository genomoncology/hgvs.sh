//! What a child has from its parents, worked out from what the file says about the three.
//!
//! Where the parts of the genome come from decides it: both parents, or only one of them on X, on
//! Y and in the mitochondrion.

pub(crate) mod hits;

use super::super::filter::{Answer, Value};
use super::{AlleleValues, Column, Reading, Role, Sex};
use serde::Serialize;
use std::ops::RangeInclusive;

/// What `well_read` asks for. docs/details.md says where each limit is from.
const LEAST_QUALITY: f64 = 20.0;
/// On a single X or Y. Where a person has the allele, a low quality mostly doubts between one copy
/// and two, and both say the same. Slivar takes it for every male on X.
const LEAST_QUALITY_OF_A_SINGLE: f64 = 10.0;
const LEAST_DEPTH: f64 = 6.0;
/// Where a man is called without the allele on his only X or Y. GATK writes the smallest depth of a
/// whole block there, and a block goes on as long as the quality stays at 99, which 3 reads give.
const LEAST_DEPTH_WITHOUT_IT: f64 = 3.0;
const SHARE_OF_ONE_COPY: RangeInclusive<f64> = 0.2..=0.8;
const SHARE_OF_A_SINGLE: f64 = 0.75;
/// A variant that is new in the child may be in a part of the cells only.
const SHARE_OF_A_NEW_SINGLE: f64 = 0.3;
const MEANING: &str = "well_read asks all three, but on Y not the mother. It wants quality 20 and depth 6. On a single X or Y, quality 10 and, for a man called without the allele, 3 reads are enough. 20 to 80% of the reads for one of two copies, and for a single X or Y more than 75%, or more than 30% if it is new in the child. At most one read in all of those called without it.";

const SEX_NOTE: &str =
    "On X and Y the answers depend on the child's sex: add --sex male or --sex female.";
const BUILD_NOTE: &str = "The ends that X and Y share lie elsewhere on each genome build: add --assembly GRCh38 or --assembly GRCh37.";

/// A question about a child and both parents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FamilyWord {
    /// The child has it, and no parent who could pass it on does.
    NewInChild,
    /// The child has two copies, and each parent has one.
    BothCopies,
    /// A boy has it on X, his mother has one copy and his father has none.
    XFromMother,
    /// Two different changes in one gene, on opposite copies.
    TwoHits,
    /// The readings that the other three rest on are good.
    WellRead,
}

const OTHER_BUILD_NOTE: &str = "The header names another genome build than GRCh37 and GRCh38. Which ends X and Y share there isn't known here, so an answer on X or Y that depends on it is unknown.";

/// The genome build of a file, which says where X and Y share their ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Build {
    /// GRCh37.
    Grch37,
    /// GRCh38.
    Grch38,
    /// Another one, whose shared ends aren't known here.
    Other,
}

impl Build {
    /// Whether this place lies in one of the ends that X and Y share. None if that isn't known.
    /// See <https://www.ncbi.nlm.nih.gov/grc/human>.
    pub(super) fn shares(self, part: Part) -> Option<bool> {
        let (ends, position) = match (part, self) {
            (Part::X(at), Self::Grch37) => {
                ([60_001.0..=2_699_520.0, 154_931_044.0..=155_260_560.0], at)
            }
            (Part::X(at), Self::Grch38) => {
                ([10_001.0..=2_781_479.0, 155_701_383.0..=156_030_895.0], at)
            }
            (Part::Y(at), Self::Grch37) => {
                ([10_001.0..=2_649_520.0, 59_034_050.0..=59_363_566.0], at)
            }
            (Part::Y(at), Self::Grch38) => {
                ([10_001.0..=2_781_479.0, 56_887_903.0..=57_217_415.0], at)
            }
            (Part::X(_) | Part::Y(_), Self::Other) => return None,
            (Part::Mitochondrion | Part::Other, _) => return Some(false),
        };
        Some(ends.iter().any(|end| end.contains(&position)))
    }
}

/// How a place is passed on to this child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// One copy from each parent.
    Both,
    /// The same, but her father has only one X.
    GirlsX,
    /// One copy, from his mother.
    BoysX,
    /// One copy, from his father.
    BoysY,
    /// She has none.
    GirlsY,
    /// From the mother, and it may be a mixture.
    Mitochondrion,
}

impl Way {
    /// Whether this parent passes something on, or this is the child.
    fn counts(self, role: Role) -> bool {
        match role {
            Role::Father => matches!(self, Self::Both | Self::GirlsX | Self::BoysY),
            Role::Mother => !matches!(self, Self::BoysY | Self::GirlsY),
            _ => true,
        }
    }

    /// Whether this person has something to read there. The answer doesn't depend on the other
    /// words, so a father is asked on his son's X too. A mother has no Y.
    fn is_read(self, role: Role) -> bool {
        role != Role::Mother || !matches!(self, Self::BoysY | Self::GirlsY)
    }

    /// Whether this person has a single X or Y there.
    fn is_single(self, role: Role) -> bool {
        match role {
            Role::Child => matches!(self, Self::BoysX | Self::BoysY),
            Role::Father => matches!(self, Self::GirlsX | Self::BoysX | Self::BoysY),
            _ => false,
        }
    }
}

/// How many of a person's copies have the allele.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Copies {
    None,
    One,
    All,
}

/// The child, the father and the mother in a file, with what decides how X and Y are passed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Trio {
    /// The place of each sample. None is the chosen one, whose fields need no name in front.
    pub(super) child: Option<usize>,
    pub(super) father: Option<usize>,
    pub(super) mother: Option<usize>,
    pub(super) absent: [bool; 2],
    pub(super) sex: Option<Sex>,
    pub(super) build: Option<Build>,
}

const PARENTS: [Role; 2] = [Role::Father, Role::Mother];
const ALL: [Role; 3] = [Role::Child, Role::Father, Role::Mother];

impl Trio {
    /// What the word says about this allele. Missing if it can't be known.
    pub fn value<'a, 'v>(&self, word: FamilyWord, allele: &impl AlleleValues<'v>) -> Value<'a> {
        match self.answer(word, allele) {
            Answer::Yes => Value::Flag(true),
            Answer::No => Value::Flag(false),
            Answer::Unknown => Value::Missing,
        }
    }

    pub(super) fn answer<'v>(&self, word: FamilyWord, allele: &impl AlleleValues<'v>) -> Answer {
        // A star says that another variant took the place away, which is no variant of its own.
        if !allele.is_alternate() || matches!(allele.value(Column::Alt), Value::Text("*")) {
            return Answer::No;
        }
        let ways = part(allele).ways(self.build, self.sex);
        let mut answers = ways.iter().flatten().map(|way| match word {
            FamilyWord::TwoHits => Answer::Unknown,
            FamilyWord::NewInChild => self.is_new(*way, allele),
            FamilyWord::BothCopies => self.is_on_both(*way, allele),
            FamilyWord::XFromMother => self.is_from_mother(*way, allele),
            FamilyWord::WellRead => self.is_well_read(*way, allele),
        });
        let first = answers.next().unwrap_or(Answer::Unknown);
        if answers.all(|answer| answer == first) {
            first
        } else {
            Answer::Unknown
        }
    }

    fn read<'v>(&self, role: Role, reading: Reading, allele: &impl AlleleValues<'v>) -> Value<'v> {
        if (role == Role::Father && self.absent[0]) || (role == Role::Mother && self.absent[1]) {
            return Value::Missing;
        }
        let place = match role {
            Role::Father => self.father,
            Role::Mother => self.mother,
            _ => self.child,
        };
        allele.value(place.map_or(reading.column(), |place| Column::At(role, place, reading)))
    }

    fn number<'v>(
        &self,
        role: Role,
        reading: Reading,
        allele: &impl AlleleValues<'v>,
    ) -> Option<f64> {
        match self.read(role, reading, allele) {
            Value::Number(number) => Some(number),
            _ => None,
        }
    }

    /// None if the genotype isn't called, or says that there is no copy where nothing was read.
    fn copies<'v>(&self, role: Role, allele: &impl AlleleValues<'v>) -> Option<Copies> {
        let Value::Text(word) = self.read(role, Reading::Genotype, allele) else {
            return None;
        };
        let number = |reading| self.number(role, reading, allele);
        match word {
            "het" => return Some(Copies::One),
            "hom" => return Some(Copies::All),
            _ => {}
        }
        let was_read = match number(Reading::Depth) {
            // A genotype at zero depth has already passed the check for counted reads.
            Some(0.0) => true,
            Some(depth) => depth >= 1.0,
            // The share is missing where the reads of all alleles come to nothing.
            None => {
                number(Reading::AltReads).is_none() || number(Reading::AlleleFraction).is_some()
            }
        };
        was_read.then_some(Copies::None)
    }

    fn has<'v>(&self, role: Role, allele: &impl AlleleValues<'v>) -> Answer {
        let copies = self.copies(role, allele);
        known(copies.map(|copies| copies != Copies::None))
    }

    fn has_exactly<'v>(
        &self,
        role: Role,
        copies: Copies,
        allele: &impl AlleleValues<'v>,
    ) -> Answer {
        known(self.copies(role, allele).map(|found| found == copies))
    }

    fn is_new<'v>(&self, way: Way, allele: &impl AlleleValues<'v>) -> Answer {
        if way == Way::GirlsY {
            return Answer::No;
        }
        let parents = PARENTS.iter().filter(|role| way.counts(**role));
        let without = parents.map(|role| self.has_exactly(*role, Copies::None, allele));
        all([self.has(Role::Child, allele)].into_iter().chain(without))
    }

    fn is_on_both<'v>(&self, way: Way, allele: &impl AlleleValues<'v>) -> Answer {
        if way != Way::Both {
            return Answer::No;
        }
        let of = |role, copies| self.has_exactly(role, copies, allele);
        all([
            of(Role::Child, Copies::All),
            of(Role::Father, Copies::One),
            of(Role::Mother, Copies::One),
        ])
    }

    fn is_from_mother<'v>(&self, way: Way, allele: &impl AlleleValues<'v>) -> Answer {
        if way != Way::BoysX {
            return Answer::No;
        }
        all([
            self.has(Role::Child, allele),
            self.has_exactly(Role::Mother, Copies::One, allele),
            self.has_exactly(Role::Father, Copies::None, allele),
        ])
    }

    fn is_well_read<'v>(&self, way: Way, allele: &impl AlleleValues<'v>) -> Answer {
        if way == Way::GirlsY {
            return Answer::No;
        }
        let mut parents = PARENTS.into_iter().filter(|role| way.counts(*role));
        let is_inherited = parents.any(|role| self.has(role, allele) == Answer::Yes);
        let mut answer = Answer::Yes;
        // Who is called without it and has a read of it, and whether one of them has more.
        let (mut with_a_read, mut has_more, mut is_known) = (0, false, true);
        for role in ALL.into_iter().filter(|role| way.is_read(*role)) {
            let number = |reading| self.number(role, reading, allele);
            let least = if way.is_single(role) {
                LEAST_QUALITY_OF_A_SINGLE
            } else {
                LEAST_QUALITY
            };
            let quality = number(Reading::GenotypeQuality).map(|found| found >= least);
            let copies = self.copies(role, allele);
            let least = if way.is_single(role) && copies == Some(Copies::None) {
                LEAST_DEPTH_WITHOUT_IT
            } else {
                LEAST_DEPTH
            };
            let depth = number(Reading::Depth).map(|found| found >= least);
            let share =
                |fits: &dyn Fn(f64) -> bool| known(number(Reading::AlleleFraction).map(fits));
            let reads = match copies {
                None => Answer::Unknown,
                Some(Copies::None) => {
                    match number(Reading::AltReads) {
                        None => is_known = false,
                        Some(reads) => {
                            with_a_read += usize::from(reads >= 1.0);
                            has_more |= reads >= 2.0;
                        }
                    }
                    Answer::Yes
                }
                Some(_) if way.is_single(role) => share(&|share| {
                    share
                        > if role == Role::Child && !is_inherited {
                            SHARE_OF_A_NEW_SINGLE
                        } else {
                            SHARE_OF_A_SINGLE
                        }
                }),
                Some(Copies::One) if way != Way::Mitochondrion => {
                    share(&|share| SHARE_OF_ONE_COPY.contains(&share))
                }
                Some(_) => Answer::Yes,
            };
            answer = all([answer, known(quality), known(depth), reads]);
        }
        let few_reads = if has_more || with_a_read > 1 {
            Answer::No
        } else if is_known {
            Answer::Yes
        } else {
            Answer::Unknown
        };
        all([answer, few_reads])
    }

    /// What a row says about the three, by the genotypes of all its alleles.
    fn look<'v>(&self, alleles: impl Iterator<Item = impl AlleleValues<'v>>) -> Seen {
        let mut called = [Called::default(); 3];
        let (mut ways, mut seen) = ([None; 3], Seen::default());
        for (index, allele) in alleles.enumerate() {
            if index == 0 {
                let part = part(&allele);
                ways = part.ways(self.build, self.sex);
                let (always, never) = part.shares(self.build);
                let by_sex = match part {
                    Part::X(_) | Part::Y(_) => !always,
                    Part::Mitochondrion | Part::Other => false,
                };
                seen.needs_sex = self.sex.is_none() && by_sex;
                seen.needs_build = !always && !never;
            }
            for (called, role) in called.iter_mut().zip(ALL) {
                called.add(index + 1, self.copies(role, &allele));
            }
        }
        let called = called.map(Called::pair);
        let mut answers = ways.into_iter().flatten().map(|way| fits(way, called));
        let first = answers.next().flatten();
        seen.fits = first.filter(|_| answers.all(|answer| answer == first));
        seen
    }
}

/// What a row adds to the counts.
#[derive(Clone, Copy, Default)]
struct Seen {
    fits: Option<bool>,
    needs_sex: bool,
    needs_build: bool,
}

/// Whether the child's genotype can come from these parents, by the rule of `bcftools +mendelian2`.
/// None if that can't be told, or if nobody whose genotype counts differs from the reference. A
/// mixture in the mitochondrion is nothing odd.
fn fits(way: Way, called: [Option<[usize; 2]>; 3]) -> Option<bool> {
    let mut counted = called.iter().zip(ALL).filter(|(_, role)| way.counts(*role));
    if counted.all(|(pair, _)| pair.is_none_or(|pair| pair == [0, 0])) {
        return None;
    }
    let [child, father, mother] = called;
    match way {
        Way::Both | Way::GirlsX => from_both(child?, father, mother),
        Way::BoysX => Some(from_one(child?, mother?)),
        Way::BoysY => Some(from_one(child?, father?)),
        Way::Mitochondrion => {
            let mother = mother?;
            Some(child?.iter().any(|copy| mother.contains(copy)))
        }
        Way::GirlsY => None,
    }
}

/// The alleles that a person has, from what each allele of the row says. 0 is the reference.
#[derive(Clone, Copy, Default)]
struct Called {
    some: [usize; 2],
    is_missing: bool,
}

impl Called {
    fn add(&mut self, index: usize, copies: Option<Copies>) {
        match (copies, self.some) {
            (None, _) => self.is_missing = true,
            (Some(Copies::None), _) => {}
            (Some(Copies::All), _) => self.some = [index, index],
            (Some(Copies::One), [0, 0]) => self.some = [0, index],
            (Some(Copies::One), [0, other]) => self.some = [other, index],
            // Three copies aren't passed on by these rules.
            (Some(Copies::One), _) => self.is_missing = true,
        }
    }

    fn pair(self) -> Option<[usize; 2]> {
        (!self.is_missing).then_some(self.some)
    }
}

fn from_one(child: [usize; 2], parent: [usize; 2]) -> bool {
    let [one, other] = child;
    one == other && parent.contains(&one)
}

fn from_both(
    child: [usize; 2],
    father: Option<[usize; 2]>,
    mother: Option<[usize; 2]>,
) -> Option<bool> {
    let [one, other] = child;
    match (father, mother) {
        (Some(father), Some(mother)) => Some(
            father.contains(&one) && mother.contains(&other)
                || mother.contains(&one) && father.contains(&other),
        ),
        // One parent is enough to see that it can't be.
        (Some(parent), None) | (None, Some(parent)) => {
            let shares = child.iter().any(|copy| parent.contains(copy));
            (!shares).then_some(false)
        }
        (None, None) => None,
    }
}

/// A part of the genome that is passed on in its own way, with the place on X or Y.
#[derive(Clone, Copy)]
pub(super) enum Part {
    X(f64),
    Y(f64),
    Mitochondrion,
    Other,
}

impl Part {
    // Avoid claiming a copy count when any possible inheritance path has only one.
    pub(super) fn single(self, build: Build, sex: Option<Sex>, role: Role) -> bool {
        self.ways(Some(build), sex)
            .into_iter()
            .flatten()
            .any(|way| {
                way.is_single(role) || matches!(way, Way::Mitochondrion | Way::BoysY | Way::GirlsY)
            })
    }

    /// Every way in which the place may be passed on. There are several if nobody says what the
    /// child's sex or the genome build is. The ends of Y were taken from X, so they count as X's.
    fn ways(self, build: Option<Build>, sex: Option<Sex>) -> [Option<Way>; 3] {
        let of_sex = |boys, girls| match sex {
            Some(Sex::Male) => [Some(boys), None],
            Some(Sex::Female) => [Some(girls), None],
            None => [Some(boys), Some(girls)],
        };
        let (always, never) = self.shares(build);
        let [first, second] = match self {
            Part::Mitochondrion => return [Some(Way::Mitochondrion), None, None],
            Part::Other => return [Some(Way::Both), None, None],
            Part::X(_) | Part::Y(_) if always => [None, None],
            Part::X(_) => of_sex(Way::BoysX, Way::GirlsX),
            Part::Y(_) => of_sex(Way::BoysY, Way::GirlsY),
        };
        [first, second, (!never).then_some(Way::Both)]
    }

    /// Whether the place surely lies in an end that X and Y share, and whether it surely doesn't.
    fn shares(self, build: Option<Build>) -> (bool, bool) {
        let each = match build {
            Some(build) => [build.shares(self); 2],
            None => [Build::Grch37, Build::Grch38].map(|build| build.shares(self)),
        };
        (each == [Some(true); 2], each == [Some(false); 2])
    }
}

fn part<'v>(allele: &impl AlleleValues<'v>) -> Part {
    let Value::Text(name) = allele.value(Column::Chromosome) else {
        return Part::Other;
    };
    location(name, || match allele.value(Column::Position) {
        Value::Number(position) => position,
        _ => 0.0,
    })
}

pub(super) fn location(name: &str, position: impl FnOnce() -> f64) -> Part {
    // RefSeq's names have a version, and PLINK writes numbers.
    let name = name.split_once('.').map_or(name, |(name, _)| name);
    let name = match name.split_at_checked(3) {
        Some((prefix, rest)) if prefix.eq_ignore_ascii_case("chr") => rest,
        _ => name,
    };
    match name {
        "X" | "x" | "23" | "NC_000023" => Part::X(position()),
        "Y" | "y" | "24" | "NC_000024" => Part::Y(position()),
        "M" | "m" | "MT" | "mt" | "mT" | "Mt" | "26" | "NC_012920" | "NC_001807" => {
            Part::Mitochondrion
        }
        _ => Part::Other,
    }
}

fn known(answer: Option<bool>) -> Answer {
    answer.map_or(Answer::Unknown, Answer::from)
}

/// Yes if all are, no if one is, and else unknown.
fn all(answers: impl IntoIterator<Item = Answer>) -> Answer {
    let mut result = Answer::Yes;
    for answer in answers {
        match answer {
            Answer::No => return Answer::No,
            Answer::Unknown => result = Answer::Unknown,
            Answer::Yes => {}
        }
    }
    result
}

/// What the summary says about a child and its parents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyTally {
    trio: Trio,
    affected: Vec<Role>,
    /// Whether the question names `well_read`.
    explains: bool,
    /// The question filters by another word and leaves `well_read` out. True if its parts are
    /// joined by `or`, so that it needs brackets first.
    advises: Option<bool>,
    checked: usize,
    wrong: usize,
    needs_sex: bool,
    needs_build: bool,
    kept: usize,
    badly_read: usize,
    untold: usize,
}

/// How many places can't come from these parents, as a page and the command say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Misfits {
    None,
    /// Every family has a few, from a misread or a new variant.
    Few,
    /// Too few places could be checked, or they say neither one nor the other.
    Unsure,
    /// Two samples may be swapped, or a parent is somebody else.
    Many,
}

/// Many is at least so many.
const MANY: usize = 5;
/// And more than one in so many. In four public families of the 1000 Genomes, 1 to 2% of the places
/// don't fit the right parents, and 8 to 33% don't fit if one of the two is a stranger.
const ONE_IN: usize = 20;
/// With fewer places than this, a stranger passes for a parent too often. Of 24 strangers in those
/// families, 47% show nothing wrong in 3 places from all over the genome. The share of those with
/// at most one in [`ONE_IN`] falls to 8.5% with 20 places, and to 4.7% with 25.
const ENOUGH: usize = 25;

impl Misfits {
    /// Nothing if no place could be checked.
    fn of(wrong: usize, checked: usize) -> Option<Self> {
        let is_usual = Self::is_usual(wrong, checked);
        (checked > 0).then_some(match wrong {
            MANY.. if !is_usual => Self::Many,
            _ if !is_usual || checked < ENOUGH => Self::Unsure,
            0 => Self::None,
            _ => Self::Few,
        })
    }

    /// Whether at most one in 20 doesn't fit.
    const fn is_usual(wrong: usize, checked: usize) -> bool {
        wrong.saturating_mul(ONE_IN) <= checked
    }

    const fn advice(self, wrong: usize, checked: usize) -> &'static str {
        match self {
            Self::None => "",
            Self::Few => " A few such places are usual.",
            Self::Unsure if Self::is_usual(wrong, checked) => {
                " That's too few places to tell whether these are the parents."
            }
            Self::Unsure => {
                " That's more than usual, but too few places to tell: check who is who."
            }
            Self::Many => " That's many: check who is who.",
        }
    }
}

/// What a person can say so that more of the family's rows have an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Need {
    /// The child's sex.
    Sex,
    /// The genome build.
    Assembly,
}

#[derive(Serialize)]
struct Counts {
    places_checked: usize,
    places_not_inherited: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    not_inherited: Option<Misfits>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    needs: Vec<Need>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rows_not_well_read: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rows_without_a_reading: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

impl Serialize for FamilyTally {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Counts {
            places_checked: self.checked,
            places_not_inherited: self.wrong,
            not_inherited: Misfits::of(self.wrong, self.checked),
            needs: self.needs(),
            rows_not_well_read: self.badly_read().map(|(badly, _)| badly),
            rows_without_a_reading: self.badly_read().map(|(_, untold)| untold),
            notes: self.notes(),
        }
        .serialize(serializer)
    }
}

impl FamilyTally {
    /// How many of the rows were read badly, and how many can't be told, if the question doesn't
    /// ask for good readings itself.
    pub(super) fn badly_read(&self) -> Option<(usize, usize)> {
        self.advises.map(|_| (self.badly_read, self.untold))
    }

    pub(super) fn new(
        trio: Trio,
        affected: Vec<Role>,
        explains: bool,
        advises: Option<bool>,
    ) -> Self {
        Self {
            trio,
            affected,
            explains,
            advises,
            checked: 0,
            wrong: 0,
            needs_sex: false,
            needs_build: false,
            kept: 0,
            badly_read: 0,
            untold: 0,
        }
    }

    /// Count a row of the file.
    pub(super) fn see<'v>(&mut self, alleles: impl Iterator<Item = impl AlleleValues<'v>>) {
        let seen = self.trio.look(alleles);
        self.checked += usize::from(seen.fits.is_some());
        self.wrong += usize::from(seen.fits == Some(false));
        self.needs_sex |= seen.needs_sex;
        self.needs_build |= seen.needs_build;
    }

    /// Count a row that is kept, by the alleles that keep it.
    pub(super) fn keep<'v>(&mut self, alleles: impl Iterator<Item = impl AlleleValues<'v>>) {
        if self.advises.is_none() {
            return;
        }
        let answers = alleles.map(|allele| self.trio.answer(FamilyWord::WellRead, &allele));
        let answer = Answer::any(answers);
        self.kept += 1;
        self.badly_read += usize::from(answer == Answer::No);
        self.untold += usize::from(answer == Answer::Unknown);
    }

    /// Everything that the summary says about the family, one sentence or two for each line.
    pub(super) fn lines(&self) -> Vec<String> {
        let mut lines: Vec<_> = self.advice().into_iter().collect();
        if self.explains || !lines.is_empty() {
            lines.push(MEANING.to_owned());
        }
        if let Some(misfits) = Misfits::of(self.wrong, self.checked) {
            let noun = if self.checked == 1 { "place" } else { "places" };
            lines.push(format!(
                "The child's genotype can't come from these parents in {} of {} {noun} where it could be checked and one of the three differs from the reference.{}",
                self.wrong,
                self.checked,
                misfits.advice(self.wrong, self.checked)
            ));
        }
        lines.extend(self.notes());
        lines
    }

    /// What `well_read` would leave out.
    fn advice(&self) -> Option<String> {
        let needs_brackets = self.advises?;
        let add = if needs_brackets {
            "put the filter in brackets and add `and well_read`"
        } else {
            "add `and well_read`"
        };
        Some(match (self.kept, self.badly_read, self.untold) {
            (_, 0, 0) => return None,
            (1, 0, _) => "1 row. It lacks a reading that would tell whether it is well read. `and well_read` leaves it out.".to_owned(),
            (1, ..) => format!("1 row. It isn't well read: {add}."),
            (kept, 0, untold) => format!(
                "{kept} rows. {untold} of them {} a reading that would tell whether they are well read. `and well_read` leaves them out.",
                if untold == 1 { "lacks" } else { "lack" }
            ),
            (kept, badly_read, untold) => {
                let are = if badly_read == 1 { "isn't" } else { "aren't" };
                let others = match untold {
                    0 => String::new(),
                    1 => ", and 1 lacks a reading that would tell".to_owned(),
                    _ => format!(", and {untold} lack a reading that would tell"),
                };
                format!("{kept} rows. {badly_read} of them {are} well read{others}: {add}.")
            }
        })
    }

    fn needs(&self) -> Vec<Need> {
        let needs = [
            (self.needs_sex, Need::Sex),
            // Another build than the two has other ends, and nobody can say where.
            (
                self.needs_build && self.trio.build != Some(Build::Other),
                Need::Assembly,
            ),
        ];
        let needs = needs.into_iter().filter(|(is_needed, _)| *is_needed);
        needs.map(|(_, need)| need).collect()
    }

    /// What a person has to know or to add.
    fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.needs_sex {
            notes.push(SEX_NOTE.to_owned());
        }
        if self.needs_build {
            let is_other = self.trio.build == Some(Build::Other);
            notes.push(
                if is_other {
                    OTHER_BUILD_NOTE
                } else {
                    BUILD_NOTE
                }
                .to_owned(),
            );
        }
        for role in &self.affected {
            let parent = role.name();
            let others = PARENTS
                .iter()
                .filter(|other| !self.affected.contains(other));
            let without: String = others
                .map(|other| format!(" and {}.genotype = ref", other.name()))
                .collect();
            notes.push(format!(
                "The PED file marks the {parent} as affected, and new_in_child, both_copies and x_from_mother assume healthy parents. For a variant from the {parent}: child.genotype in (het, hom) and {parent}.genotype in (het, hom){without}"
            ));
        }
        notes
    }
}
