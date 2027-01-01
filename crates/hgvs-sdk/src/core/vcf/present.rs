//! Words shared by VCF viewers. No abbreviation, styling or locale-specific punctuation.

use super::super::filter::{Comparison, Kind, MISSING, Simple, Step, UNKNOWN};
use super::super::{Annotation, AnnotationBatchResponse, BatchItem, GnomadStatus, decode_answer};
use super::family::{Part, location};
use super::frequency::{LARGE, LEFT_OUT};
use super::reply::INHERITED_ORDER;
use super::{Build, COLUMNS, Column, FamilyWord, Role, Roles, Sex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) type Names = &'static [(&'static str, &'static str)];
const LABELS: Names = &[
    ("gene", "Gene"),
    ("hgvs_c", "Change"),
    ("protein", "Protein"),
    ("clinvar", "ClinVar"),
    ("consequence", "Consequence"),
    ("genotype", "Genotype"),
    ("depth", "Depth"),
    ("clinvar_stars", "Review"),
    ("position", "Position"),
    ("clinvar_tumor", "ClinVar for tumors"),
    ("clinvar_tumor_stars", "Review for tumors"),
    ("clinvar_tumor_use", "Tumor tier’s use"),
    ("clinvar_id", "ClinVar ID"),
    ("gq", "Genotype quality"),
    ("allele_fraction", "Allele fraction"),
    ("quality", "Quality"),
    ("pass", "Passed"),
    ("caller_somatic", "Called somatic"),
    ("filter", "Filter names"),
    ("gnomad_max_af", "Frequency"),
    ("gnomad_any_group_af", "Highest frequency"),
    ("gnomad_any_group", "Highest group overall"),
    ("gnomad_af", "Frequency in everybody"),
    ("gnomad_left_out_af", "Frequency in groups left out"),
    ("gnomad_hom", "With two copies"),
    ("gnomad_hemi", "With a single X or Y"),
    ("gnomad", "gnomAD’s answer"),
    ("gnomad_max_group", "Most common in"),
    ("gnomad_max_an", "Alleles read"),
    ("transcript", "Transcript"),
    ("hgvs_g", "Genomic name"),
    ("chromosome", "Chromosome"),
    ("id", "ID"),
    ("ref", "Reference"),
    ("alt", "Alternate"),
];
/// What a cell for a ClinVar classification says when there is none. A filter knows the same words.
/// The service has ClinVar's list of names, and ClinVar has no record of the change.
pub(in super::super) const NO_RECORD: &str = "No record";
/// The service has no such list, or nobody asked it. So ClinVar may have the change in another record.
pub(in super::super) const NONE_FOUND: &str = "None found";
/// ClinVar has a record of the change, without a classification of this kind.
pub(in super::super) const NO_CLASSIFICATION: &str = "No classification";
pub(in super::super) const TOGETHER: &str = "Only together with others";
/// In a cell the haplotype's name follows.
pub(in super::super) const HAPLOTYPE: &str = "As the haplotype";
/// For each `place` of a record that ClinVar lists under a name of the change.
pub(in super::super) const LISTED_FOR_ANOTHER: &str = "Name listed for another change";
pub(in super::super) const LISTED_WITHOUT_PLACE: &str = "Listed without a place";
pub(in super::super) const LISTED_NOT_EXACT: &str = "Listed without an exact place";
pub(in super::super) const LISTED_ON_OTHER_BUILD: &str = "Name listed on the other build";
pub(in super::super) const LISTED_NOT_COMPARED: &str = "Name listed, not compared";
pub(in super::super) const LISTED: &str = "Name listed";
/// All of them, in the order of a list.
pub(super) const WITHOUT: &[&str] = &[
    NO_RECORD,
    TOGETHER,
    HAPLOTYPE,
    LISTED_FOR_ANOTHER,
    LISTED_WITHOUT_PLACE,
    LISTED_NOT_EXACT,
    LISTED_ON_OTHER_BUILD,
    LISTED_NOT_COMPARED,
    LISTED,
    NONE_FOUND,
    NO_CLASSIFICATION,
];
const ZERO: &str = "Zero copies";
const NOT_SEEN: &str = "Not seen";
const UNKNOWN_FREQUENCY: &str = "Can’t say";
/// Explanation for a starred frequency in a table.
pub fn frequency_star() -> String {
    let mut groups = LEFT_OUT.to_vec();
    groups.sort_by_key(|id| *id != "fin");
    let mut list = String::new();
    for (at, id) in groups.iter().enumerate() {
        if at > 0 {
            list.push_str(if at + 1 == groups.len() { " or " } else { ", " });
        }
        list.push_str(match *id {
            "fin" => "Finnish",
            "remaining" => "ungrouped",
            _ => name(GROUPS, id).unwrap_or(id),
        });
    }
    format!("* Highest among {list} people, whom Rare leaves out.")
}

pub(super) const NOT_SEEN_EXPLANATION: &str =
    "gnomAD checked this spot well in many people and saw it in none.";
pub(super) const ZERO_EXPLANATION: &str =
    "gnomAD lists the change, but no reading of it passed the checks.";

const SHARES: &[&str] = &[
    "gnomad_max_af",
    "gnomad_any_group_af",
    "gnomad_af",
    "gnomad_left_out_af",
];
const PATHOGENIC: [&str; 2] = ["Pathogenic", "Likely pathogenic"];
const BENIGN: [&str; 2] = ["Benign", "Likely benign"];
pub(super) const ALL: [(&str, [&str; 2]); 2] =
    [("All pathogenic", PATHOGENIC), ("All benign", BENIGN)];
type Parts = &'static [(u8, &'static str, &'static str)];
pub(super) const FAMILY_PARTS: Parts = &[
    (1, "child_only", "Child only"),
    (3, "child_father", "Child and father"),
    (5, "child_mother", "Child and mother"),
    (7, "all_three", "All three"),
    (2, "father_only", "Father only"),
    (4, "mother_only", "Mother only"),
    (6, "father_mother", "Father and mother"),
];
pub(super) const TUMOR_PARTS: Parts = &[
    (1, "tumor_only", "Only in the tumor"),
    (3, "both", "In both"),
    (2, "normal_only", "Only in the normal"),
];
/// The circles of a family, and all that they hold.
pub(super) const OF_FAMILY: [&str; 2] = ["Family", "Whole family"];
pub(super) const OF_TUMOR: [&str; 2] = ["Tumor and normal", "Both samples"];
pub(super) const NONE: &str = "none";
pub(super) const UNSETTLED: &str = "unsettled";

fn parts() -> impl Iterator<Item = (&'static str, &'static str)> {
    FAMILY_PARTS
        .iter()
        .chain(TUMOR_PARTS)
        .map(|&(_, k, v)| (k, v))
        .chain([(NONE, "In none of them"), (UNSETTLED, "Not settled")])
}

pub(super) const ASKS: [(&str, FamilyWord, [&str; 2]); 4] = [
    (
        "new_in_child",
        FamilyWord::NewInChild,
        ["New in the child", "No parent who could pass it on has it"],
    ),
    (
        "both_copies",
        FamilyWord::BothCopies,
        ["From both parents", "Two copies, one from each"],
    ),
    (
        "x_from_mother",
        FamilyWord::XFromMother,
        [
            "On X, from the mother",
            "A boy’s only X, and she has one copy",
        ],
    ),
    (
        "two_hits",
        FamilyWord::TwoHits,
        [
            "Two hits in one gene",
            "Two different changes on opposite copies in the child",
        ],
    ),
];
pub(super) const DOUBTS: Names = &[
    ("badly", "read badly"),
    ("unread", "quality unknown"),
    ("unknown", "unclear"),
];
pub(super) const SHARE: (&str, Names) = (
    "Share of reads, %",
    &[
        ("0%", "0"),
        ("1-24%", "1–24"),
        ("25-44%", "25–44"),
        ("45-64%", "45–64"),
        ("65-100%", "65–100"),
        (MISSING, "without a share"),
    ],
);
pub(super) const OTHER: &str = "other";
pub(super) const EFFECT: (&str, Names) = (
    "Effects",
    &[
        ("missense", "Missense"),
        ("frameshift", "Frameshift"),
        ("nonsense", "Nonsense"),
        ("splice_site", "Splice site"),
        ("synonymous", "Synonymous"),
        (OTHER, "Other"),
        (MISSING, "none given"),
        (UNKNOWN, "not known"),
    ],
);
const X_NOTE: &str =
    "A boy has his X from his mother, so it doesn’t matter here what his father carries.";
const Y_NOTE: &str =
    "A boy has his Y from his father, so it doesn’t matter here what his mother carries.";
const MT_NOTE: &str =
    "MT comes from the mother, so it doesn’t matter here what the father carries.";
const COPIES: Names = &[
    ("none", "None"),
    ("single", "Has it"),
    ("one", "One copy"),
    ("two", "Two copies"),
    ("missing", "No genotype"),
    ("unread", "Not read"),
    ("uncounted", "Not counted"),
];

/// What stands in place of an answer.
pub(super) const WAITING: &str = "Looking up…";
pub(super) const REFUSED: &str = "Refused";
pub(crate) const NO_ANSWER: &str = "No answer";
pub(super) const SKIPPED: &str = "Can’t be looked up";
/// Why an allele can't be looked up.
pub(super) const WHY: Names = &[
    ("spanning deletion", "part of a deletion in another row"),
    ("symbolic allele", "no exact bases in the file"),
    ("breakend", "no exact bases in the file"),
    ("no alternate allele", "no change in the file"),
    ("ambiguous base", "an unclear base"),
    ("unsupported contig", "a sequence that isn’t looked up"),
    ("the service failed", "no answer from the service"),
];
/// gnomAD's answer without a number.
const ANSWERS: Names = &[
    ("seen", "Seen"),
    ("zero", ZERO),
    ("not_seen", NOT_SEEN),
    ("not_covered", UNKNOWN_FREQUENCY),
];
/// gnomAD's groups.
pub(super) const GROUPS: Names = &[
    ("afr", "African"),
    ("amr", "Admixed American"),
    ("asj", "Ashkenazi Jewish"),
    ("eas", "East Asian"),
    ("fin", "European (Finnish)"),
    ("mid", "Middle Eastern"),
    ("nfe", "European (non-Finnish)"),
    ("sas", "South Asian"),
    ("remaining", "In no group"),
];

pub(super) fn name(names: Names, id: &str) -> Option<&'static str> {
    names
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, word)| *word)
}

pub(super) fn part_name(id: &str) -> Option<String> {
    if let Some(title) = parts().find_map(|(k, v)| (k == id).then_some(v)) {
        return Some(title.into());
    }
    let (ask, doubt) = id.split_once('-').map_or((id, None), |(a, b)| (a, Some(b)));
    let (_, _, [title, _]) = ASKS.iter().find(|(key, _, _)| *key == ask)?;
    Some(match doubt {
        Some(key) => format!("{title}, {}", name(DOUBTS, key)?),
        None => (*title).into(),
    })
}

pub(super) fn bar_name(effect: bool, id: &str) -> Option<String> {
    let (title, names) = if effect { EFFECT } else { SHARE };
    Some(format!("{title}: {}", name(names, id)?.to_lowercase()))
}

pub(super) fn label(field: &str) -> String {
    if let Some(title) = name(LABELS, field) {
        return title.into();
    }
    let mut plain = field.replace(['_', '.'], " ");
    if let Some(first) = plain.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    plain
}

/// What a list of filters starts with.
pub(super) const COMMON: &[&str] = &[
    "clinvar",
    "gnomad_max_af",
    "gene",
    "consequence",
    "genotype",
    "depth",
    "quality",
];

/// The vocabulary and default column lists, keyed by the reader's identifiers.
pub fn words() -> Value {
    let map = |names: Names| names.iter().copied().collect::<BTreeMap<_, _>>();
    let labels = super::TableColumn::all()
        .map(super::TableColumn::name)
        .map(|field| (field, label(field)))
        .collect::<BTreeMap<_, _>>();
    let bar = |(title, names)| json!({"title":title,"names":map(names)});
    json!({
        "labels":labels,
        "groups":{
            "Main":["clinvar","gnomad_max_af","consequence","genotype","depth","clinvar_stars","position"],
            "People":["clinvar","gnomad_max_af","consequence"],
            "ClinVar":["clinvar","clinvar_stars","clinvar_id","clinvar_tumor","clinvar_tumor_use"],
            "Frequency":["gnomad_max_af","gnomad_af","gnomad_left_out_af","gnomad_hom","gnomad_hemi"],
            "Sample":["genotype","depth","gq","allele_fraction","pass","quality"],
            "Names":["transcript","position","hgvs_g","ref","alt","id"]
        },
        "first":["gene","hgvs_c","protein"],
        "common":COMMON,
        "more":{
            "ClinVar":["clinvar_stars","clinvar_id","clinvar_tumor","clinvar_tumor_use","clinvar_tumor_stars"],
            "Frequency":["gnomad","gnomad_af","gnomad_left_out_af","gnomad_hom","gnomad_hemi","gnomad_max_group","gnomad_max_an"],
            "Sample":["gq","allele_fraction","pass","filter","caller_somatic"],
            "Names":["protein","transcript","chromosome","position","ref","alt","id"]
        },
        "usual":INHERITED_ORDER, "shares":SHARES, "leftOut":LEFT_OUT,
        "all":ALL.into_iter().collect::<BTreeMap<_,_>>(),
        "terms":{"Pathogenic/Likely pathogenic":PATHOGENIC,"Benign/Likely benign":BENIGN},
        "people":map(GROUPS),
        "without":{"none":NO_RECORD,"unsure":NONE_FOUND,"empty":NO_CLASSIFICATION,"all":WITHOUT},
        "states":{"waiting":WAITING,"none":NO_RECORD,"refused":REFUSED,"failed":NO_ANSWER,"skipped":SKIPPED},
        "frequencyStar":frequency_star(),
        "answers":map(ANSWERS),
        "why":map(WHY),
        "roles":{"child":"Child","father":"Father","mother":"Mother","tumor":"Tumor","normal":"Normal"},
        "home":{"family":OF_FAMILY[1],"pair":OF_TUMOR[1]},
        "tab":{"family":OF_FAMILY[0],"pair":OF_TUMOR[0]},
        "parts":parts().collect::<BTreeMap<_,_>>(),"asks":ASKS.into_iter().map(|(k,_,v)| (k,v)).collect::<BTreeMap<_,_>>(),"doubts":map(DOUBTS),
        "bars":{"share":bar(SHARE),"effect":bar(EFFECT)},
        "copies":map(COPIES),"notes":{"MT":MT_NOTE,"Y":Y_NOTE,"X":X_NOTE}
    })
}

// For significant digits match JavaScript's (share * 100).toPrecision(2).
// Keep the binary product's side of a decimal tie (e.g. 0.0115 gives 1.1%).
// Read shares and exact filter labels instead shift the shortest decimal spelling.
#[expect(
    clippy::float_arithmetic,
    reason = "Match the viewer's binary multiplication before rounding"
)]
fn percent(share: f64, precision: Option<i32>) -> String {
    let (full, shift) = if precision == Some(2) {
        (format!("{:.40e}", share * 100.0), 0)
    } else {
        (format!("{share:e}"), 2)
    };
    let Some((mantissa, power)) = full.split_once('e') else {
        return String::new();
    };
    let power = power.parse::<i32>().unwrap_or_default() + shift;
    let Some(places) = precision else {
        return format!(
            "{}%",
            format!("{mantissa}e{power}")
                .parse::<f64>()
                .unwrap_or_default()
        );
    };
    // Positive precision means significant digits, negative means decimal places.
    let take = if places > 0 {
        places
    } else {
        power + 1 - places
    };
    if take < 0 || share == 0.0 {
        return "0%".into();
    }
    let mut digits = mantissa
        .chars()
        .filter_map(|c| c.to_digit(10))
        .chain(std::iter::repeat(0));
    let mut rounded = 0u32;
    for _ in 0..take {
        rounded = rounded
            .saturating_mul(10)
            .saturating_add(digits.next().unwrap_or_default());
    }
    rounded = rounded.saturating_add(u32::from(digits.next().unwrap_or_default() >= 5));
    let power = power + 1 - take;
    let number = format!("{rounded}e{power}")
        .parse::<f64>()
        .unwrap_or_default();
    format!("{number}%")
}

/// Two significant digits, with the viewer’s words near 1% and 100%.
pub fn format_share_percent(share: f64) -> String {
    if (0.00995..0.01).contains(&share) {
        return "just under 1%".into();
    }
    if share > 0.995 && share < 1.0 {
        return "over 99%".into();
    }
    percent(share, Some(2))
}

/// Frequency cells or the explanation for a single variant in an annotation reply.
pub fn frequency(reply: &str) -> Option<Value> {
    let bytes = reply.as_bytes();
    let result = if let Ok(batch) = decode_answer::<AnnotationBatchResponse>(bytes) {
        let [BatchItem::Ok { result }]: [_; 1] = batch.into_items().try_into().ok()? else {
            return None;
        };
        result
    } else {
        decode_answer::<Annotation>(bytes).ok()?.result
    };
    let g = result.gnomad.as_ref()?;
    let mt = result.more.get("gnomad_mt");
    if mt.is_some_and(|m| m["status"] != "not_mitochondrial") || !g.matches(&["gnomad".into()]) {
        return None;
    }
    if g.status != GnomadStatus::Seen {
        let variant = Variant {
            gnomad: Some(g.status),
            ..Variant::default()
        };
        return Some(json!(variant.present()));
    }
    let cell = |column| super::table::frequency_text(Some(&result), column);
    Some(json!({
        "most": cell(Column::GnomadMaxAf), "group": cell(Column::GnomadMaxGroup),
        "read": cell(Column::GnomadMaxAn), "any": cell(Column::GnomadAnyGroup),
    }))
}

/// A variant's readings. Omitted population counts mean that the service did not give them.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Variant {
    /// Frequencies to format.
    pub shares: Vec<f64>,
    /// Chromosome as it stands in the file.
    pub chromosome: String,
    /// One-based position.
    pub position: u32,
    /// Reference build for the shared ends of X and Y.
    pub assembly: String,
    /// People the file names.
    pub people: Roles,
    /// Whose genotype this is.
    pub role: Option<Role>,
    /// One of the reader's genotype values.
    pub genotype: Option<String>,
    /// Reads in this sample.
    pub depth: Option<u64>,
    /// Fraction of reads with this alternate in the sample.
    pub allele_fraction: Option<f64>,
    /// The question asks about a boy's X from his mother.
    pub x_from_mother: bool,
    /// Homozygotes in gnomAD.
    pub two: Option<u64>,
    /// Hemizygotes in gnomAD.
    pub one: Option<u64>,
    /// Status from the `gnomad` column.
    pub gnomad: Option<GnomadStatus>,
    /// Highest frequency across all large groups (`gnomad_any_group_af`).
    pub any_group_af: Option<f64>,
    /// Name of the group with that frequency (`gnomad_any_group`).
    pub any_group: Option<String>,
    /// Highest compared frequency.
    pub most: Option<f64>,
    /// Number of alleles read in that group, absent for a zero without a group.
    pub read: Option<u64>,
    /// Highest frequency in the groups left out.
    pub left_out: Option<f64>,
}

/// Words for the row and its details.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presented {
    /// Compact frequency cell, including a star for a group left out of Rare.
    pub common: String,
    /// Why gnomAD reports no copies, even when the frequency is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frequency_explanation: Option<&'static str>,
    /// Formatted frequencies in input order.
    pub percent: Vec<String>,
    /// Copies for the named person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    /// When just one parent matters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
    /// What the population counts say.
    pub copies: String,
    /// A higher, visibly different frequency in a group left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub higher: Option<String>,
}

impl Variant {
    /// The frequency cell for a table. Explain a star with [`frequency_star`].
    pub fn common(&self) -> String {
        match (self.gnomad, self.any_group_af) {
            (Some(GnomadStatus::NotSeen), _) => NOT_SEEN.into(),
            (Some(GnomadStatus::Zero), Some(_)) => ZERO.into(),
            (Some(GnomadStatus::Seen), Some(share)) => {
                let mut text = format_share_percent(share);
                if share > 0.0
                    && self
                        .any_group
                        .as_deref()
                        .is_some_and(|g| LEFT_OUT.contains(&g))
                {
                    text.push('*');
                }
                text
            }
            _ => UNKNOWN_FREQUENCY.into(),
        }
    }

    /// Use the same chromosome names and shared ends as the inheritance questions.
    pub fn present(&self) -> Presented {
        let build = match self.assembly.as_str() {
            "GRCh38" => Build::Grch38,
            "GRCh37" => Build::Grch37,
            _ => Build::Other,
        };
        let part = location(&self.chromosome, || self.position.into());
        let separate = build.shares(part);
        let p = &self.people;
        let boy = p.child.is_some() && p.sex == Some(Sex::Male);
        let note = match part {
            Part::Mitochondrion if p.child.is_some() && p.father.is_some() => Some(MT_NOTE),
            Part::X(_)
                if separate == Some(false) && boy && p.father.is_some() && !self.x_from_mother =>
            {
                Some(X_NOTE)
            }
            Part::Y(_) if separate == Some(false) && boy && p.mother.is_some() => Some(Y_NOTE),
            _ => None,
        };
        let reading = self.role.and_then(|role| {
            if matches!(role, Role::Tumor | Role::Normal) {
                let Some(fraction) = self.allele_fraction else {
                    return name(
                        COPIES,
                        if self.depth.unwrap_or_default() > 0 {
                            "uncounted"
                        } else {
                            "unread"
                        },
                    )
                    .map(str::to_owned);
                };
                let text = if fraction > 0.0 && fraction < 0.0005 {
                    "under 0.1%".into()
                } else if (0.9995..1.0).contains(&fraction) {
                    "over 99.9%".into()
                } else {
                    percent(fraction, Some(-1))
                };
                return Some(text);
            }
            let single = part.single(build, p.sex, role);
            name(
                COPIES,
                match self.genotype.as_deref() {
                    None | Some("") if self.depth.unwrap_or_default() == 0 => "unread",
                    None | Some("") => "missing",
                    Some("het" | "hom") if single => "single",
                    Some("het") => "one",
                    Some("hom") => "two",
                    _ => "none",
                },
            )
            .map(str::to_owned)
        });
        let higher = self.most.zip(self.left_out).and_then(|(most, other)| {
            (self.read.is_none_or(|n| n >= LARGE)
                && other > most
                && format_share_percent(other) != format_share_percent(most))
            .then(|| format_share_percent(other))
        });
        Presented {
            common: self.common(),
            frequency_explanation: match self.gnomad {
                Some(GnomadStatus::NotSeen) => Some(NOT_SEEN_EXPLANATION),
                Some(GnomadStatus::Zero) => Some(ZERO_EXPLANATION),
                _ => None,
            },
            percent: self
                .shares
                .iter()
                .copied()
                .map(format_share_percent)
                .collect(),
            reading,
            note,
            copies: self.copies(matches!(part, Part::Y(_))),
            higher,
        }
    }

    fn copies(&self, y: bool) -> String {
        let who = |n, first| match n {
            0 if first => "Nobody".into(),
            0 => "nobody".into(),
            1 => "1 person".into(),
            _ => format!("{n} people"),
        };
        let verb = |n| if n < 2 { "has" } else { "have" };
        if y && let Some(n) = self.one {
            return format!("{} {} it", who(n, true), verb(n));
        }
        let Some(n) = self.two else {
            return String::new();
        };
        let mut text = format!("{} {} two copies", who(n, true), verb(n));
        if let Some(m) = self.one {
            text.push_str(&format!(
                ", {} with a single X {} it",
                who(m, false),
                verb(m)
            ));
        }
        text
    }
}

fn kind(field: &str) -> Option<Kind> {
    COLUMNS.iter().find(|f| f.name == field).map(|f| f.kind)
}

pub(super) fn editable(s: &Simple, list: &[Step]) -> bool {
    use Comparison::{AtLeast, AtMost, Equal, Has, In, Is, Missing, Range};
    let about = list
        .iter()
        .filter_map(|step| step.simple.as_ref())
        .filter(|other| other.field == s.field);
    if about.count() != 1 {
        return false;
    }
    let Some(kind) = kind(&s.field) else {
        return false;
    };
    if s.not && !matches!(kind, Kind::Flag) {
        return false;
    }
    if (s.or_missing || s.test == Missing) && !s.field.starts_with("clinvar") {
        return false;
    }
    match kind {
        Kind::Flag => s.test == Is,
        Kind::Number => matches!(s.test, AtLeast | AtMost | Range),
        Kind::Text => {
            matches!(s.test, Equal | In)
                && s.values
                    .iter()
                    .all(|v| !v.contains([',', ';']) && !v.contains(char::is_whitespace))
        }
        _ => matches!(s.test, Equal | In | Has | Missing),
    }
}

fn display_values(s: &Simple, no_record: &str) -> Vec<String> {
    let field = s.field.as_str();
    let mut all: Vec<_> = s
        .values
        .iter()
        .map(|v| {
            if SHARES.contains(&field)
                && let Ok(value) = v.parse()
            {
                return percent(value, None);
            }
            v.clone()
        })
        .collect();
    if s.or_missing {
        all.push(
            if field == "clinvar_tumor_use" {
                "no tumor tier"
            } else {
                no_record
            }
            .into(),
        );
    }
    all
}

pub(super) fn describe(step: &Step, combinations: bool) -> String {
    use Comparison::{AtLeast, AtMost, Has, Is, Less, Missing, More, NotEqual, Range};
    let Some(s) = &step.simple else {
        return step.text.clone();
    };
    let field = s.field.as_str();
    if kind(field).is_none() {
        return step.text.clone();
    }
    let label = label(field);
    if s.test == Is {
        return if s.not {
            format!("Not {}", label.to_lowercase())
        } else {
            label
        };
    }
    let no_record = if combinations {
        "no record of its own"
    } else {
        "none found"
    };
    let mut all = display_values(s, no_record);
    if field == "clinvar" && s.test == Has && !s.not {
        for (group, terms) in ALL {
            if terms.iter().all(|term| all.iter().any(|v| v == term)) {
                all.retain(|v| !terms.contains(&v.as_str()));
                if all.is_empty() {
                    return group.into();
                }
                all.push(group.into());
            }
        }
    }
    let not = if s.not != (s.test == NotEqual) {
        "not "
    } else {
        ""
    };
    let first = all.first().map_or("", String::as_str);
    let number = match s.test {
        AtLeast => format!("{first} or more"),
        AtMost => format!("{first} or less"),
        Less => format!("under {first}"),
        More => format!("over {first}"),
        Range => all.join(" to "),
        _ => {
            let chosen = if s.test == Missing {
                if field.starts_with("clinvar") && field != "clinvar_tumor_use" {
                    no_record.into()
                } else {
                    "none".into()
                }
            } else if all.len() != 1 {
                format!("{} chosen", all.len())
            } else if s.test == Has {
                format!("has {first}")
            } else {
                first.into()
            };
            return format!("{label}: {not}{chosen}");
        }
    };
    format!("{label} {not}{number}")
}
