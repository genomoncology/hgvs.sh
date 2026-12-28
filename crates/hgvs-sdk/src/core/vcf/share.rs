//! The shares of the reads that a filter names, and what it leaves out because nobody counted one.

use super::super::AnnotationResult;
use super::super::filter::{Answer, Filter, Pairs, Value};
use super::reply::Reply;
use super::{AlleleValues, Column, Reading, RowFilter};

/// One person's share, by the column that the filter reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Share(Column);

/// One bit for each of the shares that the filter names, in order.
pub(super) type Shares = u8;

impl Share {
    /// Those that the filter names, each once.
    pub(super) fn all(filter: &Filter<Column>) -> Vec<Self> {
        let mut shares = Vec::new();
        for share in filter.fields().map(Self) {
            if share.of(Reading::AlleleFraction) == share.0 && !shares.contains(&share) {
                shares.push(share);
            }
        }
        shares
    }

    fn pick(shares: &[Self], wanted: impl Fn(Self) -> bool) -> Shares {
        shares
            .iter()
            .enumerate()
            .filter(|(_, s)| wanted(**s))
            .fold(0, |bits, (i, _)| bits | 1 << i)
    }

    fn of(self, reading: Reading) -> Column {
        match self.0 {
            Column::At(role, place, _) => Column::At(role, place, reading),
            _ => reading.column(),
        }
    }

    /// The place of the sample. None for the chosen one.
    pub(super) fn place(self) -> Option<usize> {
        match self.0 {
            Column::At(_, place, _) => Some(place),
            _ => None,
        }
    }
}

/// The shares of an allele without which the filter would, or might, answer otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Doubts {
    pub(super) uncounted: (Answer, Shares),
    pub(super) stated: (Answer, Shares),
}

impl Doubts {
    pub(super) const NONE: Self = Self {
        uncounted: (Answer::No, 0),
        stated: (Answer::No, 0),
    };
}

/// What is known of the looked-up fields when evaluating a filter.
#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    File,
    Missing,
    Reply(&'a Reply<'a>),
}

impl RowFilter {
    fn uncounted<'v>(&self, allele: &impl AlleleValues<'v>) -> Shares {
        if self.shares.is_empty() || !matches!(allele.value(Column::Pass), Value::Flag(true)) {
            return 0;
        }
        Share::pick(&self.shares, |s| {
            let (gt, af) = (s.of(Reading::Genotype), s.of(Reading::CallerFraction));
            matches!(allele.value(s.0), Value::Number(0.0))
                && matches!(allele.value(gt), Value::Text("het" | "hom"))
                && matches!(allele.value(af), Value::Number(n) if n > 0.0)
        })
    }

    fn stated_shares<'v>(&self, allele: &impl AlleleValues<'v>) -> Shares {
        if self.shares.is_empty() {
            return 0;
        }
        Share::pick(&self.shares, |s| {
            matches!(allele.value(s.of(Reading::AltReads)), Value::Missing)
                && matches!(allele.value(s.0), Value::Number(_))
        })
    }

    /// Possible `(left, right)` answers for two share masks (`left ⊆ right`), and how many steps
    /// hold on the left, from `source` and whether the sample carries the allele.
    fn eval_pairs<'v>(
        &self,
        allele: &impl AlleleValues<'v>,
        left: Shares,
        right: Shares,
        source: Source<'_>,
    ) -> (Pairs, usize) {
        debug_assert_eq!(left & !right, 0, "left shares must be a subset of right");
        let counts = self.looks_up().then(|| self.counts(allele));
        if counts == Some(Answer::No) {
            return (Pairs::same(Answer::No), 0);
        }
        let has =
            |c, mask: Shares| mask != 0 && Share::pick(&self.shares, |s| s.0 == c) & mask != 0;
        let in_file = |c| {
            if has(c, left) {
                Value::Unknown
            } else {
                allele.value(c)
            }
        };
        let right_unknown = |c| has(c, right & !left);
        let (out, steps) = match source {
            Source::Reply(reply) => reply.pairs_by_step(self.filter(), &in_file, &right_unknown),
            _ => self.filter().pairs_by_step(
                &|c| match (c.reply_field().is_some(), source) {
                    (true, Source::File) => None,
                    (true, _) => Some(Value::Unknown),
                    (false, _) => Some(in_file(c)),
                },
                &right_unknown,
            ),
        };
        match counts {
            None | Some(Answer::Yes) => (out, steps),
            Some(c) => (out.and(Pairs::same(c)), 0),
        }
    }

    /// One decision with three answers: whether this allele is left out by an uncounted share.
    pub(super) fn left_out<'v>(
        &self,
        allele: &impl AlleleValues<'v>,
        source: Source<'_>,
    ) -> Answer {
        match self.uncounted(allele) {
            0 => Answer::No,
            open => self.eval_pairs(allele, 0, open, source).0.left_out(),
        }
    }

    /// Both doubtful-share verdicts for this allele from `source`, reusing `done.1` when `done.0`
    /// matches a share mask.
    fn doubts<'v>(
        &self,
        allele: &impl AlleleValues<'v>,
        source: Source<'_>,
        shares: (Shares, Shares),
        done: (Shares, Pairs),
    ) -> Doubts {
        let judge = |open: Shares, verdict: fn(Pairs) -> Answer| {
            if open == 0 {
                return (Answer::No, 0);
            }
            let found = if open == done.0 {
                done.1
            } else {
                self.eval_pairs(allele, 0, open, source).0
            };
            match verdict(found) {
                Answer::No => (Answer::No, 0),
                answer => (
                    answer,
                    that_matter(open, |sub, next| {
                        verdict(self.eval_pairs(allele, sub, next, source).0) != Answer::No
                    }),
                ),
            }
        };
        Doubts {
            uncounted: judge(shares.0, Pairs::left_out),
            stated: judge(shares.1, Pairs::differs),
        }
    }

    pub(super) fn file_doubts<'v>(&self, allele: &impl AlleleValues<'v>) -> Doubts {
        let shares = (self.uncounted(allele), self.stated_shares(allele));
        self.doubts(allele, Source::File, shares, (0, Pairs::same(Answer::No)))
    }

    /// Decide the filter answer, step count, and (if `with_doubts`) share doubts from `source` in
    /// one walk.
    pub(super) fn eval_source<'v>(
        &self,
        allele: &impl AlleleValues<'v>,
        source: Source<'_>,
        with_doubts: bool,
    ) -> (Answer, usize, Doubts) {
        if self.is_left_out_by_share() {
            return (self.left_out(allele, source), 0, Doubts::NONE);
        }
        let shares = if with_doubts {
            (self.uncounted(allele), self.stated_shares(allele))
        } else {
            (0, 0)
        };
        let first = if shares.0 != 0 { shares.0 } else { shares.1 };
        let (pairs, steps) = self.eval_pairs(allele, 0, first, source);
        let answer = pairs.left().settled().unwrap_or(Answer::Unknown);
        let doubts = self.doubts(allele, source, shares, (first, pairs));
        (answer, steps, doubts)
    }

    pub(super) fn decide_reply<'v>(
        &self,
        allele: &impl AlleleValues<'v>,
        reply: Option<&AnnotationResult>,
        with_doubts: bool,
    ) -> (Answer, usize, Doubts) {
        let reply = reply.map(|reply| self.reply(reply));
        let source = reply.as_ref().map_or(Source::Missing, Source::Reply);
        self.eval_source(allele, source, with_doubts)
    }
}

/// Every share in `open` that can change the verdict when opened beside some subset of the others.
fn that_matter(open: Shares, changes: impl Fn(Shares, Shares) -> bool) -> Shares {
    if open.count_ones() <= 1 {
        return open;
    }
    let mut named = 0;
    for bit in (0..8).map(|i| 1 << i).filter(|&b| open & b != 0) {
        let (others, mut sub) = (open & !bit, open & !bit);
        loop {
            if changes(sub, sub | bit) {
                named |= bit;
                break;
            }
            if sub == 0 {
                break;
            }
            sub = (sub - 1) & others;
        }
    }
    debug_assert_ne!(named, 0, "at least one share must change the verdict");
    named
}
