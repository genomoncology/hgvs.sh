//! Another text for one row, from a person who saw why the row has no answer or a doubtful one.
//!
//! The table stays as it is. The text counts in place of what the row says: a gene or a transcript
//! in it goes before those of the row, which count only for a text that names none.

use super::{
    columns::RS_KEPT,
    cut::{
        Found, has_code, has_small, is_star_pair, lone_number, read_changes, read_only_proteins,
        read_proteins, star_allele, star_name, take_numbers,
    },
    genes::is_gene,
    note::Reason,
    questions::{Asked, On, Questions, Row, STAR_PAIR, no_change, pair},
    sheet::Sheet,
    whose::{Names, known_genes},
};

fn no_row(row: usize) -> String {
    format!("Row {row} isn't a row of a table.")
}

impl Questions {
    /// Read `text` for a row of the file, counted from 1, in place of its own cells. An error says
    /// why there is no such row.
    pub fn correct(&mut self, sheet: &Sheet, row: usize, text: &str) -> Result<(), String> {
        let at = row.checked_sub(1);
        let found = at.and_then(|at| Some((at, self.rows.get(at)?)));
        let Some((at, Row::Changes(own))) = found else {
            return Err(no_row(row));
        };
        let class = own.first().map(|one| one.class.clone());
        let own = own.clone();
        let mut asked = self.read_text(sheet, at, text);
        if let Some(table) = self.table_of(at) {
            table.reader(sheet).finish_row(at, &mut asked);
        }
        let shares_class = asked.len() != 1 || own.len() != 1;
        for one in &mut asked {
            one.shares_class = shares_class;
            one.corrected = Some(text.trim().to_owned());
            one.class = class.clone().unwrap_or_default();
        }
        if let Some(row) = self.rows.get_mut(at) {
            *row = Row::Changes(asked);
        }
        // What the table says is kept from before the first correction.
        let known = self.corrected.entry(at);
        let known = known.or_insert_with(|| (String::new(), own));
        text.trim().clone_into(&mut known.0);
        Ok(())
    }

    /// Read what the table itself says for a row of the file again. An error says why there is no
    /// such row.
    pub fn restore(&mut self, row: usize) -> Result<(), String> {
        let at = row.checked_sub(1);
        let found = at.and_then(|at| Some((at, self.rows.get_mut(at)?)));
        let Some((at, Row::Changes(asked))) = found else {
            return Err(no_row(row));
        };
        if let Some((_, own)) = self.corrected.remove(&at) {
            *asked = own;
        }
        Ok(())
    }

    /// The text that a person wrote for a row, counted from 0.
    pub fn correction(&self, row: usize) -> Option<&str> {
        self.corrected.get(&row).map(|(text, _)| text.as_str())
    }

    /// Whether a person wrote a text for this row, counted from 1, and it counts.
    #[cfg(feature = "excel")]
    pub(super) fn is_corrected(&self, row: usize) -> bool {
        row.checked_sub(1)
            .is_some_and(|at| self.corrected.contains_key(&at))
    }

    fn read_text(&self, sheet: &Sheet, row: usize, text: &str) -> Vec<Asked> {
        let Some(table) = self.table_of(row) else {
            return Vec::new();
        };
        if has_code(text) || !has_small(text) && take_numbers(text, &mut Vec::new()) != text {
            return vec![Asked::refused(Reason::NoChange, RS_KEPT)];
        }
        if is_star_pair(text) {
            return vec![Asked::refused(Reason::NoChange, STAR_PAIR)];
        }
        if let Some(number) = lone_number(text) {
            let names = table.names_at(sheet, row);
            return vec![table.reader(sheet).number(row, names, number)];
        }
        let mut numbers = Vec::new();
        let text = &*take_numbers(text, &mut numbers);
        let protein = table.reader(sheet).cell(row, table.columns.protein);
        if let Some(star) = star_name(text) {
            let nothing = On::default();
            return vec![table.reader_on(sheet, &nothing).star(
                row,
                Names::default(),
                star,
                false,
                numbers,
                protein,
            )];
        }
        if let Some(allele) = star_allele(text) {
            let names = table.names_at(sheet, row);
            return vec![
                table
                    .reader(sheet)
                    .bare_star(row, names, &allele, numbers, protein),
            ];
        }
        let mut read = read_changes(text);
        if read.found.is_empty() {
            let proteins = read_only_proteins(text, true);
            read.unread = proteins.unread;
            read.found = proteins.found.into_iter().map(Found::only).collect();
        }
        if read.found.is_empty() {
            return vec![no_change(text, !numbers.is_empty())];
        }
        let genes = known_genes(text, false);
        let has_own = !genes.is_empty()
            || read.unread.is_some()
            || (read.found.iter()).any(|one| one.reference.is_some() || one.before.is_some());
        let nothing = On::default();
        // Whoever names a gene means no transcript that was given for another one.
        let on = if has_own { &nothing } else { &table.on };
        let reader = table.reader_on(sheet, on);
        let of = table.columns;
        let is_dna = read.found.iter().any(|one| !one.change.is_empty());
        let has_protein = read.found.iter().any(|one| one.protein.is_some());
        let found = if is_dna && !has_protein && of.dna.is_some() {
            let cell = reader.cell(row, of.protein);
            // This cell stays, and so does its number.
            let cell = take_numbers(cell, &mut numbers);
            pair(read.found, &read_proteins(&cell, of.bare_protein).found)
        } else {
            read.found
        };
        let with_numbers = |mut asked: Vec<Asked>| {
            reader.with_numbers(row, numbers, read.unread.as_deref(), &mut asked);
            asked
        };
        if !has_own {
            let names = table.names_at(sheet, row);
            let ask = |(at, one)| reader.ask_for(row, names, one, at, found.len());
            return with_numbers(found.iter().enumerate().map(ask).collect());
        }
        let only = match genes.as_slice() {
            [first, others @ ..] if others.iter().all(|gene| gene == first) => Some(first),
            _ => None,
        };
        let ask = |(at, one): (usize, &Found)| {
            let before = one.before.as_deref().filter(|word| is_gene(word));
            let beside = before.or(only.map(String::as_str));
            reader.ask(Names::default(), one, at, found.len(), beside)
        };
        with_numbers(found.iter().enumerate().map(ask).collect())
    }
}
