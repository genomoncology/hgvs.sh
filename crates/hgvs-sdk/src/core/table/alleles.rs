//! Bases beside an rs number. Only an ordered Ref and Alt can name the change.

use super::{address, cut::shown, grammar, is_nothing, note, place::Place, sheet::Sheet};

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

/// Read chromosome, position, Ref and Alt once, or say which cell doesn't fit.
pub(super) fn read_four(
    sheet: &Sheet,
    header: usize,
    row: usize,
    columns: [usize; 4],
) -> Result<Option<String>, note::Note> {
    let cells = columns.map(|column| sheet.cell(row, column).trim());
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
    let is_digits = (1..=9).contains(&pos_cell.len())
        && !pos_cell.starts_with('0')
        && pos_cell.bytes().all(|byte| byte.is_ascii_digit());
    let bases = |text: &str| !text.is_empty() && text.bytes().all(|byte| b"ACGT".contains(&byte));
    let is_chrom = grammar::is_accession(&format!("chr{chromosome}"));
    let checks = [
        (is_chrom, "a known chromosome"),
        (is_digits, "a position in plain digits from 1 up"),
        (bases(&reference), "DNA bases (A, C, G and T)"),
        (bases(&alternate), "DNA bases (A, C, G and T)"),
    ];
    let mut pairs = heads.into_iter().zip(cells).zip(checks);
    if let Some(((heading, value), (_, expected))) = pairs.find(|(_, (ok, _))| !ok) {
        let head = shown(heading);
        let text = match value {
            "" => format!("'{head}' is empty."),
            _ => format!("'{}' in '{head}' isn't {expected}.", shown(value)),
        };
        return Err(note::Note::doubt(note::Reason::NoChange, text));
    }
    Ok(Some(match chromosome {
        "M" => format!("chrM:{pos_cell}:{reference}:{alternate}"),
        _ => format!("{chromosome}-{pos_cell}-{reference}-{alternate}"),
    }))
}
