//! Find alleles in the file, including those outside the current result set.
use super::super::super::filter::{Answer, Filter, Value};
use super::super::{
    AlleleValues, Column, Held,
    columns::chromosome,
    row::{is_iupac_base_seq, position},
};
use super::{Fault, Lookup, Outcome, Place, Run, Session, kept::Kept};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Listed,
    Hidden,
    Waiting,
}

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    Fails,
    Missing,
    #[serde(rename = "lookup_failed")]
    LookupFailed,
    Waits,
}

#[derive(Debug, Serialize)]
pub struct Condition {
    pub text: String,
    pub value: String,
    pub why: Reason,
    #[serde(skip)]
    pub negated: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Location {
    pub row: usize,
    pub chromosome: String,
    pub position: u64,
    pub reference: String,
    pub alternate: String,
}

#[derive(Debug, Serialize)]
pub struct Variant {
    #[serde(flatten)]
    pub location: Location,
    pub answer: Verdict,
    pub conditions: Vec<Condition>,
    /// The question to ask to include this allele.
    #[serde(skip)]
    pub remaining: String,
    #[serde(skip)]
    pub hidden_by_notes: bool,
    /// The sample is known to have no copy of this alternate.
    #[serde(skip)]
    pub not_carried: bool,
}

impl Variant {
    fn new(location: Location, hidden_by_notes: bool) -> Self {
        let mut variant = Variant {
            location,
            answer: Verdict::Listed,
            conditions: Vec::new(),
            remaining: String::new(),
            hidden_by_notes,
            not_carried: false,
        };
        if variant.hidden_by_notes {
            variant.answer = Verdict::Hidden;
            variant.conditions.push(Condition {
                text: "has a note".into(),
                value: "no".into(),
                why: Reason::Fails,
                negated: false,
            });
        }
        variant
    }
}

#[derive(Default, Debug, Serialize)]
pub struct Explanation {
    pub asked: String,
    pub variants: Vec<Variant>,
    pub near: Vec<Location>,
    #[serde(skip)]
    pub more: usize,
    #[serde(skip)]
    pub incomplete: bool,
    /// Total rows when the requested number is beyond the end of the file.
    #[serde(skip)]
    pub file_rows: Option<usize>,
}

impl Explanation {
    fn includes_gene(
        &mut self,
        session: &Session,
        run: &Run,
        allele: &Kept<'_>,
        outcome: Option<&Outcome>,
    ) -> bool {
        // A file condition may have spared a frequency or transcript lookup.
        // The narrower reply still identifies the gene.
        let names;
        let known = if outcome.is_none() {
            let mut wanted = run.plan.read();
            wanted.transcripts = run.plan.question.transcripts.clone();
            wanted.gnomad = false;
            wanted.hemizygotes = false;
            names = session.answer_for(run, allele, &wanted);
            names.as_ref()
        } else {
            outcome
        };
        let Some(reply) = known.and_then(Outcome::reply) else {
            self.incomplete = true;
            return false;
        };
        let genes = Held::in_reply(Column::Gene, reply, false);
        if !genes
            .texts
            .iter()
            .any(|g| g.eq_ignore_ascii_case(self.asked.trim()))
        {
            return false;
        }
        if self.variants.len() < 10 {
            return true;
        }
        self.more += 1;
        false
    }
}

#[derive(Clone, Debug)]
enum Target {
    Row(usize),
    Site(String, u64, Option<(String, String)>),
    Gene,
}

impl Target {
    /// Outside the search, nearby, or an exact candidate.
    fn matches(&self, row: &super::Row<'_>, alt: &str) -> Option<bool> {
        let Self::Site(chrom, pos, bases) = self else {
            return Some(true);
        };
        let distance = row.pos.abs_diff(*pos);
        let close = distance <= 10;
        if !close
            && bases
                .as_ref()
                .is_none_or(|(r, _)| distance > row.ref_allele.len().max(r.len()) as u64)
        {
            return None;
        }
        if !chromosome(row.chrom).eq_ignore_ascii_case(chrom) {
            return None;
        }
        let Some((r, a)) = bases else {
            return Some(row.pos == *pos);
        };
        let (offset, old, new) = super::super::changed_bases(r, a);
        let (padding, before, after) = super::super::changed_bases(row.ref_allele, alt);
        let same = if old.is_empty() && new.is_empty() {
            row.pos == *pos && row.ref_allele.eq_ignore_ascii_case(r) && alt.eq_ignore_ascii_case(a)
        } else {
            u128::from(*pos) + offset as u128 == u128::from(row.pos) + padding as u128
                && old.eq_ignore_ascii_case(before)
                && new.eq_ignore_ascii_case(after)
        };
        (same || close).then_some(same)
    }
}

impl Location {
    fn of(row: &super::Row<'_>, number: usize, alt: &str) -> Self {
        Self {
            row: number,
            chromosome: row.chrom.to_owned(),
            position: row.pos,
            reference: row.ref_allele.to_owned(),
            alternate: alt.to_owned(),
        }
    }
}

/// A single command can discard unrelated rows after validating them. Only
/// exact candidates enter the index and can therefore trigger lookups.
#[derive(Debug)]
pub(super) struct Focus {
    target: Target,
    pub(super) near: Vec<Location>,
}

impl Focus {
    pub(super) fn keep(&mut self, row: &super::Row<'_>) -> bool {
        if let Target::Row(n) = self.target {
            return row.number == n;
        }
        let mut keep = false;
        for alt in row.alleles() {
            match self.target.matches(row, alt) {
                None => continue,
                Some(false) => self.near.push(Location::of(row, row.number, alt)),
                Some(true) => keep = true,
            }
        }
        keep
    }
}

/// Cursor for a search over one session question.
#[derive(Debug)]
pub struct Search {
    target: Target,
    next: Place,
    row: usize,
    found: Explanation,
}

fn number(text: &str) -> Option<u64> {
    let mut groups = text.split(',');
    let first = groups.next()?;
    if first.is_empty() || text.contains(',') && first.len() > 3 || groups.any(|g| g.len() != 3) {
        return None;
    }
    position(&text.replace(',', ""))
}

impl Search {
    pub fn new(asked: &str) -> Result<Self, Fault> {
        let bad = || {
            Fault::new(
                "usage",
                "Give a row number, a place such as 7:140753336 A>T, or a gene.",
            )
        };
        let text = asked.trim();
        let target = if let Some((chrom, rest)) = text.split_once(':') {
            let chrom = chromosome(chrom);
            if chrom.is_empty() || chrom.contains(char::is_whitespace) {
                return Err(bad());
            }
            let mut words = rest.split_whitespace();
            let pos = number(words.next().ok_or_else(bad)?).ok_or_else(bad)?;
            let bases = words
                .next()
                .map(|change| {
                    let (r, a) = change.split_once('>').ok_or_else(bad)?;
                    if !is_iupac_base_seq(r) || !is_iupac_base_seq(a) {
                        return Err(bad());
                    }
                    Ok((r.to_owned(), a.to_owned()))
                })
                .transpose()?;
            if words.next().is_some() {
                return Err(bad());
            }
            Target::Site(chrom.to_owned(), pos, bases)
        } else if let Some(row) = number(text) {
            Target::Row(usize::try_from(row).map_err(|_| bad())?)
        } else if text.starts_with(|c: char| c.is_ascii_alphabetic())
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            Target::Gene
        } else {
            return Err(bad());
        };
        Ok(Self {
            target,
            next: (0, 0),
            row: 0,
            found: Explanation {
                asked: asked.to_owned(),
                ..Explanation::default()
            },
        })
    }

    pub fn row(&self) -> Option<usize> {
        if let Target::Row(n) = self.target {
            Some(n)
        } else {
            None
        }
    }

    pub fn gene(&self) -> bool {
        matches!(self.target, Target::Gene)
    }
}

native_only! {
    impl Session {
        pub(crate) fn focus(&mut self, search: &Search, filter: Option<&Filter<Column>>) {
            if !search.gene() && !filter.is_some_and(|f| f.names(&Column::two_hits)) {
                self.contents.focus = Some(Focus {
                    target: search.target.clone(),
                    near: Vec::new(),
                });
            }
        }
    }
}

impl Session {
    fn answer_for(
        &self,
        run: &Run,
        allele: &Kept<'_>,
        wanted: &super::replies::Wanted,
    ) -> Option<Outcome> {
        let Lookup::Send(wire) = run.wire(&self.contents, allele) else {
            return None;
        };
        self.replies.get(wanted, &wire)
    }

    /// Advance a bounded piece of a search. Call again with the same cursor until complete.
    pub fn why(&self, search: &mut Search) -> Option<Explanation> {
        let columns = &self.contents.columns;
        let gaps = &self.contents.unreadable;
        let found = &mut search.found;
        let one = if let Target::Row(n) = search.target {
            if !self.knows_row(n) {
                return None;
            }
            let rows = self.contents.file_rows;
            found.file_rows = (n > rows).then_some(rows);
            gaps.place(n, columns.rows())
                .and_then(|row| columns.row_at(row))
        } else {
            None
        };
        let by_row = matches!(search.target, Target::Row(_));
        let mut left = if matches!(search.target, Target::Gene) {
            64
        } else {
            super::ROWS_AT_ONCE
        };
        while let Some(place) = if by_row {
            one.clone()
        } else {
            columns.row_from(search.next.0, search.next.1, search.row)
        } {
            let run = self.run.as_ref()?;
            if !run.has_seen(&self.contents) {
                return None;
            }
            let waiting = run.waits_at((place.block, place.alleles.start));
            for index in place.alleles.clone() {
                let at = (place.block, index);
                let allele = columns.allele(place.block, index)?;
                let row = allele.row();
                let Some(exact) = search.target.matches(&row, allele.alt) else {
                    continue;
                };
                let location = || Location::of(&row, gaps.number(place.row), allele.alt);
                if !exact {
                    if found.variants.is_empty() {
                        found.near.push(location())
                    }
                    continue;
                }
                let gene = matches!(search.target, Target::Gene);
                let outcome = (gene || run.plan.filter_looks_up())
                    .then(|| self.answer_for(run, &allele, &run.plan.read()))
                    .flatten();
                if gene && !found.includes_gene(self, run, &allele, outcome.as_ref()) {
                    continue;
                }
                found.near.clear();
                found.variants.push(self.explain(
                    run,
                    at,
                    &allele,
                    location(),
                    outcome.as_ref(),
                    waiting,
                ));
            }
            if by_row {
                break;
            }
            search.next = (place.block, place.alleles.end);
            search.row += 1;
            left = left.saturating_sub(place.alleles.len());
            if left == 0 {
                return None;
            }
        }
        if !by_row && !self.is_read() {
            return None;
        }
        if found.variants.is_empty()
            && let Some(focus) = &self.contents.focus
        {
            found.near.clone_from(&focus.near);
        }
        Some(std::mem::take(found))
    }

    fn explain(
        &self,
        run: &Run,
        at: Place,
        allele: &Kept<'_>,
        location: Location,
        outcome: Option<&Outcome>,
        waiting: bool,
    ) -> Variant {
        let hidden_by_notes = self.noted.is_some() && self.notes.get(at).0.is_empty();
        let mut variant = Variant::new(location, hidden_by_notes);
        if run.has(at) {
            return variant;
        }
        let Some(selection) = &run.plan.selection else {
            return variant;
        };
        let rows = &selection.filter;
        // The run defers two_hits, replacing its test by an empty conjunction.
        let original = rows
            .pairs
            .and_then(|_| self.plans.filter.clone())
            .map(|f| self.crew.cast.filter(f));
        let filter = original.as_ref().unwrap_or_else(|| rows.filter());
        let file = |column: Column| {
            if column.two_hits() {
                if run.pairs_pending() {
                    return None;
                }
                return Some(match run.answer(at) {
                    Some(Answer::Unknown) => Value::Missing,
                    _ => Value::Flag(run.has(at)),
                });
            }
            if column.reply_field().is_none() {
                return Some(allele.value(column));
            }
            outcome.map(|_| Value::Unknown)
        };
        let (mut conditions, mut remaining) = if let Some(result) = outcome.and_then(Outcome::reply)
        {
            let reply = rows.reply(result);
            reply
                .cases()
                .map(|case| reasons(filter, &|c| case(c).or_else(|| file(c)), false))
                .min_by_key(|(conditions, _)| conditions.len())
                .unwrap_or_default()
        } else {
            let failed = outcome
                .and_then(Outcome::problem)
                .is_some_and(|error| error.is_row_fault());
            reasons(filter, &file, failed)
        };
        if rows.looks_up() && rows.counts(&allele) != Answer::Yes {
            variant.not_carried = allele.is_alternate() && allele.is_carried() == Answer::No;
            if !remaining.is_empty() && rows.only_carried() {
                remaining = format!("genotype = any and {remaining}");
            }
            let value = display(allele.value(Column::Genotype));
            conditions.push(Condition {
                text: "carried by the sample".into(),
                negated: false,
                why: if value.is_empty() {
                    Reason::Missing
                } else {
                    Reason::Fails
                },
                value,
            });
        }
        // A pending sibling can hold up the whole row even when this
        // alternate already satisfies every condition.
        if conditions.is_empty() {
            return variant;
        }
        variant.answer = if (waiting || run.pairs_pending())
            && conditions.iter().any(|c| c.why == Reason::Waits)
        {
            Verdict::Waiting
        } else {
            Verdict::Hidden
        };
        variant.conditions.extend(conditions);
        variant.remaining = remaining;
        variant
    }
}

fn reasons<'a>(
    filter: &Filter<Column>,
    value: &impl Fn(Column) -> Option<Value<'a>>,
    failed: bool,
) -> (Vec<Condition>, String) {
    let mut conditions = Vec::new();
    let remaining = filter.explain(value, |text, negated, fields, answer| {
        let lookup_failed = failed
            && fields
                .iter()
                .any(|column| column.reply_field().is_some() || column.two_hits());
        let values: Vec<_> = fields.into_iter().filter_map(value).map(display).collect();
        let value = values.join(", ");
        let why = match answer {
            None => Reason::Waits,
            Some(Answer::Unknown) if lookup_failed => Reason::LookupFailed,
            Some(Answer::Unknown) => Reason::Missing,
            _ if value.is_empty() && !values.is_empty() => Reason::Missing,
            _ => Reason::Fails,
        };
        conditions.push(Condition {
            text: text.to_owned(),
            negated,
            value,
            why,
        });
    });
    (conditions, remaining)
}

fn display(value: Value<'_>) -> String {
    let held = Held::in_file(value);
    held.texts
        .into_iter()
        .chain(held.numbers.into_iter().map(|n| n.to_string()))
        .chain(held.without)
        .collect::<Vec<_>>()
        .join(", ")
}
