//! Give a change on a chromosome that was written without its `g.` the form that the cutter reads.
use super::{
    grammar::{self, Change},
    hidden,
    place::DASHES,
    questions::is_chromosome,
};
use std::borrow::Cow;

/// A number, plain or with a comma after every three digits, and what follows it.
fn number(text: &str) -> Option<(u64, &str)> {
    let rest = text.trim_start_matches(|sign: char| sign.is_ascii_digit() || sign == ',');
    let written = text.strip_suffix(rest)?;
    let mut groups = written.split(',');
    let is_grouped = matches!(groups.next()?.len(), 1..=3) && groups.all(|group| group.len() == 3);
    if written.starts_with('0') || written.contains(',') && !is_grouped {
        return None;
    }
    let plain = written.replace(',', "");
    // No chromosome has a billion bases.
    let number = (plain.len() <= 9).then(|| plain.parse().ok())??;
    Some((number, rest))
}

/// The change behind a chromosome's colon, such as `g.33471512_33484890del`, and what follows it.
/// It is written from the parts that were read. If one doesn't fit, there is no change.
fn change<'a>(chromosome: &str, text: &'a str) -> Option<(String, &'a str)> {
    let is_mitochondrial = chromosome.starts_with("chrM") || chromosome.starts_with("NC_012920.");
    let (kind, text) = match (text.strip_prefix("g."), text.strip_prefix("m.")) {
        (Some(rest), _) => ('g', rest),
        (_, Some(rest)) => ('m', rest),
        _ => (if is_mitochondrial { 'm' } else { 'g' }, text),
    };
    let (start, mut rest) = number(text)?;
    let mut place = start.to_string();
    if let Some(behind) = rest.strip_prefix(|sign| sign == '_' || DASHES.contains(&sign)) {
        let (end, behind) = number(behind).filter(|(end, _)| *end >= start)?;
        (place, rest) = (format!("{start}_{end}"), behind);
    }
    let rest = rest.strip_prefix([' ', '\u{00a0}']).unwrap_or(rest);
    let is_end = |sign: char| sign.is_whitespace() || matches!(sign, ';' | ')');
    let (mut edit, mut rest) = rest.split_at(rest.find(is_end).unwrap_or(rest.len()));
    // A comma belongs to a list only if a space follows. `A>T,G` stays whole and isn't read.
    if rest.starts_with(char::is_whitespace)
        && let Some(before) = edit.strip_suffix(',')
    {
        rest = text.get(text.len() - rest.len() - 1..)?;
        edit = before;
    }
    let edit = match edit.to_ascii_lowercase().as_str() {
        "deletion" => "del",
        "duplication" => "dup",
        "inversion" => "inv",
        _ => edit,
    };
    let dna = grammar::dna(kind, &format!("{place}{edit}"))?;
    // `140753336`, `140753336=` and `140753336A/T` don't say what the place becomes.
    let says_what = match dna.change {
        None => false,
        Some(Change::Exchange(..)) => dna.text.contains('>'),
        Some(_) => !dna.text.contains('='),
    };
    says_what.then(|| (format!("{kind}.{}", dna.text), rest))
}

/// The cell with `g.` or `m.` in each change that names its chromosome and is written in one piece.
/// If one such piece doesn't fit whole, the cell comes back as it is. Nothing from outside a piece
/// gets into it, because the names that leave the computer are cut from here.
pub(super) fn with_g(cell: &str) -> Cow<'_, str> {
    let text = hidden::plain(cell);
    let (mut rest, mut written) = (text.as_str(), String::new());
    while let Some((before, after)) = rest.split_once(':') {
        let is_name = |sign: char| {
            sign.is_ascii_alphanumeric() || "_.".contains(sign) || hidden::is_hidden(sign)
        };
        let outside = before.trim_end_matches(is_name);
        let word = before.get(outside.len()..).unwrap_or_default();
        let name = match word.split_at_checked(3) {
            Some((chr, name)) if chr.eq_ignore_ascii_case("chr") => format!("chr{name}"),
            _ => word.to_owned(),
        };
        if !is_chromosome(&name) && !name.starts_with("NC_") {
            written.extend([before, ":"]);
            rest = after;
            continue;
        }
        let starts_here = |sign: char| sign.is_whitespace() || matches!(sign, '(' | ';' | ',');
        if !is_chromosome(&name) || !(outside.is_empty() || outside.ends_with(starts_here)) {
            return cell.into();
        }
        let Some((change, behind)) = change(&name, after) else {
            return cell.into();
        };
        written.extend([outside, &name, ":", &change]);
        rest = behind;
    }
    written.push_str(rest);
    if written == text {
        cell.into()
    } else {
        written.into()
    }
}
