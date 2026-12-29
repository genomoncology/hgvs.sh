//! The lines of a table of results.

use super::super::filter::{Answer, Filter};
use super::super::{AnnotationResult, ClinVar, GnomadStatus, cells, wants_path};
use super::select::reads_transcripts;
use super::table::WARNINGS;
use super::{
    COLUMNS, Column, NOTE_COLUMN, Outcome, Row, SortOrder, Source, TableColumn, TableColumns,
    field_text, frequency::cannot_say,
};
use std::borrow::Cow;

/// The columns that a table starts with.
const PLACE: [&str; 6] = ["row", "chrom", "pos", "id", "ref", "alt"];

#[derive(Clone, Debug)]
enum Cell {
    /// The cell in this place of the line that a table has when nobody chooses its columns.
    Usual(usize),
    /// The value of a field that such a line doesn't have.
    Field(Column),
    Warnings,
    /// A person's own note.
    Note,
}

/// The header and the lines of a table.
#[derive(Clone, Debug)]
pub struct Table {
    /// The parts of each reply to show. None if nothing is looked up.
    fields: Option<Vec<String>>,
    header: Vec<String>,
    cells: Vec<Cell>,
    sources: Vec<Source>,
    pub(crate) numeric: Vec<bool>,
    sample: Option<usize>,
    is_filtered: bool,
    marks_lines: bool,
    is_usual: bool,
    /// The columns that somebody chose.
    chosen: Vec<&'static str>,
}

/// The columns that say what came of a lookup.
const STATUS: [&str; 3] = ["status", "error_code", "error_message"];
/// What a frequency says where gnomAD can't.
const NOT_COVERED: &str = "not covered";
/// The same where it read hardly anyone in the groups that it compares.
const FEW: &str = "too few read";
/// gnomAD's answer in a word.
const GNOMAD_STATUS: [&str; 2] = ["gnomad", "gnomad.status"];
/// The columns that say why a change has no name on a transcript.
const NAME_ERROR: [&str; 2] = ["name.error_code", "name.error_message"];
/// The columns that say which genes have no default transcript, so that none is shown.
const NO_DEFAULT: [&str; 2] = ["genes_without_canonical", "names_available"];

impl Table {
    /// The `chosen` columns, or else the usual ones and each field of the file that the filter or
    /// the sort names. `fields` are the parts of each reply to show, or none if nothing is looked
    /// up. `sample` is the place of the sample to read.
    pub fn new(
        fields: Option<&[String]>,
        chosen: Option<&TableColumns>,
        filter: Option<&Filter<Column>>,
        order: Option<&SortOrder>,
        sample: Option<usize>,
    ) -> Self {
        let mut usual = PLACE.to_vec();
        usual.extend(filter.map(|_| "matched"));
        usual.extend(fields.into_iter().flat_map(AnnotationResult::table_header));
        let place = |column: TableColumn| usual.iter().position(|name| *name == column.header());
        let mut table = Self {
            fields: fields.map(<[_]>::to_vec),
            header: Vec::new(),
            cells: Vec::new(),
            sources: Vec::new(),
            numeric: Vec::new(),
            sample,
            is_filtered: filter.is_some(),
            is_usual: chosen.is_none(),
            chosen: Vec::new(),
            marks_lines: fields.is_some_and(|fields| wants_path(fields, "names"))
                && filter.is_some_and(reads_transcripts),
        };
        if let Some(chosen) = chosen {
            table.chosen = chosen.iter().map(|(_, column)| column.name()).collect();
            for (typed, column) in chosen.iter() {
                let cell = match (place(column), column) {
                    (Some(place), _) => Cell::Usual(place),
                    (None, TableColumn::Field(field)) => Cell::Field(field.id),
                    (None, TableColumn::Of(_, id)) => Cell::Field(id),
                    (None, TableColumn::Only(only)) if only.name == NOTE_COLUMN => Cell::Note,
                    (None, TableColumn::Only(only)) if only.name == WARNINGS => Cell::Warnings,
                    // The checks before this leave none.
                    (None, TableColumn::Only(_)) => continue,
                };
                table.add(typed, cell, Some(column));
            }
            return table;
        }
        let found_in = |filter: Option<&Filter<Column>>, column: Column| {
            let named = filter.into_iter().flat_map(Filter::fields);
            named.into_iter().find(|id| id.is_of(column))
        };
        let is_ordered = |column: Column| {
            order.is_some_and(|order| order.names(&|named: Column| named == column))
        };
        for (index, name) in usual.iter().enumerate() {
            let column = TableColumn::all().find(|column| column.header() == *name);
            table.add(name, Cell::Usual(index), column);
        }
        for field in COLUMNS {
            let column = TableColumn::Field(field);
            let id = found_in(filter, field.id).or(is_ordered(field.id).then_some(field.id));
            if let Some(id) = id
                && column.source() == Source::File
                && place(column).is_none()
            {
                table.add(field.name, Cell::Field(id), Some(column));
            }
            for owner in field.owners {
                if let Some(id) = found_in(filter, owner.id) {
                    let name = format!("{}.{}", owner.name, field.name);
                    table.add(&name, Cell::Field(id), Some(column));
                }
            }
        }
        if fields.is_some() {
            table.add(WARNINGS, Cell::Warnings, None);
        }
        table
    }

    /// Have a column with a person's own notes, unless it is there.
    pub fn show_notes(&mut self) {
        if !self.has_notes() {
            self.add(NOTE_COLUMN, Cell::Note, None);
        }
    }

    /// Whether nobody chose the columns, so that whoever reads it expects everything.
    pub fn is_usual(&self) -> bool {
        self.is_usual
    }

    /// Whether a column has a person's own notes.
    pub fn has_notes(&self) -> bool {
        self.cells.iter().any(|cell| matches!(cell, Cell::Note))
    }

    fn add(&mut self, name: &str, cell: Cell, column: Option<TableColumn>) {
        let source = match cell {
            Cell::Note => Source::File,
            _ => column.map_or(Source::AnyReply, TableColumn::source),
        };
        // An imported note can arrive after the table's columns have been chosen.
        let before_warnings = matches!(cell, Cell::Note) && self.is_usual && self.fields.is_some();
        let at = self.header.len() - usize::from(before_warnings);
        self.numeric.insert(
            at,
            column.map_or_else(|| TableColumn::usual_number(name), TableColumn::numeric),
        );
        self.header.insert(at, name.to_owned());
        self.cells.insert(at, cell);
        self.sources.insert(at, source);
    }

    /// The names of the columns.
    pub fn header(&self) -> &[String] {
        &self.header
    }

    /// Where the values of each column come from.
    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    /// Whether the lines of one allele may have different answers from the filter: they show
    /// transcripts, and the filter reads something that belongs to one.
    pub fn marks_lines(&self) -> bool {
        self.marks_lines
    }

    /// Whether the lines may have different answers, and no column says so.
    pub fn hides_answers(&self) -> bool {
        let is_answer = |cell: &Cell| matches!(cell, Cell::Usual(place) if *place == PLACE.len());
        self.marks_lines && !self.cells.iter().any(is_answer)
    }

    /// The columns someone chose when warnings about their values would be left out.
    pub fn hides_warnings(&self) -> bool {
        !self.says(&[WARNINGS]) && self.sources.iter().any(|source| {
            matches!(source, Source::Reply(field) if field.starts_with("clinvar.") || field.starts_with("gnomad.") || matches!(*field, "names.gene" | "names.consequence"))
        })
    }

    /// The parts of a reply that the table shows.
    pub fn fields(&self) -> &[String] {
        self.fields.as_deref().unwrap_or_default()
    }

    /// The cells for the allele in this place, counting from 0: one line, or one for each
    /// transcript. `answer` is what the filter says about the allele, and `own` what it says about
    /// each line, if they may differ. The outcome is none while the lookup is still to come, and
    /// its cells are empty until then. `note` is the person's own note on the allele.
    pub fn lines(
        &self,
        row: &Row<'_>,
        place: usize,
        answer: Option<Answer>,
        own: &[Answer],
        outcome: Option<&Outcome>,
        note: &str,
    ) -> Vec<Vec<String>> {
        let alt = row.alleles().nth(place).unwrap_or(".");
        let start = [
            row.number.to_string(),
            cells::sanitize(row.chrom),
            row.pos.to_string(),
            cells::sanitize(row.id),
            cells::sanitize(row.ref_allele),
            cells::sanitize(alt),
        ];
        let answer = |line: usize| match own.get(line).copied().or(answer) {
            Some(Answer::Unknown) => "unknown",
            Some(Answer::No) => "no",
            _ => "yes",
        };
        let texts: Vec<_> = self
            .cells
            .iter()
            .map(|cell| match cell {
                Cell::Usual(_) => String::new(),
                Cell::Field(column) => {
                    let reply = outcome.and_then(Outcome::reply);
                    cells::sanitize(&field_text(*column, row, place, self.sample, reply))
                }
                Cell::Warnings => outcome
                    .and_then(Outcome::reply)
                    .map_or_else(String::new, |reply| {
                        cells::sanitize(&reply.allele_warnings())
                    }),
                Cell::Note => cells::sanitize(note),
            })
            .collect();
        let line = |(index, looked_up): (usize, &Vec<String>)| {
            let mut start = start.to_vec();
            start.extend(self.is_filtered.then(|| answer(index).to_owned()));
            let cells = self
                .cells
                .iter()
                .zip(&texts)
                .map(|(cell, text)| match cell {
                    Cell::Field(_) | Cell::Note | Cell::Warnings => text.clone(),
                    Cell::Usual(place) => {
                        let after = place.checked_sub(start.len());
                        let cell = match after {
                            Some(after) => looked_up.get(after),
                            None => start.get(*place),
                        };
                        cell.cloned().unwrap_or_default()
                    }
                });
            cells.collect()
        };
        let looked_up = self.lookup_cells(outcome);
        looked_up.iter().enumerate().map(line).collect()
    }

    /// The lines of an allele for a table that somebody saves. An empty cell there says why it has
    /// no answer, and a text from the file can't run as a formula. `lines` are all that the allele
    /// has, in their order, because each may show another transcript.
    pub fn to_save(&self, lines: Vec<Vec<String>>, outcome: Option<&Outcome>) -> Vec<Vec<String>> {
        let line = |(index, mut line): (usize, Vec<String>)| {
            for (text, cell) in line.iter_mut().zip(&self.cells) {
                let is_looked_up = matches!(cell, Cell::Usual(place) if *place >= PLACE.len());
                if !is_looked_up {
                    *text = cells::inert(text);
                }
            }
            if let Some(reply) = outcome.and_then(Outcome::reply) {
                self.say_unsaid(&mut line, reply);
                self.say_unnamed(&mut line, reply, index);
            }
            if let Some(outcome) = outcome {
                self.name_gaps(&mut line, outcome);
            }
            self.name_elsewhere(&mut line, outcome);
            line
        };
        lines.into_iter().enumerate().map(line).collect()
    }

    /// Whether one of these columns is there. A table that nobody chose columns for has them all.
    fn says(&self, names: &[&str]) -> bool {
        self.is_usual || self.chosen.iter().any(|name| names.contains(name))
    }

    /// Which fields a transcript refused, and which columns explain the refusal.
    pub(super) fn refusal(
        reply: &AnnotationResult,
        line: usize,
    ) -> Option<(&'static str, &'static [&'static str])> {
        let name = reply.names.as_deref()?.get(line)?;
        if name.error.is_some() {
            Some(("names", &NAME_ERROR))
        } else if name.protein.as_ref()?.error.is_some() {
            Some(("names.protein", &["protein.prediction"]))
        } else {
            None
        }
    }

    /// Say in each empty cell of a transcript why it has no name, unless another column does.
    fn say_unnamed(&self, cells: &mut [String], reply: &AnnotationResult, line: usize) {
        let (word, prefix, explanation) =
            if let Some((prefix, columns)) = Self::refusal(reply, line) {
                ("refused", prefix, columns)
            } else if reply
                .names
                .as_deref()
                .and_then(|names| names.get(line))
                .is_none()
                && reply.genes_without_canonical.iter().flatten().count() > 0
            {
                ("no default transcript", "names", NO_DEFAULT.as_slice())
            } else {
                return;
            };
        if self.says(explanation) {
            return;
        }
        for (cell, source) in cells.iter_mut().zip(&self.sources) {
            let is_open = matches!(source, Source::Reply(field) if field.starts_with(prefix));
            if is_open && cell.is_empty() {
                word.clone_into(cell);
            }
        }
    }

    /// Say in each empty cell of gnomAD that it can't tell, unless its status does.
    fn say_unsaid(&self, cells: &mut [String], reply: &AnnotationResult) {
        let is_covered = cannot_say(reply, false).is_none();
        if cannot_say(reply, true).is_none() || !is_covered && self.says(&GNOMAD_STATUS) {
            return;
        }
        for ((text, cell), source) in cells.iter_mut().zip(&self.cells).zip(&self.sources) {
            let compares = matches!(cell, Cell::Field(column) if column.compares_groups());
            let is_open = matches!(source, Source::Reply(field) if field.starts_with("gnomad"));
            if text.is_empty() && is_open && (compares || !is_covered) {
                *text = if is_covered { FEW } else { NOT_COVERED }.to_owned();
            }
        }
    }

    /// Put a word into each cell of a line that is empty because there is no answer. Nobody could
    /// tell it from one where the service knows nothing. A table with the status says it there.
    fn name_gaps(&self, cells: &mut [String], outcome: &Outcome) {
        let word = match outcome {
            _ if self.says(&STATUS) => return,
            Outcome::Ok { .. } => return,
            Outcome::Error { error, .. } if error.is_row_fault() => "couldn't be looked up",
            Outcome::Error { .. } => "refused",
            Outcome::NotLookedUp { .. } => "not looked up",
        };
        for (cell, source) in cells.iter_mut().zip(&self.sources) {
            if *source != Source::File && cell.is_empty() {
                word.clone_into(cell);
            }
        }
    }

    /// The cells that `hgvs annotate --tsv` writes for the same answer.
    fn lookup_cells(&self, outcome: Option<&Outcome>) -> Vec<Vec<String>> {
        let Some(fields) = &self.fields else {
            return vec![Vec::new()];
        };
        let columns = AnnotationResult::table_header(fields).len();
        match outcome {
            None => vec![Vec::new()],
            Some(Outcome::Ok { result }) => result.table_lines(fields),
            Some(Outcome::Error { input, error, .. }) => vec![cells::error(input, columns, error)],
            Some(Outcome::NotLookedUp { reason }) => {
                let mut cells = vec![String::new(), "not_looked_up".to_owned()];
                cells.resize(columns - 1, String::new());
                cells.push((*reason).to_owned());
                vec![cells]
            }
        }
    }

    /// Say in the empty cells for ClinVar's classification and status where it has the variant
    /// instead, if somebody chose the columns. A table with all of them says it in one, the status.
    /// The stars and the IDs stay empty: a script that compares them with a number would take a word
    /// for a higher one.
    fn name_elsewhere(&self, cells: &mut [String], outcome: Option<&Outcome>) {
        let Some(reply) = outcome.and_then(Outcome::reply).filter(|_| !self.is_usual) else {
            return;
        };
        for (cell, source) in cells.iter_mut().zip(&self.sources) {
            let is_word = matches!(
                source,
                Source::Reply(
                    "clinvar.status"
                        | "clinvar.records.classifications"
                        | "clinvar.records.classifications.text"
                )
            );
            if is_word
                && cell.is_empty()
                && let Some(said) = Self::elsewhere(*source, reply)
            {
                *cell = cells::sanitize(&said);
            }
        }
    }

    /// Where ClinVar has the variant, if the columns from this source are empty because it has no
    /// record of its own.
    pub fn elsewhere(source: Source, reply: &AnnotationResult) -> Option<String> {
        let is_clinvar = matches!(source, Source::Reply(field) if field.starts_with("clinvar"));
        let found = reply.clinvar.as_ref().filter(|_| is_clinvar)?;
        found.elsewhere().map(Cow::into_owned)
    }

    /// Whether the reply says that there is nothing to show in the columns from this source.
    pub fn has_no_record(source: Source, reply: &AnnotationResult) -> bool {
        let Source::Reply(field) = source else {
            return false;
        };
        if field.starts_with("clinvar") {
            matches!(reply.clinvar, Some(ClinVar::Empty { .. }))
        } else if field.starts_with("gnomad") {
            let gnomad = reply.gnomad.as_deref();
            gnomad.is_some_and(|gnomad| gnomad.status == GnomadStatus::NotSeen)
        } else {
            reply.names.as_ref().is_some_and(Vec::is_empty)
        }
    }
}
