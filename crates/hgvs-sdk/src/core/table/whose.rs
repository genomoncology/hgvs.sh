//! Which gene a row is about, if its own cells don't say so.
//!
//! An empty gene means the one above it, if the table names each gene once. A gene that a person
//! gives for the whole table counts where a row names none. Another gene in such a row, or in a
//! heading above it, puts it in doubt.

use super::{
    columns::{Columns, gene_of, genes_in_column, holds_change},
    cut::{has_other_meaning, is_symbol, shown},
    facts::Fact,
    genes::{genes_called, is_gene, is_or_was_official},
    hidden::{is_hidden, plain},
    note::{Note, Reason},
    questions::Asked,
    sheet::Sheet,
};
use std::collections::BTreeSet;

const SAME: &str = "so see whether this row is about the same gene.";

/// The cells with the gene and the transcript of a row, and whether they are from above it.
#[derive(Clone, Copy, Default)]
pub(super) struct Names<'a> {
    pub(super) gene: &'a str,
    pub(super) transcript: &'a str,
    /// Where they stand, and what else is known without their texts.
    pub(super) of: Kept,
}

/// The same without the texts, to go on from in a later step.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Kept {
    /// The rows that the gene and the transcript stand in.
    gene: usize,
    transcript: usize,
    pub(super) gene_above: bool,
    pub(super) transcript_above: bool,
    /// Whether one of the two cells has raised or lowered text.
    pub(super) is_raised: bool,
    /// The last row above without a change that names a gene, until a row has a gene of its own.
    heading: Option<usize>,
}

/// Where the names of a row can come from.
pub(super) struct Whose<'a> {
    pub(super) sheet: &'a Sheet,
    pub(super) columns: Columns,
    pub(super) habits: &'a Habits,
}

/// How a table writes its genes and samples, found in all of its rows.
#[derive(Clone, Debug, Default)]
pub(super) struct Habits {
    /// The words before a change that number something, such as samples, with a gene among them. If
    /// a table holds `C1` to `C9`, some of them are genes by chance, and none is meant as one.
    series: BTreeSet<String>,
    pub(super) ends: BTreeSet<usize>,
    pub(super) origin: Option<u8>,
    /// Whether the table names each gene once, so that an empty cell means the one above.
    pub(super) fills_gene: bool,
    /// The same for the transcript.
    pub(super) fills_transcript: bool,
    /// The columns beside the one of the genes that say so as plainly as it does.
    pub(super) other_genes: Vec<usize>,
}

impl Habits {
    /// Note a word before a change that ends in a number, unless it is the name of a gene.
    pub(super) fn learn(&mut self, word: &str) {
        if let Some(stem) = stem(word).filter(|_| !is_gene(word)) {
            self.series.insert(stem.to_owned());
        }
    }
}

/// The letters of a word that ends in a number, such as `C` in `C3`.
fn stem(word: &str) -> Option<&str> {
    let stem = word.trim_end_matches(|sign: char| sign.is_ascii_digit());
    (stem.len() < word.len()).then_some(stem)
}

/// The official names of genes in a cell, also for their other names if it's in their column.
pub(super) fn known_genes(cell: &str, in_column: bool) -> Vec<String> {
    let read = if in_column { genes_in_column } else { gene_of };
    let mut genes = read(cell).unwrap_or_default();
    genes.retain(|gene| is_gene(gene));
    genes
}

impl<'a> Whose<'a> {
    fn cell(&self, row: usize, column: Option<usize>) -> &'a str {
        column.map_or("", |column| self.sheet.cell(row, column))
    }

    /// The names of the last row of an earlier step.
    pub(super) fn again(&self, of: Kept) -> Names<'a> {
        Names {
            gene: self.cell(of.gene, self.columns.gene),
            transcript: self.cell(of.transcript, self.columns.transcript),
            of,
        }
    }

    fn has_variant(&self, row: usize) -> bool {
        holds_change(self.sheet, row)
            || self
                .columns
                .dna
                .is_some_and(|at| self.sheet.has(row, at, Fact::BareStar))
    }

    /// The names of a row, from the one above where its own cells are empty.
    pub(super) fn names(&self, row: usize, above: Names<'a>) -> Names<'a> {
        let has = |column| !self.cell(row, column).is_empty();
        let has_gene = has(self.columns.gene);
        let gene_above = !has_gene && self.habits.fills_gene && !above.gene.is_empty();
        let transcript_above = !has_gene
            && !has(self.columns.transcript)
            && self.habits.fills_transcript
            && !above.transcript.is_empty();
        let is_raised =
            |column: Option<usize>| column.is_some_and(|column| self.sheet.is_raised(row, column));
        self.again(Kept {
            gene: if gene_above { above.of.gene } else { row },
            transcript: if transcript_above {
                above.of.transcript
            } else {
                row
            },
            gene_above,
            transcript_above,
            is_raised: is_raised(self.columns.gene)
                || is_raised(self.columns.transcript)
                || (gene_above || transcript_above) && above.of.is_raised,
            heading: if self.has_variant(row) {
                above.of.heading.filter(|_| !has_gene)
            } else {
                let is_heading = !self.genes_in(row).is_empty();
                is_heading.then_some(row).or(above.of.heading)
            },
        })
    }

    /// Whether nothing above a row counts for it or for the rows below it.
    pub(super) fn begins(&self, row: usize) -> bool {
        !self.cell(row, self.columns.gene).is_empty() && self.has_variant(row)
    }

    /// Every gene that a row names by its official name.
    fn genes_in(&self, row: usize) -> Vec<String> {
        let cells = self.sheet.row(row).iter().enumerate();
        let genes = cells.flat_map(|(at, cell)| {
            let is_gene_column = self.columns.gene == Some(at);
            let genes = known_genes(cell, is_gene_column).into_iter();
            genes.filter(move |gene| is_gene_column || !has_other_meaning(gene))
        });
        genes.collect()
    }

    /// The genes that a row without one of its own, a heading and the gene cell above it name.
    pub(super) fn named(&self, row: usize, names: Names<'_>) -> Vec<(String, String)> {
        let at = |place: String| move |gene: String| (place.clone(), gene);
        let own = self.genes_in(row).into_iter().map(at("The row".into()));
        let above = known_genes(names.gene, true).into_iter();
        let above = above.filter(|_| names.of.gene_above);
        let above = above.map(at("The gene cell above".into()));
        let heading = names.of.heading.filter(|heading| *heading != row);
        let heading = heading.into_iter().flat_map(|heading| {
            let genes = self.genes_in(heading).into_iter();
            genes.map(at(format!("Row {}", heading + 1)))
        });
        own.chain(above).chain(heading).collect()
    }

    /// The official symbols in other columns that say only gene, if they aren't the row's own gene's.
    pub(super) fn rivals(&self, row: usize, asked: &Asked) -> Vec<(String, String)> {
        let own = genes_called(asked.gene.as_deref().unwrap_or_default(), false);
        let rival = |at: &usize| {
            let cell = plain(self.sheet.cell(row, *at)).trim().to_owned();
            let genes = genes_called(&cell, false);
            let is_own = genes.is_empty() || genes.iter().any(|gene| own.contains(gene));
            let head = shown(self.cell(self.columns.header, Some(*at)));
            let place = format!("Column {} ('{head}')", at + 1);
            (!is_own && is_or_was_official(&cell)).then_some((place, cell))
        };
        self.habits.other_genes.iter().filter_map(rival).collect()
    }

    /// What stands before a change, if a gene has this name and no sample does.
    pub(super) fn gene_before<'w>(&self, before: Option<&'w str>) -> Option<&'w str> {
        let is_sample =
            |word: &str| stem(word).is_some_and(|stem| self.habits.series.contains(stem));
        before.filter(|word| is_gene(word) && is_symbol(word) && !is_sample(word))
    }

    /// The names of a row for one of its changes. If a gene stands before the change, nothing of
    /// another gene is taken from a row above.
    pub(super) fn names_of<'n>(&self, before: Option<&str>, mut names: Names<'n>) -> Names<'n> {
        let is_same = |gene: &str| known_genes(names.gene, true) == [gene];
        if before.is_none_or(is_same) {
            return names;
        }
        if std::mem::take(&mut names.of.gene_above) {
            names.gene = "";
        }
        if std::mem::take(&mut names.of.transcript_above) {
            names.transcript = "";
        }
        names
    }

    /// Why what was taken from a row above may not be about this row. A transcript belongs to one
    /// gene, so it counts only if the row is known to be about that gene. `before` is the word
    /// before the change.
    pub(super) fn doubt(
        &self,
        before: Option<&str>,
        names: Names<'_>,
        is_transcript: bool,
    ) -> Option<Note> {
        if let Some(column) = self.columns.other_gene {
            let text = format!(
                "Column {} ('{}') seems to hold genes and wasn't read, {SAME}",
                column + 1,
                shown(self.cell(self.columns.header, Some(column)))
            );
            return Some(Note::doubt(Reason::GeneColumn, text));
        }
        let word = before.filter(|word| {
            let is_name = is_symbol(word) || word.contains(is_hidden);
            is_name && self.gene_before(before).is_none()
        });
        let text = if let Some(word) = word {
            format!(
                "'{}' stands before the change and can be another gene, {SAME}",
                shown(word)
            )
        } else if is_transcript && known_genes(names.gene, true).is_empty() {
            format!("The row names no gene that we know, {SAME}")
        } else {
            return None;
        };
        Some(Note::doubt(Reason::OtherGene, text))
    }
}
