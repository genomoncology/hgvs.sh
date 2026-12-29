//! What a table and ClinVar call a variant, compared by group.

use super::{
    super::{ClinVar, ClinVarClassification, ClinVarRecord, vcf},
    hidden::plain,
    is_nothing,
};

/// Classifications that count as the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    /// Pathogenic or likely pathogenic.
    Harmful,
    Uncertain,
    Conflicting,
    /// Benign or likely benign.
    Harmless,
}

const WORDS: &[(&str, Group)] = &[
    ("pathogenic", Group::Harmful),
    ("likely pathogenic", Group::Harmful),
    ("probably pathogenic", Group::Harmful),
    ("p", Group::Harmful),
    ("lp", Group::Harmful),
    ("plp", Group::Harmful),
    ("pv", Group::Harmful),
    ("lpv", Group::Harmful),
    ("class 5", Group::Harmful),
    ("class 4", Group::Harmful),
    ("class v", Group::Harmful),
    ("class iv", Group::Harmful),
    ("uncertain significance", Group::Uncertain),
    ("uncertain", Group::Uncertain),
    ("unknown significance", Group::Uncertain),
    ("variant of uncertain significance", Group::Uncertain),
    ("variant of unknown significance", Group::Uncertain),
    ("vus", Group::Uncertain),
    ("vous", Group::Uncertain),
    ("us", Group::Uncertain),
    ("class 3", Group::Uncertain),
    ("class iii", Group::Uncertain),
    ("likely benign", Group::Harmless),
    ("probably benign", Group::Harmless),
    ("benign", Group::Harmless),
    ("lb", Group::Harmless),
    ("b", Group::Harmless),
    ("blb", Group::Harmless),
    ("bv", Group::Harmless),
    ("lbv", Group::Harmless),
    ("class 1", Group::Harmless),
    ("class 2", Group::Harmless),
    ("class i", Group::Harmless),
    ("class ii", Group::Harmless),
    ("conflicting", Group::Conflicting),
    (
        "conflicting classifications of pathogenicity",
        Group::Conflicting,
    ),
    (
        "conflicting interpretations of pathogenicity",
        Group::Conflicting,
    ),
];

/// Whether a word is one of the criteria of the ACMG, such as `PVS1` or `PM2_Supporting`.
fn is_criterion(word: &str) -> bool {
    let word = word.split('_').next().unwrap_or_default();
    let letters = word.trim_end_matches(|sign: char| sign.is_ascii_digit());
    letters.len() < word.len() && ["pvs", "ps", "pm", "pp", "ba", "bs", "bp"].contains(&letters)
}

fn one(text: &str) -> Option<Group> {
    let words = text.split([' ', '\u{a0}', '\n', '-', ',', '+']);
    let words: Vec<_> = words
        .filter(|word| !word.is_empty() && !is_criterion(word))
        .collect();
    let text = words.join(" ");
    WORDS
        .iter()
        .find(|(name, _)| *name == text)
        .map(|(_, group)| *group)
}

/// The group of a classification in a table, if every part of it means the same.
pub(super) fn read(cell: &str) -> Option<Group> {
    let mut text = plain(cell).to_lowercase();
    while let Some((before, rest)) = text.split_once('(') {
        let after = rest.split_once(')').map_or("", |(_, after)| after);
        text = format!("{before} {after}");
    }
    let mut groups = text.split(['/', ';', '|']).map(one);
    let first = groups.next()??;
    groups.all(|group| group == Some(first)).then_some(first)
}

/// What ClinVar says about inherited disease, if its terms are of one group. Other terms, such as
/// `drug response`, may stand beside it.
fn of_record(record: &ClinVarRecord) -> Option<Group> {
    let texts = vcf::inherited(record).filter_map(|entry| entry.text.as_deref());
    let terms = texts.flat_map(|text| text.split(['/', ';']));
    let terms = terms.map(|term| term.to_lowercase().replace(", low penetrance", ""));
    let mut groups = terms.filter_map(|term| one(&term));
    let first = groups.next()?;
    groups.all(|group| group == first).then_some(first)
}

/// Whether ClinVar's group is another than that of the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Verdict {
    /// One of the two has none.
    #[default]
    Nothing,
    Same,
    Other,
    /// Both have one, and one of them can't be read or holds several.
    Unclear,
}

impl Verdict {
    pub(super) fn text(self) -> &'static str {
        match self {
            Self::Nothing => "",
            Self::Same => "no",
            Self::Other => "yes",
            Self::Unclear => "not compared",
        }
    }
}

/// Compare ClinVar's group with that of the table, which may be about several changes. How ClinVar
/// classifies a combination says nothing about one of its changes.
pub(super) fn compare(cell: &str, is_shared: bool, clinvar: Option<&ClinVar>) -> Verdict {
    let Some(ClinVar::Records { records, .. }) = clinvar else {
        return Verdict::Nothing;
    };
    if is_nothing(cell) {
        return Verdict::Nothing;
    }
    let mut groups = records.iter().filter_map(of_record);
    let theirs = groups.next();
    let theirs = theirs.filter(|first| groups.all(|group| group == *first));
    match (read(cell), theirs) {
        _ if is_shared => Verdict::Unclear,
        (Some(ours), Some(theirs)) if ours == theirs => Verdict::Same,
        (Some(_), Some(_)) => Verdict::Other,
        _ => Verdict::Unclear,
    }
}

/// The id, the classification and the stars of each record. `has_names` is whether the service can tell
/// that ClinVar has no record.
pub(super) fn cells(clinvar: Option<&ClinVar>, has_names: bool) -> [String; 3] {
    let records = match clinvar {
        Some(ClinVar::Records { records, .. }) => records,
        Some(found @ ClinVar::Empty { .. }) => {
            let none = if has_names {
                "not in ClinVar"
            } else {
                "not found in ClinVar"
            };
            let said = found.elsewhere().unwrap_or(none.into());
            return [String::new(), said.into_owned(), String::new()];
        }
        None => return Default::default(),
    };
    let id = |record: &ClinVarRecord| record.variant_id.to_string();
    let class = |record: &ClinVarRecord| {
        let texts: Vec<_> = vcf::inherited(record)
            .filter_map(|entry| entry.text.as_deref())
            .collect();
        if !texts.is_empty() {
            return texts.join(", ");
        }
        // ClinVar may know the variant from tumors only.
        let others = record.classifications.iter().flatten();
        let others = others.filter_map(ClinVarClassification::with_kind);
        others.collect::<Vec<_>>().join(", ")
    };
    let stars = |record: &ClinVarRecord| {
        vcf::inherited_stars(record)
            .map(|stars| stars.to_string())
            .unwrap_or_default()
    };
    let all = |cell: &dyn Fn(&ClinVarRecord) -> String| {
        records.iter().map(cell).collect::<Vec<_>>().join("|")
    };
    [all(&id), all(&class), all(&stars)]
}
