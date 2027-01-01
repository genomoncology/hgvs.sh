//! One question about the rows of a file: which rows meet it, and in what order.

use super::super::super::filter::Answer;
use super::super::super::wants_path;
use super::super::{
    Column, FamilyTally, LOOKUP_OFF, Lookup, Outcome, Question, RowCounts, Screened, Selection,
    SortKey, SortOrder, Summary,
};
use super::kept::{Kept, RowPlace};
use super::replies::{GNOMAD, HEMIZYGOTES, Replies, Wanted};
use super::scan::Contents;
use serde::Serialize;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

/// An allele: its block, and its place in it.
pub(super) type Place = (usize, usize);

/// Yes or no for every allele, in one bit each.
#[derive(Clone, Debug, Default)]
pub(super) struct Marks {
    blocks: Vec<(usize, Vec<u64>)>,
}

impl Marks {
    pub(super) fn set(&mut self, (block, index): Place) {
        while self.blocks.len() <= block {
            self.blocks.push((0, Vec::new()));
        }
        let Some((count, bits)) = self.blocks.get_mut(block) else {
            return;
        };
        let word = index / 64;
        if bits.len() <= word {
            bits.resize(word + 1, 0);
        }
        if let Some(word) = bits.get_mut(word) {
            let bit = 1 << (index % 64);
            *count += usize::from(*word & bit == 0);
            *word |= bit;
        }
    }

    pub(super) fn has(&self, (block, index): Place) -> bool {
        let word = self
            .blocks
            .get(block)
            .and_then(|(_, bits)| bits.get(index / 64));
        word.is_some_and(|word| word >> (index % 64) & 1 == 1)
    }

    /// How many are marked before this one, in the order of the file.
    fn before(&self, (block, index): Place) -> usize {
        let whole = self.blocks.iter().take(block).map(|(count, _)| count);
        let bits = self.blocks.get(block).map_or(&[][..], |(_, bits)| bits);
        let (word, bit) = (index / 64, index % 64);
        let part = bits.get(word).map_or(0, |word| word & ((1 << bit) - 1));
        let words = bits.iter().take(word).chain([&part]);
        whole.sum::<usize>() + words.map(|word| word.count_ones() as usize).sum::<usize>()
    }

    pub(super) fn count(&self) -> usize {
        self.blocks.iter().map(|(count, _)| count).sum()
    }

    /// `count` of the marked alleles from one on, in the order of the file.
    pub(super) fn entries(&self, from: usize, count: usize) -> Vec<Entry> {
        let places = self.from(from).take(count);
        places.map(|place| Entry { place, line: None }).collect()
    }

    /// The marked alleles, leaving out the first `skip`.
    fn from(&self, mut skip: usize) -> impl Iterator<Item = Place> {
        let blocks = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(move |(block, (count, bits))| {
                let skipped = skip.min(*count);
                skip -= skipped;
                (skipped < *count).then_some((block, bits, skipped))
            });
        blocks.flat_map(|(block, bits, skipped)| {
            let places = bits.iter().enumerate().flat_map(|(word, bits)| {
                let set = (0..64).filter(move |bit| bits >> bit & 1 == 1);
                set.map(move |bit| word * 64 + bit)
            });
            places.skip(skipped).map(move |index| (block, index))
        })
    }
}

/// An allele in the results, or one of its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) place: Place,
    /// None for all its lines.
    pub(super) line: Option<usize>,
}

/// What a person asked, ready to run.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub(super) selection: Option<Selection>,
    pub(super) order: Option<SortOrder>,
    pub(super) question: Question,
    /// The genome build of the file. None if nothing is to be looked up.
    pub(super) assembly: Option<String>,
    /// What to count about a child and its parents.
    pub(super) family: Option<FamilyTally>,
    /// Whose share of the reads the filter names.
    pub(super) shares: Vec<String>,
    /// The filter or the sort reads how common a variant is.
    pub(super) reads_gnomad: bool,
}

impl Plan {
    /// Whether the filter needs replies.
    pub(super) fn filter_looks_up(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|rows| rows.filter.looks_up())
    }

    /// What the filter needs of a reply.
    pub(super) fn read(&self) -> Wanted {
        Wanted {
            without_names: false,
            transcripts: self.question.scope().clone(),
            gnomad: self.reads_gnomad,
            hemizygotes: self.reads_gnomad && names_hemizygotes(&self.question.asked),
        }
    }

    /// What the sort needs of a reply, and an output with these parts of it.
    pub(super) fn shown(&self, fields: &[String]) -> Wanted {
        let gnomad = self.reads_gnomad || wants_path(fields, GNOMAD);
        let hemizygotes = [&self.question.asked, fields]
            .into_iter()
            .any(names_hemizygotes);
        Wanted {
            without_names: false,
            transcripts: self.question.transcripts.clone(),
            gnomad,
            hemizygotes: gnomad && hemizygotes,
        }
    }

    /// What to ask for before a row can be decided and put in its place.
    fn scopes(&self) -> Vec<Wanted> {
        let sorts = self
            .order
            .iter()
            .any(|order| order.reply_fields().next().is_some());
        let mut scopes = Vec::new();
        if self.filter_looks_up() {
            scopes.push(self.read());
        }
        let pairs = self
            .selection
            .as_ref()
            .is_some_and(|s| s.filter.pairs.is_some());
        if (sorts || pairs) && (scopes.is_empty() || self.question.shows_another()) {
            scopes.push(self.shown(&[]));
        }
        scopes
    }
}

fn names_hemizygotes(fields: &[String]) -> bool {
    fields.iter().any(|field| field == HEMIZYGOTES)
}

/// An [`Entry`] in little room, because a whole genome has millions: its block, its place there and
/// its line, or [`WHOLE`].
type Packed = [u32; 3];
const WHOLE: u32 = u32::MAX;

fn packed(entry: Entry) -> Packed {
    let small = |number| u32::try_from(number).unwrap_or(WHOLE);
    let (block, index) = entry.place;
    [small(block), small(index), entry.line.map_or(WHOLE, small)]
}

fn unpacked([block, index, line]: Packed) -> Entry {
    Entry {
        place: (block as usize, index as usize),
        line: (line != WHOLE).then_some(line as usize),
    }
}

/// How many results to put in order at once, so that a key never waits for all of them.
const SORTED_AT_ONCE: usize = 1 << 13;

/// The results while they are put in order: first in parts, and then those together.
#[derive(Debug, Default)]
struct Sorting {
    /// How many of the results stand in a part.
    taken: usize,
    /// Each part in its order, and how many of it stand in `entries`.
    parts: Vec<(Vec<Packed>, usize)>,
    /// The next of each part with its key and its part, the first of all at the end.
    heads: Vec<(SortKey, Packed, usize)>,
    entries: Vec<Packed>,
}

/// The results in the order that was asked for.
#[derive(Debug)]
struct Sorted {
    /// As the command writes them. A sort can put the lines of one allele apart.
    entries: Vec<Packed>,
    /// Each allele once, where its first line is. None if no allele has several entries.
    alleles: Option<Vec<Place>>,
}

/// Where one result belongs, kept because its reply may be gone before all are there.
#[derive(Debug, PartialEq)]
struct Keys {
    /// For all its lines together.
    whole: Vec<SortKey>,
    /// For each line of a table with transcripts, if they may have different places.
    lines: Vec<SortKey>,
}

/// What came of the lookups of alleles that a filter or a sort needed.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LookedUp {
    /// Those that have an answer, or were refused.
    pub(super) done: usize,
    pub(super) failed: usize,
    pub(super) waiting: usize,
}

/// A classification that is all that keeps some alleles out.
#[derive(Debug, Serialize)]
pub(super) struct Related<'a> {
    field: &'static str,
    value: &'a str,
    variants: usize,
    /// The term by which `has` finds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    term: Option<&'static str>,
}

/// Only present for a whole-file question. Store one index for each passing allele.
/// The block positions are stable even when batches return in a different order.
#[derive(Debug, Default)]
struct PairRun {
    hits: super::super::Hits,
    indices: Vec<Vec<usize>>,
    done: bool,
}

impl PairRun {
    fn collect(
        &mut self,
        contents: &Contents,
        place: &RowPlace,
        screened: &[Screened],
        answers: &[Answer],
        mut shown: impl FnMut(usize) -> Option<Outcome>,
    ) {
        for (index, (screen, answer)) in screened.iter().zip(answers).enumerate() {
            let i = place.alleles.start + index;
            if *answer != Answer::No
                && let Some(origin) = screen.origin
                && let Some(allele) = contents.columns.allele(place.block, i)
            {
                let id = self.hits.add(
                    contents.unreadable.number(place.row),
                    origin,
                    allele.calls(),
                    *answer,
                    shown(index).as_ref().and_then(Outcome::reply),
                );
                self.put((place.block, i), id);
            }
        }
    }

    fn put(&mut self, (block, place): Place, index: usize) {
        if self.indices.len() <= block {
            self.indices.resize_with(block + 1, Vec::new)
        }
        if let Some(indices) = self.indices.get_mut(block) {
            if indices.len() <= place {
                indices.resize(place + 1, 0)
            }
            if let Some(slot) = indices.get_mut(place) {
                *slot = index + 1
            }
        }
    }

    fn get(&self, (block, place): Place) -> Option<usize> {
        self.indices.get(block)?.get(place)?.checked_sub(1)
    }
}

/// The results so far.
#[derive(Debug)]
pub(super) struct Run {
    pub(super) plan: Plan,
    pairs: Option<Box<PairRun>>,
    scopes: Vec<Wanted>,
    before_gene: Option<Wanted>,
    summary: Summary,
    /// How many alleles were looked at.
    seen: usize,
    /// How many of them may still meet the first condition, the first two, and so on.
    steps: Vec<usize>,
    /// The conditions, by their places, that some alleles are counted for although nobody has
    /// looked those up: a later one rules them out.
    guessed: Range<usize>,
    /// How many of them the filter can't decide about.
    undecided: usize,
    /// The classifications close to those that the filter asks for, by the field, and how many
    /// alleles that are left out have each. With it the term by which `has` finds it.
    related: BTreeMap<(Column, String), (usize, Option<&'static str>)>,
    lookups: LookedUp,
    /// The next row to look at: its block, its first allele and its number.
    next: (usize, usize, usize),
    shown: Marks,
    /// How many of those are unknown.
    unmatched: usize,
    /// The unknown ones of all rows, also those that aren't shown.
    unknown: Marks,
    /// The rows that wait for replies, by their first allele: their number, and how many of their
    /// alleles wait.
    open: BTreeMap<Place, (usize, usize)>,
    /// If the order needs replies: the results that have theirs. Neighbours often have the same
    /// gene, and then they share it.
    keys: BTreeMap<Place, Rc<Keys>>,
    last_keys: Option<Rc<Keys>>,
    sorting: Option<Sorting>,
    sorted: Option<Sorted>,
}

/// One row while it is decided.
struct Considered {
    screened: Option<Vec<Screened>>,
    lookups: Vec<Lookup>,
}

impl Run {
    pub(super) fn new(plan: Plan) -> Self {
        let filter = plan
            .selection
            .as_ref()
            .filter(|rows| !rows.filter.is_left_out_by_share())
            .map(|rows| rows.filter.filter());
        let steps = filter.map_or(0, |filter| filter.steps().len());
        let looks_up = |column: Column| column.reply_field().is_some();
        let settled = filter.map_or(0, |filter| filter.steps_before(&looks_up));
        let mut summary = Summary::new(plan.selection.as_ref(), plan.question.is_only_listed());
        summary.count_people(plan.family.clone(), plan.shares.clone());
        Self {
            scopes: plan.scopes(),
            before_gene: plan
                .selection
                .as_ref()
                .filter(|s| s.filter.before_gene())
                .map(|_| Wanted {
                    without_names: true,
                    ..plan.read()
                }),
            pairs: plan
                .selection
                .as_ref()
                .and_then(|s| s.filter.pairs)
                .map(|_| Box::default()),
            summary,
            plan,
            seen: 0,
            steps: vec![0; steps],
            guessed: settled..settled,
            undecided: 0,
            related: BTreeMap::new(),
            lookups: LookedUp::default(),
            next: (0, 0, 0),
            shown: Marks::default(),
            unmatched: 0,
            unknown: Marks::default(),
            open: BTreeMap::new(),
            keys: BTreeMap::new(),
            last_keys: None,
            sorting: None,
            sorted: None,
        }
    }

    /// Whether every row that was read has been looked at.
    pub(super) fn has_seen(&self, contents: &Contents) -> bool {
        self.next.2 >= contents.columns.rows()
    }

    pub(super) fn pairs_pending(&self) -> bool {
        self.pairs.as_ref().is_some_and(|p| !p.done)
    }

    /// Counts may report pending lookups, but never a final count before the pair pass.
    pub(super) fn counted(&self, contents: &Contents) -> bool {
        self.has_seen(contents) && (!self.open.is_empty() || !self.pairs_pending())
    }

    pub(super) fn phase(&self) -> Option<usize> {
        let filter = &self.plan.selection.as_ref()?.filter;
        filter.pairs?.child_place(filter.sample())
    }

    /// Whether the row that was read last is the next to look at.
    pub(super) fn has_seen_all_but_one(&self, contents: &Contents) -> bool {
        self.next.2 + 1 == contents.columns.rows()
    }

    /// Whether the filter or the sort needs replies.
    pub(super) fn looks_up(&self) -> bool {
        !self.scopes.is_empty()
    }

    /// Whether it is known which of the rows are in the results.
    pub(super) fn has_results(&self, contents: &Contents) -> bool {
        !self.pairs_pending()
            && self.has_seen(contents)
            && (self.open.is_empty() || !self.plan.filter_looks_up())
    }

    /// Whether nothing is missing but the order.
    pub(super) fn is_decided(&self, contents: &Contents) -> bool {
        self.has_seen(contents) && self.open.is_empty()
    }

    pub(super) fn is_sorted(&self) -> bool {
        !self.pairs_pending() && (self.plan.order.is_none() || self.sorted.is_some())
    }

    /// The counts and the notes so far.
    pub(super) fn summary(&self) -> Summary {
        let mut summary = self.summary.clone();
        if let Some(rows) = &self.plan.selection {
            summary.not_found(&rows.sought);
        }
        summary
    }

    /// The conditions, and how many alleles each leaves of those that the ones before it left.
    /// True if a lookup could still make that less, and nobody will do it.
    pub(super) fn steps(&self) -> impl Iterator<Item = (&str, usize, bool)> {
        let filter = self.plan.selection.iter();
        let steps = filter.flat_map(|rows| rows.filter.filter().steps());
        let texts = steps.map(|step| step.text.as_str());
        let counts = texts.zip(self.steps.iter()).enumerate();
        counts.map(|(place, (text, count))| {
            if let Some(pairs) = &self.pairs
                && self
                    .plan
                    .selection
                    .as_ref()
                    .is_some_and(|s| place >= s.filter.pair_step)
            {
                return if pairs.done {
                    (text, self.matches(), false)
                } else {
                    (text, *count, true)
                };
            }
            (text, *count, self.guessed.contains(&place))
        })
    }

    /// Whether the results are narrowed by a filter.
    pub(super) fn is_filtered(&self) -> bool {
        self.plan
            .selection
            .as_ref()
            .is_some_and(|rows| !rows.filter.filter().steps().is_empty())
    }

    /// What the filter says about the rows so far.
    pub(super) fn row_counts(&self) -> RowCounts {
        self.summary.row_counts()
    }

    pub(super) fn seen(&self) -> usize {
        self.seen
    }

    pub(super) fn undecided(&self) -> usize {
        self.undecided
    }

    pub(super) fn lookups(&self) -> LookedUp {
        self.lookups
    }

    /// The classifications that are close to those that the filter asks for, from pathogenic to
    /// benign.
    pub(super) fn related(&self) -> Vec<Related<'_>> {
        let mut found: Vec<_> = self.related.iter().collect();
        found.sort_by_cached_key(|((column, text), _)| (*column, column.place_in_list(text)));
        let entries = found.into_iter();
        let entries = entries.map(|((column, value), (variants, term))| Related {
            field: column.name(),
            value,
            variants: *variants,
            term: *term,
        });
        entries.collect()
    }

    /// Take another question whose results are the same: only what the output shows differs.
    /// False if they aren't, so that it needs a run of its own.
    pub(super) fn take(&mut self, plan: &Plan) -> bool {
        let (old, new) = (&self.plan.question, &plan.question);
        if plan.scopes() != self.scopes || old.is_only_listed() != new.is_only_listed() {
            return false;
        }
        let splits = |question: &Question| wants_path(&question.fields, "names");
        if splits(old) != splits(new) {
            self.sorting = None;
            self.sorted = None;
        }
        self.plan.question = new.clone();
        true
    }

    /// Look at the next row. Returns it, and whether it is in the results.
    pub(super) fn advance(
        &mut self,
        contents: &Contents,
        replies: &Replies,
    ) -> Option<(RowPlace, bool)> {
        let (block, start, row) = self.next;
        let place = contents.columns.row_from(block, start, row)?;
        self.next = (place.block, place.alleles.end, row + 1);
        let considered = self.consider(contents, &place);
        self.summary.read(considered.screened.as_deref());
        if self.summary.counts_people() {
            let alleles = alleles(contents, &place);
            self.summary.see_people(alleles.iter());
        }
        self.seen += place.alleles.len();
        for screened in considered.screened.iter().flatten() {
            self.count_steps(screened.steps, true);
        }
        if let (Some(selection), Some(screened)) = (&self.plan.selection, &considered.screened)
            && !screened
                .iter()
                .any(|allele| selection.considers(allele.outlook))
        {
            // Nothing a lookup could say would keep the row.
            self.summary.leave_out(selection, screened);
            let steps = screened.iter().map(|allele| allele.steps);
            self.guessed.end = steps.fold(self.guessed.end, usize::max);
            let is_unknown = |allele: &&Screened| {
                let settled = allele.outlook.settled();
                settled.is_none_or(|answer| answer == Answer::Unknown)
            };
            for (index, _) in screened
                .iter()
                .enumerate()
                .filter(|(_, allele)| is_unknown(allele))
            {
                self.undecided += 1;
                self.unknown.set((place.block, place.alleles.start + index));
            }
            return Some((place, false));
        }
        let waiting = self.waiting(contents, replies, &place, &considered);
        if waiting > 0 {
            self.lookups.waiting += waiting;
            self.open
                .insert((place.block, place.alleles.start), (row, waiting));
            // If only the order needs the replies, a person can see the row meanwhile.
            let is_kept = !self.plan.filter_looks_up()
                && self.judge(contents, replies, &[], &place, &considered);
            return Some((place, is_kept));
        }
        let looked_up = self.look_up(contents, replies, &place, &considered);
        let is_kept = self.judge(contents, replies, &looked_up, &place, &considered);
        self.keep_keys(contents, replies, &place, &considered);
        Some((place, is_kept))
    }

    /// Decide the row that starts here, if it was waiting for replies that are all there now.
    pub(super) fn settle(&mut self, contents: &Contents, replies: &Replies, start: Place) -> bool {
        let Some((row, waiting)) = self.open.get(&start).copied() else {
            return false;
        };
        let Some(place) = contents.columns.row_from(start.0, start.1, row) else {
            return false;
        };
        let considered = self.consider(contents, &place);
        if self.waiting(contents, replies, &place, &considered) > 0 {
            return false;
        }
        self.open.remove(&start);
        self.lookups.waiting -= waiting;
        let looked_up = self.look_up(contents, replies, &place, &considered);
        if self.plan.filter_looks_up() {
            self.judge(contents, replies, &looked_up, &place, &considered);
        }
        self.keep_keys(contents, replies, &place, &considered);
        true
    }

    /// The alleles that rows wait for and that nobody has asked about, in the order of the file.
    /// All have the same scope. With them come all the rows up to there that wait, also for
    /// alleles that are on their way.
    fn to_look_up(
        &self,
        contents: &Contents,
        replies: &Replies,
        most: usize,
    ) -> (Option<Wanted>, Vec<String>, Vec<Place>) {
        let (mut scope, mut alleles, mut rows) = (None, BTreeSet::new(), Vec::new());
        let mut wanted = Vec::new();
        for (start, (row, _)) in &self.open {
            let Some(place) = contents.columns.row_from(start.0, start.1, *row) else {
                continue;
            };
            rows.push(*start);
            for (i, lookup) in place
                .alleles
                .clone()
                .zip(self.consider(contents, &place).lookups)
            {
                let Lookup::Send(allele) = lookup else {
                    continue;
                };
                for needed in self.needs(contents, replies, (place.block, i), &allele) {
                    if replies.is_new(needed, &allele)
                        && *scope.get_or_insert(needed) == needed
                        && alleles.insert(allele.clone())
                    {
                        wanted.push(allele.clone());
                    }
                }
            }
            if wanted.len() >= most {
                break;
            }
        }
        wanted.truncate(most);
        (scope.cloned(), wanted, rows)
    }

    /// Decide the rows that wait for nothing any more, and find the next alleles to look up. `asked`
    /// gets the rows that wait for them, or for others that are on their way.
    pub(super) fn decide_or_find(
        &mut self,
        asked: &mut BTreeSet<Place>,
        contents: &Contents,
        replies: &Replies,
        most: usize,
    ) -> (Option<Wanted>, Vec<String>, Vec<Place>) {
        let mut done = Vec::new();
        loop {
            let (scope, alleles, rows) = self.to_look_up(contents, replies, most);
            let before = done.len();
            for row in rows {
                if self.settle(contents, replies, row) {
                    done.push(row);
                } else {
                    asked.insert(row);
                }
            }
            if !alleles.is_empty() || done.len() == before {
                return (scope, alleles, done);
            }
        }
    }

    native_only! {
        /// Whether the row that starts here waits for replies.
        pub(super) fn first_pending(&self) -> Option<usize> {
            self.open.values().next().map(|(row, _)| *row)
        }
    }

    pub(super) fn waits_at(&self, start: Place) -> bool {
        self.open.contains_key(&start)
    }
}

/// One background scan with the rows it has asked to look up.
#[derive(Debug)]
pub(super) struct Watch {
    pub(super) run: Run,
    asked: BTreeSet<Place>,
}

impl Watch {
    pub(super) fn new(plan: Plan) -> Self {
        Self {
            run: Run::new(plan),
            asked: BTreeSet::new(),
        }
    }

    pub(super) fn waiting(&self) -> usize {
        self.run.lookups().waiting
    }

    pub(super) fn go_on(
        &mut self,
        c: &Contents,
        r: &Replies,
        rows: usize,
        mut on_row: impl FnMut(&Run, RowPlace),
    ) -> bool {
        if self.run.has_seen(c) {
            if self.run.finish_pairs(c) {
                let mut last = None;
                for (block, index) in self.run.shown.from(0) {
                    if let Some(place) = c.columns.row_of(block, index)
                        && last != Some(place.row)
                    {
                        last = Some(place.row);
                        on_row(&self.run, place);
                    }
                }
            }
            return false;
        }
        for _ in 0..rows {
            let Some((p, _)) = self.run.advance(c, r) else {
                break;
            };
            if !self.run.waits_at((p.block, p.alleles.start)) {
                on_row(&self.run, p);
            }
        }
        true
    }

    pub(super) fn find_lookup(
        &mut self,
        c: &Contents,
        r: &Replies,
        most: usize,
        mut on_row: impl FnMut(&Run, RowPlace),
    ) -> (Option<Wanted>, Vec<String>) {
        let (scope, alleles, done) = self.run.decide_or_find(&mut self.asked, c, r, most);
        for (b, i) in done {
            if let Some(p) = c.columns.row_of(b, i) {
                on_row(&self.run, p);
            }
        }
        (scope, alleles)
    }

    pub(super) fn settle(
        &mut self,
        c: &Contents,
        r: &Replies,
        decided: &[Place],
        mut on_row: impl FnMut(&Run, RowPlace),
    ) {
        let rows: Vec<_> = decided.iter().chain(&self.asked).copied().collect();
        for row in rows {
            if self.run.settle(c, r, row)
                && let Some(p) = c.columns.row_of(row.0, row.1)
            {
                on_row(&self.run, p);
            }
            if !self.run.waits_at(row) {
                self.asked.remove(&row);
            }
        }
    }
}

impl Run {
    fn needs(&self, contents: &Contents, replies: &Replies, at: Place, wire: &str) -> &[Wanted] {
        if let (Some(first), Some(rows)) = (&self.before_gene, &self.plan.selection)
            && !self
                .scopes
                .first()
                .is_some_and(|full| replies.has(full, wire))
        {
            let passes = replies.get(first, wire).is_some_and(|outcome| {
                contents
                    .columns
                    .allele(at.0, at.1)
                    .is_some_and(|a| rows.filter.decide_allele(&&a, outcome.reply()) != Answer::No)
            });
            if !passes {
                return std::slice::from_ref(first);
            }
        }
        &self.scopes
    }

    fn waiting(
        &self,
        contents: &Contents,
        replies: &Replies,
        place: &RowPlace,
        considered: &Considered,
    ) -> usize {
        place
            .alleles
            .clone()
            .zip(&considered.lookups)
            .filter(|(i, lookup)| {
                let Lookup::Send(allele) = lookup else {
                    return false;
                };
                self.needs(contents, replies, (place.block, *i), allele)
                    .iter()
                    .any(|scope| !replies.has(scope, allele))
            })
            .count()
    }

    fn consider(&self, contents: &Contents, place: &RowPlace) -> Considered {
        let alleles = alleles(contents, place);
        let selection = self.plan.selection.as_ref();
        let screened = selection.map(|rows| rows.filter.screen_row(alleles.iter()));
        let lookups = alleles.iter().enumerate().map(|(index, allele)| {
            let screened = screened.as_ref().and_then(|all| all.get(index).copied());
            let held_back = match (&self.plan.selection, screened) {
                (Some(rows), Some(screened)) => rows.holds_back(screened),
                _ => None,
            };
            match held_back {
                Some(lookup) => lookup,
                None if self.scopes.is_empty() => Lookup::Skip(LOOKUP_OFF),
                None => self.wire(contents, allele),
            }
        });
        let lookups = lookups.collect();
        Considered { screened, lookups }
    }

    /// What to send for an allele that the filter doesn't hold back.
    pub(super) fn wire(&self, contents: &Contents, allele: &Kept<'_>) -> Lookup {
        let row = allele.row();
        let assembly = self.plan.assembly.as_deref().unwrap_or_default();
        let skip = contents.header.mitochondrial_skip(row.chrom, assembly);
        row.lookup(allele.alt, skip)
    }

    /// Every reply that the filter needs is there. Count the row, and say whether it is in the
    /// results.
    fn judge(
        &mut self,
        contents: &Contents,
        replies: &Replies,
        looked_up: &[Outcome],
        place: &RowPlace,
        considered: &Considered,
    ) -> bool {
        let Some(mut screened) = considered.screened.clone() else {
            self.show(place, &[]);
            return true;
        };
        let mut answers = Vec::new();
        if let Some(selection) = &mut self.plan.selection {
            let reply = |index| looked_up.get(index).and_then(Outcome::reply);
            let kept = |index| contents.columns.allele(place.block, index);
            let mut near_misses = Vec::new();
            let mut other_record = None;
            let mut steps = Vec::new();
            let mut counted = false;
            for (index, screened) in screened.iter_mut().enumerate() {
                let (Some(allele), reply) = (kept(place.alleles.start + index), reply(index))
                else {
                    continue;
                };
                let (answer, passed) = selection.answer(&&allele, screened, reply);
                answers.push(answer);
                steps.push((screened.steps, passed));
                if screened.outlook.settled() == Some(Answer::No) {
                    self.guessed.end = self.guessed.end.max(passed);
                }
                if let Some(reply) = reply {
                    selection.sought.see(reply);
                    if let Some(reason) = selection.filter.unsaid(&&allele, reply) {
                        self.summary
                            .unsaid_on(reason, answer, allele.row().chrom, &mut counted);
                    }
                    if answer != Answer::Yes {
                        let near = selection.filter.near_miss_allele(&&allele, reply);
                        near_misses.extend(near.map(|near| (answer, near)));
                        other_record =
                            other_record.or_else(|| selection.filter.other_record(&&allele, reply));
                    }
                }
            }
            if let Some(pairs) = &mut self.pairs
                && answers.iter().any(|answer| *answer != Answer::No)
            {
                let scope = self.plan.shown(&[]);
                pairs.collect(contents, place, &screened, &answers, |index| {
                    let Lookup::Send(wire) = considered.lookups.get(index)? else {
                        return None;
                    };
                    replies.get(&scope, wire)
                });
                self.update_steps(steps);
                return false;
            }
            let keeps = self
                .summary
                .keeps(selection, &screened, &answers, looked_up);
            near_misses.retain(|(answer, _)| !selection.lets_through((*answer).into()));
            if let Some((_, near)) = near_misses.first().filter(|_| !keeps) {
                self.summary.near_miss(*near);
            }
            if let Some(found) = other_record.filter(|_| !keeps) {
                self.summary.in_other_record(found);
            }
            for (_, near) in near_misses {
                let related = (near.column, near.text.to_owned());
                let (count, term) = self.related.entry(related).or_default();
                *count += 1;
                *term = near.term;
            }
            if keeps && self.plan.family.is_some() {
                let alleles = alleles(contents, place);
                self.summary
                    .family_kept(selection, alleles.iter(), &answers);
            }
            self.mark_unknown(place, &answers);
            self.update_steps(steps);
            if !keeps {
                return false;
            }
        }
        self.show(place, &answers);
        true
    }

    fn mark_unknown(&mut self, place: &RowPlace, answers: &[Answer]) {
        for (index, answer) in place.alleles.clone().zip(answers) {
            if *answer == Answer::Unknown {
                self.undecided += 1;
                self.unknown.set((place.block, index));
            }
        }
    }

    fn update_steps(&mut self, steps: Vec<(usize, usize)>) {
        for (before, after) in steps {
            self.count_steps(before, false);
            self.count_steps(after, true);
        }
    }

    fn show(&mut self, place: &RowPlace, answers: &[Answer]) {
        let selection = self.plan.selection.as_ref();
        for (at, index) in place.alleles.clone().enumerate() {
            let allele = (place.block, index);
            if let Some((rows, answer)) = selection.zip(answers.get(at).copied()) {
                if !rows.lets_through(answer.into()) {
                    continue;
                }
                self.unmatched += usize::from(answer != Answer::Yes);
            }
            self.shown.set(allele);
        }
    }

    /// What came of each allele's lookup, counted.
    fn look_up(
        &mut self,
        contents: &Contents,
        replies: &Replies,
        place: &RowPlace,
        considered: &Considered,
    ) -> Vec<Outcome> {
        if let (Some(assembly), Some(_)) = (&self.plan.assembly, self.scopes.first())
            && let Some(first) = contents.columns.allele(place.block, place.alleles.start)
        {
            // Counts the row, once.
            self.summary
                .mitochondrial_skip(&contents.header, first.row().chrom, assembly);
        }
        let outcomes = considered.lookups.iter().map(|lookup| {
            let found = match (lookup, self.scopes.first()) {
                (Lookup::Send(allele), Some(scope)) => replies
                    .get(scope, allele)
                    .or_else(|| replies.get(self.before_gene.as_ref()?, allele)),
                _ => None,
            };
            if let Some(outcome) = &found {
                self.summary.looked_up(outcome);
                let failed =
                    matches!(outcome, Outcome::Error { error, .. } if error.is_row_fault());
                self.lookups.failed += usize::from(failed);
                self.lookups.done += usize::from(!failed);
            }
            found.unwrap_or_else(|| {
                let reason = match lookup {
                    Lookup::Skip(reason) => reason,
                    Lookup::Send(_) => LOOKUP_OFF,
                };
                self.summary.skip(reason);
                Outcome::NotLookedUp { reason }
            })
        });
        let outcomes: Vec<_> = outcomes.collect();
        self.summary.compare_row(&outcomes);
        outcomes
    }

    /// Every reply that the order needs is there. Note where the row's results belong.
    fn keep_keys(
        &mut self,
        contents: &Contents,
        replies: &Replies,
        place: &RowPlace,
        considered: &Considered,
    ) {
        let order = self.plan.order.as_ref();
        let Some(order) = order.filter(|order| order.reply_fields().next().is_some()) else {
            return;
        };
        for (index, lookup) in place.alleles.clone().zip(&considered.lookups) {
            let result = (place.block, index);
            // The filter may have held it back although another row has a reply for it.
            let Lookup::Send(name) = lookup else { continue };
            let Some(allele) = contents.columns.allele(place.block, index) else {
                continue;
            };
            if !self.shown.has(result)
                && self.pairs.as_ref().is_none_or(|p| p.get(result).is_none())
            {
                continue;
            }
            let outcome = replies.get(&self.plan.shown(&[]), name);
            let reply = outcome.as_ref().and_then(Outcome::reply);
            let keys = Keys {
                whole: order.line_keys(&&allele, reply, false),
                lines: if order.splits_alleles() {
                    order.line_keys(&&allele, reply, true)
                } else {
                    Vec::new()
                },
            };
            let same = self.last_keys.take().filter(|last| **last == keys);
            let keys = same.unwrap_or_else(|| Rc::new(keys));
            self.last_keys = Some(Rc::clone(&keys));
            self.keys.insert(result, keys);
        }
    }

    /// Count an allele that may still meet this many conditions, or stop counting it.
    fn count_steps(&mut self, steps: usize, adds: bool) {
        for count in self.steps.iter_mut().take(steps) {
            *count = if adds {
                *count + 1
            } else {
                count.saturating_sub(1)
            };
        }
    }

    /// Decide rows only once the last possible partner has an answer.
    pub(super) fn finish_pairs(&mut self, contents: &Contents) -> bool {
        let Some(pairs) = &mut self.pairs else {
            return false;
        };
        if pairs.done || !self.open.is_empty() || self.next.2 < contents.columns.rows() {
            return false;
        }
        let Some(selection) = &self.plan.selection else {
            return false;
        };
        pairs.done = true;
        let (mut block, mut start) = (0, 0);
        for row in 0..contents.columns.rows() {
            let Some(place) = contents.columns.row_from(block, start, row) else {
                break;
            };
            (block, start) = (place.block, place.alleles.end);
            if !place
                .alleles
                .clone()
                .any(|i| pairs.get((block, i)).is_some())
            {
                continue;
            }
            let alleles = alleles(contents, &place);
            let screened = selection.filter.screen_row(alleles.iter());
            let mut answers = Vec::new();
            for i in place.alleles.clone() {
                let at = (block, i);
                let answer = if let Some(id) = pairs.get(at) {
                    pairs.hits.answer(id, None)
                } else {
                    Answer::No
                };
                if answer == Answer::Unknown {
                    self.undecided += 1;
                    self.unknown.set(at)
                }
                if selection.lets_through(answer.into()) {
                    self.shown.set(at);
                    self.unmatched += usize::from(answer == Answer::Unknown);
                }
                answers.push(answer);
            }
            if self.summary.keeps(selection, &screened, &answers, []) {
                self.summary
                    .family_kept(selection, alleles.iter(), &answers);
            }
        }
        true
    }

    pub(super) fn partners(&self, at: Place) -> Option<Vec<super::super::Partner>> {
        let pairs = self.pairs.as_ref()?;
        let mut partners = Vec::new();
        if let Some(id) = pairs.get(at) {
            pairs.hits.answer(id, Some(&mut partners));
        }
        Some(partners)
    }

    /// Put some more of the results in the order that was asked for, once all are there.
    pub(super) fn sort(&mut self, contents: &Contents) {
        let Some(order) = &self.plan.order else {
            return;
        };
        let mut sorting = self.sorting.take().unwrap_or_default();
        let splits = self.splits(&self.plan.question.fields);
        let places = self.shown.from(sorting.taken).take(SORTED_AT_ONCE);
        let places: Vec<_> = places.collect();
        if !places.is_empty() {
            sorting.taken += places.len();
            let part = self.put_in_order(contents, order, splits, places.into_iter());
            let part = part.into_iter().map(packed).collect();
            sorting.parts.push((part, 0));
            self.sorting = Some(sorting);
            return;
        }
        // The key is worked out again, because a million of them take much more room.
        let next = |part: &mut (Vec<Packed>, usize), at: usize| {
            let entry = *part.0.get(part.1)?;
            part.1 += 1;
            let Entry { place, line } = unpacked(entry);
            let keys = self.keys_of(contents, order, splits, place);
            let key = keys.into_iter().nth(line.unwrap_or_default())?;
            Some((key.into_owned(), entry, at))
        };
        let later = |one: &(SortKey, Packed, usize), other: &(SortKey, Packed, usize)| {
            // Equal ones stay in the file's order.
            let order = order.compare(&one.0, &other.0);
            order.then_with(|| one.1.cmp(&other.1)).is_gt()
        };
        let Sorting {
            parts,
            heads,
            entries,
            ..
        } = &mut sorting;
        if entries.is_empty() {
            entries.reserve_exact(parts.iter().map(|(part, _)| part.len()).sum());
            heads.extend(parts.iter_mut().zip(0..).filter_map(|(p, at)| next(p, at)));
            heads.sort_by(|one, other| later(other, one).cmp(&later(one, other)));
        }
        for _ in 0..SORTED_AT_ONCE {
            let Some((_, entry, at)) = heads.pop() else {
                break;
            };
            entries.push(entry);
            if let Some(head) = parts.get_mut(at).and_then(|part| next(part, at)) {
                let place = heads.partition_point(|other| later(other, &head));
                heads.insert(place, head);
            }
        }
        if !sorting.heads.is_empty() {
            self.sorting = Some(sorting);
            return;
        }
        let entries = sorting.entries;
        let is_split = entries.iter().any(|[.., line]| ![0, WHOLE].contains(line));
        let alleles = is_split.then(|| {
            let mut had = Marks::default();
            let places = entries.iter().map(|entry| unpacked(*entry).place);
            let first = places.filter(|place| {
                let is_new = !had.has(*place);
                had.set(*place);
                is_new
            });
            first.collect()
        });
        self.sorted = Some(Sorted { entries, alleles });
    }

    /// Whether the lines of one allele have places of their own in the order, in an output with
    /// these parts of a reply.
    pub(super) fn splits(&self, fields: &[String]) -> bool {
        let order = self.plan.order.as_ref();
        order.is_some_and(SortOrder::splits_alleles) && wants_path(fields, "names")
    }

    /// These alleles in the order that was asked for, for an output with these parts of a reply.
    pub(super) fn in_order(
        &self,
        contents: &Contents,
        fields: &[String],
        listed: &Marks,
    ) -> Vec<Entry> {
        let Some(order) = &self.plan.order else {
            return listed.entries(0, usize::MAX);
        };
        self.put_in_order(contents, order, self.splits(fields), listed.from(0))
    }

    fn put_in_order(
        &self,
        contents: &Contents,
        order: &SortOrder,
        splits: bool,
        places: impl Iterator<Item = Place>,
    ) -> Vec<Entry> {
        let mut keys = Vec::new();
        for place in places {
            let is_split = splits && self.shown.has(place);
            let lines = self.keys_of(contents, order, splits, place).into_iter();
            keys.extend(lines.enumerate().map(|(line, key)| {
                let line = is_split.then_some(line);
                (key, Entry { place, line })
            }));
        }
        // Equal ones stay in the file's order.
        keys.sort_by(|(one, _), (other, _)| -> Ordering { order.compare(one, other) });
        keys.into_iter().map(|(_, entry)| entry).collect()
    }

    /// Where the lines of an allele belong. There is only one if the output has no transcripts.
    fn keys_of(
        &self,
        contents: &Contents,
        order: &SortOrder,
        splits: bool,
        place: Place,
    ) -> Vec<Cow<'_, SortKey>> {
        if let Some(kept) = self.keys.get(&place) {
            let kept = if splits { &kept.lines } else { &kept.whole };
            return kept.iter().map(Cow::Borrowed).collect();
        }
        // Nothing is looked up for it, or the filter hides it. A hidden one can have more
        // lines than anybody knows by now, and they stay together.
        let allele = contents.columns.allele(place.0, place.1);
        let own = allele.map(|allele| order.line_keys(&&allele, None, splits));
        own.into_iter().flatten().map(Cow::Owned).collect()
    }

    /// Each selected allele needs at least one line. A sort can retain the exact
    /// count even after the corresponding reply has left the cache.
    pub(super) fn known_rows(
        &self,
        contents: &Contents,
        replies: &Replies,
        fields: &[String],
        listed: &Marks,
    ) -> usize {
        if !wants_path(fields, "names") || (self.keys.is_empty() && !replies.has_answers()) {
            return listed.count();
        }
        let shown = self.plan.shown(fields);
        let lines = |place| {
            if let Some(keys) = self.keys.get(&place).filter(|keys| !keys.lines.is_empty()) {
                return keys.lines.len();
            }
            let Some(Lookup::Send(name)) = self.lookup(contents, place) else {
                return 1;
            };
            let answer = replies.get(&shown, &name);
            let names = answer
                .as_ref()
                .and_then(Outcome::reply)
                .and_then(|r| r.names.as_ref());
            names.map_or(1, |names| names.len().max(1))
        };
        listed.from(0).map(lines).fold(0, usize::saturating_add)
    }

    /// How many alleles match so far.
    pub(super) fn matches(&self) -> usize {
        self.shown.count() - self.unmatched
    }

    /// How many alleles are listed so far: those that match, and the unknown ones if they were
    /// asked for.
    pub(super) fn listed(&self) -> usize {
        self.shown.count()
    }

    pub(super) fn has(&self, place: Place) -> bool {
        self.shown.has(place)
    }

    /// How many results come before this row. None if they have another order than the file's, and
    /// the row isn't among them.
    pub(super) fn before(&self, row: &RowPlace) -> Option<usize> {
        let Some(sorted) = &self.sorted else {
            return Some(self.shown.before((row.block, row.alleles.start)));
        };
        let is_here = |(block, index): Place| block == row.block && row.alleles.contains(&index);
        match &sorted.alleles {
            Some(alleles) => alleles.iter().position(|place| is_here(*place)),
            None => {
                let mut entries = sorted.entries.iter();
                entries.position(|entry| is_here(unpacked(*entry).place))
            }
        }
    }

    /// The results in the file's order.
    pub(super) fn shown(&self) -> &Marks {
        &self.shown
    }

    /// Those of these alleles that are in the results, in their order.
    pub(super) fn among(&self, places: impl Iterator<Item = Place>) -> Vec<Place> {
        let mut found: BTreeSet<_> = places.filter(|place| self.shown.has(*place)).collect();
        let Some(sorted) = &self.sorted else {
            return found.into_iter().collect();
        };
        let entries = sorted.entries.iter().map(|entry| unpacked(*entry).place);
        entries.filter(|place| found.remove(place)).collect()
    }

    /// The alleles of the results from one on: in the order of the file until they are sorted.
    pub(super) fn alleles(&self, from: usize, count: usize) -> Vec<Place> {
        match &self.sorted {
            Some(Sorted {
                alleles: Some(alleles),
                ..
            }) => alleles.iter().skip(from).take(count).copied().collect(),
            _ => {
                let entries = self.entries(from, count).into_iter();
                entries.map(|entry| entry.place).collect()
            }
        }
    }

    /// The same as the command writes them.
    pub(super) fn entries(&self, from: usize, count: usize) -> Vec<Entry> {
        if let Some(sorted) = &self.sorted {
            let entries = sorted.entries.iter().skip(from).take(count);
            return entries.map(|entry| unpacked(*entry)).collect();
        }
        self.in_file_order(from, count)
    }

    /// The same in the order of the file.
    pub(super) fn in_file_order(&self, from: usize, count: usize) -> Vec<Entry> {
        self.shown.entries(from, count)
    }

    /// The filter's answer for an allele of a row in the results. None without a filter.
    pub(super) fn answer(&self, place: Place) -> Option<Answer> {
        self.plan.selection.as_ref()?;
        Some(if self.unknown.has(place) {
            Answer::Unknown
        } else if self.shown.has(place) {
            Answer::Yes
        } else {
            Answer::No
        })
    }

    /// Why an allele of the results can't be looked up, or what to send.
    pub(super) fn lookup(&self, contents: &Contents, (block, index): Place) -> Option<Lookup> {
        let allele = contents.columns.allele(block, index)?;
        if let Some(rows) = &self.plan.selection {
            let mut screened = rows.filter.screen_allele(&&allele);
            // The only possible second hit can be another change of its row.
            if screened.origin.is_some() {
                let row = contents.columns.row_of(block, index)?;
                let all = rows.filter.screen_row(alleles(contents, &row).iter());
                screened = *all.get(index - row.alleles.start)?;
            }
            if let Some(held_back) = rows.holds_back(screened) {
                return Some(held_back);
            }
        }
        Some(self.wire(contents, &allele))
    }
}

/// The alleles of a row.
fn alleles<'a>(contents: &'a Contents, place: &RowPlace) -> Vec<Kept<'a>> {
    let kept = |index| contents.columns.allele(place.block, index);
    place.alleles.clone().filter_map(kept).collect()
}
