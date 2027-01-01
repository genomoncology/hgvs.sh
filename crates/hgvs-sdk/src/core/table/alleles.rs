//! Bases beside an rs number. Only an ordered Ref and Alt can name the change.

use super::{
    address, builds::build_in_cell, cut::shown, grammar, is_nothing, note, place::Place,
    sheet::Sheet,
};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Alleles {
    pub chromosome: Option<usize>,
    pub position: Option<usize>,
    pub reference: Option<usize>,
    pub alternate: Option<usize>,
    pub effect: Option<usize>,
    pub other: Option<usize>,
    pub ambiguous: bool,
}

impl Alleles {
    pub(super) fn address_columns(self) -> Option<[usize; 4]> {
        let (chr, pos) = (self.chromosome?, self.position?);
        Some([chr, pos, self.reference?, self.alternate?])
    }

    pub(super) fn read(self, sheet: &Sheet, row: usize) -> Option<Box<Evidence>> {
        let mut ambiguous = self.ambiguous;
        let mut get = |column: Option<usize>| {
            let at = column?;
            ambiguous |= sheet.is_raised(row, at);
            let text = sheet.cell(row, at).trim();
            (!is_nothing(text)).then(|| text.to_ascii_uppercase())
        };
        let chromosome = get(self.chromosome);
        let position = get(self.position);
        let ordered = [get(self.reference), get(self.alternate)];
        let pair = [get(self.effect), get(self.other)];
        let mut alleles = ordered.iter().chain(&pair);
        if chromosome.is_none() && position.is_none() && alleles.all(Option::is_none) {
            return None;
        }
        Some(Box::new(Evidence {
            ordered,
            pair,
            chromosome,
            position,
            ambiguous,
            sent: false,
        }))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Evidence {
    ordered: [Option<String>; 2],
    pair: [Option<String>; 2],
    chromosome: Option<String>,
    position: Option<String>,
    ambiguous: bool,
    pub(super) sent: bool,
}

impl Evidence {
    pub(super) fn has_pair(&self) -> bool {
        self.ordered.iter().all(Option::is_some) || self.pair.iter().all(Option::is_some)
    }

    fn chromosome(&self) -> Option<&str> {
        let chr = self.chromosome.as_deref()?;
        Some(chr.strip_prefix("CHR").unwrap_or(chr))
    }

    pub(super) fn question(&self) -> Option<String> {
        if self.ambiguous {
            return None;
        }
        let [Some(reference), Some(alternate)] = &self.ordered else {
            return None;
        };
        let chr = self.chromosome()?;
        let pos = self.position.as_deref()?;
        let name = format!("{chr}-{pos}-{reference}-{alternate}");
        // Don't let a cell supply an extra field or a build label.
        address(&name).filter(|a| a.build.is_none())?;
        Some(name)
    }

    pub(super) fn doubt(&self, name: &str, is_star: bool) -> Option<&'static str> {
        if self.ambiguous {
            return Some("The allele columns or their genome builds aren't clear.");
        }
        let place = Place::of_answer(name);
        if self
            .chromosome()
            .is_some_and(|chr| place.as_ref().and_then(|p| p.chromosome.as_deref()) != Some(chr))
            || self.position.as_ref().is_some_and(|pos| {
                pos.parse::<i64>()
                    .ok()
                    .is_none_or(|n| place.as_ref().and_then(Place::position) != Some(n))
            })
        {
            return Some(if is_star {
                "The place beside the star name doesn't match the answer."
            } else {
                "The place beside the rs number doesn't match the answer."
            });
        }
        let present = |pair: &[Option<String>; 2]| pair.iter().any(Option::is_some);
        if !present(&self.ordered) && !present(&self.pair) {
            return None;
        }
        let Some([reference, alternate]) = place.as_ref().and_then(Place::exchange) else {
            return Some(if is_star {
                "The alleles beside the star name couldn't be compared with the answer."
            } else {
                "The alleles beside the rs number couldn't be compared with the answer."
            });
        };
        let agrees =
            |cell: &Option<String>, base: &str| cell.as_deref().is_none_or(|value| value == base);
        if !agrees(&self.ordered[0], reference) || !agrees(&self.ordered[1], alternate) {
            return Some(if is_star {
                "Ref or Alt beside the star name doesn't match the answer."
            } else {
                "Ref or Alt beside the rs number doesn't match the answer."
            });
        }
        let fits = |a, b| agrees(&self.pair[0], a) && agrees(&self.pair[1], b);
        if !fits(reference, alternate) && !fits(alternate, reference) {
            return Some("The effect and other alleles don't match the answer on this strand.");
        }
        None
    }
}

/// The columns that write a variant as a place and its bases.
#[derive(Clone, Copy, Debug)]
pub(super) struct Four {
    /// Chromosome, position, Ref and Alt. Only these are sent, and beside a `-` the end.
    pub cells: [usize; 4],
    /// Where the variant ends, which a `-` in Ref or Alt needs.
    pub end: Option<usize>,
    pub strand: Option<usize>,
    /// Whether Alt is the `Tumor_Seq_Allele2` of a MAF file.
    pub is_maf: bool,
    pub first_allele: Option<usize>,
    /// The columns that name the genome build in their cells, such as `NCBI_Build`.
    pub builds: [Option<usize>; 6],
}

// What a cell has to be.
const POSITION: &str = "a position in plain digits from 1 up";
const BASES: &str = "DNA bases (A, C, G and T)";
const END: &str = "the end that the position and the bases give";
const BUILD: &str = "one genome build that we know, such as GRCh38";
const STRAND: &str = "'+', the strand that Ref and Alt have to be on";
const FIRST_ALLELE: &str = "one of this row's two alleles, so it can be another change";

/// A position as `POSITION` says.
fn position(text: &str) -> Option<usize> {
    let is_plain = (1..=9).contains(&text.len())
        && !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|_| is_plain)
}

pub(super) fn whole(text: &str) -> Option<i64> {
    let text = text.trim().trim_start_matches('\'');
    if text.contains(',') {
        let (n, rest) = super::place::number(text)?;
        return rest.is_empty().then_some(n);
    }
    let number = text.parse::<f64>().ok()?;
    (number.fract() == 0.).then_some(number as i64)
}

pub(super) fn bases(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b"ACGTacgt".contains(&b))
}

/// Read chromosome, position, Ref and Alt once, or say which cell doesn't fit.
pub(super) fn read_four(
    sheet: &Sheet,
    header: usize,
    row: usize,
    four: Four,
) -> Result<Option<String>, note::Note> {
    let cell = |column: usize| sheet.cell(row, column).trim();
    let columns = four.cells;
    let cells = columns.map(cell);
    let heads = columns.map(|column| sheet.cell(header, column).trim());
    let [_, pos_cell, ref_cell, alt_cell] = cells;
    let mut pairs = cells.iter().zip(heads);
    if pairs.all(|(cell, head)| cell.eq_ignore_ascii_case(head))
        || [pos_cell, ref_cell, alt_cell].into_iter().all(is_nothing)
    {
        return Ok(None);
    }
    if columns.iter().any(|&column| sheet.is_raised(row, column)) {
        let text = "A cell of this row has raised or lowered text, such as a footnote mark, so nothing was sent. Remove the mark and try again.";
        return Err(note::Note::doubt(note::Reason::RaisedText, text));
    }
    let [upper, _, reference, alternate] = cells.map(str::to_ascii_uppercase);
    let chromosome = upper.strip_prefix("CHR").unwrap_or(&upper);
    // A `-` stands for no bases, but not on both sides.
    let is_insertion = reference == "-" && alternate != "-";
    let is_deletion = alternate == "-";
    let start = position(pos_cell);
    let check = |at, fits: bool, expected: &str| {
        if fits {
            return Ok(());
        }
        let head = shown(sheet.cell(header, at).trim());
        let text = match cell(at) {
            "" => format!("'{head}' is empty."),
            value => format!("'{}' in '{head}' isn't {expected}.", shown(value)),
        };
        Err(note::Note::doubt(note::Reason::NoChange, text))
    };
    let [chr, pos, before, after] = columns;
    let known = grammar::is_accession(&format!("chr{chromosome}"));
    check(chr, known, "a known chromosome")?;
    check(pos, start.is_some(), POSITION)?;
    check(before, is_insertion || bases(&reference), BASES)?;
    check(after, is_deletion || bases(&alternate), BASES)?;
    for at in four.builds.into_iter().flatten() {
        let value = cell(at);
        let known = is_nothing(value) || build_in_cell(value).is_some();
        check(at, known, BUILD)?;
    }
    // A dash can be a strand or a deletion.
    let empty = |s: &str| is_nothing(s) && s.is_ascii() && !s.contains('-');
    let dashed = is_insertion || is_deletion;
    if let Some(at) = four.strand.filter(|_| four.is_maf || dashed) {
        let strand = cell(at);
        let plus = matches!(strand, "+" | "1" | "+1") || empty(strand);
        check(at, plus, STRAND)?;
    }
    if let Some(at) = four.first_allele {
        let first = cell(at).to_ascii_uppercase();
        let fits = empty(&first) || first == reference || first == alternate;
        check(at, fits, FIRST_ALLELE)?;
    }
    let ends = start.zip(four.end.and_then(|at| position(cell(at))));
    if dashed {
        let dash = if is_insertion { before } else { after };
        let single = "clear without one End column beside it";
        check(dash, four.end.is_some(), single)?;
        let at = four.end.unwrap_or(dash);
        check(at, ends.is_some(), POSITION)?;
        if let Some((a, b)) = ends {
            let fits = if is_insertion {
                a == b || four.is_maf && b == a + 1
            } else {
                b + 1 == a + reference.len()
            };
            check(at, fits, END)?;
        }
    }
    let prefix = format!("chr{chromosome}:g.");
    Ok(Some(match ends {
        Some((start, _)) if is_insertion => format!("{prefix}{start}_{}ins{alternate}", start + 1),
        Some((a, b)) if is_deletion && a == b => format!("{prefix}{a}del{reference}"),
        Some((a, b)) if is_deletion => format!("{prefix}{a}_{b}del{reference}"),
        _ if chromosome == "M" => format!("chrM:{pos_cell}:{reference}:{alternate}"),
        _ => format!("{chromosome}-{pos_cell}-{reference}-{alternate}"),
    }))
}
