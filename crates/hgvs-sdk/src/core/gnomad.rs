//! What gnomAD counted for one variant.

use super::{
    annotate::{MAX_SAFE_INT, Nullable, optional_objects, wants_path},
    object, optional,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

wire_enum! {
    /// Which of its four answers gnomAD gives for a variant. The last two are easily confused: only `not_seen` says that the variant is rare.
    enum GnomadStatus as "gnomAD status" {
        /// At least one allele that passed gnomAD's checks has the variant.
        Seen => "seen",
        /// gnomAD lists the variant, but no allele that has it passed its checks.
        Zero => "zero",
        /// gnomAD checked this spot well in many people and saw it in none.
        NotSeen => "not_seen",
        /// gnomAD can't say. `reason` says why. A variant that gnomAD lists can have this answer too, if nobody has it among very few people read.
        NotCovered => "not_covered",
    }
}

/// What gnomAD counted in one group of people.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GnomadGroup {
    /// gnomAD's short name of the group: `afr` (African and African American), `amr` (Admixed American), `asj` (Ashkenazi Jewish), `eas` (East Asian), `fin` (Finnish), `mid` (Middle Eastern), `nfe` (non-Finnish European), `sas` (South Asian) or `remaining`.
    #[schemars(length(min = 1))]
    pub group: String,
    /// Alleles in this group that have the variant.
    pub allele_count: u64,
    /// Alleles read in this group, with the variant or without it.
    pub allele_number: u64,
    /// Share of the alleles read that have the variant, from 0 to 1. `null` when gnomAD gives none.
    #[serde(deserialize_with = "nullable")]
    #[schemars(with = "Nullable<f64>", range(min = 0, max = 1))]
    pub frequency: Option<f64>,
    /// People in this group with the variant on both copies. People with a single X or Y are in `hemizygotes` instead. `null` when gnomAD gives none.
    #[serde(deserialize_with = "nullable")]
    #[schemars(with = "Nullable<u64>")]
    pub homozygotes: Option<u64>,
    /// People in this group with a single X or Y who have the variant on it. Present only on X and Y outside their shared ends.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub hemizygotes: Option<u64>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// How common a variant is among the people whose exomes gnomAD read. Always carries `status`. The service can include its reason, warnings and counting chromosome even when you didn't ask for them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Gnomad {
    /// Which of its four answers gnomAD gives. Always present.
    pub status: GnomadStatus,
    /// Why gnomAD can't say how common the variant is. Present only with `not_covered`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub reason: Option<String>,
    /// Alleles that have the variant.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub allele_count: Option<u64>,
    /// Alleles read, with the variant or without it.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub allele_number: Option<u64>,
    /// Share of the alleles read that have the variant, from 0 to 1. Absent when gnomAD gives none.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "f64", range(min = 0, max = 1))]
    pub frequency: Option<f64>,
    /// People with the variant on both copies. People with a single X or Y are in `hemizygotes` instead. Absent when gnomAD gives none.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub homozygotes: Option<u64>,
    /// People with a single X or Y who have the variant on it. Present only on X and Y outside their shared ends.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub hemizygotes: Option<u64>,
    /// The group with the highest frequency among those that gnomAD compares. It leaves out Finnish, Ashkenazi Jewish and remaining people, so the variant can be more common in one of `groups`. It can also be a group in which few people were read. `null` when gnomAD names none.
    #[serde(
        default,
        deserialize_with = "nullable_group",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Option<GnomadGroup>")]
    pub highest: Option<Option<GnomadGroup>>,
    /// Every group, in the service's order.
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<GnomadGroup>")]
    pub groups: Option<Vec<GnomadGroup>>,
    /// gnomAD's own doubts about the reading, by the names it gives them, e.g. `AC0`. Empty when it has none.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub warnings: Option<Vec<String>>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

fn nullable<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(decoder)
}

#[expect(clippy::option_option, reason = "null says that gnomAD names no group")]
fn nullable_group<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<Option<GnomadGroup>>, D::Error> {
    #[derive(Deserialize)]
    struct Named(#[serde(deserialize_with = "object")] GnomadGroup);

    Option::<Named>::deserialize(decoder).map(|group| Some(group.map(|Named(group)| group)))
}

fn possible(count: u64, number: u64, frequency: Option<f64>, people: [Option<u64>; 2]) -> bool {
    number <= MAX_SAFE_INT
        && count <= number
        && frequency.is_none_or(|share| (0.0..=1.0).contains(&share))
        && people.into_iter().flatten().all(|people| people <= number)
}

impl GnomadGroup {
    fn is_valid(&self) -> bool {
        !self.group.trim().is_empty()
            && possible(
                self.allele_count,
                self.allele_number,
                self.frequency,
                [self.homozygotes, self.hemizygotes],
            )
    }
}

impl Gnomad {
    pub(super) fn matches(&self, fields: &[String]) -> bool {
        let wants = |path: &str| wants_path(fields, path);
        let counted = match self.status {
            GnomadStatus::Seen | GnomadStatus::Zero => true,
            GnomadStatus::NotSeen | GnomadStatus::NotCovered => false,
        };
        // These come exactly when they are asked for.
        let came = |present: bool, path: &str| present == (counted && wants(path));
        // gnomAD itself can leave these out.
        let may_come = |present: bool, path: &str| !present || (counted && wants(path));
        let mut names = BTreeSet::new();
        // A service can always qualify its answer, even for a narrow request.
        let mark = |present: bool, applies: bool, path: &str| {
            if present {
                applies
            } else {
                !applies || !wants(path)
            }
        };
        mark(
            self.reason.is_some(),
            self.status == GnomadStatus::NotCovered,
            "gnomad.reason",
        ) && self
            .reason
            .as_deref()
            .is_none_or(|text| !text.trim().is_empty())
            && came(self.allele_count.is_some(), "gnomad.allele_count")
            && came(self.allele_number.is_some(), "gnomad.allele_number")
            && came(self.highest.is_some(), "gnomad.highest")
            && came(self.groups.is_some(), "gnomad.groups")
            && mark(self.warnings.is_some(), counted, "gnomad.warnings")
            && may_come(self.frequency.is_some(), "gnomad.frequency")
            && may_come(self.homozygotes.is_some(), "gnomad.homozygotes")
            && may_come(self.hemizygotes.is_some(), "gnomad.hemizygotes")
            && self
                .allele_count
                .is_none_or(|count| (count > 0) == (self.status == GnomadStatus::Seen))
            && possible(
                self.allele_count.unwrap_or(0),
                self.allele_number.unwrap_or(MAX_SAFE_INT),
                self.frequency,
                [self.homozygotes, self.hemizygotes],
            )
            && self.highest.iter().flatten().all(GnomadGroup::is_valid)
            && self
                .groups
                .iter()
                .flatten()
                .all(|group| group.is_valid() && names.insert(group.group.as_str()))
            && self
                .warnings
                .iter()
                .flatten()
                .all(|text| !text.trim().is_empty())
    }

    /// Drop what a request for `fields` alone would not have returned.
    pub(super) fn keep_only(&mut self, fields: &[String]) {
        let unless = |path: &str| !wants_path(fields, path);
        if unless("gnomad.allele_count") {
            self.allele_count = None;
        }
        if unless("gnomad.allele_number") {
            self.allele_number = None;
        }
        if unless("gnomad.frequency") {
            self.frequency = None;
        }
        if unless("gnomad.homozygotes") {
            self.homozygotes = None;
        }
        if unless("gnomad.hemizygotes") {
            self.hemizygotes = None;
        }
        if unless("gnomad.highest") {
            self.highest = None;
        }
        if unless("gnomad.groups") {
            self.groups = None;
        }
    }
}
