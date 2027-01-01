//! Which columns hold the gene, the transcript, the changes and the table's own classification.

use super::{
    super::vcf::NOTE_COLUMN,
    Missing, Refusal, Use,
    alleles::{Four, read_four},
    beside::{Beside, Number},
    builds::{build_of, glued, without_build},
    cut::{
        changes, gene_words, has_code, has_other_meaning, has_small, is_date, proteins, shown,
        symbols, take_numbers,
    },
    facts::{Fact, Facts},
    genes::{genes_called, got_number, is_gene},
    hidden::plain,
    place::{Place, is_chromosome, only_number, read},
    sheet::Sheet,
    verdict,
};
use std::collections::{BTreeMap, BTreeSet};

const NO_HEADINGS: &str =
    "The table has no headings above its first variant. Add a row with a heading for each column.";
const NO_CHANGES: &str =
    "The table has no column with DNA or protein changes, such as c.76A>T, p.Gly12Ser or rs334.";

pub(super) const RS_KEPT: &str = "A name such as RS1043 or rs001 can be a study's code for a person, so it stayed on your computer. If it is an rs number, write it in small letters and with no zero in front, as in rs1043.";

/// The cells whose rs numbers stay here, by row and column: the text without them, and the reason.
pub(super) type Codes = BTreeMap<(usize, usize), (String, String)>;

/// The columns that a person names, by heading, number or letter, and the row of the headings.
#[derive(Clone, Debug, Default)]
pub struct Choice {
    /// Column with the gene.
    pub gene: Option<String>,
    /// Column with the transcript.
    pub transcript: Option<String>,
    /// Column with the DNA change.
    pub dna: Option<String>,
    /// Column with the protein change.
    pub protein: Option<String>,
    /// Column with the table's own classification.
    pub class: Option<String>,
    /// Row of the headings, counted from 1.
    pub header_row: Option<usize>,
    /// Columns by their number, counted from 1. No heading is ever taken for one, and they go before
    /// those that are named above.
    pub places: BTreeMap<Use, usize>,
}

impl Choice {
    fn name(&self, of: Use) -> Option<&str> {
        match of {
            Use::Gene => &self.gene,
            Use::Transcript => &self.transcript,
            Use::Dna => &self.dna,
            Use::Protein => &self.protein,
            Use::Class => &self.class,
            Use::Rs | Use::Star | Use::Place | Use::Build | Use::Checked => return None,
        }
        .as_deref()
    }

    /// Whether a person chose the column for it.
    fn has(&self, of: Use) -> bool {
        self.places.contains_key(&of) || self.name(of).is_some()
    }

    /// Whether a person chose anything.
    pub(super) fn is_some(&self) -> bool {
        self.header_row.is_some() || Use::ALL.into_iter().any(|of| self.has(of))
    }

    /// The row that ended the star choice, if any. Only the chosen heading can renew it.
    pub(super) fn star_rows(&self, sheet: &Sheet, of: Columns, end: usize) -> Vec<Option<usize>> {
        let Some(at) = of.dna.filter(|_| of.chosen_dna) else {
            return Vec::new();
        };
        let same = heading_matches(sheet.cell(of.header, at));
        let by_name = self.dna.as_deref().is_some_and(&same);
        let gene_at = |row| of.gene.map_or("", |i| sheet.cell(row, i).trim());
        let mut stopped = None;
        let mut rows = Vec::new();
        for row in of.header + 1..end {
            let cell = sheet.cell(row, at).trim();
            let gene = gene_at(row);
            // Allele lists also hold combinations such as *13+*1.
            let data = cell.is_empty()
                && (gene.is_empty() || !sheet.row(row).iter().any(|head| says_star(head)))
                || matches!(cell.as_bytes(), [b'*', b'0'..=b'9', ..])
                || [Fact::Star, Fact::Change, Fact::Protein, Fact::Rs]
                    .into_iter()
                    .any(|fact| sheet.has(row, at, fact))
                || !gene.is_empty() && genes_called(gene, false) == [gene];
            let heading = says_gene(gene) || !gene.is_empty() && gene == gene_at(of.header);
            if heading || !data {
                stopped = (!(by_name && same(cell))).then_some(stopped.unwrap_or(row));
            }
            rows.push(stopped);
        }
        rows
    }

    /// The rs numbers that stay here. Capitals go only below a heading for rs numbers or in a chosen
    /// column, up to the first blank row or cell with something else.
    pub(super) fn kept_rs(&self, sheet: &Sheet, of: Columns, end: usize) -> Codes {
        let mut kept = Codes::new();
        for at in [of.dna, of.protein, of.rs].into_iter().flatten() {
            let head = sheet.cell(of.header, at);
            let same = heading_matches(head);
            let is_chosen = of.chosen_dna && of.dna == Some(at);
            let by_name = is_chosen && self.dna.as_deref().is_some_and(&same);
            let code = (of.header + 1..end).find(|&row| has_code(sheet.cell(row, at)));
            let note = code.map_or_else(|| RS_KEPT.to_owned(), |row| {
                let (cell, title) = (shown(sheet.cell(row, at)), shown(head));
                format!("'{cell}' in row {} isn't an rs number, because dbSNP writes none with a zero in front. So column '{title}' ({}) can hold a study's codes for people, and none of its rs numbers was sent. If the others are rs numbers, correct that cell.", row + 1, at + 1)
            });
            let mut is_open = is_chosen || says_rs(head);
            for row in of.header + 1..end {
                let (cell, mut numbers) = (sheet.cell(row, at), Vec::new());
                let rest = take_numbers(cell, &mut numbers);
                let has = |fact| sheet.has(row, at, fact);
                let is_data = super::is_nothing(&rest) || has(Fact::Change) || has(Fact::Protein);
                is_open &= is_data && texts(sheet, row).next().is_some();
                is_open |= by_name && same(cell);
                if !numbers.is_empty() && (code.is_some() || !is_open && !has_small(cell)) {
                    // Without its number a region would be another name.
                    let rest = if has(Fact::Whole) { "" } else { &rest };
                    kept.insert((row, at), (rest.to_owned(), note.clone()));
                }
            }
        }
        kept
    }

    /// The column that a person means.
    fn find(&self, sheet: &Sheet, header: usize, of: Use) -> Result<Option<usize>, Refusal> {
        if let Some(number) = self.places.get(&of) {
            let column = number.checked_sub(1).filter(|at| *at < sheet.width());
            let none = || Refusal::from(format!("The table has no column {number}."));
            return column.map(Some).ok_or_else(none);
        }
        self.name(of)
            .map(|wanted| named(sheet, header, wanted))
            .transpose()
    }
}

/// Where everything is. Rows and columns are counted from 0.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Columns {
    pub(super) header: usize,
    pub(super) gene: Option<usize>,
    pub(super) transcript: Option<usize>,
    pub(super) dna: Option<usize>,
    pub(super) protein: Option<usize>,
    pub(super) class: Option<usize>,
    /// The first populated rsID column beside the change.
    pub(super) rs: Option<usize>,
    pub(super) alleles: super::alleles::Alleles,
    pub(super) four: Option<Four>,
    /// Whether the column of the protein changes may write them without `p.`: its heading says that
    /// it holds them, or a person does.
    pub(super) bare_protein: bool,
    /// The heading or a column choice allows addresses without a build.
    pub(super) bare_address: bool,
    /// Only a DNA column chosen by the reader can supply a star name.
    pub(super) chosen_dna: bool,
    /// Another column that seems to hold genes. It wasn't read, so it can contradict what was.
    pub(super) other_gene: Option<usize>,
}

impl Columns {
    fn each(&self) -> [(Use, Option<usize>); 5] {
        [
            (Use::Gene, self.gene),
            (Use::Transcript, self.transcript),
            (Use::Dna, self.dna),
            (Use::Protein, self.protein),
            (Use::Class, self.class),
        ]
    }

    /// Whether something was taken from a column.
    pub(super) fn has(&self, column: usize) -> bool {
        self.each().iter().any(|(_, of)| *of == Some(column))
            || (self.four).is_some_and(|four| {
                four.cells.contains(&column) || four.is_maf && four.end == Some(column)
            })
    }

    /// These columns with what a person chose, for a table that can't be read that way. It still
    /// shows their choice.
    pub(super) fn chosen(mut self, sheet: &Sheet, choice: &Choice) -> Self {
        if self.each().iter().all(|(_, column)| column.is_none()) {
            return self;
        }
        for of in Use::ALL {
            let Ok(Some(chosen)) = choice.find(sheet, self.header, of) else {
                continue;
            };
            let all = [
                (Use::Gene, &mut self.gene),
                (Use::Transcript, &mut self.transcript),
                (Use::Dna, &mut self.dna),
                (Use::Protein, &mut self.protein),
                (Use::Class, &mut self.class),
            ];
            for (other, column) in all {
                if other == of {
                    *column = Some(chosen);
                } else if *column == Some(chosen) {
                    *column = None;
                }
            }
        }
        self
    }

    /// What is sent of a row comes from these.
    #[cfg(feature = "excel")]
    pub(super) fn sent(&self) -> impl Iterator<Item = usize> {
        let sent = self.each().into_iter();
        sent.filter_map(|(of, column)| column.filter(|_| of != Use::Class))
            .chain(self.rs)
            .chain(self.four.into_iter().flat_map(|four| four.cells))
            .chain(self.alleles.address_columns().into_iter().flatten())
    }

    /// A column has one use, so that what is said about it is what happens to it.
    fn check(&self, sheet: &Sheet) -> Result<(), Refusal> {
        let mut uses = BTreeMap::new();
        for (of, column) in self.each() {
            let Some(column) = column else {
                continue;
            };
            if of != Use::Class && about_people(sheet.cell(self.header, column)) {
                return Err(format!(
                    "Column {} is about people or samples. Choose another column.",
                    column + 1
                )
                .into());
            }
            if let Some(first) = uses.insert(column, of) {
                let heading = shown(sheet.cell(self.header, column));
                return Err(format!(
                    "Column '{heading}' is chosen as {} and as {}. Choose it for one of them.",
                    first.name(),
                    of.name(),
                )
                .into());
            }
        }
        Ok(())
    }
}

/// The words of a heading in small letters. A capital behind a small letter begins a new one, as
/// in `geneSymbol`.
fn words(heading: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut was_small = false;
    for sign in plain(heading).chars() {
        if !sign.is_alphanumeric() || was_small && sign.is_uppercase() {
            words.push(String::new());
        }
        was_small = sign.is_lowercase();
        if let Some(word) = words.last_mut().filter(|_| sign.is_alphanumeric()) {
            word.extend(sign.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

fn has(heading: &str, wanted: &[&str]) -> bool {
    words(heading)
        .iter()
        .any(|word| wanted.contains(&word.as_str()))
}

/// An unlabelled address needs a variant heading. In "Variant ID" the ID
/// is the variant's, whereas "Sample Variant ID" could still identify a sample.
pub(super) fn says_address(heading: &str) -> bool {
    let gnomad = has(&heading.to_ascii_lowercase(), &["gnomad"]);
    (gnomad || says_dna(heading)) && !about_people(heading)
}

fn about_people(heading: &str) -> bool {
    words(heading).iter().any(|word| {
        let word = word
            .split(|c: char| c.is_ascii_digit())
            .next()
            .unwrap_or_default();
        let word = word.strip_suffix('s').unwrap_or(word);
        matches!(
            word.strip_suffix("id").unwrap_or(word),
            "sample"
                | "person"
                | "people"
                | "individual"
                | "donor"
                | "family"
                | "case"
                | "order"
                | "patient"
                | "specimen"
                | "subject"
                | "participant"
                | "mrn"
                | "barcode"
                | "tube"
                | "pt"
        )
    })
}

fn says_gene(heading: &str) -> bool {
    has(heading, &["gene", "genes", "symbol", "hgnc", "locus"])
}

fn says_transcript(heading: &str) -> bool {
    has(
        heading,
        &["transcript", "transcripts", "refseq", "accession"],
    )
}

fn says_dna(heading: &str) -> bool {
    has(
        heading,
        &[
            "cdna",
            "dna",
            "nucleotide",
            "hgvsc",
            "c",
            "coding",
            "variant",
            "variants",
            "mutation",
            "hgvs",
        ],
    )
}

/// `P` or `AA` alone can head anything, such as the numbers of patients.
pub(super) fn says_protein(heading: &str) -> bool {
    has(
        heading,
        &[
            "protein",
            "proteins",
            "amino",
            "aminoacid",
            "aachange",
            "hgvsp",
            "peptide",
        ],
    ) || has(heading, &["aa", "p"])
        && has(
            heading,
            &[
                "change",
                "changes",
                "hgvs",
                "mutation",
                "variant",
                "substitution",
            ],
        )
}

fn says_class(heading: &str) -> bool {
    has(
        heading,
        &[
            "classification",
            "class",
            "acmg",
            "pathogenicity",
            "interpretation",
            "significance",
            "verdict",
        ],
    ) && !has(heading, &["clinvar"])
}

fn says_chromosome(heading: &str) -> bool {
    has(
        heading,
        &["chr", "chrom", "chromosome", "chromosomal", "cytoband"],
    )
}

/// The number of a place on its chromosome, and not of one in the transcript or the protein.
fn says_number(heading: &str) -> bool {
    has(
        heading,
        &[
            "pos",
            "position",
            "start",
            "coordinate",
            "coordinates",
            "bp",
        ],
    ) && !has(
        heading,
        &["cdna", "cds", "coding", "protein", "aa", "amino"],
    )
}

/// The number where that place ends.
fn says_end(heading: &str) -> bool {
    has(heading, &["end", "stop"])
}

/// Whether a number is one on a chromosome, and that of a variant.
fn says_on_genome(heading: &str) -> bool {
    let is_genome = has(
        heading,
        &[
            "chr",
            "chrom",
            "chromosome",
            "chromosomal",
            "genomic",
            "genome",
        ],
    ) || build_of(heading).or_else(|| glued(heading)).is_some();
    let of_others = [
        "gene",
        "exon",
        "intron",
        "transcript",
        "amplicon",
        "region",
        "probe",
        "primer",
        "tss",
    ];
    is_genome && !has(heading, &of_others)
}

/// Whether a heading says gene and nothing else, unlike `Gene panel` or `Locus`.
fn says_only_gene(heading: &str) -> bool {
    let only = ["gene", "genes", "symbol", "name", "hgnc", "hugo"];
    let words = words(heading);
    says_gene(heading) && words.iter().all(|word| only.contains(&word.as_str()))
}

/// The columns beside the one of the genes that say so as plainly as it does.
pub(super) fn other_genes(sheet: &Sheet, columns: Columns) -> Vec<usize> {
    let is_plain = |at: &usize| says_only_gene(sheet.cell(columns.header, *at));
    let gene = columns.gene.filter(is_plain);
    let is_other = |at: &usize| gene.is_some_and(|gene| gene != *at) && is_plain(at);
    (0..sheet.width()).filter(is_other).collect()
}

/// Whether the column is from an earlier run.
fn is_ours(heading: &str) -> bool {
    let name = heading.trim_end_matches(|sign: char| sign.is_ascii_digit() || sign == '_');
    name == "hgvs_address" || super::HEADINGS.contains(&name)
}

/// The column that a spreadsheet calls so, such as `AB`.
fn of_letters(name: &str) -> Option<usize> {
    if name.is_empty() || name.len() > 3 || !name.bytes().all(|sign| sign.is_ascii_alphabetic()) {
        return None;
    }
    let digits = name
        .bytes()
        .map(|sign| usize::from(sign.to_ascii_uppercase() - b'A') + 1);
    Some(digits.fold(0, |column, digit| column * 26 + digit) - 1)
}

fn by_position(sheet: &Sheet, wanted: &str) -> Option<usize> {
    let number = wanted
        .trim()
        .parse::<usize>()
        .ok()
        .and_then(|number| number.checked_sub(1));
    let column = number.or_else(|| of_letters(wanted.trim()));
    column.filter(|at| *at < sheet.width())
}

fn heading_matches(wanted: &str) -> impl Fn(&str) -> bool {
    let seen = |text: &str| plain(text).trim().to_lowercase();
    let wanted = seen(wanted);
    move |head| seen(head) == wanted
}

/// The column that a person means.
fn named(sheet: &Sheet, header: usize, wanted: &str) -> Result<usize, Refusal> {
    let heads = sheet.row(header);
    let is = heading_matches(wanted);
    let mut found = heads
        .iter()
        .enumerate()
        .filter(|(_, head)| is(head))
        .map(|(at, _)| at);
    match (found.next(), found.count()) {
        (Some(at), 0) => return Ok(at),
        (Some(_), more) => {
            return Err(format!(
                "{} columns have the heading '{wanted}'. Give the number of the column.",
                more + 1
            )
            .into());
        }
        (None, _) => {}
    }
    by_position(sheet, wanted).ok_or_else(|| {
        let heads: Vec<_> = heads
            .iter()
            .map(|head| head.trim())
            .filter(|head| !head.is_empty())
            .collect();
        format!(
            "The table has no column '{wanted}'. Its headings are {}.",
            heads.join(", ")
        )
        .into()
    })
}

/// What the columns hold, counted over all rows.
struct Finder<'a> {
    sheet: &'a Sheet,
    header: usize,
    /// The genome build that is asked for.
    build: &'a str,
    /// The rows with a change.
    body: Vec<usize>,
}

impl Finder<'_> {
    /// Whether the heading of a column says that it is on the build that is asked for. None if it
    /// names no build.
    fn is_on_build(&self, column: usize) -> Option<bool> {
        // Merged headings above are about places, and not about a change on a transcript beside them.
        let is_place = self.holds_places(column);
        let from = if is_place { 0 } else { self.header };
        let over = build_over(self.sheet, from..=self.header, column)?;
        Some(over.build == self.build)
    }

    /// Whether a column has places on a chromosome and no change on a transcript.
    fn holds_places(&self, column: usize) -> bool {
        let any = |fact| {
            self.body
                .iter()
                .any(|row| self.sheet.has(*row, column, fact))
        };
        !any(Fact::Dna) && any(Fact::Change)
    }

    /// The column of the changes among those with some. One on the other build is never taken if
    /// there is another. Of places on a chromosome, one that names this build goes first.
    fn dna(&self, guess: usize, counts: &[usize]) -> usize {
        let has_some = |column: &usize| counts.get(*column).is_some_and(|count| *count > 0);
        let open = (0..counts.len())
            .filter(has_some)
            .filter(|column| self.is_on_build(*column) != Some(false));
        let open: Vec<_> = open.collect();
        let mut said = open
            .iter()
            .filter(|column| self.is_on_build(**column) == Some(true));
        match said.next() {
            Some(column) if self.holds_places(guess) => *column,
            _ if open.contains(&guess) => guess,
            _ => {
                let most = |column: &&usize| (counts.get(**column), usize::MAX - **column);
                open.iter().max_by_key(most).copied().unwrap_or(guess)
            }
        }
    }

    fn heading(&self, column: usize) -> &str {
        self.sheet.cell(self.header, column)
    }

    /// Whether at least half of the cells with a text are as they should be, by their row.
    fn mostly(&self, column: usize, is: impl Fn(usize) -> bool) -> bool {
        let is_text = |row: &usize| {
            !self.sheet.has(*row, column, Fact::Nothing)
                || self.sheet.cell(*row, column).eq_ignore_ascii_case("na")
        };
        let (mut all, mut good) = (0_usize, 0_usize);
        for row in self.body.iter().copied().filter(is_text) {
            all += 1;
            good += usize::from(is(row));
        }
        good > 0 && good * 2 >= all
    }

    fn mostly_has(&self, column: usize, fact: Fact) -> bool {
        self.mostly(column, |row| self.sheet.has(row, column, fact))
    }

    fn free(&self, taken: Columns) -> impl Iterator<Item = usize> {
        (0..self.sheet.width())
            .filter(move |column| !taken.has(*column))
            .filter(|column| {
                !is_ours(self.heading(*column)) && !about_people(self.heading(*column))
            })
    }

    fn gene(&self, taken: Columns) -> Option<usize> {
        let columns = self
            .free(taken)
            .filter(|column| says_gene(self.heading(*column)));
        columns
            .filter(|column| self.mostly(*column, |row| is_gene_cell(self.sheet, row, *column)))
            .min_by_key(|column| !says_only_gene(self.heading(*column)))
    }

    /// A column that says it holds genes, or holds them, and that isn't one of those taken.
    fn other_gene(&self, taken: Columns) -> Option<usize> {
        let has_text = |column: usize| {
            let mut rows = self.body.iter();
            rows.any(|row| !self.sheet.has(*row, column, Fact::Nothing))
        };
        self.free(taken).find(|column| {
            says_gene(self.heading(*column)) && has_text(*column)
                || self.mostly_has(*column, Fact::Gene)
        })
    }

    fn transcript(&self, taken: Columns) -> Option<usize> {
        let mut columns: Vec<_> = self
            .free(taken)
            .filter(|column| self.mostly_has(*column, Fact::Transcript))
            .collect();
        if columns
            .iter()
            .any(|column| self.is_on_build(*column) != Some(false))
        {
            columns.retain(|column| self.is_on_build(*column) != Some(false));
        }
        let said = columns
            .iter()
            .find(|column| says_transcript(self.heading(**column)));
        said.or(columns.first()).copied()
    }

    /// Whether most cells of a column hold a DNA name of their own, or a place with its bases. A
    /// protein change in such a cell belongs to that name, and not to the one in another column. Half
    /// of them aren't enough, because a few rows can have the two columns the wrong way round.
    fn has_own_names(&self, column: usize) -> bool {
        let is_named = |row: usize| {
            let places = || read(self.sheet.cell(row, column)).places;
            self.sheet.has(row, column, Fact::Change)
                || places().iter().any(|place| place.is_change)
        };
        let rows = self.body.iter().copied();
        let rows = rows.filter(|row| !self.sheet.has(*row, column, Fact::Nothing));
        let (named, others): (Vec<_>, Vec<_>) = rows.partition(|row| is_named(*row));
        named.len() > others.len()
    }

    fn protein(&self, taken: Columns) -> Option<usize> {
        let is_protein = |column: usize| {
            let bare = says_protein(self.heading(column));
            self.mostly(column, |row| {
                self.sheet.has(row, column, protein_change(bare))
                    || taken.dna.is_none() && bare && self.sheet.has(row, column, Fact::Whole)
            })
        };
        let columns: Vec<_> = self
            .free(taken)
            .filter(|column| is_protein(*column) && !self.has_own_names(*column))
            .collect();
        let said = columns
            .iter()
            .find(|column| says_protein(self.heading(**column)));
        said.or(columns.first()).copied()
    }

    fn class(&self, taken: Columns) -> Option<usize> {
        let columns = self
            .free(taken)
            .filter(|column| says_class(self.heading(*column)));
        let columns: Vec<_> = columns
            .filter(|column| {
                self.mostly(*column, |row| {
                    let mut parts = self.sheet.cell(row, *column).split([';', ',']);
                    parts.any(|part| verdict::read(part).is_some())
                })
            })
            .collect();
        let said = columns
            .iter()
            .find(|column| has(self.heading(**column), &["acmg"]));
        said.or(columns.first()).copied()
    }

    /// The columns with variants that weren't taken. One that was taken for its protein changes or
    /// transcripts can hold DNA changes or places too.
    fn beside(&self, taken: Columns) -> Beside {
        let (mut beside, mut numbers) = (Beside::default(), Vec::new());
        let held = Held::of(self.sheet, self.header);
        let free: Vec<_> = self.free(taken).collect();
        let all = self.free(Columns::default());
        for column in all.filter(|column| Some(*column) != taken.dna) {
            let heading = self.heading(column);
            let Some(held) = held.get(column).filter(|held| held.texts > 0) else {
                continue;
            };
            if heading.trim() == NOTE_COLUMN {
                continue;
            }
            let mostly = |count: usize| count > 0 && count * 2 >= held.texts;
            let places = held.places + held.unread;
            let cells = |is: &dyn Fn(&str) -> bool| {
                self.mostly(column, |row| is(self.sheet.cell(row, column)))
            };
            if mostly(held.dna) {
                beside.dna.push(column);
            } else if mostly(held.proteins) && free.contains(&column) && !self.has_own_names(column)
            {
                beside.protein.push(column);
            } else if mostly(places) {
                beside.places.push(column);
                if held.unread > held.places {
                    beside.open.push(column);
                }
            } else if !free.contains(&column) {
                // What it was taken for is compared elsewhere.
            } else if cells(&|cell| is_chromosome(cell, says_chromosome(heading))) {
                beside.chromosomes.push(column);
            } else if (says_number(heading) || says_end(heading))
                && cells(&|cell| only_number(cell).is_some())
            {
                numbers.push(column);
            } else if says_gene(heading) && self.mostly_has(column, Fact::Gene) {
                beside.open.push(column);
            }
        }
        self.pair_numbers(&numbers, &mut beside);
        beside
    }

    /// Find the chromosome of each number, which stands before it, and where the place ends.
    fn pair_numbers(&self, numbers: &[usize], beside: &mut Beside) {
        let mut numbers = numbers.iter().copied().peekable();
        while let Some(column) = numbers.next() {
            let heading = self.heading(column);
            if !says_number(heading) {
                continue;
            }
            let end = numbers.next_if(|next| says_end(self.heading(*next)));
            let before = beside.chromosomes.iter().rfind(|other| **other < column);
            match before.or(beside.chromosomes.first()).copied() {
                Some(chromosome) => beside.numbers.push(Number {
                    column,
                    end,
                    chromosome,
                    is_said: says_on_genome(heading),
                }),
                None => beside.open.push(column),
            }
        }
    }
}

/// How many cells of a column hold what, below the headings.
#[derive(Clone, Copy, Default)]
struct Held {
    texts: usize,
    dna: usize,
    proteins: usize,
    places: usize,
    /// Cells that name a place in a way that can't be read.
    unread: usize,
}

impl Held {
    /// The numbers for each column.
    fn of(sheet: &Sheet, header: usize) -> Vec<Self> {
        let bare = (0..sheet.width()).map(|column| says_protein(sheet.cell(header, column)));
        let bare: Vec<_> = bare.map(protein_change).collect();
        let mut held = vec![Self::default(); sheet.width()];
        for row in header + 1..sheet.len() {
            let cells = sheet.facts(row).zip(sheet.row(row));
            for (column, ((held, protein), (facts, cell))) in
                held.iter_mut().zip(&bare).zip(cells).enumerate()
            {
                if facts.has(Fact::Nothing)
                    || facts.has(Fact::Unlabelled) && !says_address(sheet.cell(header, column))
                {
                    continue;
                }
                let found = (!facts.has(Fact::Dna)).then(|| read(cell));
                let found = found.unwrap_or_default();
                held.texts += 1;
                held.dna += usize::from(facts.has(Fact::Dna));
                held.proteins += usize::from(facts.has(*protein));
                let is_read = found.places.iter().any(Place::has_number);
                held.places += usize::from(is_read);
                held.unread += usize::from(!is_read && found.is_unread);
            }
        }
        held
    }
}

pub(super) fn first_word(cell: &str) -> &str {
    let words = cell.trim().split([' ', '(', ',', ';', '/', '\n', ':']);
    words.into_iter().next().unwrap_or_default()
}

/// A protein change, also one with a hidden sign that nobody can read. It is `bare` where it can
/// stand without its `p.`.
fn protein_change(bare: bool) -> Fact {
    if bare {
        Fact::BareProtein
    } else {
        Fact::MarkedProtein
    }
}

/// How many cells of each column hold what is wanted there.
fn count(sheet: &Sheet, wanted: impl Fn(usize) -> Fact) -> Vec<usize> {
    let mut counts = vec![0_usize; sheet.width()];
    let wanted: Vec<_> = (0..counts.len()).map(wanted).collect();
    for row in 0..sheet.len() {
        for ((facts, count), wanted) in sheet.facts(row).zip(&mut counts).zip(&wanted) {
            *count += usize::from(facts.has(*wanted));
        }
    }
    for (column, count) in counts.iter_mut().enumerate() {
        if *count == 0 {
            continue;
        }
        // A title may mention patients above a perfectly usable column.
        let personal = || {
            let wanted = *wanted.get(column)?;
            let first = (0..sheet.len()).find(|&row| sheet.has(row, column, wanted))?;
            let header = find_header(sheet, first, column, false)?;
            Some(about_people(sheet.cell(header, column)))
        };
        if heads(sheet, column, is_ours)
            || heads(sheet, column, about_people) && personal() == Some(true)
        {
            *count = 0;
        }
    }
    counts
}

fn bare_stop(sheet: &Sheet, row: usize, column: usize) -> bool {
    sheet.has(row, column, Fact::BareProtein) && sheet.cell(row, column).trim().starts_with('*')
}

/// The headings of the columns above the first change. Several rows may stand there, so it is the
/// one with the most words that we know, and the lowest of those. A protein change is no heading, and
/// its row must not be taken for one: it would get no answer.
fn find_header(sheet: &Sheet, first: usize, column: usize, chosen: bool) -> Option<usize> {
    let is_heading = |row: &usize| {
        !sheet.has(*row, column, Fact::Nothing) && !sheet.has(*row, column, Fact::Protein)
    };
    let rows = (0..first).filter(is_heading);
    // A chosen protein column may start late. A preceding c. change in
    // another column can itself look like a heading because of the c.
    let is_variant = |row: usize| (chosen || known(sheet, row) == 0) && holds_change(sheet, row);
    let is_rs = sheet.has(first, column, Fact::Rs);
    let is_star = sheet.has(first, column, Fact::Star)
        || sheet.has(first, column, Fact::BareStar)
        || sheet.has(first, column, Fact::StarPair);
    let score = |row: usize| {
        known(sheet, row)
            + usize::from(is_rs && says_rs(sheet.cell(row, column)))
            + usize::from(is_star && says_star(sheet.cell(row, column)))
    };
    rows.max_by_key(|row| (!is_variant(*row), score(*row)))
}

/// Whether a cell is a heading that we know.
pub(super) fn is_heading(cell: &str) -> bool {
    cell.len() <= 60
        && (says_gene(cell)
            || says_transcript(cell)
            || says_dna(cell)
            || says_protein(cell)
            || says_class(cell))
}

/// How many cells of a row are such headings.
fn known(sheet: &Sheet, row: usize) -> usize {
    sheet
        .facts(row)
        .filter(|facts| facts.has(Fact::Heading))
        .count()
}

pub(super) fn holds_change(sheet: &Sheet, row: usize) -> bool {
    let mut cells = sheet.facts(row);
    cells.any(|facts| {
        facts.has(Fact::Change)
            || facts.has(Fact::Rs)
            || facts.has(Fact::Star)
            || facts.has(Fact::Protein)
    })
}

/// The headings of a table without our own.
pub(super) fn headings(sheet: &Sheet, header: usize) -> impl Iterator<Item = &str> {
    let cells = sheet.row(header).iter().map(String::as_str);
    cells.filter(|cell| !is_ours(cell.trim()))
}

/// Whether the headings of these columns are what they should be, and not the texts of a variant.
pub(super) fn is_headed(sheet: &Sheet, columns: Columns) -> bool {
    let says = |column: Option<usize>, says: fn(&str) -> bool| {
        column.is_some_and(|column| says(sheet.cell(columns.header, column)))
    };
    says(columns.dna, says_dna) || says(columns.protein, says_protein)
}

/// The columns of a row that hold a text.
pub(super) fn texts(sheet: &Sheet, row: usize) -> impl Iterator<Item = usize> {
    let cells = sheet.row(row).iter().enumerate();
    cells.filter_map(|(at, cell)| (!cell.trim().is_empty()).then_some(at))
}

/// The first row that belongs to a table below another one: its headings, or a title or a row of
/// merged headings above them that names a genome build.
pub(super) fn top(sheet: &Sheet, header: usize) -> usize {
    let is_build = |cell: &String| build_of(cell).or_else(|| glued(cell)).is_some();
    let says_build = |row: usize| sheet.row(row).iter().any(is_build);
    let mut top = header;
    for row in (0..header).rev() {
        if holds_change(sheet, row) || !says_build(row) && texts(sheet, row).nth(1).is_some() {
            break;
        }
        if says_build(row) {
            top = row;
        }
    }
    top
}

/// What the heading of a column says about its genome build.
pub(super) struct Over<'s> {
    /// The heading.
    pub(super) text: &'s str,
    pub(super) build: &'static str,
    /// Whether the build stands there as a word of its own. Glued to other letters, as in
    /// `POShg19`, it can speak against another build, but it confirms none.
    pub(super) is_sure: bool,
}

/// The genome build that the heading of a column names, with the text that says so. It can also
/// stand in a row above the headings, over several columns that are merged there. A text that stands
/// alone where the table begins is a title, and not about one column.
pub(super) fn build_over(
    sheet: &Sheet,
    rows: std::ops::RangeInclusive<usize>,
    column: usize,
) -> Option<Over<'_>> {
    let header = *rows.end();
    let begins = texts(sheet, header).next();
    rows.rev().find_map(|row| {
        let mut above = texts(sheet, row);
        if row < header && above.next() <= begins && above.next().is_none() {
            return None;
        }
        let over = |at: &usize| !sheet.cell(row, *at).is_empty();
        let at = if row == header {
            Some(column)
        } else {
            (0..=column).rev().find(over)
        };
        let text = sheet.cell(row, at?);
        let whole = build_of(text);
        Some(Over {
            text,
            build: whole.or_else(|| glued(text))?,
            is_sure: whole.is_some(),
        })
    })
}

/// The first rows of the tables that stand below each other in one sheet. A new one begins with a
/// row of headings, if the one above it holds a variant. A row with a number is no such row.
pub(super) fn starts(sheet: &Sheet) -> Vec<usize> {
    let is_heading = |row: usize| {
        if holds_change(sheet, row) || known(sheet, row) < 2 {
            return false;
        }
        let has = |says: fn(&str) -> bool| {
            let mut cells = sheet.row(row).iter();
            cells.any(|cell| cell.len() <= 60 && says(cell))
        };
        let about = usize::from(has(says_gene) || has(says_transcript));
        let about = about + usize::from(has(says_class));
        let changes = usize::from(has(says_dna)) + usize::from(has(says_protein));
        let mut cells = sheet.row(row).iter();
        let has_number = cells.any(|cell| cell.trim().parse::<f64>().is_ok());
        !has_number && changes > 0 && about + changes >= 2
    };
    let (mut starts, mut has_variant) = (vec![0], false);
    let mut header = 0;
    for row in 0..sheet.len() {
        if is_heading(row) {
            header = row;
            if has_variant {
                starts.push(row);
                has_variant = false;
            }
        }
        has_variant = has_variant
            || holds_change(sheet, row)
            || sheet
                .facts(row)
                .enumerate()
                .any(|(at, facts)| facts.has(Fact::Whole) && allows_whole(sheet.cell(header, at)));
    }
    starts
}

/// The first change in a row that stands outside of the columns that were read.
pub(super) fn elsewhere(
    sheet: &Sheet,
    row: usize,
    columns: Option<Columns>,
) -> Option<(String, usize)> {
    let is_free = |at: usize| {
        columns.is_none_or(|of| {
            of.dna != Some(at)
                && of.protein != Some(at)
                && of.four.is_none_or(|four| !four.cells.contains(&at))
        }) && !is_ours(sheet.cell(columns.map_or(0, |of| of.header), at))
    };
    let is_change = |facts: Facts| facts.has(Fact::Change) || facts.has(Fact::Protein);
    let cells = sheet.row(row).iter().zip(sheet.facts(row)).enumerate();
    let mut cells = cells.filter(|(at, (_, facts))| {
        is_change(*facts)
            && is_free(*at)
            && (!facts.has(Fact::Unlabelled)
                || columns.is_some_and(|of| says_address(sheet.cell(of.header, *at))))
    });
    cells.find_map(|(at, (cell, _))| {
        let found = changes(cell).into_iter().find(|f| !f.rewritten);
        let found = found.map(|f| f.change);
        let found = found.or_else(|| proteins(cell, false).into_iter().next());
        found.map(|change| (change, at))
    })
}

/// The column with the most changes, and one whose heading says so before others with as many.
fn fullest(counts: &[usize], says: impl Fn(usize) -> bool) -> Option<usize> {
    let columns = counts.iter().enumerate().filter(|(_, count)| **count > 0);
    let best = columns.max_by_key(|(at, count)| (**count, says(*at), usize::MAX - at));
    best.map(|(at, _)| at)
}

pub(super) fn no_changes() -> Refusal {
    Refusal {
        message: NO_CHANGES.to_owned(),
        missing: Some(Missing::Changes),
    }
}

/// Refuse a table with a column for each variant and not a row.
fn check_side(sheet: &Sheet, counts: &[usize], short: bool) -> Result<(), Refusal> {
    // A row can only be too wide with more changes than any column has, and two are never too many.
    let enough = counts.iter().copied().max().unwrap_or_default().max(2);
    let ours: Vec<_> = (0..sheet.width())
        .map(|at| heads(sheet, at, is_ours))
        .collect();
    let different = |row: usize| {
        let most = sheet.facts(row).map(Facts::most_changes);
        if most.fold(0, usize::saturating_add) <= enough {
            return 0;
        }
        let all = sheet
            .row(row)
            .iter()
            .zip(&ours)
            .filter(|(_, ours)| !**ours)
            .flat_map(|(cell, _)| changes(cell))
            .filter(|found| short || !found.rewritten);
        let all = all.map(|found| found.change);
        all.collect::<BTreeSet<_>>().len()
    };
    let widest = (0..sheet.len()).map(different).enumerate();
    let widest = widest.max_by_key(|(row, count)| (*count, usize::MAX - row));
    match widest {
        Some((row, count)) if count > 2 && counts.iter().all(|column| *column < count) => {
            Err(format!(
                "Row {} holds {count} DNA changes side by side, and each variant needs its own row. Turn the table, and try again. In Excel, copy it and choose Paste Special, Transpose.",
                row + 1
            )
            .into())
        }
        _ => Ok(()),
    }
}

/// Whether a cell in the first rows is a heading as `is` wants it.
fn heads(sheet: &Sheet, column: usize, is: impl Fn(&str) -> bool) -> bool {
    let mut cells = (0..sheet.len().min(50)).map(|row| sheet.cell(row, column));
    cells.any(is)
}

pub(super) fn says_rs(heading: &str) -> bool {
    let key = heading
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '_', '-', '#'], "");
    matches!(
        key.as_str(),
        "rs" | "rsid" | "rsnumber" | "dbsnp" | "dbsnpid" | "dbsnprsid" | "snp" | "snpid" | "refsnp"
    )
}

pub(super) fn allows_whole(heading: &str) -> bool {
    !about_people(heading)
        && (says_dna(heading)
            || says_protein(heading)
            || heading.trim().eq_ignore_ascii_case("change"))
}

fn allows_rs(heading: &str) -> bool {
    says_address(heading)
        || says_protein(heading)
        || says_rs(heading)
        || heading.trim().eq_ignore_ascii_case("change")
}

fn rs_header(sheet: &Sheet, column: usize) -> Option<usize> {
    let first = (0..sheet.len()).find(|&row| sheet.has(row, column, Fact::Rs))?;
    find_header(sheet, first, column, false)
}

/// Whether the non-empty cells of a column below its heading are mostly rs numbers.
fn mostly_rs(sheet: &Sheet, column: usize) -> bool {
    let Some(first) = (0..sheet.len()).find(|&row| sheet.has(row, column, Fact::Rs)) else {
        return false;
    };
    let header = find_header(sheet, first, column, false);
    let title = header.map(|row| sheet.cell(row, column));
    let from = header.map_or(0, |row| row + 1);
    let (mut all, mut good) = (0_usize, 0_usize);
    for row in from..sheet.len() {
        if sheet.has(row, column, Fact::Nothing) || title == Some(sheet.cell(row, column)) {
            continue;
        }
        all += 1;
        good += usize::from(sheet.has(row, column, Fact::Rs));
    }
    good > 0 && good * 2 > all
}

/// Why no rs number of a column goes without a choice, if that is so.
fn rs_refusal(sheet: &Sheet, at: usize) -> Option<Refusal> {
    let header = rs_header(sheet, at).filter(|&row| !about_people(sheet.cell(row, at)))?;
    let mut of = Columns::default();
    (of.header, of.dna) = (header, Some(at));
    let kept = Choice::default().kept_rs(sheet, of, sheet.len());
    let goes = |row| sheet.has(row, at, Fact::Rs) && !kept.contains_key(&(row, at));
    let refusal = kept.values().next().map(|(_, note)| note.clone().into());
    refusal.filter(|_| !(header + 1..sheet.len()).any(goes))
}

fn count_rs(sheet: &Sheet, explicit: bool) -> Vec<usize> {
    let mut numbers = count(sheet, |_| Fact::Rs);
    if !explicit {
        for (at, n) in numbers.iter_mut().enumerate().filter(|(_, n)| **n > 0) {
            *n *= usize::from(rs_refusal(sheet, at).is_none());
        }
        let headed = |at: usize| {
            rs_header(sheet, at).is_some_and(|header| allows_rs(sheet.cell(header, at)))
        };
        let has_headed = numbers
            .iter()
            .enumerate()
            .any(|(at, &n)| n > 0 && headed(at));
        for (at, n) in numbers.iter_mut().enumerate() {
            if *n > 0
                && !(if has_headed {
                    headed(at)
                } else {
                    mostly_rs(sheet, at)
                })
            {
                *n = 0;
            }
        }
        // Two number columns can describe different things. Use the first populated one.
        if let Some(first) = numbers.iter().position(|&count| count > 0) {
            for count in numbers.iter_mut().skip(first + 1) {
                *count = 0;
            }
        }
    }
    numbers
}

fn says_star(heading: &str) -> bool {
    has(
        heading,
        &["allele", "alleles", "star", "haplotype", "haplotypes"],
    )
}

/// A name that needs a DNA column choice. A stop change written as a protein is still readable.
pub(super) fn withheld(sheet: &Sheet, row: usize, at: usize, header: usize) -> bool {
    if !sheet.has(row, at, Fact::Star) && !sheet.has(row, at, Fact::BareStar) {
        return false;
    }
    let heading = sheet.cell(header, at);
    // An asterisk can mark a footnote.
    let key = heading
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '_', '-'], "");
    let footnote = sheet.has(row, at, Fact::BareStar)
        && (matches!(key.as_str(), "note" | "notes" | "pvalue")
            || says_rs(heading) && super::cut::star_allele(sheet.cell(row, at)).is_none());
    !(about_people(heading) || footnote)
}

/// Count names for the sheet picker, even before a column is chosen.
pub(super) fn star_count(sheet: &Sheet) -> usize {
    (0..sheet.width())
        .map(|at| {
            (0..sheet.len())
                .filter(|&row| withheld(sheet, row, at, 0))
                .count()
        })
        .sum()
}

pub(super) fn star_choice(sheet: &Sheet, header_row: Option<usize>) -> Option<Refusal> {
    for at in 0..sheet.width() {
        let Some(first) = (0..sheet.len())
            .find(|&row| sheet.has(row, at, Fact::Star) || sheet.has(row, at, Fact::BareStar))
        else {
            continue;
        };
        if first == 0 {
            return Some(NO_HEADINGS.to_owned().into());
        }
        let header = header_row
            .and_then(|row| row.checked_sub(1))
            .or_else(|| find_header(sheet, first, at, false))
            .unwrap_or(0);
        if !withheld(sheet, first, at, header) {
            continue;
        }
        let number = at + 1;
        let title = shown(sheet.cell(header, at));
        return Some(Refusal {
            message: format!(
                "Column '{title}' ({number}) holds star names. Together they can be a person's genotype, so none was sent."
            ),
            missing: Some(Missing::Star { number, header }),
        });
    }
    None
}

fn pair_refusal(heading: Option<&str>) -> Refusal {
    let message = match heading.map(str::trim).filter(|h| !h.is_empty()) {
        Some(title) => format!(
            "Column '{}' holds star-name pairs, which name both copies of a gene, so nothing was sent. Look up one at a time.",
            shown(title)
        ),
        None => "The table holds star-name pairs, which name both copies of a gene, so nothing was sent. Look up one at a time.".to_owned(),
    };
    Refusal {
        message,
        missing: Some(Missing::Changes),
    }
}

/// Refuse a table whose only candidate column holds star-name pairs (genotypes).
fn find_pair_refusal(sheet: &Sheet) -> Option<Refusal> {
    for at in 0..sheet.width() {
        let Some(first) = (0..sheet.len()).find(|&row| sheet.has(row, at, Fact::StarPair)) else {
            continue;
        };
        let header = find_header(sheet, first, at, false);
        if is_pair_column(sheet, header.unwrap_or(0), at) {
            let heading = header.map(|row| sheet.cell(row, at));
            return Some(pair_refusal(heading));
        }
    }
    None
}

/// Whether a chosen column holds star-name pairs rather than individual variants.
fn is_pair_column(sheet: &Sheet, header: usize, at: usize) -> bool {
    let heading = sheet.cell(header, at);
    let allows_whole = allows_whole(heading);
    let bare_protein = says_protein(heading);
    let (mut stars, mut pairs) = (0_usize, 0_usize);
    for row in header + 1..sheet.len() {
        if sheet.has(row, at, Fact::Nothing) || sheet.cell(row, at) == heading {
            continue;
        }
        if sheet.has(row, at, Fact::StarPair)
            && !(bare_protein && super::cut::is_stop_loss_list(sheet.cell(row, at)))
        {
            pairs += 1;
            continue;
        }
        if sheet.has(row, at, Fact::Change)
            || sheet.has(row, at, Fact::Rs)
            || sheet.has(row, at, protein_change(bare_protein))
            || sheet.has(row, at, Fact::Whole) && allows_whole
        {
            return false;
        }
        stars += usize::from(sheet.has(row, at, Fact::Star) || sheet.has(row, at, Fact::BareStar));
    }
    pairs > 0 && pairs > stars
}

/// How many rs numbers a sheet holds in its readable rs column, for ranking Excel sheets.
pub(super) fn rs_count(sheet: &Sheet) -> usize {
    count_rs(sheet, false).into_iter().sum()
}

/// How many DNA changes each column holds. Places on the genome count only where there is nothing
/// else, and our own columns never do.
fn count_dna(sheet: &Sheet, explicit: bool, protein: bool) -> (Vec<usize>, bool) {
    let counts = count(sheet, |_| Fact::Dna);
    if counts.iter().any(|count| *count > 0) {
        return (counts, false);
    }
    let mut changes = count(sheet, |_| Fact::Change);
    let bare = count(sheet, |_| Fact::Unlabelled);
    let labelled: Vec<_> = if explicit {
        changes.clone()
    } else {
        changes
            .iter()
            .zip(&bare)
            .map(|(all, bare)| all.saturating_sub(*bare))
            .collect()
    };
    if labelled.iter().any(|&n| n > 0) {
        return (labelled, false);
    }
    if changes.iter().all(|&n| n == 0) && (explicit || !protein) {
        let mut whole = count(sheet, |_| Fact::Whole);
        for (at, n) in whole.iter_mut().enumerate() {
            if *n > 0 && !heads(sheet, at, allows_whole) {
                *n = 0;
            }
        }
        if whole.iter().any(|&n| n > 0) {
            return (whole, false);
        }
        return (count_rs(sheet, explicit), false);
    }
    if !protein && changes == bare {
        // Keep these candidates until the actual heading row is known.
        return (changes, true);
    }
    for (all, bare) in changes.iter_mut().zip(bare) {
        *all = all.saturating_sub(bare);
    }
    (changes, false)
}

/// The column with the changes, before the row of the headings is known.
#[derive(Clone, Copy)]
struct Guess {
    only_bare: bool,
    dna: Option<usize>,
    protein: Option<usize>,
}

impl Guess {
    fn new(sheet: &Sheet, choice: &Choice) -> (Self, Vec<usize>) {
        let bare: Vec<_> = (0..sheet.width())
            .map(|column| heads(sheet, column, says_protein))
            .collect();
        let is_bare = |at: usize| bare.get(at).copied().unwrap_or_default();
        let proteins = count(sheet, |at| protein_change(is_bare(at)));
        let protein = fullest(&proteins, |column| heads(sheet, column, says_protein));
        let (counts, only_bare) = count_dna(
            sheet,
            choice.has(Use::Dna),
            protein.is_some() || choice.has(Use::Protein),
        );
        let says = |cell: &str| says_dna(cell) && !Facts::of(cell, false).has(Fact::Dna);
        let dna = fullest(&counts, |column| heads(sheet, column, says));
        (
            Self {
                dna,
                protein,
                only_bare,
            },
            counts,
        )
    }

    fn keep_mixed_changes(&mut self, sheet: &Sheet, header: usize) {
        // A mixed variant column still has readable p. changes and rs numbers
        // when a bare stop change such as *2844K needs a p. of its own.
        if self.dna.is_none()
            && let Some(at) = self.protein
            && sheet.row(header).iter().any(|head| says_gene(head))
            && allows_whole(sheet.cell(header, at))
            && !says_protein(sheet.cell(header, at))
            && (header + 1..sheet.len()).any(|row| bare_stop(sheet, row, at))
        {
            self.dna = Some(at);
        }
    }

    /// The row of the headings, above the first change.
    fn header(self, sheet: &Sheet, choice: &Choice, allow_four: bool) -> Result<usize, Refusal> {
        if let Some(row) = choice.header_row {
            let found = row.checked_sub(1).filter(|row| *row < sheet.len());
            return found.ok_or_else(|| Refusal::from(format!("The table has no row {row}.")));
        }
        // A chosen column may be the only evidence of a change. Resolve it again
        // on the actual heading row to check for missing or duplicate headings.
        for (of, fact) in [(Use::Dna, Fact::Change), (Use::Protein, Fact::BareProtein)] {
            if !choice.has(of) {
                continue;
            }
            let place = choice.places.get(&of);
            let wanted = choice.name(of).filter(|_| place.is_none());
            let position = place
                .and_then(|number| number.checked_sub(1))
                .or_else(|| by_position(sheet, wanted?));
            let mut column = position;
            let is = |head: &String| wanted.is_some_and(|wanted| heading_matches(wanted)(head));
            for (row, cells) in sheet.cells().enumerate() {
                // A count below the headings can look like a column number.
                let star = position.filter(|&at| {
                    of == Use::Dna
                        && (sheet.has(row, at, Fact::BareStar) || sheet.has(row, at, Fact::Star))
                });
                if let Some(at) = star.or(column)
                    && (sheet.has(row, at, fact)
                        || sheet.has(row, at, Fact::Rs)
                        || sheet.has(row, at, Fact::Star)
                        || sheet.has(row, at, Fact::BareStar)
                        || sheet.has(row, at, Fact::StarPair)
                        || sheet.has(row, at, Fact::Whole) && heads(sheet, at, allows_whole))
                {
                    return find_header(sheet, row, at, true)
                        .ok_or_else(|| NO_HEADINGS.to_owned().into());
                }
                // A heading takes precedence over a number or letter, as in named.
                column = cells.iter().position(is).or(column);
            }
        }
        let Some(column) = self.dna.or(self.protein) else {
            if let Some(refusal) = find_pair_refusal(sheet) {
                return Err(refusal);
            }
            if allow_four && let Some((row, _)) = address_header(sheet) {
                return Ok(row);
            }
            return Err(no_changes());
        };
        let bare = heads(sheet, column, says_protein);
        let holds = |row: &usize| {
            let has = |fact| sheet.has(*row, column, fact);
            has(Fact::Change)
                || has(Fact::Rs)
                || has(Fact::Star)
                || has(Fact::BareStar)
                || bare_stop(sheet, *row, column)
                || has(Fact::StarPair)
                || has(Fact::Whole) && heads(sheet, column, allows_whole)
                || self.dna.is_none() && has(protein_change(bare))
        };
        let first = (0..sheet.len()).find(holds);
        let header = first.and_then(|first| find_header(sheet, first, column, false));
        header.ok_or_else(|| NO_HEADINGS.to_owned().into())
    }
}

/// Find the columns, and the others that hold variants too.
pub(super) fn find(
    sheet: &Sheet,
    choice: &Choice,
    build: &str,
) -> Result<(Columns, Beside), Refusal> {
    let run = |sheet: &Sheet, short: bool| -> Result<(Columns, Beside), Refusal> {
        let (mut guess, mut counts) = Guess::new(sheet, choice);
        if !choice.has(Use::Dna) {
            check_side(sheet, &counts, short)
                .map_err(|refusal| star_choice(sheet, choice.header_row).unwrap_or(refusal))?;
        }
        let allow_four = short && !choice.has(Use::Dna) && !choice.has(Use::Protein);
        let header = guess.header(sheet, choice, allow_four)?;
        guess.keep_mixed_changes(sheet, header);
        if guess.only_bare
            && let Some(first) = guess.dna
        {
            for (at, count) in counts.iter_mut().enumerate() {
                if *count > 0 && !says_address(sheet.cell(header, at)) {
                    *count = 0;
                }
            }
            guess.dna = fullest(&counts, |_| true);
            if guess.dna.is_none() {
                let title = shown(sheet.cell(header, first));
                return Err(Refusal {
                    message: format!(
                        "Column '{title}' could hold identifiers. Its heading doesn't say that these are variants."
                    ),
                    ..no_changes()
                });
            }
        }
        let given = |of| choice.find(sheet, header, of);
        let mut columns = Columns {
            header,
            gene: given(Use::Gene)?,
            transcript: given(Use::Transcript)?,
            dna: given(Use::Dna)?,
            protein: given(Use::Protein)?,
            class: given(Use::Class)?,
            bare_protein: choice.has(Use::Protein),
            bare_address: choice.has(Use::Dna),
            chosen_dna: choice.has(Use::Dna),
            ..Columns::default()
        };
        columns.check(sheet)?;
        if columns.dna.is_none() {
            // A column that a person chose for something else is no DNA change, whatever it holds.
            for (_, count) in (counts.iter_mut().enumerate()).filter(|(at, _)| columns.has(*at)) {
                *count = 0;
            }
            let free = guess.dna.filter(|at| !columns.has(*at));
            columns.dna = free.or_else(|| fullest(&counts, |_| true));
        }
        let full = columns.dna.or(columns.protein).or(guess.protein);
        let has_change = |row: &usize| full.is_none_or(|at| !sheet.has(*row, at, Fact::Nothing));
        let finder = Finder {
            sheet,
            header,
            build,
            body: (header + 1..sheet.len()).filter(has_change).collect(),
        };
        let mut finder = finder;
        if let (false, Some(guess)) = (choice.has(Use::Dna), columns.dna) {
            let taken = finder.dna(guess, &counts);
            columns.dna = Some(taken);
            let has_change = |row: &usize| !sheet.has(*row, taken, Fact::Nothing);
            finder.body = (header + 1..sheet.len()).filter(has_change).collect();
        }
        let columns = finish_columns(columns, &finder, choice, allow_four)?;
        Ok((columns, finder.beside(columns)))
    };
    // Changes without their `g.` and four-column addresses lead only where nothing else does, so
    // that a table which was read before is read the same.
    let found = match run(sheet, false) {
        Err(refusal) if refusal.message == NO_CHANGES => run(&sheet.with_short(), true),
        columns => columns,
    };
    found.map_err(|refusal| {
        if refusal.message == NO_CHANGES && !choice.has(Use::Dna) {
            star_choice(sheet, choice.header_row)
                .or_else(|| (0..sheet.width()).find_map(|at| rs_refusal(sheet, at)))
                .unwrap_or(refusal)
        } else {
            refusal
        }
    })
}

pub(super) const ENDS: &[&str] = &["end", "chrend", "chromend", "endposition", "endpos"];

fn find_four(sheet: &Sheet, row: usize, taken: Columns) -> Result<(Four, usize), Refusal> {
    let (mut slots, mut competing) = ([None; 4], None);
    let empty = |column| (row + 1..sheet.len()).all(|at| super::is_nothing(sheet.cell(at, column)));
    for column in (0..sheet.width()).filter(|column| !taken.has(*column)) {
        let slot = match without_build(sheet.cell(row, column)).as_str() {
            "chr" | "chrom" | "chromosome" => 0,
            "pos" | "position" | "start" | "chrstart" | "chromstart" | "chrpos"
            | "genomicposition" | "startposition" => 1,
            "ref" | "reference" | "refallele" | "referenceallele" => 2,
            "alt" | "alternate" | "altallele" | "alternateallele" | "alternativeallele" => 3,
            _ => continue,
        };
        if let Some(target) = slots.get_mut(slot) {
            let kept = target.filter(|&first| !empty(first));
            let previous = kept.or_else(|| target.replace(column));
            competing = competing.or(previous.map(|first| (first, column)));
        }
    }
    let named = |headings: &'static [&str]| {
        let heading = move |at: &usize| without_build(sheet.cell(row, *at));
        (0..sheet.width()).filter(move |at| headings.contains(&heading(at).as_str()))
    };
    // One column with such a heading. Of two, neither is sure.
    let only = |headings| {
        let mut named = named(headings);
        named.next().filter(|_| named.next().is_none())
    };
    let mut builds = named(&[
        "ncbibuild",
        "genomebuild",
        "build",
        "assembly",
        "genomeassembly",
        "referencegenome",
    ]);
    // `Tumor_Seq_Allele1` is mostly the reference again.
    let [chrom, pos, before, alternate] = slots;
    let is_maf = alternate.is_none();
    let after = alternate.or_else(|| only(&["tumorseqallele2"]));
    let (Some(chrom), Some(pos), Some(before), Some(after)) = (chrom, pos, before, after) else {
        return Err(no_changes());
    };
    let four = Four {
        cells: [chrom, pos, before, after],
        end: only(ENDS),
        // The strand of a transcript can stand far behind that of a MAF file.
        strand: named(&["strand"]).next(),
        is_maf,
        first_allele: named(&["tumorseqallele1"]).next().filter(|_| is_maf),
        builds: std::array::from_fn(|_| builds.next()),
    };
    let valid = |&at: &usize| {
        matches!(read_four(sheet, row, at, four), Ok(Some(_))) || sheet.cell(at, pos).trim() == "0"
    };
    let count = (row + 1..sheet.len()).filter(valid).count();
    match competing {
        _ if count == 0 => Err(no_changes()),
        Some((first, second)) => {
            let [first, second] = [first, second].map(|column| shown(sheet.cell(row, column)));
            Err(format!("Columns '{first}' and '{second}' compete for a genomic address.").into())
        }
        None => Ok((four, count)),
    }
}

pub(super) fn address_header(sheet: &Sheet) -> Option<(usize, usize)> {
    let rows = (0..sheet.len()).filter(|&row| !sheet.cell(row, 0).trim_start().starts_with("##"));
    rows.take(50)
        .find_map(|row| match find_four(sheet, row, Columns::default()) {
            Ok((_, count)) => Some((row, count)),
            Err(refusal) if refusal.message != NO_CHANGES => Some((row, 0)),
            Err(_) => None,
        })
}

fn finish_columns(
    mut columns: Columns,
    finder: &Finder<'_>,
    choice: &Choice,
    allow_four: bool,
) -> Result<Columns, Refusal> {
    columns.bare_address |= columns
        .dna
        .is_some_and(|at| says_address(finder.heading(at)));
    columns.gene = columns.gene.or_else(|| finder.gene(columns));
    columns.transcript = columns.transcript.or_else(|| finder.transcript(columns));
    columns.protein = columns.protein.or_else(|| finder.protein(columns));
    columns.class = columns.class.or_else(|| finder.class(columns));
    let heading = columns.protein.map(|column| finder.heading(column));
    columns.bare_protein |= heading.is_some_and(says_protein);
    if let Some(at) = columns.protein {
        let rows = finder.header + 1..finder.sheet.len();
        let is_star = |row| withheld(finder.sheet, row, at, finder.header);
        let is_protein = |row| finder.sheet.has(row, at, Fact::BareProtein);
        if rows.clone().any(is_star) && !rows.clone().any(is_protein) {
            columns.protein = None;
        }
    }
    if columns.dna.is_none() && columns.protein.is_none() {
        if !allow_four {
            return Err(no_changes());
        }
        columns.four = Some(find_four(finder.sheet, finder.header, columns)?.0);
    }
    columns.other_gene = finder.other_gene(columns);
    for at in [columns.dna, columns.protein].into_iter().flatten() {
        if is_pair_column(finder.sheet, finder.header, at) {
            return Err(pair_refusal(Some(finder.heading(at))));
        }
    }
    let has_change = columns.protein.is_some()
        || columns.dna.is_some_and(|at| {
            (finder.header + 1..finder.sheet.len()).any(|row| {
                finder.sheet.has(row, at, Fact::Change)
                    || finder.sheet.has(row, at, Fact::Whole) && allows_whole(finder.heading(at))
            })
        });
    // A separate number never overrides a change or a person's choice of columns.
    if has_change && !choice.has(Use::Dna) && !choice.has(Use::Protein) {
        let first = (0..finder.sheet.width()).find(|&at| {
            says_rs(finder.heading(at))
                && (finder.header + 1..finder.sheet.len())
                    .any(|row| finder.sheet.has(row, at, Fact::Rs))
        });
        columns.rs = first.filter(|at| !columns.has(*at));
    }
    for at in finder.free(columns) {
        let heading = finder.heading(at);
        let key = heading
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '_', '-'], "");
        let alleles = &mut columns.alleles;
        let cell = match key.as_str() {
            "ref" | "reference" | "refallele" | "referenceallele" => &mut alleles.reference,
            "alt" | "alternate" | "altallele" | "alternateallele" | "alternativeallele" => {
                &mut alleles.alternate
            }
            "effectallele" => &mut alleles.effect,
            "otherallele" => &mut alleles.other,
            _ if says_number(heading) => &mut alleles.position,
            _ if says_chromosome(heading) => &mut alleles.chromosome,
            _ => continue,
        };
        alleles.ambiguous |= cell.replace(at).is_some()
            || build_over(finder.sheet, 0..=finder.header, at)
                .is_some_and(|over| over.build != finder.build);
    }
    columns.check(finder.sheet)?;
    Ok(columns)
}

/// The only gene in a cell, or why there is none.
pub(super) fn gene_of(cell: &str) -> Result<Vec<String>, String> {
    if is_date(&plain(cell)) {
        return Err(format!(
            "The gene is the date {cell}, which a spreadsheet makes of names such as SEPT2 or MARCH1."
        ));
    }
    Ok(symbols(cell))
}

/// The same in the column of the genes, where `HER2 (ERBB2)`, all of it names of one gene, is today's.
pub(super) fn genes_in_column(cell: &str) -> Result<Vec<String>, String> {
    let found = gene_of(cell)?;
    let text = plain(cell);
    let words: Vec<_> = gene_words(&text).collect();
    let is_read = !found.is_empty() && found.iter().all(|gene| is_gene(gene));
    if is_read || has_other_meaning(&text.trim().to_ascii_uppercase()) {
        return Ok(found);
    }
    let called = words
        .iter()
        .map(|word| genes_called(word, words.len() == 1));
    let shared = called.reduce(|mut genes, other| {
        genes.retain(|gene| other.contains(gene));
        genes
    });
    Ok(match shared.as_deref() {
        Some([gene]) => vec![(*gene).to_owned()],
        _ => found,
    })
}

/// The name of a gene before it got a number. It's sent as typed, because a relative can be meant.
pub(super) fn old_name(cell: &str, gene: &str) -> Option<String> {
    let text = plain(cell);
    let mut words = gene_words(&text);
    let word = words.next().filter(|_| words.next().is_none())?;
    (genes_called(word, true) == [gene] && got_number(word, gene)).then(|| word.to_owned())
}

/// Whether a cell below a heading for genes can be one.
fn is_gene_cell(sheet: &Sheet, row: usize, column: usize) -> bool {
    let cell = sheet.cell(row, column);
    let has_other = || genes_in_column(cell).is_ok_and(|genes| !genes.is_empty());
    sheet.has(row, column, Fact::Symbol) || symbols(cell).is_empty() && has_other()
}
