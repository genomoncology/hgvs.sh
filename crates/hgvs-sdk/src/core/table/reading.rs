//! Which tables a sheet holds, and what to ask for each of their rows. A long sheet is read in
//! steps, so that a page can do something else between them.

use super::{
    Missing, Refusal,
    beside::{Beside, Others},
    builds::{build_in_cell, build_of, glued},
    columns::{self, Choice, Codes, Columns},
    cut::{proteins, read_changes, shown, take_numbers},
    facts::Fact,
    note::Reason,
    questions::{Asked, Learning, On, Questions, Reader, Row},
    sheet::Sheet,
    whose::{Habits, Kept, Names, Whose},
};
use std::collections::BTreeMap;

/// The build that older transcript versions belong to.
pub(super) const OLDER: &str = "GRCh37";

/// What a person says about a table.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// Its columns, and the row of its headings in the file.
    pub columns: Choice,
    /// The gene or the transcript of a table that names none.
    pub on: Option<String>,
    /// Its genome build, GRCh37 or GRCh38.
    pub assembly: Option<String>,
    /// A saved build controls the request but does not confirm the table.
    pub configured: bool,
}

/// What a person says about the tables of a sheet.
#[derive(Clone, Debug)]
pub enum Choices {
    /// The same for the whole sheet. If a column or the row of the headings is among it, the sheet
    /// is one table. One that can't be read stops all.
    Whole(Wish),
    /// Something of its own for each table, by its number from 0. Tables that stand below each
    /// other are found as without a choice, and one that can't be read stops no other.
    Each(BTreeMap<usize, Wish>),
}

/// The genome build that a table is read on.
#[derive(Clone, Copy, Debug)]
struct Build<'a> {
    /// GRCh37 or GRCh38.
    name: &'a str,
    /// Whether a person chose it for this table.
    is_chosen: bool,
}

/// One of the tables that stand below each other.
#[derive(Clone, Debug, Default)]
struct Section {
    start: usize,
    end: usize,
    columns: Columns,
    /// Other columns with variants.
    others: Beside,
}

/// A table with everything that all of its rows tell about each of them.
#[derive(Clone, Debug, Default)]
pub(super) struct Table {
    /// The first row below the table above it.
    pub(super) from: usize,
    pub(super) end: usize,
    pub(super) columns: Columns,
    star_rows: Vec<Option<usize>>,
    kept_rs: Codes,
    pub(super) others: Others,
    pub(super) build: String,
    /// Whether a person, a heading or a title names that build.
    pub(super) is_build_said: bool,
    pub(super) configured: bool,
    pub(super) on: On,
    pub(super) habits: Habits,
    /// Why it can't be read. Its rows say it then.
    pub(super) refusal: Option<Refusal>,
}

impl Table {
    pub(super) fn reader<'a>(&'a self, sheet: &'a Sheet) -> Reader<'a> {
        self.reader_on(sheet, &self.on)
    }

    /// The same with another gene or transcript for rows that name none.
    pub(super) fn reader_on<'a>(&'a self, sheet: &'a Sheet, on: &'a On) -> Reader<'a> {
        Reader {
            sheet,
            columns: self.columns,
            on,
            whose: Whose {
                sheet,
                columns: self.columns,
                habits: &self.habits,
            },
            is_build_said: self.is_build_said,
            configured: self.configured,
            star_rows: &self.star_rows,
            kept_rs: &self.kept_rs,
            others: &self.others,
        }
    }

    /// The names of one row, without reading the rows above that can't matter for it.
    pub(super) fn names_at<'a>(&'a self, sheet: &'a Sheet, row: usize) -> Names<'a> {
        let whose = self.reader(sheet).whose;
        let first = (self.columns.header + 1..row + 1)
            .rev()
            .find(|row| whose.begins(*row));
        let rows = first.unwrap_or(self.columns.header + 1)..row + 1;
        rows.fold(Names::default(), |above, row| whose.names(row, above))
    }
}

/// Where the last step ended in a table.
#[derive(Clone, Debug, Default)]
struct Hold {
    /// The names of the last row.
    names: Option<Kept>,
    /// The first row of a table without headings above the first ones.
    headless: Option<usize>,
}

/// Reads a sheet in steps.
#[derive(Clone, Debug)]
pub struct Reading {
    questions: Questions,
    /// The table that is read.
    at: usize,
    hold: Option<Hold>,
    learning: Option<Learning>,
}

/// The columns of each table as a person chose them for it.
fn chosen(
    sheet: &Sheet,
    wishes: &BTreeMap<usize, Wish>,
    assembly: &str,
) -> Vec<(Section, Wish, Option<Refusal>)> {
    let none = Choice::default();
    let (base, refusal) = match sections(sheet, &none, assembly) {
        Ok(base) => (base, None),
        Err(refusal) => {
            let whole = Section {
                end: sheet.len(),
                ..Section::default()
            };
            (vec![whole], Some(refusal))
        }
    };
    let is_alone = base.len() == 1;
    let find = |at: usize, section: &Section, wish: &Wish| {
        let build = wish.assembly.as_deref().unwrap_or(assembly);
        if !wish.columns.is_some() {
            // The same tables, as they are found with this build.
            let same = sections(sheet, &none, build)?;
            let is_same =
                |other: &&Section| (other.start, other.end) == (section.start, section.end);
            if let Some(same) = same.get(at).filter(is_same) {
                return Ok(same.clone());
            }
        }
        let start = if is_alone { 0 } else { section.start };
        let part = (!is_alone).then(|| sheet.part(start..section.end));
        let mut choice = wish.columns.clone();
        if let Some(row) = &mut choice.header_row {
            let is_inside = (start + 1..=section.end).contains(row);
            if !is_inside {
                return Err(format!("The table has no row {row}.").into());
            }
            *row -= start;
        }
        let found = columns::find(part.as_ref().unwrap_or(sheet), &choice, build);
        let (mut columns, others) = found?;
        columns.header += start;
        Ok(Section {
            start: section.start,
            end: section.end,
            columns,
            others,
        })
    };
    let tables = base.into_iter().enumerate().map(|(at, section)| {
        let wish = wishes.get(&at).cloned().unwrap_or_default();
        let is_other = wish.columns.is_some()
            || wish
                .assembly
                .as_deref()
                .is_some_and(|build| build != assembly);
        if !is_other {
            return (section, wish, refusal.clone());
        }
        match find(at, &section, &wish) {
            Ok(section) => (section, wish, None),
            Err(refusal) => {
                let columns = section.columns.chosen(sheet, &wish.columns);
                (Section { columns, ..section }, wish, Some(refusal))
            }
        }
    });
    tables.collect()
}

impl Reading {
    /// Find the tables and their columns. `assembly` is the genome build of a table for which
    /// nobody chose one.
    pub fn new(sheet: &Sheet, choices: &Choices, assembly: &str) -> Self {
        let whole = |refusal| {
            let whole = Section {
                end: sheet.len(),
                ..Section::default()
            };
            vec![(whole, Wish::default(), Some(refusal))]
        };
        let found = match choices {
            Choices::Whole(wish) => {
                let build = wish.assembly.as_deref().unwrap_or(assembly);
                let on = wish.on.as_deref().map(On::read).transpose();
                match on.and_then(|_| sections(sheet, &wish.columns, build)) {
                    Ok(sections) => {
                        let sections = sections.into_iter();
                        sections
                            .map(|section| (section, wish.clone(), None))
                            .collect()
                    }
                    Err(refusal) => whole(refusal),
                }
            }
            Choices::Each(wishes) => chosen(sheet, wishes, assembly),
        };
        let mut tables: Vec<Table> = Vec::new();
        for (section, wish, mut refusal) in found {
            let from = tables.last().map_or(0, |above| above.end);
            let build = Build {
                name: wish.assembly.as_deref().unwrap_or(assembly),
                is_chosen: wish.assembly.is_some(),
            };
            let on = wish.on.as_deref().map(On::read).transpose();
            let on = on.unwrap_or_else(|reason| {
                refusal.get_or_insert(reason);
                None
            });
            let mut section = section;
            if let Some(Missing::Star { header, .. }) = refusal.as_ref().and_then(|r| r.missing) {
                section.columns.header = header;
            }
            let is_said = match &refusal {
                None => is_build_said(sheet, from, &section, build),
                Some(_) => Ok(false),
            };
            let is_said = is_said.unwrap_or_else(|reason| {
                refusal = Some(reason);
                false
            });
            let others = match &refusal {
                None => others(sheet, from, &section, build),
                Some(_) => Others::default(),
            };
            tables.push(Table {
                from,
                end: section.end,
                columns: section.columns,
                star_rows: wish.columns.star_rows(sheet, section.columns, section.end),
                kept_rs: wish.columns.kept_rs(sheet, section.columns, section.end),
                others,
                build: build.name.to_owned(),
                is_build_said: is_said,
                configured: wish.configured,
                on: on.unwrap_or_default(),
                habits: Habits::default(),
                refusal,
            });
        }
        Self {
            questions: Questions {
                with_address: false,
                tables,
                rows: Vec::with_capacity(sheet.len()),
                is_whole: matches!(choices, Choices::Whole(_)),
                corrected: BTreeMap::new(),
            },
            at: 0,
            hold: None,
            learning: None,
        }
    }

    /// The build is a saved one, which confirms no table.
    pub fn configured(mut self) -> Self {
        for table in &mut self.questions.tables {
            table.configured = true;
        }
        self
    }

    /// Read the next rows. Returns whether there are more.
    pub fn step(&mut self, sheet: &Sheet, rows: usize) -> bool {
        let Questions {
            tables, rows: read, ..
        } = &mut self.questions;
        let mut left = rows;
        while left > 0
            && let Some(table) = tables.get_mut(self.at)
        {
            let from = read.len();
            if from >= table.end {
                self.at += 1;
                self.hold = None;
                continue;
            }
            if self.hold.is_none() && table.refusal.is_none() {
                // All rows tell something about each of them, so they are gone through twice.
                let learning = self
                    .learning
                    .get_or_insert_with(|| Learning::new(table.columns));
                while left > 0 && learning.row < table.end {
                    learning.see(sheet, table.columns);
                    left -= 1;
                }
                if learning.row < table.end {
                    return true;
                }
                if let Some(learning) = self.learning.take() {
                    table.habits = learning.finish(sheet, table.columns);
                }
            }
            let hold = self.hold.get_or_insert_with(|| Hold {
                headless: (table.from == 0)
                    .then(|| headless(sheet, table.columns.header))
                    .flatten(),
                ..Hold::default()
            });
            let end = table.end.min(from.saturating_add(left));
            left -= end - from;
            read_rows(sheet, table, from..end, hold, read);
        }
        let more = self.at < tables.len();
        // A protein beside a star name can look usable until we discover it lacks a gene.
        if !more
            && !self.questions.changes().any(|item| item.name.is_some())
            && let [table] = self.questions.tables.as_mut_slice()
            && table.refusal.is_none()
            && !table.columns.chosen_dna
        {
            table.refusal = columns::star_choice(sheet, Some(table.columns.header + 1));
        }
        more
    }

    /// The questions, once no step is left.
    pub fn finish(self) -> Questions {
        self.questions
    }
}

/// Read some rows of a table.
fn read_rows(
    sheet: &Sheet,
    table: &Table,
    at: std::ops::Range<usize>,
    hold: &mut Hold,
    read: &mut Vec<Row>,
) {
    let (header, from) = (table.columns.header, table.from);
    let reader = table.reader(sheet);
    let names = hold.names.map(|kept| reader.whose.again(kept));
    let mut names = names.unwrap_or_default();
    for row in at {
        let is_empty = sheet.row(row).iter().all(|cell| cell.trim().is_empty());
        read.push(if let Some(refusal) = &table.refusal {
            match row {
                _ if is_empty || from == 0 && row < header => Row::Outside,
                _ if row == header => Row::Headings,
                _ => Row::Changes(vec![Asked::refused(
                    refusal.reason(),
                    refusal.message.as_str(),
                )]),
            }
        } else if row == header {
            Row::Headings
        } else if is_empty {
            Row::Outside
        } else if row < header && reader.held_column(row).is_some() {
            Row::Changes(vec![Asked::refused(
                Reason::NoChange,
                super::questions::STAR_KEPT,
            )])
        } else if from == 0 && row < header {
            match hold.headless {
                Some(first) if row >= first => {
                    Row::Changes(without_headings(sheet, row).into_iter().collect())
                }
                _ => Row::Outside,
            }
        } else if row < header {
            Row::Changes(misplaced(sheet, row, table.columns).into_iter().collect())
        } else {
            names = reader.whose.names(row, names);
            let mut asked = reader.row(row, names);
            if asked.is_empty() {
                asked.extend(misplaced(sheet, row, table.columns));
            }
            Row::Changes(asked)
        });
    }
    hold.names = Some(names.of);
}

/// The columns of each table in the file. One that can't be read by its own headings goes with the
/// one above it, whose columns then count.
fn sections(sheet: &Sheet, choice: &Choice, build: &str) -> Result<Vec<Section>, Refusal> {
    let starts = if choice.is_some() {
        vec![0]
    } else {
        let starts = columns::starts(sheet).into_iter();
        starts.map(|row| columns::top(sheet, row)).collect()
    };
    let ends = starts.iter().skip(1).copied().chain([sheet.len()]);
    let (mut sections, mut refusal): (Vec<Section>, _) = (Vec::new(), None);
    for (start, end) in starts.iter().copied().zip(ends) {
        let found = if starts.len() == 1 {
            columns::find(sheet, choice, build)
        } else {
            let part = sheet.part(start..end);
            let found = columns::find(&part, choice, build);
            if start > 0
                && let Some(above) = sections.last_mut()
                && !found
                    .as_ref()
                    .is_ok_and(|(columns, _)| columns::is_headed(&part, *columns))
            {
                above.end = end;
                continue;
            }
            found
        };
        match found {
            Ok((mut columns, others)) => {
                columns.header += start;
                sections.push(Section {
                    start,
                    end,
                    columns,
                    others,
                });
            }
            Err(reason) => {
                if let Some(above) = sections.last_mut() {
                    above.end = end;
                }
                refusal = refusal.or(Some(reason));
            }
        }
    }
    match refusal {
        Some(refusal) if sections.is_empty() => Err(refusal),
        _ => Ok(sections),
    }
}

/// The build that some texts name, if they name one, with the text that says so.
fn named_build<'t>(texts: impl Iterator<Item = &'t str>) -> Option<(&'t str, &'static str)> {
    let found: Vec<_> = texts
        .filter_map(|text| Some((text, build_of(text)?)))
        .collect();
    let first = *found.first()?;
    found
        .iter()
        .all(|(_, build)| *build == first.1)
        .then_some(first)
}

/// Whether the service reads this genome build.
pub fn is_read(build: &str) -> bool {
    matches!(build, "GRCh37" | "GRCh38")
}

fn other_build(text: &str, said: &str, build: Build<'_>, missing: Missing) -> Refusal {
    Refusal {
        message: format!(
            "'{}' names {said}, and {} would be read.",
            shown(text),
            build.name
        ),
        missing: Some(missing),
    }
}

/// Whether cells such as those under `NCBI_Build` name the build that is read. Another build stops
/// the table, as in a heading.
fn is_build_in_cells(sheet: &Sheet, of: &Section, build: Build<'_>) -> Result<bool, Refusal> {
    let columns = of.columns.four.map(|four| four.builds).unwrap_or_default();
    let mut said = BTreeMap::new();
    for column in columns.into_iter().flatten() {
        let cells = (of.columns.header + 1..of.end).map(|row| sheet.cell(row, column).trim());
        said.extend(cells.filter_map(|cell| Some((build_in_cell(cell)?, column))));
    }
    let Some((other, column)) = said.iter().find(|(named, _)| **named != build.name) else {
        return Ok(!said.is_empty());
    };
    let heading = sheet.cell(of.columns.header, *column);
    let missing = Missing::ColumnAssembly(other);
    let mut refusal = other_build(heading, other, build, missing);
    if said.len() > 1 {
        // Choosing one build doesn't help then.
        refusal.message += " Other cells name another build. Put the rows of each build into a table of their own, or correct the cells.";
        refusal.missing = None;
    }
    Err(refusal)
}

/// Whether a person, a heading or a title names the build that is read.
///
/// A column whose heading names the other build is never read as this one, whatever else is said.
/// If a title or another column names only the other build, a person has to decide. Those count only
/// if the changes are places on a chromosome: a change on a transcript is the same on both builds.
fn is_build_said(
    sheet: &Sheet,
    from: usize,
    section: &Section,
    build: Build<'_>,
) -> Result<bool, Refusal> {
    let (header, columns) = (section.columns.header, section.columns);
    let has = |r, f| columns.dna.is_some_and(|at| sheet.has(r, at, f));
    let is_on_genome = columns.four.is_some()
        || (header + 1..section.end).any(|r| has(r, Fact::Place) || has(r, Fact::ShortPlace));
    let mut is_own = false;
    // If a person chose the columns, they count for the tables below too.
    let below = columns::starts(sheet).into_iter();
    let below = below.filter(|row| (header + 1..section.end).contains(row));
    for heading in [header].into_iter().chain(below) {
        // Merged headings above are about places, and not about a change on a transcript.
        let top = match heading == header {
            _ if !is_on_genome => heading,
            true => from,
            false => columns::top(sheet, heading),
        };
        let checked = [columns.dna, columns.transcript].into_iter().flatten();
        for column in checked.chain(columns.four.into_iter().flat_map(|four| four.cells)) {
            let named = columns::build_over(sheet, top..=heading, column);
            // Of a build that the service doesn't have, only the places are of no use.
            let named = named.filter(|over| is_on_genome || is_read(over.build));
            if let Some(over) = named {
                if over.build != build.name {
                    let missing = Missing::ColumnAssembly(over.build);
                    return Err(other_build(over.text, over.build, build, missing));
                }
                is_own |= heading == header && over.is_sure;
            }
        }
    }
    is_own |= is_build_in_cells(sheet, section, build)?;
    if is_own || build.is_chosen || !is_on_genome {
        return Ok(is_own || build.is_chosen);
    }
    let beside = named_build(columns::headings(sheet, header));
    let title = || {
        let titles = (from..header).flat_map(|row| sheet.row(row));
        named_build(titles.map(String::as_str)).or_else(|| named_build([sheet.name()].into_iter()))
    };
    // Another column on this build says nothing about the changes, and a title does.
    let is_other = |text: &str| glued(text).is_some_and(|said| said != build.name);
    let is_title = beside.is_none() && !columns::headings(sheet, header).any(is_other);
    match beside.or_else(title) {
        Some((text, said)) if said != build.name => {
            Err(other_build(text, said, build, Missing::Assembly(said)))
        }
        said => Ok(is_title && said.is_some()),
    }
}

/// The columns that weren't taken, with the genome build that its heading, a person or a title names
/// for each of them.
fn others(sheet: &Sheet, from: usize, section: &Section, build: Build<'_>) -> Others {
    let header = section.columns.header;
    let titles = (from..header).flat_map(|row| sheet.row(row));
    let title = named_build(titles.map(String::as_str))
        .or_else(|| named_build([sheet.name()].into_iter()))
        .map(|(_, said)| said);
    let general = if build.is_chosen {
        Some(build.name)
    } else {
        title
    };
    let columns = section.others.clone();
    let over = |column| columns::build_over(sheet, from..=header, column).map(|over| over.build);
    let builds = columns.all().into_iter().map(|(column, _)| {
        // A number belongs to the chromosome beside it.
        let mut numbers = columns.numbers.iter();
        let number = numbers.find(|number| number.column == column);
        let beside = || over(number?.chromosome);
        (column, over(column).or_else(beside))
    });
    let builds: Vec<_> = builds.collect();
    // If one column names its build and another one doesn't, that one can be on any.
    let is_general = section.columns.dna.and_then(over).is_none()
        && builds.iter().all(|(_, over)| over.is_none());
    let general = general.filter(|_| is_general);
    let builds = builds
        .into_iter()
        .filter_map(|(column, over)| Some((column, over.or(general)?.to_owned())));
    let is_bare = |column: &usize| columns::says_protein(sheet.cell(header, *column));
    Others {
        builds: builds.collect(),
        bare: columns.protein.iter().copied().filter(is_bare).collect(),
        columns,
    }
}

/// The first change in a row, wherever it stands. A protein change without `p.`, such as G12D, counts
/// beside a gene, but not in a longer text.
fn change_in(sheet: &Sheet, row: usize) -> Option<String> {
    if let Some((change, _)) = columns::elsewhere(sheet, row, None) {
        return Some(change);
    }
    let is_between = |sign: char| sign.is_whitespace() || matches!(sign, ',' | ';' | '|');
    let is_short = |cell: &&String| {
        let words = cell.split(is_between).filter(|word| !word.is_empty());
        words.count() <= 2
    };
    let short = || sheet.row(row).iter().filter(is_short);
    let mut words = short().flat_map(|cell| cell.split(is_between));
    let has_gene = words.any(|word| columns::gene_of(word).is_ok_and(|genes| !genes.is_empty()));
    let mut found = short().filter_map(|cell| proteins(cell, true).into_iter().next());
    found.next().filter(|_| has_gene)
}

/// The first row of a table that stands above the first headings, if there is one. A title can
/// mention a change too, but it stands alone in its row and begins with another word.
fn headless(sheet: &Sheet, header: usize) -> Option<usize> {
    let is_alone = |row: usize| columns::texts(sheet, row).nth(1).is_none();
    let is_title = |row: usize| {
        let text = columns::texts(sheet, row).next();
        let text = text.map_or("", |at| sheet.cell(row, at)).trim();
        let first = text.split_whitespace().next().unwrap_or_default();
        let is_name = !read_changes(first).found.is_empty()
            || columns::gene_of(first).is_ok_and(|genes| !genes.is_empty());
        is_alone(row)
            && !is_name
            && read_changes(&take_numbers(text, &mut Vec::new()))
                .unread
                .is_some()
    };
    let holds = |row: &usize| change_in(sheet, *row).is_some() && !is_title(*row);
    let first = (0..header).find(holds)?;
    // The rows directly above belong to it, even if they hold no change.
    let above = (0..first).rev().take_while(|row| !is_alone(*row));
    Some(above.last().unwrap_or(first))
}

/// Say that nothing tells what the cells of a row are.
fn without_headings(sheet: &Sheet, row: usize) -> Option<Asked> {
    let change = change_in(sheet, row)?;
    let text = format!(
        "'{}' stands above the headings, so nothing says what the cells of this row are. Put a row of headings above it.",
        shown(&change)
    );
    Some(Asked::refused(Reason::AboveHeadings, text))
}

/// Say that a change stands where no column was read.
fn misplaced(sheet: &Sheet, row: usize, columns: Columns) -> Option<Asked> {
    let (change, at) = columns::elsewhere(sheet, row, Some(columns))?;
    let from = match columns.dna.or(columns.protein) {
        Some(read) => format!("column {}", read + 1),
        None => "the chromosome, position, Ref and Alt columns".to_owned(),
    };
    let text = format!(
        "'{}' stands in column {}, and the changes were read from {from}. Put such rows into a table of their own.",
        shown(&change),
        at + 1,
    );
    Some(Asked::refused(Reason::OtherColumn, text))
}

impl Questions {
    /// Find the tables of a sheet and read all of their rows at once.
    pub fn read(sheet: &Sheet, choices: &Choices, assembly: &str) -> Self {
        let mut reading = Reading::new(sheet, choices, assembly);
        while reading.step(sheet, usize::MAX) {}
        reading.finish()
    }
}
