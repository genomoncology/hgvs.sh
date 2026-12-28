//! A small search language: conditions on named fields, joined by `and`, `or`, `not` and brackets.
//!
//! This module reads a line, checks its names and values, and answers yes, no or unknown.
//! The caller supplies the [`Field`]s a line may name and, for each thing it asks about, a
//! function that gives the [`Value`] of a field. So the language knows nothing about VCF.
//!
//! ```
//! use hgvs_sh::filter::{Answer, Field, Filter, Kind, Value};
//!
//! static FIELDS: &[Field<char>] = &[Field {
//!     id: 'a',
//!     name: "age",
//!     kind: Kind::Number,
//!     meaning: "Age in years.",
//!     example: "age >= 18",
//!     also: &["years"],
//!     plain: |text| text,
//!     covers: |_| &[],
//!     without: &[],
//!     owners: &[],
//! }];
//!
//! let filter = Filter::parse("not age in 0..17", FIELDS)?;
//! assert_eq!(filter.answer(&|_| Value::Number(18.0)), Answer::Yes);
//! assert_eq!(filter.answer(&|_| Value::Missing), Answer::Unknown);
//! # Ok::<(), hgvs_sh::filter::FilterError>(())
//! ```

mod next;
pub(crate) mod owned;
mod read;
mod step;

pub(crate) use next::{Next, Wants, next, written};
pub use step::{Comparison, Simple, Step};

use serde::Serialize;
use std::ops::{Bound, RangeBounds};

/// The most characters a filter line may have.
pub const MAX_CHARACTERS: usize = 20_000;
/// How deep brackets and `not` may nest.
pub const MAX_NESTING: usize = 50;

/// Whether something meets a condition. A value that isn't there makes the answer unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It meets the condition.
    Yes,
    /// It doesn't.
    No,
    /// A value the answer depends on is missing.
    Unknown,
}

impl Answer {
    /// Yes if any answer is yes, else unknown if any is unknown, else no.
    pub fn any(answers: impl IntoIterator<Item = Self>) -> Self {
        let mut result = Self::No;
        for answer in answers {
            match answer {
                Self::Yes => return Self::Yes,
                Self::Unknown => result = Self::Unknown,
                Self::No => {}
            }
        }
        result
    }
}

/// The answers that are still possible while some values are yet to come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outlook(Pairs);

impl Outlook {
    /// Settled only by a lookup, which answers yes or no.
    pub(crate) const YES_OR_NO: Self = Self(Pairs(0o401));

    /// Whether this answer is still possible.
    pub fn can_be(self, answer: Answer) -> bool {
        self.0.0 & Pairs::same(answer).0 != 0
    }

    /// The answer, if only one is possible.
    pub fn settled(self) -> Option<Answer> {
        match self.0.0 {
            0o400 => Some(Answer::Yes),
            0o001 => Some(Answer::No),
            0o020 => Some(Answer::Unknown),
            _ => None,
        }
    }

    /// The outlook for both conditions together.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self(self.0.and(other.0))
    }
}

/// Possible `(left, right)` answer pairs, one bit per pair: `No=0, Unknown=1, Yes=2`, bit `3*l+r`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pairs(u16);

impl Pairs {
    const DIAG: u16 = 0o421;
    const LEFT_OUT: u16 = 0o006;
    const DIFF: u16 = 0o777 & !Self::DIAG;
    const OPEN: Self = Self(Self::DIAG);

    #[inline]
    pub(crate) const fn one(left: Answer, right: Answer) -> Self {
        const fn code(a: Answer) -> u8 {
            match a {
                Answer::No => 0,
                Answer::Unknown => 1,
                Answer::Yes => 2,
            }
        }
        Self(1 << (code(left) * 3 + code(right)))
    }

    #[inline]
    pub(crate) const fn same(answer: Answer) -> Self {
        Self::one(answer, answer)
    }

    #[inline]
    pub(crate) fn and(self, other: Self) -> Self {
        let (a, b) = (self.0, other.0);
        if (a | b) & !Self::DIAG == 0 {
            let y = a & b & 0o400;
            let u = ((a & b) | ((a >> 4) & b) | (a & (b >> 4))) & 0o020;
            let n = (a | b) & 0o001;
            return Self(y | u | n);
        }
        Self::and_general(a, b)
    }

    #[cold]
    fn and_general(mut a: u16, b: u16) -> Self {
        let mut out = 0;
        while a != 0 {
            let i = a.trailing_zeros() as u8;
            a &= a - 1;
            let mut right = b;
            while right != 0 {
                let j = right.trailing_zeros() as u8;
                right &= right - 1;
                out |= 1 << ((i / 3).min(j / 3) * 3 + (i % 3).min(j % 3));
            }
        }
        Self(out)
    }

    #[inline]
    pub(crate) fn or(self, other: Self) -> Self {
        self.opposite().and(other.opposite()).opposite()
    }

    #[inline]
    fn all(pairs: impl IntoIterator<Item = Self>) -> Self {
        let mut result = Self::same(Answer::Yes);
        for pair in pairs {
            result = result.and(pair);
            if result == Self::same(Answer::No) {
                break;
            }
        }
        result
    }

    #[inline]
    fn opposite(self) -> Self {
        Self(self.0.reverse_bits() >> 7)
    }

    /// The answers possible on the left side.
    #[inline]
    pub(crate) fn left(self) -> Outlook {
        let m = self.0;
        let n = u16::from(m & 0o007 != 0);
        let u = u16::from(m & 0o070 != 0) << 4;
        let y = u16::from(m & 0o700 != 0) << 8;
        Outlook(Self(y | u | n))
    }

    fn verdict(self, mask: u16) -> Answer {
        if self.0 & mask == 0 {
            Answer::No
        } else if self.0 & !mask == 0 {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }

    /// Whether every possible pair is `(No, != No)` (`Yes`), none is (`No`), or some are (`Unknown`).
    pub(crate) fn left_out(self) -> Answer {
        self.verdict(Self::LEFT_OUT)
    }

    /// Whether the two sides differ in every possible pair (`Yes`), in none (`No`), or in some (`Unknown`).
    pub(crate) fn differs(self) -> Answer {
        self.verdict(Self::DIFF)
    }
}

impl From<Answer> for Outlook {
    fn from(answer: Answer) -> Self {
        Self(Pairs::same(answer))
    }
}

impl From<bool> for Answer {
    fn from(met: bool) -> Self {
        if met { Self::Yes } else { Self::No }
    }
}

/// What a field holds. It decides which conditions fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "values", rename_all = "lowercase")]
pub enum Kind {
    /// Yes or no. The name stands alone, as in `pass`.
    Flag,
    /// A number, for `= != < <= > >=`, ranges and lists.
    Number,
    /// Text, for `=`, `!=` and lists. Upper and lower case are the same.
    Text,
    /// One of these words.
    Choice(&'static [&'static str]),
    /// One of these terms, or several with `/` or `;` between them, in any order. An underscore is
    /// a space. `has` finds a text by any of its terms.
    Terms(&'static [&'static str]),
}

impl Kind {
    /// The terms that `has` finds in a text, each once and as the field spells them. None for a
    /// field that doesn't combine terms.
    ///
    /// ```
    /// use hgvs_sh::filter::Kind;
    ///
    /// let kind = Kind::Terms(&["Pathogenic", "Pathogenic, low penetrance", "risk factor"]);
    /// let terms = kind.terms_in("Pathogenic, low penetrance; risk factor");
    /// assert_eq!(terms, ["Pathogenic, low penetrance", "Pathogenic", "risk factor"]);
    /// ```
    pub fn terms_in(self, text: &str) -> Vec<&'static str> {
        let Self::Terms(known) = self else {
            return Vec::new();
        };
        let term = |part: &str| known.iter().find(|term| term.eq_ignore_ascii_case(part));
        if text.contains('/')
            && let Some(one) = term(text)
        {
            return vec![one];
        }
        let mut found = Vec::new();
        for term in parts(text).filter_map(term) {
            if !found.contains(term) {
                found.push(*term);
            }
        }
        found
    }
}

/// The terms that one text combines. A comma belongs to a term.
fn terms(text: &str) -> impl Iterator<Item = &str> {
    text.split(['/', ';']).map(str::trim)
}

/// Whether the text combines exactly these terms, in any order.
fn combines(text: &str, wanted: &[String]) -> bool {
    let is_wanted = |term: &str| wanted.iter().any(|word| word.eq_ignore_ascii_case(term));
    let is_there = |word: &String| terms(text).any(|term| term.eq_ignore_ascii_case(word));
    terms(text).all(is_wanted) && wanted.iter().all(is_there)
}

/// Whether the text has one of these terms, alone or with others. A term in `known` may have a `/`
/// of its own, and then it is one term.
fn holds(text: &str, words: &[String], known: &[&str]) -> bool {
    let is_wanted = |part: &str| words.iter().any(|word| word.eq_ignore_ascii_case(part));
    let is_one = text.contains('/') && known.iter().any(|word| word.eq_ignore_ascii_case(text));
    is_wanted(text) || (!is_one && parts(text).any(is_wanted))
}

/// Every term that a text holds. A term may hold a comma, so `Pathogenic, low penetrance` counts as
/// itself and as `Pathogenic`.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    terms(text).flat_map(|term| std::iter::once(term).chain(term.split(',').map(str::trim)))
}

/// The word that asks whether a value is missing, for any field but a flag.
pub(crate) const MISSING: &str = "missing";
/// The word that matches every value of a choice field that lists it, including missing.
pub(crate) const ANY: &str = "any";
/// The word that matches an unknown value of a choice field that lists it (e.g. a refused lookup).
pub(crate) const UNKNOWN: &str = "unknown";

/// A name that a filter line may use.
#[derive(Debug, Serialize)]
pub struct Field<F: 'static> {
    /// What the caller calls the field when it is asked for a value.
    #[serde(skip)]
    pub id: F,
    /// The word a person types.
    pub name: &'static str,
    /// What it holds.
    #[serde(flatten)]
    pub kind: Kind,
    /// What it means, in one or two sentences.
    pub meaning: &'static str,
    /// A condition that uses it.
    pub example: &'static str,
    /// Other words for it. A line that uses one is refused with this field as the suggestion.
    #[serde(skip)]
    pub also: &'static [&'static str],
    /// Brings text in the line to the spelling the caller's values use, such as `chr17` to `17`.
    #[serde(skip)]
    pub plain: fn(&str) -> &str,
    /// For a [`Kind::Choice`], the words that another vocabulary's word covers. A line that uses it
    /// is refused with them.
    #[serde(skip)]
    pub covers: fn(&str) -> &'static [&'static str],
    /// For [`Kind::Terms`], words that say why there is no value. Each finds a part of what
    /// `missing` finds, stands alone and is no term.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub without: &'static [&'static str],
    /// Those that a line can put in front of the name, each with a value of its own.
    #[serde(
        rename = "people",
        skip_serializing_if = "<[_]>::is_empty",
        serialize_with = "names"
    )]
    pub owners: &'static [Owner<F>],
}

/// Somebody or something that has a value of its own in a field, as in `father.depth`.
#[derive(Debug)]
pub struct Owner<F: 'static> {
    /// The word before the dot.
    pub name: &'static str,
    /// Other words for it. A line that uses one is refused with the name as the suggestion.
    pub also: &'static [&'static str],
    /// What the caller calls this owner's value.
    pub id: F,
}

fn names<F, S: serde::Serializer>(owners: &[Owner<F>], out: S) -> Result<S::Ok, S::Error> {
    out.collect_seq(owners.iter().map(|owner| owner.name))
}

/// The value of one field for one thing.
#[derive(Clone, Debug, PartialEq)]
pub enum Value<'a> {
    /// Nothing was measured or recorded, so a condition on it is unknown.
    Missing,
    /// Nobody could find out, so even whether it is missing is unknown.
    Unknown,
    /// For a [`Kind::Flag`].
    Flag(bool),
    /// For a [`Kind::Number`].
    Number(f64),
    /// For a [`Kind::Text`], a [`Kind::Choice`] or [`Kind::Terms`].
    Text(&'a str),
    /// Any number of texts. A condition holds if it holds for any of them, so with none it is no.
    Texts(Vec<&'a str>),
    /// There is no value, and a word of [`Field::without`] says why.
    Without {
        /// The word.
        word: &'a str,
        /// Whether a condition on a value is no, as for empty [`Texts`](Self::Texts), or unknown,
        /// as for [`Missing`](Self::Missing).
        is_answer: bool,
        /// If another word may be true as well, because nobody can tell: the words that surely aren't.
        surely_not: Option<&'a [&'a str]>,
    },
}

#[derive(Clone, Debug)]
enum Test {
    Flag,
    Missing,
    Any,
    Unknown,
    Text(String),
    /// A text that combines these.
    Terms {
        terms: Vec<String>,
        /// The same as the field spells them.
        text: String,
        /// All that the field knows.
        known: &'static [&'static str],
    },
    /// A text that holds one of the first, alone or with others. The field knows the second ones.
    Holds(Vec<String>, &'static [&'static str]),
    Number(Bound<f64>, Bound<f64>),
    /// There is no value, for the reason that this word of the field gives.
    Without(&'static str),
}

impl Test {
    fn answer(&self, value: &Value<'_>) -> Answer {
        match (self, value) {
            (Self::Any, _) => Answer::Yes,
            (Self::Unknown, Value::Unknown) => Answer::Yes,
            (Self::Unknown, _) => Answer::No,
            (_, Value::Unknown) => Answer::Unknown,
            (Self::Without(wanted), Value::Without { word, .. }) if wanted == word => Answer::Yes,
            (
                Self::Without(wanted),
                Value::Without {
                    surely_not: Some(not),
                    ..
                },
            ) if !not.contains(wanted) => Answer::Unknown,
            (Self::Without(_), _) => Answer::No,
            (Self::Missing, value) => match value {
                Value::Missing | Value::Without { .. } => Answer::Yes,
                Value::Texts(texts) => texts.is_empty().into(),
                _ => Answer::No,
            },
            (
                _,
                Value::Missing
                | Value::Without {
                    is_answer: false, ..
                },
            ) => Answer::Unknown,
            (Self::Flag, Value::Flag(met)) => (*met).into(),
            (Self::Text(wanted), Value::Text(text)) => wanted.eq_ignore_ascii_case(text).into(),
            (Self::Text(wanted), Value::Texts(texts)) => texts
                .iter()
                .any(|text| wanted.eq_ignore_ascii_case(text))
                .into(),
            (Self::Terms { terms, .. }, Value::Text(text)) => combines(text, terms).into(),
            (Self::Terms { terms, .. }, Value::Texts(texts)) => {
                texts.iter().any(|text| combines(text, terms)).into()
            }
            (Self::Holds(words, known), Value::Text(text)) => holds(text, words, known).into(),
            (Self::Holds(words, known), Value::Texts(texts)) => {
                texts.iter().any(|text| holds(text, words, known)).into()
            }
            (Self::Number(low, high), Value::Number(number)) => {
                (*low, *high).contains(number).into()
            }
            _ => Answer::No,
        }
    }
}

#[derive(Clone, Debug)]
enum Node<F> {
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
    /// Any of the tests may hold.
    Condition(F, Vec<Test>),
}

/// A filter line that has been read and checked.
#[derive(Clone, Debug)]
pub struct Filter<F> {
    root: Node<F>,
    /// Original conditions in tree order, counting a negation as one.
    parts: Vec<(String, bool)>,
    steps: Vec<Step>,
    reading: Option<String>,
    /// Each field in the line, and the bytes it covers.
    named: Vec<(F, usize, usize)>,
}

impl<F: Copy> Filter<F> {
    /// The same line, where each field has the ID that `new` gives for its old one.
    pub(crate) fn map(self, new: &impl Fn(F) -> F) -> Self {
        Self {
            root: self.root.map(new),
            named: self
                .named
                .into_iter()
                .map(|(field, start, end)| (new(field), start, end))
                .collect(),
            ..self
        }
    }

    /// The fields that the line names, in order, each time that it names them.
    pub(crate) fn fields(&self) -> impl Iterator<Item = F> {
        self.named.iter().map(|(field, ..)| *field)
    }

    /// The fields whose values the line actually reads (skipping conditions that only test `any`).
    pub(crate) fn read_fields(&self) -> Vec<F> {
        let mut out = Vec::new();
        self.root.read_fields(&mut out);
        out
    }

    /// Whether the line reads the value of any field that `wanted` picks.
    pub(crate) fn reads(&self, wanted: &impl Fn(F) -> bool) -> bool {
        self.read_fields().into_iter().any(wanted)
    }

    /// The line with `prefix` inserted before every field that `wanted` picks.
    pub(crate) fn qualify(&self, line: &str, prefix: &str, wanted: &impl Fn(F) -> bool) -> String {
        let mut out = line.to_owned();
        for &(field, start, _) in self.named.iter().rev() {
            if wanted(field) {
                out.insert_str(start, prefix);
            }
        }
        out
    }

    /// Read a line that may name any of `fields`.
    pub fn parse(line: &str, fields: &'static [Field<F>]) -> Result<Self, FilterError> {
        read::line(line, fields, |_| false)
    }

    pub(crate) fn with_positive_flags(
        line: &str,
        fields: &'static [Field<F>],
        flag: fn(F) -> bool,
    ) -> Result<Self, FilterError> {
        read::line(line, fields, flag)
    }

    /// The steps of the line: the parts that `and` joins outside any brackets, or else the whole
    /// line.
    ///
    /// ```
    /// # use hgvs_sh::{filter::{Answer, Filter, Value}, vcf::{COLUMNS, Column}};
    /// let filter = Filter::parse("pass and (gq > 90 or depth > 20) and quality > 5", COLUMNS)?;
    /// let texts: Vec<_> = filter.steps().iter().map(|step| step.text.as_str()).collect();
    /// assert_eq!(texts, ["pass", "(gq > 90 or depth > 20)", "quality > 5"]);
    ///
    /// let (outlook, passed) = filter.outlook_by_step(&|column| match column {
    ///     Column::Pass => Some(Value::Flag(true)),
    ///     Column::Quality => Some(Value::Number(3.0)),
    ///     _ => None,
    /// });
    /// assert_eq!(outlook.settled(), Some(Answer::No));
    /// assert_eq!(passed, 2);
    ///
    /// let filter = Filter::parse("pass and gq > 90 or depth > 20", COLUMNS)?;
    /// assert_eq!(filter.steps()[0].text, "pass and gq > 90 or depth > 20");
    /// # Ok::<(), hgvs_sh::filter::FilterError>(())
    /// ```
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Whether it is a choice of conditions joined by `or`, so that another one can't be added at
    /// the end without brackets.
    pub fn is_choice(&self) -> bool {
        matches!(self.root, Node::Any(_))
    }

    /// How many steps come before the first that names a field that `wanted` picks.
    pub fn steps_before(&self, wanted: &impl Fn(F) -> bool) -> usize {
        let steps = self.nodes().iter();
        steps.take_while(|node| !node.names(wanted)).count()
    }

    /// A line without any step, which everything meets.
    #[must_use]
    pub fn everything() -> Self {
        Self {
            root: Node::All(Vec::new()),
            steps: Vec::new(),
            reading: None,
            named: Vec::new(),
            parts: Vec::new(),
        }
    }

    /// The same line without the steps that name a field that `wanted` picks.
    ///
    /// ```
    /// # use hgvs_sh::{filter::Filter, vcf::{COLUMNS, Column}};
    /// let filter = Filter::parse("pass and depth > 20 and not depth > 90", COLUMNS)?;
    /// let others = filter.without(&|column| column == Column::Depth);
    /// assert_eq!(others.steps().len(), 1);
    /// assert_eq!(others.steps()[0].text, "pass");
    /// # Ok::<(), hgvs_sh::filter::FilterError>(())
    /// ```
    #[must_use]
    pub fn without(&self, wanted: &impl Fn(F) -> bool) -> Self
    where
        F: Clone,
    {
        let steps = self.nodes().iter().zip(&self.steps);
        let others = steps.filter(|(node, _)| !node.names(wanted));
        let (nodes, steps) = others
            .map(|(node, step)| (node.clone(), step.clone()))
            .unzip();
        Self {
            root: Node::All(nodes),
            steps,
            reading: None,
            named: Vec::new(),
            parts: Vec::new(),
        }
    }

    /// One node for each step.
    fn nodes(&self) -> &[Node<F>] {
        match &self.root {
            Node::All(nodes) if self.steps.len() == nodes.len() => nodes,
            root => std::slice::from_ref(root),
        }
    }

    /// The line with brackets around each `and` group, if it mixes `and` and `or` without them.
    pub fn reading(&self) -> Option<&str> {
        self.reading.as_deref()
    }

    /// Decide about one thing. `value_of` gives its value for a field and is asked only when needed.
    pub fn answer<'a>(&self, value_of: &impl Fn(F) -> Value<'a>) -> Answer {
        let outlook = self.outlook(&|field| Some(value_of(field)));
        outlook.settled().unwrap_or(Answer::Unknown)
    }

    /// What is still possible for one thing. `value_of` gives none for a value that is yet to come.
    pub fn outlook<'a>(&self, value_of: &impl Fn(F) -> Option<Value<'a>>) -> Outlook {
        self.outlook_by_step(value_of).0
    }

    /// The same, and how many of the [`steps`](Self::steps), from the first, may all hold.
    pub fn outlook_by_step<'a>(
        &self,
        value_of: &impl Fn(F) -> Option<Value<'a>>,
    ) -> (Outlook, usize) {
        let (pairs, passed) = self.pairs_by_step(value_of, &|_| false);
        (Outlook(pairs), passed)
    }

    /// Possible `(left, right)` answer pairs while some fields are yet to come (`None`), which then
    /// yield the same unknown answer on both sides, and how many of the [`steps`](Self::steps),
    /// from the first, may all hold on the left. Fields where `right_unknown` holds are unknown on
    /// the right. Where the same looked-up field stands in two conditions, their answers are taken
    /// as independent, so a provisional verdict can still be too cautious there, never wrong for
    /// certain and never silent.
    pub(crate) fn pairs_by_step<'a>(
        &self,
        value_of: &impl Fn(F) -> Option<Value<'a>>,
        right_unknown: &impl Fn(F) -> bool,
    ) -> (Pairs, usize) {
        let mut whole = Pairs::same(Answer::Yes);
        let mut passed = 0;
        for (place, node) in self.nodes().iter().enumerate() {
            whole = whole.and(node.pairs(value_of, right_unknown));
            if whole == Pairs::same(Answer::No) {
                break;
            }
            if passed == place && whole.0 & 0o700 != 0 {
                passed += 1;
            }
        }
        (whole, passed)
    }

    /// A file-wide flag must stand alone or under conjunctions only.
    pub(crate) fn misplaced(&self, flag: &impl Fn(F) -> bool) -> Option<std::ops::Range<usize>> {
        fn valid<F: Copy>(node: &Node<F>, flag: &impl Fn(F) -> bool, seen: &mut usize) -> bool {
            match node {
                Node::All(nodes) => nodes.iter().all(|n| valid(n, flag, seen)),
                Node::Condition(f, tests)
                    if flag(*f) && matches!(tests.as_slice(), [Test::Flag]) =>
                {
                    *seen += 1;
                    true
                }
                _ => !node.names(flag),
            }
        }
        let mut seen = 0;
        if valid(&self.root, flag, &mut seen) {
            return None;
        }
        let (_, start, end) = self.named.iter().filter(|(f, ..)| flag(*f)).nth(seen)?;
        Some(*start..*end)
    }

    /// Evaluate the other conditions first. Keep the step positions for counting.
    pub(crate) fn defer(&mut self, flag: &impl Fn(F) -> bool) {
        fn skip<F: Copy>(node: &mut Node<F>, flag: &impl Fn(F) -> bool) {
            match node {
                Node::All(nodes) => nodes.iter_mut().for_each(|n| skip(n, flag)),
                Node::Condition(f, _) if flag(*f) => *node = Node::All(Vec::new()),
                _ => {}
            }
        }
        skip(&mut self.root, flag);
    }

    /// Whether the line names a field that `wanted` picks.
    pub fn names(&self, wanted: &impl Fn(F) -> bool) -> bool {
        self.root.names(wanted)
    }

    /// Whether one of the [`steps`](Self::steps) names a field that `wanted` picks and another that
    /// it doesn't.
    pub(crate) fn mixes(&self, wanted: &impl Fn(F) -> bool) -> bool {
        let mut steps = self.nodes().iter();
        steps.any(|node| node.names(wanted) && node.names(&|field| !wanted(field)))
    }

    /// The bytes of the line that the first field picked by `wanted` covers.
    pub fn place(&self, wanted: &impl Fn(F) -> bool) -> Option<std::ops::Range<usize>> {
        let mut named = self.named.iter();
        let (_, start, end) = named.find(|(field, ..)| wanted(*field))?;
        Some(*start..*end)
    }

    /// Whether the line asks for a value in a field that `wanted` picks, as `x = word` and
    /// `x != missing` do. A plain `x = missing` doesn't.
    pub fn wants_value(&self, wanted: &impl Fn(F) -> bool) -> bool {
        self.root.wants_value(wanted, false)
    }

    /// Whether the line asks why a field has no value, by a word of [`Field::without`].
    pub fn asks_why(&self) -> bool {
        self.root.asks_why()
    }

    /// The texts that the line compares with a field that `wanted` picks, each once.
    pub fn texts(&self, wanted: &impl Fn(F) -> bool) -> Vec<&str> {
        let mut texts = Vec::new();
        self.root.texts(wanted, &mut texts);
        texts
    }

    /// Whether the line asks for one of `words` in a field that `wanted` picks, as `x = word` does.
    /// `x != word` rules the word out, so it doesn't.
    pub fn asks_for(&self, wanted: &impl Fn(F) -> bool, words: &[&str]) -> bool {
        self.root.asks_for(wanted, words, false)
    }

    /// The same line, where a condition that asks for a term also holds for a text that has the
    /// term among others, or that has one of those that `near` gives for it. A condition under
    /// `not` stays as it is.
    pub(crate) fn widened(&self, near: &impl Fn(F, &str) -> &'static [&'static str]) -> Self
    where
        F: Clone,
    {
        let mut wider = self.clone();
        wider.root.widen(near, false);
        wider
    }

    /// The single terms that the line asks for in a field that combines terms, each once.
    pub(crate) fn asked_terms(&self, field: F) -> Vec<&'static str>
    where
        F: PartialEq,
    {
        let mut found = Vec::new();
        for test in self.asked(field) {
            let (words, known) = match test {
                Test::Terms { text, known, .. } => (std::slice::from_ref(text), known),
                Test::Holds(words, known) => (words.as_slice(), known),
                _ => continue,
            };
            for word in words {
                let term = known.iter().find(|term| term.eq_ignore_ascii_case(word));
                if let Some(term) = term.filter(|term| !found.contains(*term)) {
                    found.push(*term);
                }
            }
        }
        found
    }

    /// All that the line asks of a field that combines terms, as one condition with `has`. A text
    /// that combines several stays whole, unless one of the terms finds it.
    pub(crate) fn with_has(&self, field: F, name: &str) -> String
    where
        F: PartialEq,
    {
        let terms = self.asked_terms(field);
        let asked = self.asked(field);
        let whole = asked.iter().filter_map(|test| match test {
            Test::Terms { text, known, .. } => {
                let held = Kind::Terms(known).terms_in(text);
                let is_found = terms.iter().any(|term| held.contains(term));
                (!is_found).then(|| format!(" or {name} = \"{text}\""))
            }
            _ => None,
        });
        let whole: String = whole.collect();
        let mut listed: Vec<_> = terms.iter().map(|term| format!("\"{term}\"")).collect();
        for test in &asked {
            if let Test::Without(word) = test {
                let word = format!("\"{word}\"");
                if !listed.contains(&word) {
                    listed.push(word);
                }
            }
        }
        if asked.iter().any(|test| matches!(test, Test::Missing)) {
            listed.push(MISSING.to_owned());
        }
        let has = match (terms.as_slice(), listed.as_slice()) {
            ([_], [term]) => format!("{name} has {term}"),
            _ => format!("{name} has ({})", listed.join(", ")),
        };
        if whole.is_empty() {
            has
        } else {
            format!("({has}{whole})")
        }
    }

    /// The tests of the conditions on this field that aren't under `not`.
    fn asked(&self, field: F) -> Vec<&Test>
    where
        F: PartialEq,
    {
        let mut found = Vec::new();
        self.root.asked(field, false, &mut found);
        found
    }

    /// Whether a condition on this field asks for a text such as this one.
    pub(crate) fn accepts(&self, field: F, text: &str) -> bool
    where
        F: PartialEq,
    {
        self.root.accepts(field, &Value::Text(text), false)
    }
}

impl<F: Copy> Node<F> {
    fn map(self, new: &impl Fn(F) -> F) -> Self {
        let each = |nodes: Vec<Self>| nodes.into_iter().map(|node| node.map(new)).collect();
        match self {
            Self::All(nodes) => Self::All(each(nodes)),
            Self::Any(nodes) => Self::Any(each(nodes)),
            Self::Not(node) => Self::Not(Box::new(node.map(new))),
            Self::Condition(field, tests) => Self::Condition(new(field), tests),
        }
    }

    fn widen(&mut self, near: &impl Fn(F, &str) -> &'static [&'static str], negated: bool) {
        match self {
            Self::All(nodes) | Self::Any(nodes) => {
                for node in nodes {
                    node.widen(near, negated);
                }
            }
            Self::Not(node) => node.widen(near, !negated),
            Self::Condition(_, _) if negated => {}
            Self::Condition(field, tests) => {
                let mut wider = Vec::new();
                for test in tests.iter() {
                    let (asked, known) = match test {
                        // A combination has nothing close to it.
                        Test::Terms { terms, known, .. } if terms.len() == 1 => (terms, *known),
                        Test::Holds(terms, known) => (terms, *known),
                        _ => continue,
                    };
                    let near = asked.iter().flat_map(|term| near(*field, term));
                    let near = near.map(|&word| word.to_owned());
                    wider.push(Test::Holds(
                        asked.iter().cloned().chain(near).collect(),
                        known,
                    ));
                }
                tests.append(&mut wider);
            }
        }
    }

    /// The tests of the conditions on this field that aren't under `not`.
    fn asked<'t>(&'t self, field: F, negated: bool, found: &mut Vec<&'t Test>)
    where
        F: PartialEq,
    {
        match self {
            Self::All(nodes) | Self::Any(nodes) => {
                for node in nodes {
                    node.asked(field, negated, found);
                }
            }
            Self::Not(node) => node.asked(field, !negated, found),
            Self::Condition(named, tests) => {
                if !negated && *named == field {
                    found.extend(tests);
                }
            }
        }
    }

    fn accepts(&self, field: F, text: &Value<'_>, negated: bool) -> bool
    where
        F: PartialEq,
    {
        match self {
            Self::All(nodes) | Self::Any(nodes) => {
                nodes.iter().any(|node| node.accepts(field, text, negated))
            }
            Self::Not(node) => node.accepts(field, text, !negated),
            Self::Condition(named, tests) => {
                let accepts = |test: &Test| test.answer(text) == Answer::Yes;
                !negated && *named == field && tests.iter().any(accepts)
            }
        }
    }

    fn pairs<'a>(
        &self,
        value_of: &impl Fn(F) -> Option<Value<'a>>,
        right_unknown: &impl Fn(F) -> bool,
    ) -> Pairs {
        match self {
            Self::All(nodes) => Pairs::all(nodes.iter().map(|n| n.pairs(value_of, right_unknown))),
            Self::Any(nodes) => {
                let ops = nodes
                    .iter()
                    .map(|n| n.pairs(value_of, right_unknown).opposite());
                Pairs::all(ops).opposite()
            }
            Self::Not(node) => node.pairs(value_of, right_unknown).opposite(),
            Self::Condition(field, tests) => value_of(*field).map_or(Pairs::OPEN, |value| {
                let left = Answer::any(tests.iter().map(|test| test.answer(&value)));
                if right_unknown(*field) {
                    Pairs::one(left, Answer::Unknown)
                } else {
                    Pairs::same(left)
                }
            }),
        }
    }

    fn names(&self, wanted: &impl Fn(F) -> bool) -> bool {
        match self {
            Self::All(nodes) | Self::Any(nodes) => nodes.iter().any(|node| node.names(wanted)),
            Self::Not(node) => node.names(wanted),
            Self::Condition(field, _) => wanted(*field),
        }
    }

    fn read_fields(&self, out: &mut Vec<F>) {
        match self {
            Self::All(nodes) | Self::Any(nodes) => {
                for node in nodes {
                    node.read_fields(out);
                }
            }
            Self::Not(node) => node.read_fields(out),
            Self::Condition(field, tests) if !tests.iter().all(|t| matches!(t, Test::Any)) => {
                out.push(*field);
            }
            Self::Condition(..) => {}
        }
    }

    fn wants_value(&self, wanted: &impl Fn(F) -> bool, negated: bool) -> bool {
        match self {
            Self::All(nodes) | Self::Any(nodes) => {
                nodes.iter().any(|node| node.wants_value(wanted, negated))
            }
            Self::Not(node) => node.wants_value(wanted, !negated),
            Self::Condition(field, tests) => {
                let has_word = tests
                    .iter()
                    .any(|test| !matches!(test, Test::Missing | Test::Unknown | Test::Without(_)));
                wanted(*field) && (negated || has_word)
            }
        }
    }

    fn asks_why(&self) -> bool {
        match self {
            Self::All(nodes) | Self::Any(nodes) => nodes.iter().any(Self::asks_why),
            Self::Not(node) => node.asks_why(),
            Self::Condition(_, tests) => tests.iter().any(|test| matches!(test, Test::Without(_))),
        }
    }

    fn texts<'t>(&'t self, wanted: &impl Fn(F) -> bool, found: &mut Vec<&'t str>) {
        match self {
            Self::All(nodes) | Self::Any(nodes) => {
                for node in nodes {
                    node.texts(wanted, found);
                }
            }
            Self::Not(node) => node.texts(wanted, found),
            Self::Condition(field, tests) if wanted(*field) => {
                for test in tests {
                    if let Test::Text(text) = test
                        && !found.iter().any(|known| known.eq_ignore_ascii_case(text))
                    {
                        found.push(text);
                    }
                }
            }
            Self::Condition(..) => {}
        }
    }

    fn asks_for(&self, wanted: &impl Fn(F) -> bool, words: &[&str], negated: bool) -> bool {
        match self {
            Self::All(nodes) | Self::Any(nodes) => nodes
                .iter()
                .any(|node| node.asks_for(wanted, words, negated)),
            Self::Not(node) => node.asks_for(wanted, words, !negated),
            Self::Condition(field, tests) => {
                let named = |test: &Test| match test {
                    Test::Missing => words.contains(&MISSING),
                    Test::Any => words.contains(&ANY),
                    Test::Unknown => words.contains(&UNKNOWN),
                    Test::Text(text) => words.iter().any(|word| word.eq_ignore_ascii_case(text)),
                    Test::Terms { terms, .. } => words.iter().any(|word| combines(word, terms)),
                    Test::Holds(wanted, known) => {
                        words.iter().any(|word| holds(word, wanted, known))
                    }
                    Test::Without(word) => words.contains(word),
                    Test::Flag | Test::Number(..) => false,
                };
                !negated && wanted(*field) && tests.iter().any(named)
            }
        }
    }
}

/// Why a line can't be used, and where.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FilterError {
    /// One or two sentences that name the word and the fix.
    #[serde(skip)]
    pub message: String,
    /// Where the wrong part starts, counting characters from 1.
    pub position: usize,
    /// How many characters it has. Zero when something is missing at the end.
    pub length: usize,
    /// The word that was probably meant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<&'static str>,
}

impl std::fmt::Display for FilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FilterError {}

/// A decimal number such as `20`, `0.35` or `1e-5`. Words such as `inf` and `nan` are not numbers.
pub(crate) fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let plain = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.');
    plain
        .then(|| text.parse().ok())
        .flatten()
        .filter(|value: &f64| value.is_finite())
}

impl<F: Copy> Filter<F> {
    /// Visit the unmet conditions of a parsed line. Keep a successful choice intact,
    /// including its alternatives. The remaining text can be asked as a new question.
    pub(crate) fn explain<'a>(
        &self,
        value: &impl Fn(F) -> Option<Value<'a>>,
        mut unmet: impl FnMut(&str, bool, Vec<F>, Option<Answer>),
    ) -> String {
        self.root
            .remaining(&mut self.parts.iter(), value, &mut unmet, true)
    }
}

impl<F: Copy> Node<F> {
    fn remaining<'a>(
        &self,
        parts: &mut std::slice::Iter<'_, (String, bool)>,
        value: &impl Fn(F) -> Option<Value<'a>>,
        unmet: &mut impl FnMut(&str, bool, Vec<F>, Option<Answer>),
        check: bool,
    ) -> String {
        let answer = if check {
            self.pairs(value, &|_| false).left().settled()
        } else {
            Some(Answer::Yes)
        };
        let failed = answer != Some(Answer::Yes);
        match self {
            Self::All(nodes) | Self::Any(nodes) => {
                let choice = matches!(self, Self::Any(_));
                let kept: Vec<_> = nodes
                    .iter()
                    .map(|node| node.remaining(parts, value, unmet, failed))
                    .filter(|text| !text.is_empty())
                    .collect();
                if choice && kept.len() > 1 {
                    format!("({})", kept.join(" or "))
                } else {
                    kept.join(" and ")
                }
            }
            Self::Not(_) | Self::Condition(..) => {
                let (text, negated) = parts.next().map_or(("", false), |(s, n)| (s.as_str(), *n));
                if !failed {
                    return text.to_owned();
                }
                let mut fields = Vec::new();
                self.read_fields(&mut fields);
                unmet(text, negated, fields, answer);
                String::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_algebra_matches_pointwise_kleene() {
        let answers = [Answer::No, Answer::Unknown, Answer::Yes];
        let k_not = |a| match a {
            Answer::No => Answer::Yes,
            Answer::Unknown => Answer::Unknown,
            Answer::Yes => Answer::No,
        };
        let k_and = |a, b| match (a, b) {
            (Answer::No, _) | (_, Answer::No) => Answer::No,
            (Answer::Unknown, _) | (_, Answer::Unknown) => Answer::Unknown,
            (Answer::Yes, Answer::Yes) => Answer::Yes,
        };
        let k_or = |a, b| k_not(k_and(k_not(a), k_not(b)));
        let decode = |mask: u16| -> Vec<(Answer, Answer)> {
            (0..9u8)
                .filter(|i| mask & (1 << i) != 0)
                .map(|i| (answers[(i / 3) as usize], answers[(i % 3) as usize]))
                .collect()
        };
        // Exhaustively check all 7x7 diagonal pairs and a wide sweep of off-diagonal masks.
        let diag: Vec<u16> = (1..8u16)
            .map(|m| (m & 1) | ((m & 2) << 3) | ((m & 4) << 6))
            .collect();
        let samples: Vec<u16> = diag
            .iter()
            .copied()
            .chain((1..=511u16).step_by(17))
            .collect();
        for &a in &samples {
            let mut want_not = 0u16;
            for (l, r) in decode(a) {
                want_not |= Pairs::one(k_not(l), k_not(r)).0;
            }
            assert_eq!(Pairs(a).opposite().0, want_not);
            for &b in &samples {
                let (mut want_and, mut want_or) = (0u16, 0u16);
                for (l1, r1) in decode(a) {
                    for (l2, r2) in decode(b) {
                        want_and |= Pairs::one(k_and(l1, l2), k_and(r1, r2)).0;
                        want_or |= Pairs::one(k_or(l1, l2), k_or(r1, r2)).0;
                    }
                }
                assert_eq!(Pairs(a).and(Pairs(b)).0, want_and, "{a:#x} & {b:#x}");
                assert_eq!(Pairs(a).or(Pairs(b)).0, want_or, "{a:#x} | {b:#x}");
            }
        }
        // Left projection agrees with the left answers of every mask, and Outlook::and matches.
        for &a in &samples {
            let left = Pairs(a).left();
            for ans in answers {
                assert_eq!(left.can_be(ans), decode(a).iter().any(|&(l, _)| l == ans));
            }
        }
        for &a in &diag {
            for &b in &diag {
                assert_eq!(
                    Outlook(Pairs(a)).and(Outlook(Pairs(b))),
                    Outlook(Pairs(a).and(Pairs(b)))
                );
            }
        }
    }
}
