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
        Some([
            self.chromosome?,
            self.position?,
            self.reference?,
            self.alternate?,
        ])
    }

    pub(super) fn read(self, sheet: &Sheet, row: usize) -> Option<Box<Evidence>> {
        let get = |column: Option<usize>| {
            let text = sheet.cell(row, column?).trim();
            (!is_nothing(text)).then(|| text.to_ascii_uppercase())
        };
        let ordered = [get(self.reference), get(self.alternate)];
        let pair = [get(self.effect), get(self.other)];
        let chromosome = get(self.chromosome);
        let position = get(self.position);
        if ordered.iter().chain(&pair).all(Option::is_none)
            && chromosome.is_none()
            && position.is_none()
        {
            return None;
        }
        let mut evidence = Evidence {
            ordered,
            pair,
            chromosome,
            position,
            ambiguous: self.ambiguous,
            sent: false,
        };
        let present_columns = [
            self.chromosome,
            self.position,
            self.reference,
            self.alternate,
            self.effect,
            self.other,
        ];
        evidence.ambiguous |= present_columns
            .into_iter()
            .flatten()
            .any(|column| sheet.is_raised(row, column));
        Some(Box::new(evidence))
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

/// Whether the cells beside the bases fit them: each column, whether it does, and what would.
fn check_beside<'a>(
    four: Four,
    cell: impl Fn(usize) -> &'a str,
    alleles: [&str; 2],
) -> Vec<(usize, bool, &'static str)> {
    // A dash isn't nothing here: it can be a strand or a deletion.
    let is_empty = |text: &str| is_nothing(text) && text.is_ascii() && !text.contains('-');
    let is_known = |text: &str| is_nothing(text) || build_in_cell(text).is_some();
    let is_plus = |text: &str| matches!(text, "+" | "1" | "+1") || is_empty(text);
    let is_ours = |text: &str| {
        is_empty(text)
            || alleles
                .iter()
                .any(|allele| allele.eq_ignore_ascii_case(text))
    };
    let strand = four
        .strand
        .filter(|_| four.is_maf || alleles.contains(&"-"));
    let builds = four.builds.into_iter().flatten();
    let builds = builds.map(|column| (column, is_known(cell(column)), BUILD));
    let strand = strand.map(|column| (column, is_plus(cell(column)), STRAND));
    let first = four.first_allele;
    let first = first.map(|column| (column, is_ours(cell(column)), FIRST_ALLELE));
    builds.chain(strand).chain(first).collect()
}

/// The deletion or insertion of a row with a `-` in Alt or Ref, if it ends there.
fn dashed_change(
    (start, end): (usize, usize),
    [reference, alternate]: [&str; 2],
    is_maf: bool,
) -> Option<String> {
    if reference == "-" {
        // ANNOVAR repeats the position as the end, and only MAF gives the one behind it.
        let behind = start + 1;
        let is_end = end == start || is_maf && end == behind;
        return is_end.then(|| format!("{start}_{behind}ins{alternate}"));
    }
    let range = match reference.len() {
        1 => start.to_string(),
        _ => format!("{start}_{end}"),
    };
    (end + 1 == start + reference.len()).then(|| format!("{range}del{reference}"))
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
    let bases = |text: &str| !text.is_empty() && text.bytes().all(|byte| b"ACGT".contains(&byte));
    // A `-` stands for no bases, but not on both sides.
    let is_insertion = reference == "-" && alternate != "-";
    let is_deletion = alternate == "-";
    let start = position(pos_cell);
    let is_chrom = grammar::is_accession(&format!("chr{chromosome}"));
    let [chrom_column, pos_column, ref_column, alt_column] = columns;
    let mut checks = vec![
        (chrom_column, is_chrom, "a known chromosome"),
        (pos_column, start.is_some(), POSITION),
        (ref_column, is_insertion || bases(&reference), BASES),
        (alt_column, is_deletion || bases(&alternate), BASES),
    ];
    let alleles = [reference.as_str(), alternate.as_str()];
    checks.extend(check_beside(four, cell, alleles));
    let mut change = None;
    if is_insertion || is_deletion {
        let dashed = if is_insertion { ref_column } else { alt_column };
        let end_column = four.end.unwrap_or(dashed);
        let end = position(cell(end_column));
        let ends = start.zip(end);
        change = ends.and_then(|ends| dashed_change(ends, alleles, four.is_maf));
        checks.extend([
            (
                dashed,
                four.end.is_some(),
                "clear without one End column beside it",
            ),
            (end_column, end.is_some(), POSITION),
            (end_column, change.is_some(), END),
        ]);
    }
    if let Some((column, _, expected)) = checks.into_iter().find(|(_, is_fit, _)| !is_fit) {
        let head = shown(sheet.cell(header, column).trim());
        let text = match cell(column) {
            "" => format!("'{head}' is empty."),
            value => format!("'{}' in '{head}' isn't {expected}.", shown(value)),
        };
        return Err(note::Note::doubt(note::Reason::NoChange, text));
    }
    if let Some(change) = change {
        return Ok(Some(format!("chr{chromosome}:g.{change}")));
    }
    Ok(Some(match chromosome {
        "M" => format!("chrM:{pos_cell}:{reference}:{alternate}"),
        _ => format!("{chromosome}-{pos_cell}-{reference}-{alternate}"),
    }))
}
