//! What the gnomAD fields of a filter hold for one allele.

use super::super::filter::Value;
use super::super::{AnnotationResult, Gnomad, GnomadGroup, GnomadStatus};
use super::Column;

/// The answers that gnomAD gives.
pub(super) const ANSWERS: &[&str] = &["seen", "zero", "not_seen", "not_covered"];

/// The six groups used by `gnomad_max_af`, followed by the three gnomAD leaves out.
pub(super) const GROUPS: &[&str] = &[
    "afr",
    "amr",
    "eas",
    "mid",
    "nfe",
    "sas",
    "asj",
    "fin",
    "remaining",
];
pub(super) const COMPARED: &[&str] = GROUPS.split_at(6).0;
pub(super) const LEFT_OUT: &[&str] = GROUPS.split_at(6).1;

/// ClinGen's least number of alleles for a group whose frequency counts against a variant
/// (pmc.ncbi.nlm.nih.gov/articles/PMC6188666).
pub(super) const LARGE: u64 = 2_000;
/// The highest frequency that counts as rare.
const RARE: f64 = 0.01;

/// Why a variant that gnomAD lists has no highest frequency.
const FEW_COMPARED: &str = "gnomAD read hardly anyone in the groups that it compares";
/// For a service that gives no reason.
const NO_REASON: &str = "The service doesn't say why";

impl Column {
    /// Whether the value comes from the groups that gnomAD compares.
    pub(super) fn compares_groups(self) -> bool {
        matches!(
            self,
            Self::Rare | Self::GnomadMaxAf | Self::GnomadMaxGroup | Self::GnomadMaxAn
        )
    }

    /// Whether gnomAD holds the value.
    pub fn is_frequency(self) -> bool {
        let field = self.reply_field();
        field.is_some_and(|field| field.starts_with("gnomad."))
    }
}

/// The value, or none for a field that gnomAD has nothing to do with.
pub(super) fn frequency(reply: Option<&AnnotationResult>, column: Column) -> Option<Value<'_>> {
    if !column.is_frequency() {
        return None;
    }
    if column == Column::Rare {
        return Some(rare(reply));
    }
    let Some(gnomad) = reply.and_then(|reply| reply.gnomad.as_deref()) else {
        return Some(Value::Unknown);
    };
    let names_group = matches!(
        column,
        Column::GnomadMaxGroup | Column::GnomadMaxAn | Column::GnomadAnyGroup
    );
    Some(match gnomad.status {
        _ if column == Column::Gnomad => Value::Text(word(gnomad.status)),
        // Nobody has it, and the groups say whether enough people were read to know.
        GnomadStatus::Zero if matches!(column, Column::GnomadMaxAf | Column::GnomadAnyGroupAf) => {
            counted(gnomad, column)
        }
        GnomadStatus::Zero | GnomadStatus::NotSeen if !names_group => Value::Number(0.0),
        GnomadStatus::Seen => counted(gnomad, column),
        _ => Value::Missing,
    })
}

fn word(status: GnomadStatus) -> &'static str {
    match status {
        GnomadStatus::Seen => "seen",
        GnomadStatus::Zero => "zero",
        GnomadStatus::NotSeen => "not_seen",
        GnomadStatus::NotCovered => "not_covered",
    }
}

/// `gnomad_max_af < 0.01 or gnomad_max_an < 2000`, from those two fields.
fn rare(reply: Option<&AnnotationResult>) -> Value<'static> {
    let below = |column, limit| match frequency(reply, column) {
        Some(Value::Number(value)) => Value::Flag(value < limit),
        Some(Value::Missing) => Value::Missing,
        _ => Value::Unknown,
    };
    match (
        below(Column::GnomadMaxAf, RARE),
        below(Column::GnomadMaxAn, LARGE as f64),
    ) {
        (Value::Flag(true), _) | (_, Value::Flag(true)) => Value::Flag(true),
        (Value::Flag(false), Value::Flag(false)) => Value::Flag(false),
        (Value::Unknown, _) | (_, Value::Unknown) => Value::Unknown,
        _ => Value::Missing,
    }
}

fn counted(gnomad: &Gnomad, column: Column) -> Value<'_> {
    let share = |share: Option<f64>| share.map_or(Value::Missing, Value::Number);
    let count = |count: Option<u64>| share(count.map(|count| count as f64));
    match column {
        Column::GnomadAf => return share(gnomad.frequency),
        Column::GnomadHom => return count(gnomad.homozygotes),
        Column::GnomadHemi => return count(gnomad.hemizygotes),
        _ => {}
    }
    let Some(groups) = gnomad.groups.as_deref() else {
        return Value::Unknown;
    };
    if column == Column::GnomadLeftOutAf {
        return share(highest(groups, LEFT_OUT, 0).map(|(share, _)| share));
    }
    // Among small groups a copy says something, and no copy says nothing.
    let in_small = || highest(groups, COMPARED, 0).filter(|(share, _)| *share > 0.0);
    let found = match column {
        Column::GnomadAnyGroupAf | Column::GnomadAnyGroup => highest(groups, GROUPS, LARGE),
        _ => highest(groups, COMPARED, LARGE).or_else(in_small),
    };
    let owner = found.filter(|(share, _)| *share > 0.0);
    match column {
        Column::GnomadMaxGroup | Column::GnomadAnyGroup => owner
            .map_or(Value::Missing, |(_, group)| {
                Value::Text(group.group.as_str())
            }),
        Column::GnomadMaxAn => count(owner.map(|(_, group)| group.allele_number)),
        _ => share(found.map(|(share, _)| share)),
    }
}

/// Why gnomAD can't say how common the variant is, if it can't. `compares` asks about its highest
/// frequency too.
pub(super) fn cannot_say(reply: &AnnotationResult, compares: bool) -> Option<&str> {
    let gnomad = reply.gnomad.as_deref()?;
    if gnomad.status == GnomadStatus::NotCovered {
        return Some(gnomad.reason.as_deref().unwrap_or(NO_REASON));
    }
    let highest = compares.then(|| frequency(Some(reply), Column::GnomadMaxAf));
    (highest == Some(Some(Value::Missing))).then_some(FEW_COMPARED)
}

/// The highest frequency among these groups with at least `least` alleles, and the group that has
/// it. Break ties in favor of compared groups, then more alleles.
fn highest<'r>(
    groups: &'r [GnomadGroup],
    names: &[&str],
    least: u64,
) -> Option<(f64, &'r GnomadGroup)> {
    let large = groups
        .iter()
        .filter(|group| names.contains(&group.group.as_str()) && group.allele_number >= least);
    let shares = large.filter_map(|group| Some((group.frequency?, group)));
    shares.max_by(|(one, first), (other, second)| {
        let compared = |g: &GnomadGroup| COMPARED.contains(&g.group.as_str());
        one.total_cmp(other)
            .then_with(|| compared(first).cmp(&compared(second)))
            .then(first.allele_number.cmp(&second.allele_number))
    })
}
