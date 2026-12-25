//! The gene names that may leave the computer.

/// One name a line, sorted by its bytes, below a line that says where they are from.
const NAMES: &str = include_str!("genes.txt");

/// Whether HGNC has a gene of this name, today or, where the service still uses it, earlier.
pub(super) fn is_gene(word: &str) -> bool {
    if word.is_empty() || word.contains(['\n', '#']) {
        return false;
    }
    let (mut low, mut high) = (0, NAMES.len());
    while low < high {
        let middle = low + (high - low) / 2;
        let before = NAMES.get(..middle).and_then(|text| text.rfind('\n'));
        let start = before.map_or(0, |at| at + 1);
        let rest = NAMES.get(start..).unwrap_or_default();
        let line = rest.split('\n').next().unwrap_or_default();
        match line.cmp(word) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => low = start + line.len() + 1,
            std::cmp::Ordering::Greater => high = start,
        }
    }
    false
}
