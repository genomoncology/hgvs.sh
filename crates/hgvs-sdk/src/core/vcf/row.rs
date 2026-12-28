//! One variant row: its columns, its alternate alleles and its samples' values.

use super::super::filter::number;
use super::super::words::excerpt;
use super::contig;

const MAX_ALLELE_BASES: usize = 1_000;
/// The longest name that the service reads.
const MAX_NAME: usize = 1_000;

/// An allele as [`Lookup::Send`] has it, with the genome build of its file, such as
/// `17|7577538|C|T|GRCh38`. Without the build, the service would look at the other one too. A name
/// that the build would make too long goes without it.
pub fn on_build(allele: &str, assembly: &str) -> String {
    if allele.len() + 1 + assembly.len() > MAX_NAME {
        return allele.to_owned();
    }
    format!("{allele}|{assembly}")
}

/// The columns of one row, as written.
#[derive(Clone, Copy)]
pub struct Row<'a> {
    /// Its place among the variant rows, counting from 1.
    pub number: usize,
    /// CHROM.
    pub chrom: &'a str,
    /// POS.
    pub pos: u64,
    /// ID.
    pub id: &'a str,
    /// REF.
    pub ref_allele: &'a str,
    /// ALT, with commas between alleles.
    pub alts: &'a str,
    /// QUAL.
    pub quality: &'a str,
    /// FILTER.
    pub filters: &'a str,
    /// INFO.
    pub info: &'a str,
    /// Everything before INFO.
    pub prefix: &'a str,
    /// Everything after INFO: FORMAT and the samples.
    pub tail: Option<&'a str>,
}

impl std::fmt::Debug for Row<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Row")
            .field("number", &self.number)
            .field("chrom", &self.chrom)
            .field("pos", &self.pos)
            .finish_non_exhaustive()
    }
}

/// What to do about one alternate allele.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// Send this description to the service.
    Send(String),
    /// Don't, for this reason.
    Skip(&'static str),
}

impl<'a> Row<'a> {
    /// Read a line that is not blank and not part of the header.
    pub fn parse(line: &'a str, number: usize) -> Result<Self, String> {
        let malformed = |problem: &str| format!("Malformed VCF at row {number}: {problem}");
        let mut parts = line.splitn(9, '\t');
        let mut column = || {
            parts
                .next()
                .ok_or_else(|| malformed("expected at least 8 tab-separated columns."))
        };
        let [
            chrom,
            pos_text,
            id,
            ref_allele,
            alts,
            quality,
            filters,
            info,
        ] = [
            column()?,
            column()?,
            column()?,
            column()?,
            column()?,
            column()?,
            column()?,
            column()?,
        ];
        let tail = parts.next();
        if chrom.is_empty() || ref_allele.is_empty() || alts.is_empty() {
            return Err(malformed("CHROM, REF and ALT must be non-empty."));
        }
        let invalid =
            |what: &str, text: &str| malformed(&format!("invalid {what} '{}'.", excerpt(text)));
        let pos = position(pos_text).ok_or_else(|| invalid("position", pos_text))?;
        if !is_iupac_base_seq(ref_allele) {
            return Err(invalid("REF allele", ref_allele));
        }
        for alt in alts.split(',') {
            if alt.is_empty() {
                return Err(malformed("empty alternate allele."));
            }
            if !is_iupac_base_seq(alt) && not_sequence(alt).is_none() {
                return Err(invalid("ALT allele", alt));
            }
        }
        let before_info = line.len() - info.len() - 1 - tail.map_or(0, |tail| tail.len() + 1);
        Ok(Self {
            number,
            chrom,
            pos,
            id,
            ref_allele,
            alts,
            quality,
            filters,
            info,
            prefix: line.get(..before_info).unwrap_or_default(),
            tail,
        })
    }

    /// The alternate alleles in order. A row without one has the single entry `.`.
    pub fn alleles(&self) -> impl Iterator<Item = &'a str> + use<'a> {
        self.alts.split(',')
    }

    /// The values of the sample in this place, counting from 0. A short row has none.
    pub fn sample(&self, index: usize) -> Sample<'a> {
        let mut columns = self.tail.unwrap_or_default().split('\t');
        Sample {
            keys: columns.next().unwrap_or_default(),
            values: columns.nth(index).unwrap_or_default(),
        }
    }

    /// The values of every sample that the row has, in order.
    pub fn samples(&self) -> impl Iterator<Item = Sample<'a>> + use<'a> {
        let mut columns = self.tail.unwrap_or_default().split('\t');
        let keys = columns.next().unwrap_or_default();
        columns.map(move |values| Sample { keys, values })
    }

    /// Whether the service can look up `alt`, one of this row's alleles. `skip` is a reason that
    /// holds for the whole row, such as [`Header::mitochondrial_skip`](super::Header::mitochondrial_skip).
    pub fn lookup(&self, alt: &str, skip: Option<&'static str>) -> Lookup {
        if let Some(reason) = not_sequence(alt) {
            return Lookup::Skip(reason);
        }
        if self.ref_allele.len() > MAX_ALLELE_BASES || alt.len() > MAX_ALLELE_BASES {
            return Lookup::Skip("longer than 1,000 bases");
        }
        if has_ambiguous_base(self.ref_allele) || has_ambiguous_base(alt) {
            return Lookup::Skip("ambiguous base");
        }
        if let Some(reason) = skip {
            return Lookup::Skip(reason);
        }
        let Some(chrom) = contig(self.chrom) else {
            return Lookup::Skip("unsupported contig");
        };
        Lookup::Send(format!(
            "{chrom}|{}|{}|{}",
            self.pos,
            self.ref_allele.to_ascii_uppercase(),
            alt.to_ascii_uppercase()
        ))
    }
}

/// One sample's values in a row, under the row's FORMAT keys.
#[derive(Clone, Copy)]
pub struct Sample<'a> {
    keys: &'a str,
    values: &'a str,
}

impl std::fmt::Debug for Sample<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sample").finish_non_exhaustive()
    }
}

impl<'a> Sample<'a> {
    /// Whether the row's FORMAT lists `key`.
    pub(super) fn has(&self, key: &str) -> bool {
        self.keys.split(':').any(|found| found == key)
    }

    /// Whether this person has no reads here. One positive count settles that even
    /// when a dot elsewhere in AD prevents computing a total or a fraction.
    pub(super) fn no_reads(self) -> bool {
        let counts = self.get("AD").map(|ad| ad.split(',').map(number));
        if self.has("DP") {
            return self.get("DP").and_then(number) == Some(0.0)
                && !counts.is_some_and(|ad| ad.flatten().any(|n| n > 0.0));
        }
        counts.is_some_and(|mut ad| ad.all(|n| n == Some(0.0)))
    }

    /// The value under `key`, unless it is missing.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        let place = self.keys.split(':').position(|found| found == key)?;
        let value = self.values.split(':').nth(place)?;
        (!matches!(value, "" | ".")).then_some(value)
    }
}

/// Offset and bases left after removing the unchanged suffix and prefix, in that order.
pub(crate) fn changed_bases<'a>(before: &'a str, after: &'a str) -> (usize, &'a [u8], &'a [u8]) {
    let (mut old, mut new) = (before.as_bytes(), after.as_bytes());
    while let ([a @ .., x], [b @ .., y]) = (old, new)
        && x.eq_ignore_ascii_case(y)
    {
        (old, new) = (a, b);
    }
    let mut offset = 0;
    while let ([x, a @ ..], [y, b @ ..]) = (old, new)
        && x.eq_ignore_ascii_case(y)
    {
        (old, new) = (a, b);
        offset += 1;
    }
    (offset, old, new)
}

pub(super) fn position(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u64>().ok().filter(|&pos| pos > 0)
}

/// What an ALT entry is when it isn't a sequence of bases.
fn not_sequence(alt: &str) -> Option<&'static str> {
    match alt {
        "*" => Some("spanning deletion"),
        "." => Some("no alternate allele"),
        _ if is_symbolic_allele(alt) => Some("symbolic allele"),
        _ if is_breakend_allele(alt) => Some("breakend"),
        _ => None,
    }
}

fn is_sendable_base(b: u8) -> bool {
    matches!(
        b,
        b'A' | b'C' | b'G' | b'T' | b'N' | b'a' | b'c' | b'g' | b't' | b'n'
    )
}

fn is_ambiguous_base(b: u8) -> bool {
    matches!(
        b,
        b'R' | b'Y'
            | b'S'
            | b'W'
            | b'K'
            | b'M'
            | b'B'
            | b'D'
            | b'H'
            | b'V'
            | b'r'
            | b'y'
            | b's'
            | b'w'
            | b'k'
            | b'm'
            | b'b'
            | b'd'
            | b'h'
            | b'v'
    )
}

pub(super) fn is_iupac_base_seq(seq: &str) -> bool {
    !seq.is_empty()
        && seq
            .bytes()
            .all(|b| is_sendable_base(b) || is_ambiguous_base(b))
}

fn has_ambiguous_base(seq: &str) -> bool {
    seq.bytes().any(is_ambiguous_base)
}

fn is_symbolic_allele(alt: &str) -> bool {
    let Some(inner) = alt.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    !inner.is_empty()
        && !inner
            .bytes()
            .any(|b| b.is_ascii_whitespace() || matches!(b, b'<' | b'>' | b','))
}

fn is_breakend_mate(mate: &str) -> bool {
    let Some((contig, pos)) = mate.rsplit_once(':') else {
        return false;
    };
    !contig.is_empty()
        && !pos.is_empty()
        && pos.bytes().all(|b| b.is_ascii_digit())
        && !contig
            .bytes()
            .any(|b| b.is_ascii_whitespace() || matches!(b, b'[' | b']'))
}

fn is_breakend_allele(alt: &str) -> bool {
    if let Some(seq) = alt.strip_prefix('.') {
        return is_iupac_base_seq(seq);
    }
    if let Some(seq) = alt.strip_suffix('.') {
        return is_iupac_base_seq(seq);
    }
    for delim in ['[', ']'] {
        if let Some(rest) = alt.strip_prefix(delim)
            && let Some((mate, seq)) = rest.split_once(delim)
        {
            return is_breakend_mate(mate) && is_iupac_base_seq(seq);
        }
        if let Some(rest) = alt.strip_suffix(delim)
            && let Some((seq, mate)) = rest.split_once(delim)
        {
            return is_iupac_base_seq(seq) && is_breakend_mate(mate);
        }
    }
    false
}
