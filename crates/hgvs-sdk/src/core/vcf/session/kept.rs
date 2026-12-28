//! The columns of the file that a filter and a sort can name, for every allele.
//!
//! With them, a new filter needs no second read of the file. Everything else of a row, such as
//! INFO and the samples that have no role and that no question named, is read from the file again
//! when it is shown.

use super::super::super::filter::{Answer, Value};
use super::super::{AlleleValues, Column, Reading, Row};
use super::numbers::Numbers;
#[expect(
    clippy::disallowed_types,
    reason = "Formats an rs ID lazily when a caller asks for it through &self"
)]
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::ops::Range;

/// The alleles of a block, unless its last row has more.
const BLOCK: usize = 1 << 16;
/// A block remembers how many rows start before every allele of this many.
const COUNTED: usize = 1 << 5;
/// The bits of a number that isn't there. No number that the reader accepts has them.
const MISSING: u64 = u64::MAX;
/// REF can't be the last.
const BASES: [&str; 5] = ["A", "C", "G", "T", "."];
/// In place of a pair of bases, or of the number of an rs name: look for the text.
const TEXT: u64 = 255;
const OTHER_ID: u64 = u32::MAX as u64;

/// The samples whose values are kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Keep {
    /// The one that a field without a name in front is about.
    pub(super) own: Option<usize>,
    /// Those that a question names, such as the father's.
    pub(super) others: Vec<usize>,
    pub(super) phase: Option<usize>,
    pub(super) caller: Option<super::super::Caller>,
}

impl Keep {
    /// Whether a question about the `wanted` samples can be answered from these.
    pub(super) fn has(&self, wanted: &Self) -> bool {
        let has = |place: &usize| self.own == Some(*place) || self.others.contains(place);
        self.own == wanted.own
            && wanted.others.iter().all(has)
            && (wanted.phase.is_none() || self.phase == wanted.phase)
    }
}

/// What one of the others has for each allele of a block.
#[derive(Debug, Default)]
struct Readings {
    depth: Numbers,
    genotype_quality: Numbers,
    fraction: Numbers,
    caller_fraction: Numbers,
    alt_reads: Numbers,
    genotype: Numbers,
}

/// Texts that repeat from row to row, each kept once.
#[derive(Debug, Default)]
struct Words {
    all: Vec<String>,
    places: BTreeMap<String, usize>,
    last: usize,
}

impl Words {
    fn place(&mut self, word: &str) -> u64 {
        // Rows that follow each other mostly share a chromosome and a FILTER.
        if self.all.get(self.last).is_none_or(|last| last != word) {
            self.last = self.places.get(word).copied().unwrap_or_else(|| {
                self.all.push(word.to_owned());
                self.places.insert(word.to_owned(), self.all.len() - 1);
                self.all.len() - 1
            });
        }
        self.last as u64
    }

    /// Zero for none, else one more than the genotype's place.
    fn call<'a>(&mut self, allele: &impl AlleleValues<'a>) -> u64 {
        match allele.value(Column::Genotype) {
            Value::Text(word) => self.place(word) + 1,
            _ => 0,
        }
    }

    fn get(&self, place: u64) -> &str {
        let place = usize::try_from(place).ok();
        place
            .and_then(|place| self.all.get(place))
            .map_or("", String::as_str)
    }
}

/// Texts of a few of a block's alleles.
#[derive(Debug, Default)]
struct Texts {
    /// Which alleles have one, in order.
    alleles: Vec<u32>,
    /// Where the text of each ends.
    ends: Vec<u32>,
    text: String,
}

impl Texts {
    fn push(&mut self, allele: usize, parts: &[&str]) {
        for part in parts {
            self.text.push_str(part);
        }
        self.alleles.push(u32::try_from(allele).unwrap_or(u32::MAX));
        self.ends
            .push(u32::try_from(self.text.len()).unwrap_or(u32::MAX));
    }

    fn get(&self, allele: usize) -> &str {
        let find = || {
            let place = self
                .alleles
                .binary_search(&u32::try_from(allele).ok()?)
                .ok()?;
            let start = match place.checked_sub(1) {
                Some(before) => *self.ends.get(before)?,
                None => 0,
            };
            self.text
                .get(start as usize..*self.ends.get(place)? as usize)
        };
        find().unwrap_or_default()
    }

    fn pack(&mut self) {
        self.alleles.shrink_to_fit();
        self.ends.shrink_to_fit();
        self.text.shrink_to_fit();
    }
}

/// Alleles that follow each other in the file. A row is never split over two blocks.
#[derive(Debug, Default)]
struct Block {
    len: usize,
    phase: Vec<super::super::Calls>,
    somatic: Vec<Option<bool>>,
    /// How many rows of the file come before this block.
    rows_before: usize,
    /// How many of its rows start before each 32nd allele, so that finding an allele's row takes
    /// the same time everywhere in the block.
    rows_until: Vec<u32>,
    chrom: Numbers,
    filters: Numbers,
    /// From the lowest bit: whether a row starts, whether the sample carries the allele, and the
    /// genotype encoded by Words::call.
    state: Numbers,
    position: Numbers,
    depth: Numbers,
    genotype_quality: Numbers,
    quality: Numbers,
    fraction: Numbers,
    caller_fraction: Numbers,
    alt_reads: Numbers,
    /// One for each of the others, in their order.
    others: Vec<Readings>,
    /// REF and ALT when both are one base, else [`TEXT`].
    bases: Numbers,
    /// Zero for none, the number of a name such as rs6025, or [`OTHER_ID`].
    ids: Numbers,
    /// REF, a tab and ALT.
    alleles: Texts,
    other_ids: Texts,
}

impl Block {
    fn numbers(&mut self) -> impl Iterator<Item = &mut Numbers> {
        let others = self.others.iter_mut().flat_map(|readings| {
            [
                &mut readings.depth,
                &mut readings.genotype_quality,
                &mut readings.fraction,
                &mut readings.caller_fraction,
                &mut readings.alt_reads,
                &mut readings.genotype,
            ]
        });
        let own = [
            &mut self.chrom,
            &mut self.filters,
            &mut self.state,
            &mut self.position,
            &mut self.depth,
            &mut self.genotype_quality,
            &mut self.quality,
            &mut self.fraction,
            &mut self.caller_fraction,
            &mut self.alt_reads,
            &mut self.bases,
            &mut self.ids,
        ];
        own.into_iter().chain(others)
    }

    fn pack(&mut self) {
        for numbers in self.numbers() {
            numbers.pack();
        }
        self.alleles.pack();
        self.other_ids.pack();
        self.rows_until.shrink_to_fit();
    }

    fn starts_row(&self, index: usize) -> bool {
        self.state.get(index) & 1 == 1
    }
}

/// Every allele of the file, in its order.
#[derive(Debug)]
pub(super) struct Columns {
    keep: Keep,
    blocks: Vec<Block>,
    /// How many alleles fill a block.
    full: usize,
    rows: usize,
    chroms: Words,
    filters: Words,
    genotypes: Words,
}

/// The alleles of one row: a block, and where they are in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RowPlace {
    pub(super) block: usize,
    pub(super) alleles: Range<usize>,
    /// Its place among the rows that could be read, counting from 0.
    pub(super) row: usize,
}

impl Default for Columns {
    fn default() -> Self {
        Self::in_blocks_of(BLOCK)
    }
}

impl Columns {
    pub(super) fn in_blocks_of(alleles: usize) -> Self {
        Self {
            keep: Keep::default(),
            blocks: Vec::new(),
            full: alleles,
            rows: 0,
            chroms: Words::default(),
            filters: Words::default(),
            genotypes: Words::default(),
        }
    }

    pub(super) fn rows(&self) -> usize {
        self.rows
    }

    #[cfg(test)]
    pub(super) fn blocks(&self) -> usize {
        self.blocks.len()
    }

    /// The samples whose values are kept.
    pub(super) fn keeps(&self) -> &Keep {
        &self.keep
    }

    /// Say whose values to keep, before the first row.
    pub(super) fn keep(&mut self, keep: Keep) {
        self.keep = keep;
    }

    /// Keep a row.
    pub(super) fn push(&mut self, row: &Row<'_>) {
        self.start_block();
        self.add(row);
    }

    fn start_block(&mut self) {
        if self
            .blocks
            .last()
            .is_none_or(|block| block.len >= self.full)
        {
            if let Some(full) = self.blocks.last_mut() {
                full.pack();
            }
            let others = self.keep.others.iter().map(|_| Readings::default());
            self.blocks.push(Block {
                rows_before: self.rows,
                others: others.collect(),
                ..Block::default()
            });
        }
    }

    fn add(&mut self, row: &Row<'_>) {
        let rows_here = self
            .blocks
            .last()
            .map_or(0, |block| self.rows - block.rows_before);
        self.rows += 1;
        let (chrom, filters) = (
            self.chroms.place(row.chrom),
            self.filters.place(row.filters),
        );
        let Some(block) = self.blocks.last_mut() else {
            return;
        };
        for (sample, readings) in self.keep.others.iter().zip(&mut block.others) {
            for allele in row.with_sample(Some(*sample)) {
                let number = |column| bits(&allele.value(column));
                readings.depth.push(number(Column::Depth));
                let quality = number(Column::GenotypeQuality);
                readings.genotype_quality.push(quality);
                readings.fraction.push(number(Column::AlleleFraction));
                let stated = number(Column::CallerFraction);
                readings.caller_fraction.push(stated);
                readings.alt_reads.push(number(Column::AltReads));
                readings.genotype.push(self.genotypes.call(&allele));
            }
        }
        let own = row.with_sample(self.keep.own);
        for (place, (allele, alt)) in own.zip(row.alleles()).enumerate() {
            let number = |column| bits(&allele.value(column));
            if let Some(caller) = self.keep.caller {
                block.somatic.push(caller.somatic(row, place + 1));
            }
            if let Some(people) = self.keep.phase {
                block
                    .phase
                    .push(super::super::Calls::read(row, place + 1, people));
            }
            let genotype = self.genotypes.call(&allele);
            let carried = match allele.is_carried() {
                Answer::No => 0,
                Answer::Yes => 1,
                Answer::Unknown => 2,
            };
            if block.len.is_multiple_of(COUNTED) {
                let started = rows_here + usize::from(place > 0);
                let started = u32::try_from(started).unwrap_or(u32::MAX);
                block.rows_until.push(started);
            }
            block
                .state
                .push(genotype << 3 | carried << 1 | u64::from(place == 0));
            block.chrom.push(chrom);
            block.filters.push(filters);
            block.position.push(row.pos);
            block.depth.push(number(Column::Depth));
            block.genotype_quality.push(number(Column::GenotypeQuality));
            block.quality.push(number(Column::Quality));
            block.fraction.push(number(Column::AlleleFraction));
            block.caller_fraction.push(number(Column::CallerFraction));
            block.alt_reads.push(number(Column::AltReads));
            let bases = pair(row.ref_allele, alt).unwrap_or_else(|| {
                block.alleles.push(block.len, &[row.ref_allele, "\t", alt]);
                TEXT
            });
            block.bases.push(bases);
            let id = rs_number(row.id).unwrap_or_else(|| {
                block.other_ids.push(block.len, &[row.id]);
                OTHER_ID
            });
            block.ids.push(id);
            block.len += 1;
        }
    }

    /// The row that starts at this allele of this block, or the first of the next block.
    pub(super) fn row_from(&self, block: usize, start: usize, row: usize) -> Option<RowPlace> {
        let mut place = (block, start);
        if self.blocks.get(block)?.len <= start {
            place = (block + 1, 0);
        }
        let (block, start) = place;
        let found = self.blocks.get(block).filter(|found| found.len > start)?;
        let next = (start + 1..found.len).find(|index| found.starts_row(*index));
        Some(RowPlace {
            block,
            alleles: start..next.unwrap_or(found.len),
            row,
        })
    }

    /// The row in this place among those that could be read, counting from 0.
    pub(super) fn row_at(&self, row: usize) -> Option<RowPlace> {
        let after = self
            .blocks
            .partition_point(|block| block.rows_before <= row);
        let block = after.checked_sub(1)?;
        let found = self.blocks.get(block)?;
        let row_here = row - found.rows_before;
        let after = found
            .rows_until
            .partition_point(|rows| *rows as usize <= row_here);
        let part = after.checked_sub(1)?;
        let before = *found.rows_until.get(part)? as usize;
        let mut starts = (part * COUNTED..found.len).filter(|at| found.starts_row(*at));
        self.row_from(block, starts.nth(row_here - before)?, row)
    }

    /// The row that this allele belongs to.
    pub(super) fn row_of(&self, block: usize, index: usize) -> Option<RowPlace> {
        let found = self.blocks.get(block).filter(|found| found.len > index)?;
        let start = (0..=index).rev().find(|at| found.starts_row(*at))?;
        let counted = start / COUNTED;
        let before = *found.rows_until.get(counted)? as usize;
        let since = (counted * COUNTED..start).filter(|at| found.starts_row(*at));
        self.row_from(block, start, found.rows_before + before + since.count())
    }

    pub(super) fn allele(&self, block: usize, index: usize) -> Option<Kept<'_>> {
        let found = self.blocks.get(block).filter(|found| found.len > index)?;
        let (ref_allele, alt) = match usize::try_from(found.bases.get(index)) {
            Ok(pair) if pair < BASES.len() * BASES.len() => (
                BASES.get(pair / BASES.len()).copied().unwrap_or_default(),
                BASES.get(pair % BASES.len()).copied().unwrap_or_default(),
            ),
            _ => found
                .alleles
                .get(index)
                .split_once('\t')
                .unwrap_or_default(),
        };
        Some(Kept {
            columns: self,
            block: found,
            index,
            #[expect(
                clippy::disallowed_types,
                reason = "Formats an rs ID lazily when a caller asks for it through &self"
            )]
            rs_name: OnceCell::new(),
            ref_allele,
            alt,
        })
    }
}

/// One allele from the kept columns.
#[derive(Debug)]
pub(super) struct Kept<'a> {
    columns: &'a Columns,
    block: &'a Block,
    index: usize,
    /// Written only when somebody asks for the ID.
    #[expect(
        clippy::disallowed_types,
        reason = "Formats an rs ID lazily when a caller asks for it through &self"
    )]
    rs_name: OnceCell<String>,
    ref_allele: &'a str,
    pub(super) alt: &'a str,
}

impl Kept<'_> {
    pub(super) fn calls(&self) -> super::super::Calls {
        self.block
            .phase
            .get(self.index)
            .copied()
            .unwrap_or_default()
    }

    /// The row as if this were its only allele, with what the columns hold.
    pub(super) fn row(&self) -> Row<'_> {
        Row {
            number: 0,
            chrom: self.columns.chroms.get(self.block.chrom.get(self.index)),
            pos: self.block.position.get(self.index),
            id: match self.block.ids.get(self.index) {
                0 => ".",
                OTHER_ID => self.block.other_ids.get(self.index),
                number => self.rs_name.get_or_init(|| format!("rs{number}")),
            },
            ref_allele: self.ref_allele,
            alts: self.alt,
            quality: "",
            filters: self.columns.filters.get(self.block.filters.get(self.index)),
            info: "",
            prefix: "",
            tail: None,
        }
    }
}

impl<'a> Kept<'a> {
    fn genotype(&self, call: u64) -> Value<'a> {
        match call.checked_sub(1) {
            None => Value::Missing,
            Some(word) => Value::Text(self.columns.genotypes.get(word)),
        }
    }

    fn number(&self, numbers: &Numbers) -> Value<'a> {
        match numbers.get(self.index) {
            MISSING => Value::Missing,
            bits => Value::Number(f64::from_bits(bits)),
        }
    }

    /// The value of one of the others.
    fn of(&self, sample: usize, reading: Reading) -> Value<'a> {
        let mut others = self.columns.keep.others.iter();
        let place = others.position(|other| *other == sample);
        let Some(readings) = place.and_then(|place| self.block.others.get(place)) else {
            // The file is read again before a question about somebody else is answered.
            return Value::Unknown;
        };
        match reading {
            Reading::Depth => self.number(&readings.depth),
            Reading::GenotypeQuality => self.number(&readings.genotype_quality),
            Reading::AlleleFraction => self.number(&readings.fraction),
            Reading::CallerFraction => self.number(&readings.caller_fraction),
            Reading::AltReads => self.number(&readings.alt_reads),
            Reading::Genotype => self.genotype(readings.genotype.get(self.index)),
        }
    }
}

impl<'a> AlleleValues<'a> for &'a Kept<'_> {
    fn value(&self, column: Column) -> Value<'a> {
        let number = |numbers: &Numbers| self.number(numbers);
        match column {
            Column::Depth => number(&self.block.depth),
            Column::GenotypeQuality => number(&self.block.genotype_quality),
            Column::Quality => number(&self.block.quality),
            Column::AlleleFraction => number(&self.block.fraction),
            Column::CallerFraction => number(&self.block.caller_fraction),
            Column::Somatic(_) | Column::CallerSomatic => self
                .block
                .somatic
                .get(self.index)
                .copied()
                .flatten()
                .map_or(Value::Missing, Value::Flag),
            Column::AltReads => number(&self.block.alt_reads),
            Column::Genotype => self.genotype(self.block.state.get(self.index) >> 3),
            Column::At(_, sample, reading) if self.columns.keep.own == Some(sample) => {
                self.value(reading.column())
            }
            Column::At(_, sample, reading) => self.of(sample, reading),
            Column::Trio(word, trio) => trio.value(word, self),
            _ => {
                let row = self.row();
                let mut alleles = row.with_sample(None);
                alleles
                    .next()
                    .map_or(Value::Missing, |allele| allele.value(column))
            }
        }
    }

    fn is_alternate(&self) -> bool {
        self.alt != "."
    }

    fn is_carried(&self) -> Answer {
        match self.block.state.get(self.index) >> 1 & 3 {
            0 => Answer::No,
            1 => Answer::Yes,
            _ => Answer::Unknown,
        }
    }
}

/// How a value is kept if it is a number, or else [`MISSING`].
fn bits(value: &Value<'_>) -> u64 {
    match value {
        Value::Number(value) => value.to_bits(),
        _ => MISSING,
    }
}

/// The number for these two alleles, if each is one of the usual bases or a dot.
fn pair(ref_allele: &str, alt: &str) -> Option<u64> {
    let place = |allele| BASES.iter().position(|base| *base == allele);
    Some((place(ref_allele)? * BASES.len() + place(alt)?) as u64)
}

/// The number that gives this ID back: zero for a dot, else that of a name such as rs6025.
fn rs_number(id: &str) -> Option<u64> {
    if id == "." {
        return Some(0);
    }
    let digits = id.strip_prefix("rs")?;
    let number = digits.parse::<u32>().ok().map(u64::from)?;
    // A sign or a zero in front would be lost.
    (digits.starts_with(|c: char| matches!(c, '1'..='9')) && number != OTHER_ID).then_some(number)
}
