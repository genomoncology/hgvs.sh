//! What a cell holds, found once and kept, because finding the columns asks it many times.

use super::{
    columns::{first_word, is_heading},
    cut::{
        Found, accessions, cell_star_allele, cell_star_name, changes, is_date, is_star_form,
        is_star_pair, is_symbol, lone_number, proteins,
    },
    genes::is_gene,
    hidden::{is_seen, readings},
    is_nothing,
};

/// One thing that a cell can hold.
#[derive(Clone, Copy, Debug)]
#[repr(u32)]
pub(super) enum Fact {
    /// A DNA change.
    Change = 1,
    /// One on a transcript.
    Dna = 1 << 1,
    /// One on a chromosome.
    Place = 1 << 2,
    /// A protein change with its `p.` or in three letters.
    Protein = 1 << 4,
    /// An address without its build could be an identifier.
    Unlabelled = 1 << 3,
    /// The same, also with a hidden sign that nobody can read.
    MarkedProtein = 1 << 5,
    /// The same, also as short as `G12D`.
    BareProtein = 1 << 6,
    /// A word that can be a gene, also one that a spreadsheet made a date of.
    Symbol = 1 << 7,
    /// The official name of a gene.
    Gene = 1 << 8,
    /// The accession of a transcript or of a protein.
    Transcript = 1 << 9,
    /// Nothing, in one of the ways to say so.
    Nothing = 1 << 10,
    /// A heading that we know, such as `Gene`.
    Heading = 1 << 11,
    /// One rs number occupying the whole cell.
    Rs = 1 << 12,
    /// A complete name only in a column headed for changes.
    Whole = 1 << 13,
    /// A full star name such as `CYP2C9*3` or `CYP2C9 *3`.
    Star = 1 << 14,
    /// A bare star allele such as `*3` or `*2A`, valid only beside a gene column.
    BareStar = 1 << 15,
    /// A genotype pair of star alleles such as `*1/*3` or `CYP2C9*1/*3`.
    StarPair = 1 << 16,
    /// A change on a chromosome that was written without its `g.`.
    ShortPlace = 1 << 17,
    /// A pair of star names, or star names in a form that we don't read, such as `*2xN`.
    StarForm = 1 << 18,
}

/// All that a cell holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Facts {
    facts: u32,
    /// How many DNA changes it holds, up to 255.
    changes: u8,
}

impl Facts {
    pub(super) fn of(cell: &str, short: bool) -> Self {
        let mut found = changes(cell);
        let mut facts = Self::default();
        let is_short = |one: &Found| one.rewritten && one.change.starts_with('g');
        facts.set(Fact::ShortPlace, found.iter().any(is_short));
        found.retain(|one| short || !one.rewritten);
        facts.changes = u8::try_from(found.len()).unwrap_or(u8::MAX);
        let starts = |signs: &[char]| {
            found
                .iter()
                .any(|one| one.address.is_none() && one.change.starts_with(signs))
        };
        facts.set(Fact::StarPair, is_star_pair(cell));
        facts.set(
            Fact::Star,
            found.is_empty() && cell_star_name(cell).is_some(),
        );
        facts.set(
            Fact::BareStar,
            found.is_empty() && cell_star_allele(cell).is_some(),
        );
        let is_form = cell.contains('*') && !facts.has(Fact::BareStar) && is_star_form(cell);
        facts.set(Fact::StarForm, is_form || facts.has(Fact::StarPair));
        facts.set(
            Fact::Whole,
            found.is_empty() && super::cut::whole_name(cell),
        );
        facts.set(Fact::Rs, lone_number(cell).is_some());
        facts.set(Fact::Change, !found.is_empty());
        facts.set(
            Fact::Unlabelled,
            found
                .iter()
                .any(|one| one.address.is_some_and(|a| a.build.is_none())),
        );
        facts.set(Fact::Dna, starts(&['c', 'n']));
        facts.set(
            Fact::Place,
            starts(&['g']) || found.iter().any(|one| one.address.is_some()),
        );
        let has_protein = |cell: &str, bare: bool| !proteins(cell, bare).is_empty();
        let has_own = has_protein(cell, false);
        facts.set(Fact::Protein, has_own);
        // Without a hidden sign, both ways to read a cell are the cell.
        let ways = readings(cell);
        let is_plain = cell.chars().all(is_seen);
        let any = |bare: bool| ways.iter().any(|cell| has_protein(cell, bare));
        facts.set(
            Fact::MarkedProtein,
            if is_plain { has_own } else { any(false) },
        );
        let has_bare = if is_plain {
            has_protein(cell, true)
        } else {
            any(true)
        };
        facts.set(Fact::BareProtein, has_bare);
        let is_one = |cell: &String| {
            is_symbol(first_word(cell)) || is_gene(cell.trim()) || is_date(cell.trim())
        };
        facts.set(Fact::Symbol, ways.iter().any(is_one));
        let is_known = |cell: &String| is_symbol(first_word(cell)) && is_gene(first_word(cell));
        facts.set(Fact::Gene, ways.iter().any(is_known));
        let is_transcript = |name: &String| {
            !name.starts_with(['c', 'L']) && !name.starts_with("NC_") && !name.starts_with("NG_")
        };
        facts.set(Fact::Transcript, accessions(cell).iter().any(is_transcript));
        facts.set(Fact::Nothing, is_nothing(cell));
        facts.set(Fact::Heading, is_heading(cell));
        facts
    }

    fn set(&mut self, fact: Fact, holds: bool) {
        if holds {
            self.facts |= fact as u32;
        }
    }

    pub(super) fn has(self, fact: Fact) -> bool {
        self.facts & fact as u32 != 0
    }

    /// The most DNA changes that it can hold.
    pub(super) fn most_changes(self) -> usize {
        match self.changes {
            u8::MAX => usize::MAX,
            count => usize::from(count),
        }
    }
}
