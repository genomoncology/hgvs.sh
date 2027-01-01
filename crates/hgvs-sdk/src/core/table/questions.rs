//! What to ask for each row.

use super::{
    super::asides::renamed,
    Missing, Refusal,
    alleles::{bases, read_four, whole},
    beside::{Given, LeftOut, Others, Own, Pair},
    builds::{build_in_cell, without_build},
    columns::{self, Codes, Columns},
    cut::{
        self, Found, accessions, changes, read_changes, read_only_proteins, read_proteins, shown,
        take_numbers,
    },
    facts::Fact,
    genes::{genes_called, is_gene},
    grammar,
    hidden::{self, is_hidden, marked, plain},
    is_nothing,
    note::{Note, Reason},
    reading::Table,
    same_protein::same_protein,
    sheet::Sheet,
    whose::{Habits, Names, Whose},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

const NO_CHANGE: &str = "The cell holds no change such as c.76A>T.";
pub(super) const STAR_PAIR: &str =
    "This names both copies of the gene, so it wasn't sent. Look up one at a time.";
pub(super) const STAR_KEPT: &str =
    "The star name stayed on your computer because you didn't choose its column for DNA changes.";
const ONLY_NUMBER: &str = "Write one rs number on its own, or give the change beside it.";
const NO_GENE: &str = "The row names no gene and no transcript.";
const ONLY_PROTEIN: &str =
    "A protein change alone is looked up by its gene, and the row names none.";
const RAISED: &str = "A cell of this row has raised or lowered text, such as a footnote mark, and it was read as part of the name. See whether it belongs to it.";
const SWAPPED: &str = "The DNA and the protein change stand in each other's column.";
const GENE_ABOVE: &str = "The gene is from a row above.";
const TRANSCRIPT_ABOVE: &str = "The transcript is from a row above.";

/// One change of a row: the name to ask for, or why there is none.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    /// The name, as it is sent.
    pub name: Option<String>,
    /// A printed label or a chromosome accession can put this row on another build.
    pub(super) build: Option<&'static str>,
    /// Why nothing can be asked.
    pub(super) refused: Option<Note>,
    /// What to say about how the name was made.
    pub(super) notes: Vec<Note>,
    /// The gene that the table names, to compare with the answer.
    pub(super) gene: Option<String>,
    /// Whether the row itself names its gene or its transcript.
    is_own: bool,
    /// The genes that speak for or against the one in the answer, each with where it stands.
    pub(super) named: Vec<(String, String)>,
    /// The transcripts that the table names, if none of them can be asked for.
    pub(super) unused: Vec<String>,
    /// Whether only the protein change is known.
    pub(super) only_protein: bool,
    /// What to say about a hidden sign in its cells that can change the meaning.
    pub(super) hidden: Option<String>,
    /// What the table calls it.
    pub(super) class: String,
    /// Whether that is one word for several changes, so that nobody can tell which it is about.
    pub(super) shares_class: bool,
    /// A place on a chromosome that doesn't say its genome build.
    pub(super) on_genome: Option<OnGenome>,
    /// The places in the genome that other columns give for it.
    pub(super) beside: Vec<Given>,
    /// Number from a separate cell sent alongside a name.
    pub(super) separate_number: Option<String>,
    pub(super) evidence: Option<Box<super::alleles::Evidence>>,
    /// Whether this row asks for a star name such as `CYP2C9*3`.
    pub(super) is_star: bool,
    /// A star name stayed here, whatever the service says about the other change.
    pub(super) held_star: Option<String>,
    /// A protein change beside a star name, compared locally against the answer.
    pub(super) star_protein: Option<String>,
    /// DNA changes in other columns, compared locally against the answer of a star name.
    pub(super) beside_dna: Vec<(usize, String, Option<String>, String)>,
    /// The changes that other columns name beside it.
    pub(super) own: Vec<Own>,
    /// The protein changes that stand there with a DNA change or a place.
    pub(super) pairs: Vec<Pair>,
    /// The text that a person wrote for this row, if it isn't what the table says.
    pub(super) corrected: Option<String>,
}

impl Asked {
    /// Whether the row gives places for it that can be on either genome build.
    pub(super) fn has_places(&self) -> bool {
        self.beside.iter().any(Given::has_number)
    }

    pub(super) fn refused(reason: Reason, text: impl Into<String>) -> Self {
        Self {
            refused: Some(Note::doubt(reason, text)),
            ..Self::default()
        }
    }

    /// Why nothing can be asked, if that is so.
    pub fn refusal(&self) -> Option<&str> {
        self.refused.as_ref().map(|note| note.text.as_str())
    }

    fn include_number(&mut self, mut name: String, number: &str, separate: bool) {
        name.push(' ');
        name.push_str(number);
        self.name = Some(name);
        self.separate_number = separate.then(|| number.to_owned());
    }

    fn doubt(&mut self, reason: Reason, text: impl Into<String>) {
        self.notes.push(Note::doubt(reason, text));
    }

    fn says(&mut self, reason: Reason, text: impl Into<String>) {
        self.notes.push(Note::says(reason, text));
    }

    /// Say which gene was read if its cell has only another name for it.
    fn say_other_name(&mut self, cell: &str, gene: &str) {
        let cell = plain(cell);
        let mut words = cut::gene_words(&cell);
        if words.clone().all(|word| !word.eq_ignore_ascii_case(gene))
            && let Some(name) = words.next()
        {
            self.says(Reason::AnotherName, renamed(name, gene));
        }
    }
}

/// What speaks for the genome build of a place such as `chr7:g.140753336A>T`.
#[derive(Clone, Copy, Debug)]
pub(super) struct OnGenome {
    /// Whether it names bases that can be compared.
    pub(super) has_bases: bool,
    /// Whether a person, a heading or a title names the build.
    pub(super) is_said: bool,
}

/// What a row of the file is.
#[derive(Clone, Debug)]
pub(super) enum Row {
    /// Above the first headings, or without any text. It gets no cells.
    Outside,
    /// The headings of a table.
    Headings,
    /// Its changes, or none.
    Changes(Vec<Asked>),
}

/// The names to ask for a whole file.
#[derive(Clone, Debug, Default)]
pub struct Questions {
    /// Include the service's address as the last column.
    pub with_address: bool,
    pub(super) tables: Vec<Table>,
    pub(super) rows: Vec<Row>,
    /// Whether one table that can't be read stops the others, as in the command.
    pub(super) is_whole: bool,
    /// The rows for which a person wrote another text, with that text and what the table says.
    pub(super) corrected: BTreeMap<usize, (String, Vec<Asked>)>,
}

/// The gene or transcript of a table that doesn't name one.
#[derive(Clone, Debug, Default)]
pub(super) struct On {
    pub(super) gene: Option<String>,
    pub(super) transcript: Option<String>,
}

impl On {
    pub(super) fn read(text: &str) -> Result<Self, Refusal> {
        let text = text.trim();
        if is_gene(text) {
            return Ok(Self {
                gene: Some(text.to_owned()),
                transcript: None,
            });
        }
        match accessions(text).pop().filter(|name| name == text) {
            Some(name) if is_transcript(&name) => Ok(Self {
                gene: None,
                transcript: Some(name),
            }),
            Some(name) if grammar::is_accession(&name) && !name.contains('.') => Err(format!(
                "'{name}' has no version. Write the transcript with one, as in NM_004333.6."
            )
            .into()),
            _ => Err(format!(
                "'{text}' is no gene that we know, such as BRAF, and no transcript such as NM_004333.6. Write the official gene name, which genenames.org finds, or a transcript."
            )
            .into()),
        }
    }
}

/// Whether the service can look a transcript up by this name.
pub(super) fn is_transcript(name: &str) -> bool {
    let Some(name) = crate::core::transcripts::transcript(name) else {
        return false;
    };
    ["NM_", "NR_", "XM_", "XR_"]
        .iter()
        .any(|lead| name.starts_with(lead))
        && name.contains('.')
        && grammar::is_accession(name)
}

/// Whether the name says where a `g.` or `m.` change is.
pub(super) fn is_chromosome(name: &str) -> bool {
    (name.starts_with("NC_") && name.contains('.') || name.starts_with("chr"))
        && grammar::is_accession(name)
}

/// Why a change can't be read. The text says itself if that is because of a hidden sign.
fn unreadable(text: String) -> Note {
    let reason = if hidden::is_said(&text) {
        Reason::HiddenSign
    } else {
        Reason::NoChange
    };
    Note::doubt(reason, text)
}

/// Say why nothing was found in a cell with a text. `has_number` is whether an rs number stood there.
pub(super) fn no_change(cell: &str, has_number: bool) -> Asked {
    let without = || if has_number { ONLY_NUMBER } else { NO_CHANGE }.to_owned();
    let text = cut::nearly(cell);
    Asked {
        refused: Some(unreadable(text.unwrap_or_else(without))),
        ..Asked::default()
    }
}

/// The item for one of several changes: its own, or the only one there is.
fn share<T>(items: &[T], at: usize, of: usize) -> Option<&T> {
    match items {
        [only] => Some(only),
        _ if items.len() == of => items.get(at),
        _ => None,
    }
}

/// Send the rs number of a row with its change. With several of either nobody can tell from here whose
/// a number is, so none is sent, and the row is to check. A number can make a protein change sure, so
/// with it goes only one whose cell was read to the end. `unread` is what was left there.
fn add_numbers(
    numbers: &[String],
    separate: Option<&str>,
    unread: Option<&str>,
    asked: &mut [Asked],
) {
    let (Some((last, first)), count) = (numbers.split_last(), asked.len()) else {
        return;
    };
    for one in asked {
        let Some(name) = &one.name else { continue };
        let is_address = super::address(name).is_some();
        let why = if count > 1 || name.contains('/') && !is_address {
            ", because the row has more than one change".to_owned()
        } else if !first.is_empty() {
            ", because the row has more than one number".to_owned()
        } else if is_address && separate.is_none() {
            ", because it can't go with an address".to_owned()
        } else if let Some(text) = unread.filter(|_| one.only_protein) {
            format!(", because '{}' in the cell wasn't read", shown(text))
        } else {
            one.include_number(name.clone(), last, separate.is_some());
            continue;
        };
        let text = match first {
            [] => format!("{last} wasn't compared{why}."),
            _ => format!("{} and {last} weren't compared{why}.", first.join(", ")),
        };
        one.doubt(Reason::NotCompared, text);
    }
}

/// A column that names a value once for several rows. An empty cell means the one above only if
/// the table never repeats a value itself.
#[derive(Clone, Debug)]
struct Once {
    column: Option<usize>,
    last: Option<String>,
}

impl Once {
    fn see(&mut self, sheet: &Sheet, row: usize) {
        let cell = self.column.map_or("", |column| sheet.cell(row, column));
        if cell.is_empty() {
            return;
        }
        let cell = plain(cell);
        if self.last.as_ref() == Some(&cell) {
            self.column = None;
        }
        self.last = Some(cell);
    }
}

// A small positive number can be minutes even under End.
fn earlier(n: i64, start: i64) -> bool {
    n < start && !(start >= 1_000_000 && (1..60).contains(&n))
}

fn span(sheet: &Sheet, row: usize, of: Columns) -> Option<([usize; 4], i64, i64, bool)> {
    let cells = of.four.map(|f| f.cells).or(of.alleles.address_columns())?;
    let [_, pos, reference, alt] = cells.map(|at| sheet.cell(row, at).trim());
    let start = i64::from(pos.parse::<u32>().ok()?);
    let last = start + i64::try_from(reference.len()).ok()? - 1;
    (bases(reference) && bases(alt)).then_some((cells, start, last, alt.len() > reference.len()))
}

/// Finds out what all rows of a table tell about each of them, one row after the other.
#[derive(Clone, Debug)]
pub(super) struct Learning {
    /// The next row.
    pub(super) row: usize,
    habits: Habits,
    votes: BTreeMap<usize, [usize; 4]>,
    gene: Once,
    transcript: Once,
}

impl Learning {
    pub(super) fn new(columns: Columns) -> Self {
        let once = |column| Once { column, last: None };
        Self {
            row: columns.header + 1,
            habits: Habits::default(),
            votes: BTreeMap::new(),
            gene: once(columns.gene),
            transcript: once(columns.transcript),
        }
    }

    pub(super) fn see(&mut self, sheet: &Sheet, columns: Columns) {
        let row = self.row;
        if let Some((cells, start, last, insertion)) = span(sheet, row, columns) {
            let others = (0..sheet.width()).filter(|at| !cells.contains(at));
            let number = |at| whole(sheet.cell(row, at)).map(|n| (at, n));
            for (at, n) in others.filter_map(number) {
                if earlier(n, start) {
                    self.habits.ends.insert(at);
                }
                if !insertion || n == last + 2 {
                    let [exact, fits, total, plain] = self.votes.entry(at).or_default();
                    *exact += usize::from(n == last);
                    *fits += usize::from(insertion || n == last || n == last + 1);
                    *total += 1;
                    *plain += usize::from(!insertion);
                }
            }
        }
        self.row += 1;
        self.gene.see(sheet, row);
        self.transcript.see(sheet, row);
        let has = |c| sheet.has(row, c, Fact::Change) || sheet.has(row, c, Fact::ShortPlace);
        if let Some(column) = columns.dna.filter(|&c| has(c)) {
            let found = changes(sheet.cell(row, column)).into_iter();
            for word in found.filter_map(|found| found.before) {
                self.habits.learn(&word);
            }
        }
    }

    pub(super) fn finish(mut self, sheet: &Sheet, columns: Columns) -> Habits {
        let named = |&at: &usize| {
            let head = without_build(sheet.cell(columns.header, at));
            head == "stop" || columns::ENDS.contains(&head.as_str())
        };
        let mut votes = self.votes;
        votes.retain(|_, [_, fits, n, plain]| *plain > 0 && *fits * 2 >= *n);
        if votes.is_empty() {
            self.habits.ends.retain(named);
        } else {
            let known = votes.keys().any(named);
            votes.retain(|at, _| !known || named(at));
            let one = votes.values().any(|[exact, ..]| *exact > 0);
            self.habits.origin = Some(u8::from(one));
            votes.retain(|_, [exact, ..]| !one || *exact > 0);
            self.habits.ends = votes.into_keys().collect();
        }
        self.habits.other_genes = columns::other_genes(sheet, columns);
        self.habits.fills_gene = self.gene.column.is_some();
        // Beside a gene it follows the gene, and a new gene never takes the transcript above.
        self.habits.fills_transcript = match columns.gene {
            Some(_) => self.habits.fills_gene,
            None => self.transcript.column.is_some(),
        };
        self.habits
    }
}

/// Reads the rows of one table.
pub(super) struct Reader<'a> {
    pub(super) sheet: &'a Sheet,
    pub(super) columns: Columns,
    pub(super) on: &'a On,
    pub(super) whose: Whose<'a>,
    pub(super) is_build_said: bool,
    pub(super) configured: bool,
    pub(super) star_rows: &'a [Option<usize>],
    pub(super) kept_rs: &'a Codes,
    pub(super) others: &'a Others,
}

impl<'a> Reader<'a> {
    /// A cell without the rs numbers that stay here.
    pub(super) fn cell(&self, row: usize, column: Option<usize>) -> &'a str {
        column.map_or("", |column| match self.kept_rs.get(&(row, column)) {
            Some((rest, _)) => rest,
            None => self.sheet.cell(row, column),
        })
    }

    fn is_raised(&self, row: usize, columns: [Option<usize>; 2]) -> bool {
        let mut columns = columns.into_iter().flatten();
        columns.any(|column| self.sheet.is_raised(row, column))
    }

    /// The changes of a row. A mark behind a name, such as a raised `a`, can't be told from a
    /// letter of it, so nothing that was read with one is sure.
    pub(super) fn row(&self, row: usize, names: Names<'_>) -> Vec<Asked> {
        let mut asked = match self.columns.four {
            None => self.read(row, names),
            Some(four) => match read_four(self.sheet, self.columns.header, row, four) {
                Ok(Some(name)) if name.contains(":g.") => {
                    self.asked(row, names, &read_changes(&name).found, 0)
                }
                Ok(Some(change)) => {
                    let one = Found {
                        address: Some(super::Address { build: None }),
                        change,
                        has_bases: true,
                        ..Found::default()
                    };
                    self.asked(row, names, &[one], 0)
                }
                Ok(None) => return Vec::new(),
                Err(note) if self.sheet.cell(row, four.cells[1]).trim() != "0" => {
                    return vec![Asked::refused(note.reason, note.text)];
                }
                Err(note) => vec![Asked::refused(note.reason, note.text)],
            },
        };
        let evidence = asked.iter().find_map(|one| one.evidence.as_ref());
        if self.columns.four.is_some() || evidence.is_some_and(|bases| bases.sent) {
            let habits = self.whose.habits;
            let zero = habits.origin == Some(0);
            let conflict = span(self.sheet, row, self.columns).and_then(|(_, start, last, ins)| {
                habits.ends.iter().find_map(|&at| {
                    let n = whole(self.sheet.cell(row, at))?;
                    let shifted = n == last + 1 + i64::from(ins);
                    let bad = habits.origin.map_or_else(|| earlier(n, start), |_| shifted);
                    bad.then_some((at, n, last))
                })
            });
            if zero || conflict.is_some() {
                let mut note = conflict.map_or_else(String::new, |(at, n, last)| {
                    let head = shown(self.sheet.cell(self.columns.header, at));
                    format!("'{n}' in '{head}' conflicts with Start and Ref ending at {last}.")
                });
                if zero {
                    note += " This table seems to count from 0. If so, add 1 to Start and leave End unchanged.";
                }
                let mut one = Asked::refused(Reason::NoChange, note.trim());
                one.evidence = asked.into_iter().find_map(|one| one.evidence);
                return vec![one];
            }
        }
        if names.of.is_raised || self.is_raised(row, [self.columns.dna, self.columns.protein]) {
            for one in &mut asked {
                one.doubt(Reason::RaisedText, RAISED);
            }
        }
        self.say_kept(row, &mut asked);
        if let Some(at) = self.held_column(row) {
            if let Some(first) = asked.first_mut() {
                if self.columns.chosen_dna {
                    let title = shown(self.sheet.cell(self.columns.header, at));
                    first.held_star = Some(format!(
                        "The star name in column '{title}' ({}) stayed on your computer.",
                        at + 1
                    ));
                } else if first.refusal() != Some(STAR_KEPT) {
                    first.held_star = Some(STAR_KEPT.to_owned());
                }
            } else {
                asked.push(Asked::refused(Reason::NoChange, STAR_KEPT));
            }
        }
        self.say_hidden(row, names, &mut asked);
        self.finish_row(row, &mut asked);
        asked
    }

    /// Say which rs number of the row stays here, and why.
    fn say_kept(&self, row: usize, asked: &mut Vec<Asked>) {
        let numbers = |cell: &str| {
            let mut found = Vec::new();
            let _ = take_numbers(cell, &mut found);
            found
        };
        let read = [self.columns.dna, self.columns.protein, self.columns.rs];
        let others = read.map(|at| numbers(self.cell(row, at))).concat();
        // The same number can stand in another cell of the row that may go.
        let stays = |((_, at), _): &(&(usize, usize), _)| {
            let mut own = numbers(self.sheet.cell(row, *at)).into_iter();
            own.any(|number| !others.contains(&number))
        };
        let mut kept = self.kept_rs.range((row, 0)..(row + 1, 0));
        if let Some((_, (_, note))) = kept.find(stays) {
            for one in asked.iter_mut() {
                one.doubt(Reason::NotCompared, note);
            }
            if asked.is_empty() {
                asked.push(Asked::refused(Reason::NoChange, note));
            }
        }
    }

    fn star_refusal(&self, row: usize) -> Option<String> {
        let at = row.checked_sub(self.columns.header + 1);
        let Some(stop) = at.and_then(|i| self.star_rows.get(i)) else {
            return Some(STAR_KEPT.to_owned());
        };
        let stop = (*stop)?;
        let text = shown(self.cell(stop, self.columns.dna));
        let cell = if text.is_empty() {
            "blank".to_owned()
        } else {
            format!("'{text}'")
        };
        Some(format!(
            "The star name stayed on your computer. Your column choice ended at row {}, where the cell is {cell}. Save the rows you want with their headings in a separate file and choose the DNA column there.",
            stop + 1
        ))
    }

    fn held_star(&self, row: usize, at: usize) -> bool {
        !(self.columns.chosen_dna && self.columns.dna == Some(at))
            && columns::withheld(self.sheet, row, at, self.columns.header)
    }

    pub(super) fn held_column(&self, row: usize) -> Option<usize> {
        (0..self.sheet.row(row).len()).find(|&at| self.held_star(row, at))
    }

    /// A row has one data label. Read the build the same way for original and corrected cells.
    pub(super) fn finish_row(&self, row: usize, asked: &mut [Asked]) {
        let mut labels = asked.iter().filter_map(|one| {
            one.build
                .or_else(|| one.name.as_deref().and_then(super::Address::label))
        });
        if let Some(build) = labels.next() {
            if labels.any(|other| other != build) {
                let reason = "The changes in this row name different genome builds. Put them on separate rows.";
                asked.fill(Asked::refused(Reason::Build, reason));
                return;
            }
            for one in &mut *asked {
                one.build = (!self.is_build_said && !self.configured).then_some(build);
            }
        }
        let header = self.columns.header;
        self.others.note(self.sheet, header, row, asked);
    }

    /// A sign that nobody sees and that can be a lost minus is said for each change of the row.
    fn say_hidden(&self, row: usize, names: Names<'_>, asked: &mut Vec<Asked>) {
        let is_said = |one: &Asked| {
            let refused = one.refused.as_ref();
            refused.is_some_and(|note| note.reason == Reason::HiddenSign)
        };
        // A change that isn't read because of its sign says so itself.
        let dna = self.columns.dna.filter(|_| !asked.iter().any(is_said));
        let own = [dna, self.columns.protein].map(|column| self.cell(row, column));
        let own = own.into_iter().find_map(hidden::note_of);
        if asked.is_empty() && own.is_some() {
            asked.push(Asked::default());
        }
        let mut names = [names.gene, names.transcript].into_iter();
        let Some(note) = own.or_else(|| names.find_map(hidden::note_of)) else {
            return;
        };
        for one in asked {
            if one.name.is_some() {
                one.hidden = Some(note.clone());
                continue;
            }
            if !is_said(one) {
                let text = format!("{note} {}", one.refusal().unwrap_or_default());
                one.refused = Some(Note::doubt(Reason::HiddenSign, text.trim_end()));
            }
        }
    }

    pub(super) fn with_numbers(
        &self,
        row: usize,
        mut numbers: Vec<String>,
        unread: Option<&str>,
        asked: &mut [Asked],
    ) {
        let separate = cut::lone_number(self.cell(row, self.columns.rs));
        if let Some(number) = &separate
            && !numbers.contains(number)
        {
            numbers.push(number.clone());
        }
        add_numbers(&numbers, separate.as_deref(), unread, asked);
        if separate.is_some() && self.is_raised(row, [self.columns.rs, None]) {
            for one in asked {
                one.doubt(Reason::RaisedText, RAISED);
            }
        }
    }

    /// The number is the entire question. The rest of the row still has to agree.
    pub(super) fn number(&self, row: usize, names: Names<'_>, number: String) -> Asked {
        let mut asked = self.standalone(row, names, "the rs number");
        let mut evidence = self.columns.alleles.read(self.sheet, row);
        if let Some(bases) = evidence.as_mut()
            && let Some(name) = bases.question()
        {
            asked.include_number(name, &number, true);
            asked.on_genome = Some(OnGenome {
                has_bases: true,
                is_said: self.is_build_said,
            });
            bases.sent = true;
        } else {
            asked.name = Some(number);
        }
        if evidence.as_ref().is_none_or(|bases| !bases.has_pair()) {
            asked.doubt(
                Reason::NotCompared,
                "Read from the rs number alone. It can stand for other changes too.",
            );
        }
        asked.evidence = evidence;
        asked
    }

    fn standalone(&self, row: usize, names: Names<'_>, what: &str) -> Asked {
        let genes = columns::genes_in_column(names.gene);
        let mut asked = Asked {
            gene: self.on.gene.clone(),
            named: self.whose.named(row, names),
            class: self.cell(row, self.columns.class).to_owned(),
            ..Asked::default()
        };
        if !is_nothing(names.gene) {
            match genes {
                Ok(genes) if genes.len() == 1 => {
                    asked.say_other_name(names.gene, &genes.concat());
                    asked.gene = genes.into_iter().next();
                }
                Err(date) => asked.doubt(Reason::UnknownGene, date),
                _ => asked.doubt(
                    Reason::NotCompared,
                    "The gene cell doesn't give one clear name.",
                ),
            }
        }
        asked.named.extend(self.whose.rivals(row, &asked));
        if !is_nothing(names.transcript) || self.on.transcript.is_some() {
            asked.doubt(
                Reason::NotCompared,
                format!("The transcript wasn't compared with {what}."),
            );
        }
        asked
    }

    fn whole_cell(&self, row: usize, names: Names<'_>, dna: &str, protein: &str) -> Option<Asked> {
        let column = match (is_nothing(dna), is_nothing(protein)) {
            (true, true) => self.columns.rs,
            (false, true) => self.columns.dna,
            (true, false) => self.columns.protein,
            (false, false) => None,
        }?;
        let cell = self.cell(row, Some(column));
        if let Some(number) = cut::lone_number(cell) {
            let mut asked = self.number(row, names, number);
            if self.columns.rs == Some(column) && self.sheet.is_raised(row, column) {
                asked.doubt(Reason::RaisedText, RAISED);
            }
            return Some(asked);
        }
        if !self.sheet.has(row, column, Fact::Whole)
            || !columns::allows_whole(self.sheet.cell(self.columns.header, column))
        {
            return None;
        }
        let mut asked = self.standalone(row, names, "this name");
        asked.name = Some(cell.trim().to_owned());
        // A region name already ends in its own number.
        if let Some(number) = cell
            .split_whitespace()
            .next_back()
            .and_then(cut::lone_number)
        {
            if let Some(other) = cut::lone_number(self.cell(row, self.columns.rs))
                && number != other
            {
                return Some(Asked::refused(
                    Reason::NotCompared,
                    "The row has more than one number. Give one rs number for the change.",
                ));
            }
        } else {
            self.with_numbers(row, Vec::new(), None, std::slice::from_mut(&mut asked));
        }
        Some(asked)
    }

    /// A star name cell, joined (`CYP2C9*3`) or bare (`*3`) beside a gene column.
    fn star_cell(&self, row: usize, names: Names<'_>, dna: &str, protein: &str) -> Option<Asked> {
        if is_nothing(dna) {
            return None;
        }
        let mut numbers = Vec::new();
        let _ = take_numbers(dna, &mut numbers);
        if let Some(star) = cut::cell_star_name(dna) {
            let own_names = if names.of.gene_above {
                Names { gene: "", ..names }
            } else {
                names
            };
            return Some(self.star(row, own_names, star, false, numbers, protein));
        }
        if !numbers.is_empty()
            && self
                .columns
                .dna
                .is_some_and(|at| columns::says_rs(self.sheet.cell(self.columns.header, at)))
        {
            return None;
        }
        let allele = cut::cell_star_allele(dna)?;
        Some(self.bare_star(row, names, &allele, numbers, protein))
    }

    pub(super) fn bare_star(
        &self,
        row: usize,
        names: Names<'_>,
        allele: &str,
        numbers: Vec<String>,
        protein: &str,
    ) -> Asked {
        let gene_cell = if is_nothing(names.gene) {
            ""
        } else {
            names.gene
        };
        let genes = columns::genes_in_column(gene_cell);
        let table_gene = genes
            .as_ref()
            .ok()
            .filter(|genes| genes.len() == 1)
            .and_then(|genes| genes.first())
            .cloned();
        let (gene, from_above) = if !gene_cell.is_empty() && !names.of.gene_above {
            match table_gene.filter(|gene| is_gene(gene)) {
                Some(gene) => (gene, false),
                None => {
                    return Asked {
                        refused: Some(no_gene(genes, names.gene, None, &Asked::default())),
                        ..Asked::default()
                    };
                }
            }
        } else if let Some(on_gene) = &self.on.gene {
            (on_gene.clone(), false)
        } else if names.of.gene_above
            && let Some(gene) = table_gene.filter(|gene| is_gene(gene))
        {
            (gene, true)
        } else {
            return Asked {
                refused: Some(no_gene(genes, names.gene, None, &Asked::default())),
                ..Asked::default()
            };
        };
        self.star(
            row,
            names,
            format!("{gene}{allele}"),
            from_above,
            numbers,
            protein,
        )
    }

    pub(super) fn star(
        &self,
        row: usize,
        names: Names<'_>,
        star: String,
        from_above: bool,
        mut numbers: Vec<String>,
        protein: &str,
    ) -> Asked {
        if let Some(note) = self.star_refusal(row) {
            return Asked::refused(Reason::NoChange, note);
        }
        let transcript_compared = self
            .columns
            .transcript
            .is_some_and(|at| self.others.columns.dna.contains(&at))
            && read_changes(names.transcript).found.iter().any(|one| {
                one.address.is_none() && one.problem.is_none() && one.change.starts_with(['c', 'n'])
            });
        let standalone_names = if transcript_compared {
            Names {
                transcript: "",
                ..names
            }
        } else {
            names
        };
        let mut asked = self.standalone(row, standalone_names, "the star name");
        asked.is_star = true;
        asked.name = Some(star);
        asked.evidence = self.columns.alleles.read(self.sheet, row);
        if from_above {
            asked.says(Reason::FromAbove, GENE_ABOVE);
            asked.notes.extend(self.whose.doubt(None, names, false));
        }
        let protein = take_numbers(protein, &mut numbers);
        if !is_nothing(&protein) {
            let read = read_proteins(&protein, self.columns.bare_protein);
            let unread = read.unread.filter(|text| !text.contains(is_hidden));
            match read.found.as_slice() {
                [only] => {
                    if let Ok(parsed) = protein_of(Some(only), &mut asked) {
                        asked.star_protein = parsed;
                    }
                }
                [] if unread.is_none() => {
                    asked.doubt(
                        Reason::NotCompared,
                        format!(
                            "'{}' in the protein column wasn't compared.",
                            shown(protein.trim())
                        ),
                    );
                }
                [] => {}
                _ => {
                    asked.doubt(
                        Reason::NotCompared,
                        "The row has more than one protein change, so they weren't compared.",
                    );
                }
            }
            if read.found.len() <= 1
                && let Some(unread) = unread
            {
                asked.doubt(
                    Reason::UnreadWord,
                    format!(
                        "'{}' in the cell wasn't read, so see whether it changes the meaning.",
                        shown(&unread)
                    ),
                );
            }
        }
        self.with_numbers(row, numbers, None, std::slice::from_mut(&mut asked));
        asked
    }

    fn read(&self, row: usize, names: Names<'_>) -> Vec<Asked> {
        let readable = |at: &usize| !self.held_star(row, *at);
        let dna = self.cell(row, self.columns.dna.filter(readable));
        let protein = self.cell(row, self.columns.protein.filter(readable));
        let is_heading = |column: Option<usize>, cell: &str| {
            !cell.is_empty() && cell == self.cell(self.columns.header, column)
        };
        if is_heading(self.columns.dna, dna) || is_heading(self.columns.protein, protein) {
            return Vec::new();
        }
        if cut::is_star_pair(dna)
            || cut::is_star_pair(protein)
                && !(is_nothing(dna)
                    && self.columns.bare_protein
                    && cut::is_stop_loss_list(protein))
        {
            return vec![Asked::refused(Reason::NoChange, STAR_PAIR)];
        }
        if let Some(asked) = self.star_cell(row, names, dna, protein) {
            return vec![asked];
        }
        if let Some(asked) = self.whole_cell(row, names, dna, protein) {
            return vec![asked];
        }
        // The changes are read as if no rs number stood beside them, so that it can hide none of them.
        let mut numbers = Vec::new();
        let [dna, protein] = [dna, protein].map(|cell| take_numbers(cell, &mut numbers));
        let (dna, protein) = (&*dna, &*protein);
        let is_swapped = changes(dna).is_empty()
            && !read_proteins(dna, false).found.is_empty()
            && !changes(protein).is_empty();
        let (dna, protein) = if is_swapped {
            (protein, dna)
        } else {
            (dna, protein)
        };
        let own = read_changes(dna);
        if !own.found.is_empty() {
            let beside = read_proteins(protein, self.columns.bare_protein);
            let unread = own.unread.or(beside.unread);
            let unread = unread.filter(|text| !text.contains(is_hidden));
            let unread = unread.map(|text| {
                format!(
                    "'{}' in the cell wasn't read, so see whether it changes the meaning.",
                    shown(&text)
                )
            });
            let beside = beside.found;
            let differ = differ(&own.found, &beside);
            let found = pair(own.found, &beside);
            let mut asked = self.asked(row, names, &found, beside.len());
            for one in &mut asked {
                if is_swapped {
                    one.says(Reason::Swapped, SWAPPED);
                }
                one.notes.extend(differ.clone());
                if let Some(unread) = &unread {
                    one.doubt(Reason::UnreadWord, unread);
                }
            }
            self.with_numbers(row, numbers, None, &mut asked);
            return asked;
        }
        let only = if is_nothing(dna) {
            read_only_proteins(protein, self.columns.bare_protein)
        } else {
            read_proteins(dna, false)
        };
        if !only.found.is_empty() {
            let found: Vec<_> = only.found.into_iter().map(Found::only).collect();
            let mut asked = self.asked(row, names, &found, 0);
            self.with_numbers(row, numbers, only.unread.as_deref(), &mut asked);
            return asked;
        }
        if is_nothing(dna) && numbers.is_empty() {
            return Vec::new();
        }
        vec![no_change(dna, !numbers.is_empty())]
    }

    fn asked(&self, row: usize, names: Names<'_>, found: &[Found], beside: usize) -> Vec<Asked> {
        let class = self.cell(row, self.columns.class);
        let classes: Vec<_> = class.split([';', ',', '\n']).map(str::trim).collect();
        let ask = |(at, one): (usize, &Found)| {
            let mut asked = self.ask_for(row, names, one, at, found.len());
            asked.class = match found.len() {
                1 => class.to_owned(),
                count if count == classes.len() => {
                    classes.get(at).copied().unwrap_or_default().to_owned()
                }
                _ => {
                    asked.shares_class = true;
                    class.to_owned()
                }
            };
            if beside > 0 && found.iter().all(|one| one.protein.is_none()) {
                let plural = |count: usize| if count == 1 { "" } else { "s" };
                let text = format!(
                    "The row has {} DNA change{} and {beside} protein change{}, so the protein changes weren't compared.",
                    found.len(),
                    plural(found.len()),
                    plural(beside)
                );
                asked.doubt(Reason::NotCompared, text);
            }
            asked
        };
        found.iter().enumerate().map(ask).collect()
    }

    /// The name for one of `of` changes, and what puts the gene of its row in doubt.
    pub(super) fn ask_for(
        &self,
        row: usize,
        names: Names<'_>,
        one: &Found,
        at: usize,
        of: usize,
    ) -> Asked {
        let before = self.whose.gene_before(one.before.as_deref());
        let names = self.whose.names_of(before, names);
        let mut asked = self.ask(names, one, at, of, before);
        asked.named = if asked.is_own {
            let before = before.map(|gene| ("The row".to_owned(), gene.to_owned()));
            before.into_iter().collect()
        } else {
            self.whose.named(row, names)
        };
        asked.named.extend(self.whose.rivals(row, &asked));
        let has = |text: &str| asked.notes.iter().any(|note| note.text == text);
        let is_transcript = has(TRANSCRIPT_ABOVE);
        if is_transcript || has(GENE_ABOVE) {
            let doubt = self
                .whose
                .doubt(one.before.as_deref(), names, is_transcript);
            asked.notes.extend(doubt);
        }
        asked
    }

    /// What speaks for the build of a place, if its chromosome doesn't say it. The mitochondrial
    /// sequence is the same on both builds.
    fn on_genome(&self, reference: &str, one: &Found) -> Option<OnGenome> {
        let has_build = !reference.starts_with("chr") || reference.starts_with("chrM");
        (!has_build).then_some(OnGenome {
            has_bases: one.has_bases,
            is_said: self.is_build_said,
        })
    }

    // An address must reach the service exactly as printed, even beside a protein.
    fn printed(
        &self,
        mut asked: Asked,
        one: &Found,
        address: super::Address,
        protein: Option<String>,
    ) -> Asked {
        if self.columns.four.is_none() && !self.columns.bare_address && address.build.is_none() {
            let heading = shown(self.cell(self.columns.header, self.columns.dna));
            asked.refused = Some(unreadable(format!(
                "This could be an identifier in '{heading}'. Choose it with --dna-column to look it up."
            )));
            return asked;
        }
        asked.name = Some(one.change.clone());
        asked.is_own = true;
        let is_mt = self.columns.four.is_some()
            && (one.change.starts_with("MT-") || one.change.starts_with("chrM:"));
        asked.on_genome = (!is_mt).then_some(OnGenome {
            has_bases: true,
            is_said: self.is_build_said || address.build.is_some(),
        });
        if let Some(protein) = protein {
            asked.doubt(
                Reason::NotCompared,
                format!(
                    "The protein change '{}' beside the address wasn't compared.",
                    shown(&protein)
                ),
            );
        }
        asked
    }

    /// The name for one change, with the most exact place that the row gives. `beside` is the gene
    /// that stands with it.
    pub(super) fn ask(
        &self,
        names: Names<'_>,
        one: &Found,
        at: usize,
        of: usize,
        beside: Option<&str>,
    ) -> Asked {
        let mut asked = Asked {
            only_protein: one.change.is_empty(),
            refused: one.problem.clone().map(unreadable),
            ..Asked::default()
        };
        if asked.refused.is_some() {
            // A malformed second change can still carry a conflicting reference.
            asked.build = one.reference.as_deref().and_then(super::Address::reference);
            return asked;
        }
        let Ok(known) = protein_of(one.protein.as_deref(), &mut asked) else {
            return asked;
        };
        let before = beside.map(str::to_owned);
        let gene = names.gene;
        let genes = columns::genes_in_column(if is_nothing(gene) { "" } else { gene });
        let table_gene = genes.iter().find_map(|genes| share(genes, at, of).cloned());
        asked.gene = table_gene.clone().or_else(|| before.clone());
        if let Some(today) = &table_gene {
            asked.say_other_name(gene, today);
        }
        if let Some(address) = one.address {
            return self.printed(asked, one, address, known);
        }
        let in_row = accessions(names.transcript);
        let in_gene = accessions(names.gene);
        let fits = |name: &&String| match one.change.chars().next() {
            Some('g' | 'm') => is_chromosome(name),
            _ => is_transcript(name),
        };
        let usable = |names: &[String]| {
            let usable: Vec<_> = names.iter().filter(fits).cloned().collect();
            share(&usable, at, of).cloned()
        };
        let own = one.reference.as_ref().filter(fits).cloned();
        let from_row = own.is_none().then(|| usable(&in_row)).flatten();
        if from_row.is_some() && names.of.transcript_above {
            asked.says(Reason::FromAbove, TRANSCRIPT_ABOVE);
        }
        let on = self.on.transcript.clone().filter(|name| fits(&name));
        let from_gene = (own.is_none() && from_row.is_none())
            .then(|| usable(&in_gene))
            .flatten();
        if from_gene.is_some() && names.of.gene_above {
            asked.says(Reason::FromAbove, GENE_ABOVE);
        }
        let own_gene = table_gene.as_ref().filter(|_| !names.of.gene_above);
        let own_gene = own_gene.or(before.as_ref()).filter(|gene| is_gene(gene));
        asked.is_own = own_gene.is_some()
            || own.is_some()
            || from_row.is_some() && !names.of.transcript_above
            || from_gene.is_some() && !names.of.gene_above;
        let reference = own.or(from_row).or(from_gene).or(on);
        let change = [one.change.as_str(), known.as_deref().unwrap_or_default()];
        let change = change.join(" ").trim().to_owned();
        if let Some(reference) = reference.filter(|_| !asked.only_protein) {
            asked.on_genome = self.on_genome(&reference, one);
            asked.name = Some(format!("{reference}:{change}"));
            return asked;
        }
        if one.change.starts_with(['g', 'm']) {
            let kind = one.change.get(..1).unwrap_or_default();
            let text = format!("A {kind}. change needs its chromosome, such as NC_000007.14.");
            asked.refused = Some(Note::doubt(Reason::NoChromosome, text));
            return asked;
        }
        let unused = one.reference.iter().chain(&in_row).chain(&in_gene);
        asked.unused = marked_once(unused);
        let gene = own_gene.cloned().or_else(|| self.on.gene.clone());
        let gene = gene.or(table_gene).or(before);
        if let Some(gene) = gene.as_ref().filter(|gene| is_gene(gene)) {
            if names.of.gene_above && self.on.gene.is_none() {
                asked.says(Reason::FromAbove, GENE_ABOVE);
            }
            asked.name = Some(format!("{gene} {change}"));
        } else {
            let word = one.before.as_deref().filter(|_| gene.is_none());
            asked.refused = Some(no_gene(genes, names.gene, word, &asked));
        }
        asked
    }
}

/// Names for a note, each once.
fn marked_once<'n>(names: impl Iterator<Item = &'n String>) -> Vec<String> {
    let mut found = Vec::new();
    for name in names.map(|name| marked(name)) {
        if !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// The protein change of a cell written anew, if it is one that we can read. An error means that
/// nothing is left to ask for, and `asked` says why.
fn protein_of(name: Option<&str>, asked: &mut Asked) -> Result<Option<String>, ()> {
    let Some(name) = name else {
        return Ok(None);
    };
    if let Some(read) = grammar::protein(name.trim_start_matches("p.")) {
        return Ok(Some(format!("p.{}", read.text)));
    }
    let odd = if name.contains("ins") {
        format!(
            "'{}' could hold a name, so it wasn't sent. Write an insertion as in D770_N771insSVD or Asp770_Asn771insSerValAsp. It wasn't read",
            shown(name)
        )
    } else {
        format!(
            "'{}' has signs that we don't know in a protein change, so it wasn't sent",
            shown(name)
        )
    };
    if asked.only_protein {
        asked.refused = Some(Note::doubt(Reason::NoChange, format!("{odd}.")));
        return Err(());
    }
    asked.doubt(Reason::NotCompared, format!("{odd} or compared."));
    Ok(None)
}

/// Why a row can't be asked for by a gene.
fn no_gene(
    genes: Result<Vec<String>, String>,
    cell: &str,
    before: Option<&str>,
    asked: &Asked,
) -> Note {
    let transcript = "or a transcript such as NM_004333.6";
    let (reason, text) = match (genes, asked.unused.as_slice()) {
        (Err(date), _) => (Reason::UnknownGene, date),
        (Ok(genes), _) if genes.len() > 1 => (
            Reason::OtherGene,
            format!("The row names several genes: {}.", genes.join(", ")),
        ),
        (Ok(genes), _) if !genes.is_empty() || !is_nothing(cell) && accessions(cell).is_empty() => {
            let name = shown(genes.first().map_or(cell, String::as_str));
            let mut genes = genes_called(name.trim(), true);
            let more = genes.split_off(genes.len().min(6)).len();
            let why = match (genes.len(), more) {
                (0 | 1, _) => "isn't a gene name that we know".to_owned(),
                (_, 0) => format!("can mean {}", genes.join(" or ")),
                _ => format!("can mean {} and {more} more", genes.join(" or ")),
            };
            (
                Reason::UnknownGene,
                format!(
                    "'{name}' {why}, so it wasn't sent. Write the official one, which genenames.org finds, {transcript}."
                ),
            )
        }
        (Ok(_), _) if asked.only_protein => (Reason::NoGene, ONLY_PROTEIN.to_owned()),
        (Ok(_), []) => match before {
            Some(word) if word.chars().any(char::is_alphanumeric) => (
                Reason::UnknownGene,
                format!(
                    "'{}' before the change isn't a gene name that we know, so nothing was sent. If it is one, give the row the official name, which genenames.org finds, {transcript}.",
                    shown(word)
                ),
            ),
            _ => (Reason::NoGene, NO_GENE.to_owned()),
        },
        (Ok(_), [name]) if !name.contains('.') => (
            Reason::NoGene,
            format!("{name} has no version, and the row names no gene."),
        ),
        (Ok(_), [name]) => (
            Reason::NoGene,
            format!("{name} can't be looked up, and the row names no gene."),
        ),
        (Ok(_), names) => (
            Reason::NoGene,
            format!(
                "The row names several transcripts, {}, and no gene.",
                names.join(", ")
            ),
        ),
    };
    Note::doubt(reason, text)
}

/// Say where a protein change beside the DNA change isn't the one in the protein column.
fn differ(found: &[Found], beside: &[String]) -> Option<Note> {
    let pairs = found
        .iter()
        .filter_map(|one| one.protein.as_ref())
        .zip(beside);
    let is_paired = found.len() == beside.len() && found.iter().all(|one| one.protein.is_some());
    let pairs = pairs.filter(|_| is_paired);
    let said = pairs.map(|(own, other)| (same_protein(own, other), own, other));
    let said: Vec<_> = said.collect();
    let find = |wanted: Option<bool>| said.iter().find(|(is_same, ..)| *is_same == wanted);
    let (is_same, own, other) = find(Some(false)).or_else(|| find(None))?;
    let text = format!(
        "The row has two protein changes, {} and {}. Only the first was compared.",
        shown(own),
        shown(other)
    );
    Some(Note {
        is_doubt: is_same.is_some(),
        ..Note::says(Reason::NotCompared, text)
    })
}

/// Give each DNA change its protein change from the other column, if there are as many. The same
/// change on both copies counts once.
pub(super) fn pair(mut found: Vec<Found>, beside: &[String]) -> Vec<Found> {
    let give = |found: &mut Vec<Found>| {
        if found.len() == beside.len() && found.iter().all(|one| one.protein.is_none()) {
            for (one, protein) in found.iter_mut().zip(beside) {
                one.protein = Some(protein.clone());
            }
        }
    };
    give(&mut found);
    let mut once: Vec<Found> = Vec::new();
    for one in found {
        if !once.contains(&one) {
            once.push(one);
        }
    }
    give(&mut once);
    once
}

impl Questions {
    /// The changes of all rows.
    pub(super) fn changes(&self) -> impl Iterator<Item = &Asked> {
        self.changes_in(0..self.rows.len())
    }

    pub(super) fn changes_in(&self, rows: Range<usize>) -> impl Iterator<Item = &Asked> {
        let rows = self.rows.get(rows).unwrap_or_default().iter();
        rows.flat_map(|row| match row {
            Row::Changes(asked) => asked.as_slice(),
            _ => &[],
        })
    }

    /// The changes of the tables on this genome build.
    pub(super) fn changes_on(&self, build: &str) -> impl Iterator<Item = &Asked> {
        self.tables.iter().flat_map(move |table| {
            self.changes_in(table.from..table.end)
                .filter(move |one| one.build.unwrap_or(&table.build) == build)
        })
    }

    /// The genome builds of the tables, each once.
    pub(super) fn builds(&self) -> Vec<&str> {
        let mut builds: Vec<&str> = Vec::new();
        for table in &self.tables {
            if !builds.contains(&table.build.as_str()) {
                builds.push(&table.build);
            }
        }
        for build in self.changes().filter_map(|one| one.build) {
            if !builds.contains(&build) {
                builds.push(build);
            }
        }
        builds
    }

    /// The table that a row, counted from 0, belongs to.
    pub(super) fn table_of(&self, row: usize) -> Option<&Table> {
        let at = self.tables.partition_point(|table| table.end <= row);
        self.tables.get(at)
    }

    /// Every name once, in the order of the file.
    pub fn names(&self) -> Vec<String> {
        each_once(self.changes()).cloned().collect()
    }

    /// The changes of each row with its number in the file, counted from 1.
    pub fn rows(&self) -> impl Iterator<Item = (usize, &[Asked])> {
        let rows = self.rows.iter().enumerate();
        rows.filter_map(|(row, asked)| match asked {
            Row::Changes(asked) => Some((row + 1, asked.as_slice())),
            _ => None,
        })
    }

    /// The same questions for one row alone, counted from 1.
    pub fn only(&self, row: usize) -> Self {
        let rows = self.rows.iter().enumerate();
        let rows = rows.map(|(at, of)| match of {
            Row::Changes(_) if at + 1 != row => Row::Outside,
            of => of.clone(),
        });
        Self {
            with_address: self.with_address,
            tables: self.tables.clone(),
            rows: rows.collect(),
            is_whole: self.is_whole,
            corrected: BTreeMap::new(),
        }
    }

    /// For each table: how many of its rows below the headings aren't empty, how many changes they
    /// name, and whether a person or the file itself names its genome build.
    pub fn about_tables(&self) -> impl Iterator<Item = (usize, usize, bool)> {
        self.tables.iter().map(|table| {
            let rows = self.rows.get(table.from..table.end).unwrap_or_default();
            let rows = rows.iter().filter(|row| matches!(row, Row::Changes(_)));
            let changes = self.changes_in(table.from..table.end);
            let changes = changes.filter(|one| one.name.is_some()).count();
            (rows.count(), changes, table.is_build_said)
        })
    }

    /// The changes of one row, counted from 0.
    pub fn asked(&self, row: usize) -> &[Asked] {
        match self.rows.get(row) {
            Some(Row::Changes(asked)) => asked,
            _ => &[],
        }
    }

    /// The row after the last one of each table, counted from 0.
    pub fn ends(&self) -> Vec<usize> {
        self.tables.iter().map(|table| table.end).collect()
    }

    /// Whether one choice for a table, counted from 0, can settle this reason for all of its rows.
    /// One transcript can't, if the table asks for several genes by their names.
    pub fn is_settled_at_once(&self, table: usize, reason: Reason) -> bool {
        let Some(table) = self.tables.get(table) else {
            return false;
        };
        let by_gene = |one: &'_ Asked| {
            let (gene, _) = one.name.as_deref()?.split_once(' ')?;
            (!gene.contains(':')).then(|| gene.to_owned())
        };
        let mut genes = self.changes_in(table.from..table.end).filter_map(by_gene);
        let is_on_transcript =
            matches!(reason, Reason::DefaultTranscript | Reason::OtherTranscript);
        reason.settled_by().is_some()
            && reason.helps_on(&table.build)
            && (!is_on_transcript
                || genes
                    .next()
                    .is_none_or(|first| genes.all(|gene| gene == first)))
    }

    /// How many of these rows, counted from 0 and in their order, have a variant.
    pub fn count_with_variant(&self, rows: &[usize]) -> usize {
        let has_variant = |row: &&usize| matches!(self.rows.get(**row), Some(Row::Changes(asked)) if !asked.is_empty());
        rows.iter().filter(has_variant).count()
    }

    /// The first row of headings, counted from 1.
    pub fn header_row(&self) -> usize {
        let first = self.tables.first();
        first.map_or(1, |table| table.columns.header + 1)
    }

    /// Why nothing can be asked for the whole file, if that is so.
    pub fn refusal(&self) -> Option<Refusal> {
        let mut refused = self
            .tables
            .iter()
            .filter_map(|table| table.refusal.as_ref());
        let all = self.tables.iter().all(|table| table.refusal.is_some());
        if (self.is_whole || all)
            && let Some(refusal) = refused.next()
        {
            return Some(refusal.clone());
        }
        if self.changes().next().is_none() {
            return Some(columns::no_changes());
        }
        needs_gene(self.changes())
    }

    pub(super) fn address_columns(&self, table: &Table) -> Option<[usize; 4]> {
        if let Some(four) = table.columns.four {
            return Some(four.cells);
        }
        table.columns.alleles.address_columns().filter(|_| {
            self.changes_in(table.from..table.end)
                .any(|asked| asked.evidence.as_ref().is_some_and(|bases| bases.sent))
        })
    }

    /// What some row needs beside its place or number. The end is sent only for a `-`.
    fn beside_address(&self, table: &Table, sheet: &Sheet) -> Vec<(Use, usize)> {
        let checked = |column| (Use::Checked, column);
        let rows = || table.columns.header + 1..table.end;
        let ends = table.habits.ends.iter().copied().map(checked);
        let Some(four) = table.columns.four else {
            let (of, sent) = (table.columns.alleles, self.address_columns(table));
            let mut asked = self.changes_in(table.from..table.end);
            let is_read = asked.any(|one| one.evidence.is_some());
            let bases = [of.reference, of.alternate, of.effect, of.other].into_iter();
            let is_own = |at: &usize| is_read && sent.is_none_or(|sent| !sent.contains(at));
            let other = bases.flatten().filter(is_own).map(checked);
            return other.chain(ends.filter(|_| sent.is_some())).collect();
        };
        let cell = |row, column| sheet.cell(row, column).trim();
        let builds = four.builds.into_iter().flatten().map(|at| {
            let is_named = rows().any(|row| build_in_cell(cell(row, at)).is_some());
            (if is_named { Use::Build } else { Use::Checked }, at)
        });
        let [_, position, bases @ ..] = four.cells;
        let has_dash = rows().any(|row| {
            !is_nothing(cell(row, position)) && bases.iter().any(|at| cell(row, *at) == "-")
        });
        let sent = four.end.filter(|_| has_dash);
        let strand = four.strand.filter(|_| four.is_maf || has_dash);
        let others = strand.into_iter().chain(four.first_allele).map(checked);
        let other = ends.filter(|&(_, at)| Some(at) != sent);
        let ends = sent.map(|at| (Use::Place, at)).into_iter().chain(other);
        ends.chain(builds).chain(others).collect()
    }

    /// The columns that were taken from each table in the file.
    pub fn tables<'a>(&'a self, sheet: &'a Sheet) -> impl Iterator<Item = Taken<'a>> {
        self.tables.iter().map(|table| {
            let of = &table.columns;
            let named = |column: usize| (sheet.cell(of.header, column), column + 1);
            let dna_use = if of.dna.is_some_and(|at| only_rs(sheet, table, at)) {
                Use::Rs
            } else if of.dna.is_some_and(|at| only_star(sheet, table, at)) {
                Use::Star
            } else {
                Use::Dna
            };
            let columns = [
                (Use::Gene, of.gene),
                (Use::Transcript, of.transcript),
                (dna_use, of.dna),
                (Use::Protein, of.protein),
                (Use::Class, of.class),
                (Use::Rs, of.rs),
            ];
            let columns = columns.into_iter().filter_map(|(what, column)| {
                let (heading, number) = named(column?);
                Some((what, heading, number))
            });
            let address = self.address_columns(table);
            let places = address.into_iter().flatten().map(|at| (Use::Place, at));
            let places: Vec<_> = places.chain(self.beside_address(table, sheet)).collect();
            let parts = places.iter().map(|&(what, column)| {
                let (heading, number) = named(column);
                (what, heading, number)
            });
            let columns = columns.chain(parts);
            let refusal = table.refusal.clone();
            Taken {
                rows: table.from + 1..table.end + 1,
                header_row: of.header + 1,
                columns: columns.collect(),
                left_out: table
                    .others
                    .columns
                    .all()
                    .into_iter()
                    .filter(|(column, _)| places.iter().all(|(_, at)| at != column))
                    .map(|(column, holds)| {
                        let (heading, number) = named(column);
                        LeftOut {
                            heading,
                            number,
                            holds,
                        }
                    })
                    .collect(),
                build: &table.build,
                refusal: refusal.or_else(|| needs_gene(self.changes_in(table.from..table.end))),
            }
        })
    }
}

/// Whether column `at` of `table` holds only rs numbers, with no DNA, place, protein, star or
/// other whole-cell changes.
fn only_rs(sheet: &Sheet, table: &Table, at: usize) -> bool {
    let heading = sheet.cell(table.columns.header, at);
    let allows_whole = columns::allows_whole(heading);
    let mut has_rs = false;
    for row in table.columns.header + 1..table.end {
        let cell = sheet.cell(row, at);
        if !cell.is_empty() && cell == heading {
            continue;
        }
        if sheet.has(row, at, Fact::Change)
            || sheet.has(row, at, Fact::MarkedProtein)
            || sheet.has(row, at, Fact::Star)
            || !columns::says_rs(heading) && sheet.has(row, at, Fact::BareStar)
            || (!sheet.has(row, at, Fact::Rs) && sheet.has(row, at, Fact::Whole) && allows_whole)
        {
            return false;
        }
        has_rs |= sheet.has(row, at, Fact::Rs);
    }
    has_rs
}

/// Whether column `at` of `table` holds only star names, with no DNA, place, protein, rs or other
/// whole-cell changes.
fn only_star(sheet: &Sheet, table: &Table, at: usize) -> bool {
    let heading = sheet.cell(table.columns.header, at);
    let allows_whole = columns::allows_whole(heading);
    let bare_ok =
        (table.columns.gene.is_some() || table.on.gene.is_some()) && !columns::says_rs(heading);
    let mut has_star = false;
    for row in table.columns.header + 1..table.end {
        let cell = sheet.cell(row, at);
        if !cell.is_empty() && cell == heading {
            continue;
        }
        let is_star =
            sheet.has(row, at, Fact::Star) || bare_ok && sheet.has(row, at, Fact::BareStar);
        if sheet.has(row, at, Fact::Change)
            || sheet.has(row, at, Fact::MarkedProtein)
            || sheet.has(row, at, Fact::Rs)
            || (!is_star && sheet.has(row, at, Fact::Whole) && allows_whole)
        {
            return false;
        }
        has_star |= is_star;
    }
    has_star
}

/// The names of some changes, each once and in their order.
pub(super) fn each_once<'q>(
    asked: impl Iterator<Item = &'q Asked>,
) -> impl Iterator<Item = &'q String> {
    let mut seen = BTreeSet::new();
    let names = asked.filter_map(|one| one.name.as_ref());
    names.filter(move |name| seen.insert(*name))
}

/// Say that a table needs a gene, if nothing can be asked and a row lacks one.
fn needs_gene<'q>(asked: impl Iterator<Item = &'q Asked>) -> Option<Refusal> {
    let mut lacks = false;
    for one in asked {
        if one.name.is_some() {
            return None;
        }
        lacks |= matches!(one.refusal(), Some(NO_GENE | ONLY_PROTEIN));
    }
    lacks.then(|| Refusal {
        message: "The table names no gene and no transcript.".to_owned(),
        missing: Some(Missing::Gene),
    })
}

/// What a column is for.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Use {
    /// The gene.
    Gene,
    /// The transcript.
    Transcript,
    /// The DNA change.
    Dna,
    /// The protein change.
    Protein,
    /// The table's own classification.
    Class,
    /// A column of rs numbers.
    Rs,
    /// A column of star names.
    Star,
    /// Part of a genomic address.
    Place,
    /// It names the genome build, which goes with each question.
    Build,
    /// It is only checked, such as the strand beside a place.
    Checked,
}

impl Use {
    /// Columns a person can select.
    pub const ALL: [Self; 5] = [
        Self::Gene,
        Self::Transcript,
        Self::Dna,
        Self::Protein,
        Self::Class,
    ];

    /// What it is called in a sentence.
    pub fn name(self) -> &'static str {
        match self {
            Self::Gene => "Gene",
            Self::Transcript => "Transcript",
            Self::Dna => "DNA change",
            Self::Protein => "Protein change",
            Self::Class => "Classification",
            Self::Rs => "rs number",
            Self::Star => "Star name",
            Self::Place => "Genomic address",
            Self::Build => "Build",
            Self::Checked => "Only checked",
        }
    }
}

/// What was taken from a table.
#[derive(Clone, Debug)]
pub struct Taken<'a> {
    /// Its rows in the file with whatever stands above its headings, counted from 1.
    pub rows: Range<usize>,
    /// The row of the headings, counted from 1.
    pub header_row: usize,
    /// What each column is for, its heading and its number.
    pub columns: Vec<(Use, &'a str, usize)>,
    /// Other columns with variants, which weren't asked for.
    pub left_out: Vec<LeftOut<'a>>,
    /// The genome build that it is read on.
    pub build: &'a str,
    /// Why nothing can be asked for it, if that is so.
    pub refusal: Option<Refusal>,
}
