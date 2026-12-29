//! What the service says about another record or another transcript than the change's own. ClinVar
//! has some changes only in a combination with others, or as a haplotype, and it lists a name of some
//! for another change. How ClinVar classifies those stays on ClinVar's own page, because it isn't the
//! change's classification.

use super::{
    ClinVar, ReadAs, SearchResult,
    annotate::MAX_SAFE_INT,
    objects, optional,
    table::typed_protein,
    vcf::present::{
        HAPLOTYPE, LISTED, LISTED_FOR_ANOTHER, LISTED_NOT_COMPARED, LISTED_NOT_EXACT,
        LISTED_ON_OTHER_BUILD, LISTED_WITHOUT_PLACE, TOGETHER,
    },
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{borrow::Cow, num::NonZeroU64};

/// How many changes a sentence names, and how many combinations. Some changes are in 35, and one
/// combination holds 43.
const SHOWN: usize = 3;
/// A longer name of a change says little that its size and its record don't say better.
const LONGEST: usize = 60;
/// Where ClinVar shows a record, before its number.
const RECORDS: &str = "https://www.ncbi.nlm.nih.gov/clinvar/variation/";
/// ClinVar's title for a change that it has no name for.
const NAMELESS: &str = "Single allele";

/// Where ClinVar has a change that it lists only together with others. ClinVar classifies the
/// combination and not the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OnlyTogether {
    /// ClinVar's Variation ID of the change's own record, which has no classification.
    pub variant_id: NonZeroU64,
    /// Each haplotype or genotype that holds the change.
    #[serde(deserialize_with = "objects")]
    pub combinations: Vec<ClinVarCombination>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One haplotype or genotype of several changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClinVarCombination {
    /// The Variation ID of the combination.
    pub variant_id: NonZeroU64,
    /// The other changes. Empty when ClinVar names none.
    #[serde(deserialize_with = "objects")]
    pub with: Vec<ClinVarPartner>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Another change of a combination.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClinVarPartner {
    /// Its Variation ID.
    pub variant_id: NonZeroU64,
    /// ClinVar's name for it.
    pub name: String,
    /// The exact name to send for it. Left out when it has no exact place on this build.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub variant: Option<String>,
    /// Path to the variant on the service, when supplied.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub address: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// A named haplotype that is one change alone, such as CYP2C19*10. ClinVar classifies the haplotype
/// and not the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AsHaplotype {
    /// ClinVar's Variation ID of the haplotype.
    pub variant_id: NonZeroU64,
    /// ClinVar's name for the haplotype.
    pub name: String,
    /// The kind of its classification, such as `drug_response`. What it says stands in the record.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub classified_for: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// A record at this genomic place that may belong to another change on the typed transcript.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AtPlace {
    /// The service's explanation.
    pub message: String,
    /// Path to the genomic place on the service.
    pub address: String,
    /// The change at this place on the typed transcript, when known.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_c: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// A record that ClinVar lists under a name of the variant, and that isn't the variant's own. Its
/// classification stays in the record, because it's about another change, or nothing shows that it's
/// this one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListedByName {
    /// ClinVar's Variation ID of the record.
    pub variant_id: NonZeroU64,
    /// The name in ClinVar that means the variant.
    pub name: String,
    /// The change that the record is about. It's another one, unless there is a `place`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub change: Option<String>,
    /// Why nothing says that it's another change: `none` if ClinVar gives the record no place on the
    /// genome, `not_exact` if it gives no exact one, `other_build` if it gives one on the other build
    /// alone, `not_compared` if the service can't compare the two, and `no_change` if neither the name
    /// nor what the record is about changes the genome. A newer service can say more.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub place: Option<String>,
    /// How many bases ClinVar says the record changes, where it gives no exact place.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub bases: Option<u64>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// `May 2026` for the release `2026_May`. A label of another form stays as it is.
pub fn clinvar_month(release: &str) -> Cow<'_, str> {
    match release.split_once('_') {
        Some((year, month)) => format!("{month} {year}").into(),
        None => release.into(),
    }
}

impl SearchResult {
    /// On which transcript the change gives the protein change in the text, if the gene's default
    /// one has another there. Others may give it too, so never say that it is the only one.
    pub fn says_protein_on(&self) -> Option<String> {
        self.read_as.as_ref()?.says_protein_on(&self.input)
    }
}

impl ReadAs {
    pub(super) fn says_protein_on(&self, input: &str) -> Option<String> {
        let on = self.protein_agrees_on.as_deref()?;
        let typed = typed_protein(input).unwrap_or("The protein change in the text");
        Some(format!("{typed} is what this change gives on {on}"))
    }
}

type Beside<'a> = (
    &'a Option<Box<OnlyTogether>>,
    &'a Option<Box<AsHaplotype>>,
    &'a Vec<ListedByName>,
    &'a Map<String, Value>,
);

impl ClinVar {
    /// Why a record at the same place may belong to another change on the typed transcript.
    pub fn at_place(&self) -> Option<&AtPlace> {
        match self {
            Self::Empty { at_place, .. } => at_place.as_deref(),
            Self::Records { .. } => None,
        }
    }

    /// The records that ClinVar lists under a name of the variant, and that aren't its own. They can
    /// stand beside the variant's own record.
    pub fn listed_by_name(&self) -> &[ListedByName] {
        self.beside().2
    }

    /// What can stand beside the records and in their place, and the fields that this version doesn't know.
    #[doc(hidden)]
    pub fn beside(&self) -> Beside<'_> {
        let (Self::Records {
            only_together,
            as_haplotype,
            listed_by_name,
            more,
            ..
        }
        | Self::Empty {
            only_together,
            as_haplotype,
            listed_by_name,
            more,
            ..
        }) = self;
        (only_together, as_haplotype, listed_by_name, more)
    }

    /// What to say in a few words in place of "no record", if ClinVar has the change, or only a name
    /// of it, in another record than its own.
    pub fn elsewhere(&self) -> Option<Cow<'static, str>> {
        let word = self.elsewhere_word()?;
        Some(match self.beside().1 {
            Some(found) if word == HAPLOTYPE => format!("{word} {}", found.name).into(),
            _ => word.into(),
        })
    }

    /// The same without the name of a haplotype, so that a filter can ask for it.
    pub(super) fn elsewhere_word(&self) -> Option<&'static str> {
        match self {
            Self::Empty {
                only_together: Some(_),
                ..
            } => Some(TOGETHER),
            Self::Empty {
                as_haplotype: Some(_),
                ..
            } => Some(HAPLOTYPE),
            Self::Empty { listed_by_name, .. } => {
                listed_by_name.first().map(ListedByName::in_short)
            }
            Self::Records { .. } => None,
        }
    }

    /// The same few words from the JSON of a ClinVar result, for a package whose results are its own
    /// objects.
    #[doc(hidden)]
    pub fn elsewhere_of_json(clinvar: &str) -> Result<Option<String>, String> {
        let found: Self = serde_json::from_str(clinvar).map_err(|error| error.to_string())?;
        Ok(found.elsewhere().map(Cow::into_owned))
    }

    /// The same in full, with the numbers of ClinVar's records. Name the release where nothing else
    /// around it does.
    pub fn elsewhere_in_full(&self, release: Option<&str>) -> Option<String> {
        if let Some(place) = self.at_place() {
            return Some(place.message.clone());
        }
        let month = release.map(|release| format!(" {}", clinvar_month(release)));
        let source = format!("ClinVar{}", month.unwrap_or_default());
        match self {
            Self::Empty {
                only_together: Some(found),
                ..
            } => Some(format!("{source} {}", found.said())),
            Self::Empty {
                as_haplotype: Some(found),
                ..
            } => Some(format!("{source} {}", found.said())),
            _ => None,
        }
    }

    /// For which other changes ClinVar lists a name of the variant, a sentence for each record, with
    /// its number and its address. Say it before the variant's own classification.
    pub fn listed_in_full(&self) -> Vec<String> {
        ListedByName::sentences(self.listed_by_name())
    }
}

impl ListedByName {
    pub(super) fn sentences(found: &[Self]) -> Vec<String> {
        let mut said: Vec<_> = found.iter().take(SHOWN).map(Self::said).collect();
        let more = found.len() - said.len();
        if more > 0 {
            let records = if more == 1 { "record" } else { "records" };
            said.push(format!(
                "{more} more {records} under a name of this change."
            ));
        }
        said
    }

    /// Whether ClinVar gives the record another change for sure.
    pub fn is_another_change(&self) -> bool {
        self.place.is_none() && self.change.is_some()
    }

    pub(super) fn is_valid(&self) -> bool {
        is_safe(self.variant_id) && self.bases.is_none_or(|bases| bases <= MAX_SAFE_INT)
    }

    fn in_short(&self) -> &'static str {
        match self.place.as_deref() {
            None => LISTED_FOR_ANOTHER,
            Some("none") => LISTED_WITHOUT_PLACE,
            Some("not_exact") => LISTED_NOT_EXACT,
            Some("other_build") => LISTED_ON_OTHER_BUILD,
            Some("not_compared") => LISTED_NOT_COMPARED,
            Some(_) => LISTED,
        }
    }

    /// The words of the service's own page about a variant. `conformance/listed/replies.json` has some
    /// of its pages, and a test compares the two.
    fn said(&self) -> String {
        let (name, id) = (&self.name, self.variant_id);
        let change = self.change.as_deref();
        let short = change.filter(|change| change.len() <= LONGEST);
        let any = short.unwrap_or("a change");
        let what = match (self.place.as_deref(), change) {
            (Some("other_build"), _) => format!(" for {any} on the other build"),
            (Some("not_compared"), _) => {
                format!(" for {any}, which this service can't compare with this one")
            }
            (Some("none"), _) => ", without a place on the genome".to_owned(),
            (Some("not_exact"), _) => {
                let size = self.bases.map(|bases| {
                    let noun = if bases == 1 { "base" } else { "bases" };
                    format!(" for a change of {} {noun}", grouped(bases))
                });
                let size = size.unwrap_or_default();
                format!("{size}, without one exact place on a chromosome")
            }
            // Neither the name nor what the record is about changes anything, as `c.803=`.
            (Some("no_change"), _) => String::new(),
            // A newer service can have a reason that this version doesn't know.
            (Some(_), _) | (None, None) => {
                return format!("ClinVar lists {name} in record {id}: {RECORDS}{id}/");
            }
            (None, Some(change)) => match (short, change.rsplit_once("ins")) {
                (Some(short), _) => format!(" for another change: {short}"),
                (None, Some((_, new))) => {
                    let new = u64::try_from(new.len()).unwrap_or(u64::MAX);
                    format!(" for another change, with {} new bases", grouped(new))
                }
                (None, None) => " for another change".to_owned(),
            },
        };
        format!("ClinVar lists {name}{what}. ClinVar record {id} for that name: {RECORDS}{id}/")
    }
}

/// `1,234` for 1234.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut said = String::new();
    for (at, digit) in digits.char_indices() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

impl AsHaplotype {
    fn said(&self) -> String {
        let kind = self.classified_for.as_deref();
        let kind = kind.map(|kind| format!(", classified for {}", kind.replace('_', " ")));
        format!(
            "has this change as the haplotype {}{}. ClinVar record {} for the haplotype.",
            self.name,
            kind.unwrap_or_default(),
            self.variant_id
        )
    }
}

impl OnlyTogether {
    pub(super) fn is_valid(&self) -> bool {
        let others = self.combinations.iter();
        let ids = others.flat_map(|one| {
            let with = one.with.iter().map(|other| other.variant_id);
            with.chain([one.variant_id])
        });
        ids.chain([self.variant_id]).all(is_safe)
    }

    fn said(&self) -> String {
        const NONE: &str = ", and no classification of its own.";
        let own = self.variant_id;
        if let [
            ClinVarCombination {
                variant_id, with, ..
            },
        ] = self.combinations.as_slice()
        {
            let (first, whole) = match with.len() {
                0 => ("as a part of another record".to_owned(), "the whole"),
                1 => (format!("together with {}", names(with)), "both together"),
                _ => (format!("together with {}", names(with)), "all together"),
            };
            return format!(
                "has this change only {first}{NONE} ClinVar record {own} for this change, record {variant_id} for {whole}."
            );
        }
        let all = self.combinations.len();
        let mut said =
            format!("has this change only together with others, in {all} combinations{NONE}");
        for one in self.combinations.iter().take(SHOWN) {
            said += &if one.with.is_empty() {
                format!(" As a part of another record: record {}.", one.variant_id)
            } else {
                format!(" With {}: record {}.", names(&one.with), one.variant_id)
            };
        }
        said += &format!(" ClinVar record {own} for this change");
        if all > SHOWN {
            said += &format!(", which names {} more", all - SHOWN);
        }
        said + "."
    }
}

pub(super) fn is_safe(id: NonZeroU64) -> bool {
    id.get() <= MAX_SAFE_INT
}

/// `A`, `A and B` or `A, B, C and 39 others`.
fn names(with: &[ClinVarPartner]) -> String {
    let mut shown: Vec<Cow<'_, str>> = with.iter().take(SHOWN).map(ClinVarPartner::said).collect();
    let more = with.len() - shown.len();
    if more > 0 {
        let others = if more == 1 { "other" } else { "others" };
        shown.push(format!("{more} {others}").into());
    }
    match shown.split_last() {
        Some((last, first)) if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => shown.concat(),
    }
}

impl ClinVarPartner {
    fn said(&self) -> Cow<'_, str> {
        match &self.variant {
            Some(name) => name.into(),
            None if self.name == NAMELESS => "a change that ClinVar doesn't name".into(),
            None => (&self.name).into(),
        }
    }
}
