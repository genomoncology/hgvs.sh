//! Which of the genes and transcripts that a filter names turn up in the replies.

use super::super::{AnnotationResult, filter::Filter};
use super::Column;
use super::reply::no_overlap;

/// The genes and transcripts that a filter names and that no reply has held yet.
///
/// A name that stays here may be misspelled, or belong to a gene without a variant among those
/// looked up. Nothing in a reply can tell the two apart.
#[derive(Clone, Debug, Default)]
pub struct Sought {
    genes: Option<Vec<String>>,
    transcripts: Option<Vec<String>>,
    has_seen: bool,
}

impl Sought {
    /// The names in this filter.
    pub fn new(filter: &Filter<Column>) -> Self {
        let names = |column| {
            let is_named = |named| named == column;
            let texts = filter.texts(&is_named).into_iter().map(str::to_owned);
            filter.names(&is_named).then(|| texts.collect())
        };
        Self {
            genes: names(Column::Gene),
            transcripts: names(Column::Transcript),
            has_seen: false,
        }
    }

    /// Cross off what this reply holds.
    pub fn see(&mut self, reply: &AnnotationResult) {
        self.has_seen = true;
        let rows = reply.names.iter().flatten().filter(|row| !no_overlap(row));
        for row in rows {
            let accession = row.transcript.split('.').next().unwrap_or_default();
            cross_off(&mut self.genes, &row.gene);
            cross_off(&mut self.transcripts, &row.transcript);
            cross_off(&mut self.transcripts, accession);
        }
        for gene in reply.genes_without_canonical.iter().flatten() {
            cross_off(&mut self.genes, gene);
        }
    }

    /// The genes that no reply held, as the filter spells them. None if the filter names no gene,
    /// or if there was no reply at all.
    pub fn genes(&self) -> Option<&[String]> {
        self.genes.as_deref().filter(|_| self.has_seen)
    }

    /// The same for transcripts.
    pub fn transcripts(&self) -> Option<&[String]> {
        self.transcripts.as_deref().filter(|_| self.has_seen)
    }
}

fn cross_off(names: &mut Option<Vec<String>>, found: &str) {
    if let Some(names) = names {
        names.retain(|name| !name.eq_ignore_ascii_case(found));
    }
}
