//! What ClinVar's tumor tiers are about. A tier stands for one use, so nothing here shows two uses
//! or two tiers as one.

use super::ClinVarClassification;
use super::annotate::{Nullable, classification_text};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::borrow::Cow;

// Remove these readers once the service sends the full name. Only classification kinds
// and the gene count change. A submission's origin can still be somatic.
const IMPACT: &str = "somatic_clinical_impact";

fn current(kind: String) -> String {
    if kind == "somatic" {
        IMPACT.to_owned()
    } else {
        kind
    }
}

pub(super) fn kind<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(current)
}

pub(super) fn kinds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Vec::<String>::deserialize(d)?
        .into_iter()
        .map(current)
        .collect())
}

pub(super) fn gene_fields<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Map<String, Value>, D::Error> {
    let mut fields = Map::deserialize(d)?;
    if let Some(Value::Object(counts)) = fields.get_mut("by_classification")
        && let Some(count) = counts.remove("clinical_impact")
    {
        counts.entry(IMPACT).or_insert(count);
    }
    Ok(fields)
}

/// Every word that a filter knows. The first of each kind finds all of its kind, also with a word of
/// ClinVar's that is newer than this list.
pub(super) const USES: &[&str] = &[
    "diagnosis",
    "outlook",
    "a better outlook",
    "a poorer outlook",
    "therapy",
    "response to a drug",
    "reduced response to a drug",
    "resistance to a drug",
    NO_USE,
];

const NO_USE: &str = "no use given";
const NO_TEXT: &str = "No description";

/// How many submissions give a tumor tier for the same use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClinVarStatement {
    /// The tier, or `null` when ClinVar gives none.
    #[serde(deserialize_with = "classification_text")]
    #[schemars(with = "Nullable<String>")]
    pub text: Option<String>,
    /// What the tier is about in ClinVar's word, such as `diagnostic`, `prognostic` or
    /// `therapeutic`. Absent when ClinVar gives no use.
    #[serde(
        default,
        deserialize_with = "super::optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub assertion_type: Option<String>,
    /// What it says there in ClinVar's words, such as `poor outcome` or `resistance`.
    #[serde(
        default,
        deserialize_with = "super::optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub clinical_significance: Option<String>,
    /// How many submissions say this.
    pub submissions: u32,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Our word for a use, if we have one.
fn known_use(kind: &str, says: Option<&str>) -> Option<&'static str> {
    Some(match (kind, says) {
        ("diagnostic", None | Some("supports diagnosis")) => "diagnosis",
        ("prognostic", Some("better outcome")) => "a better outlook",
        ("prognostic", Some("poor outcome")) => "a poorer outlook",
        ("prognostic", None) => "outlook",
        ("therapeutic", Some("sensitivity/response")) => "response to a drug",
        ("therapeutic", Some("reduced sensitivity")) => "reduced response to a drug",
        ("therapeutic", Some("resistance")) => "resistance to a drug",
        ("therapeutic", None) => "therapy",
        _ => return None,
    })
}

/// A use in plain English. A word of ClinVar's that we don't know stays as it is.
pub(super) fn plain_use<'a>(kind: Option<&'a str>, says: Option<&'a str>) -> Option<Cow<'a, str>> {
    let kind = kind?;
    if let Some(word) = known_use(kind, says) {
        return Some(word.into());
    }
    Some(match (known_use(kind, None), says) {
        (Some(wide), Some(says)) => format!("{wide}, {says}").into(),
        _ => kind.into(),
    })
}

/// The word of a filter for what somebody wrote: without its article, shorter, or ClinVar's own.
pub(super) fn filter_word(text: &str) -> &str {
    const ALSO: &[(&str, &[&str])] = &[
        ("diagnosis", &["diagnostic", "supports diagnosis"]),
        ("a better outlook", &["better outlook", "better outcome"]),
        (
            "a poorer outlook",
            &["poorer outlook", "poor outlook", "poor outcome"],
        ),
        ("outlook", &["prognostic", "prognosis"]),
        (
            "response to a drug",
            &["response", "sensitivity", "sensitivity/response"],
        ),
        (
            "reduced response to a drug",
            &["reduced response", "reduced sensitivity"],
        ),
        ("resistance to a drug", &["resistance"]),
        ("therapy", &["therapeutic"]),
        (NO_USE, &["no use"]),
    ];
    let text_is = |other: &&str| other.eq_ignore_ascii_case(text);
    let entry = ALSO.iter().find(|(_, also)| also.iter().any(text_is));
    entry.map_or(text, |(word, _)| word)
}

impl ClinVarStatement {
    pub(super) fn is_valid(&self) -> bool {
        let texts = [
            &self.text,
            &self.assertion_type,
            &self.clinical_significance,
        ];
        texts
            .into_iter()
            .flatten()
            .all(|text| !text.trim().is_empty())
    }

    /// What the tier is about in plain English, such as `resistance to a drug`. None when ClinVar
    /// gives no use.
    pub fn plain_use(&self) -> Option<Cow<'_, str>> {
        plain_use(
            self.assertion_type.as_deref(),
            self.clinical_significance.as_deref(),
        )
    }
}

/// `for diagnosis (7), a better outlook (1)`. The statements without a use come last.
fn counted_uses(statements: &[&ClinVarStatement]) -> String {
    let mut counts: Vec<(Option<Cow<'_, str>>, u64)> = Vec::new();
    for one in statements {
        let name = one.plain_use();
        let count = u64::from(one.submissions);
        match counts.iter_mut().find(|(other, _)| *other == name) {
            Some((_, sum)) => *sum = sum.saturating_add(count),
            None => counts.push((name, count)),
        }
    }
    counts.sort_by_key(|(name, _)| name.is_none());
    let said = counts.iter().enumerate().map(|(place, (name, count))| {
        let start = if place == 0 && name.is_some() {
            "for "
        } else {
            ""
        };
        format!("{start}{} ({count})", name.as_deref().unwrap_or(NO_USE))
    });
    said.collect::<Vec<_>>().join(", ")
}

impl ClinVarClassification {
    /// What a tumor tier is about, and every other tier that a submission gives:
    /// `for diagnosis (7), a better outlook (1); also Tier II - Potential, for diagnosis (3)`.
    ///
    /// None when the service doesn't say. That doesn't mean that the tier isn't about a drug.
    pub fn about(&self) -> Option<String> {
        let Some(statements) = &self.statements else {
            // One submission has a single use.
            let own = plain_use(
                self.assertion_type.as_deref(),
                self.clinical_significance.as_deref(),
            );
            return own.map(|own| format!("for {own}"));
        };
        let (own, mut rest): (Vec<_>, Vec<_>) =
            statements.iter().partition(|one| one.text == self.text);
        let mut said = Vec::new();
        if !own.is_empty() {
            said.push(counted_uses(&own));
        }
        while let Some(first) = rest.first().copied() {
            let (same, left): (Vec<_>, Vec<_>) =
                rest.into_iter().partition(|one| one.text == first.text);
            let tier = first.text.as_deref().unwrap_or(NO_TEXT);
            said.push(format!("also {tier}, {}", counted_uses(&same)));
            rest = left;
        }
        (!said.is_empty()).then(|| said.join("; "))
    }

    /// The classification in one line, with what a tumor tier is about:
    /// `Tier I - Strong, for resistance to a drug (1)`.
    pub fn summary(&self) -> String {
        let text = self.text.as_deref().unwrap_or(NO_TEXT);
        self.about()
            .map_or_else(|| text.to_owned(), |about| format!("{text}, {about}"))
    }

    /// `oncogenicity: Oncogenic`, with what a tumor tier is about in brackets. None without a text.
    pub(super) fn with_kind(&self) -> Option<String> {
        let about = self.about().map(|about| format!(" ({about})"));
        let (kind, text) = (&self.kind, self.text.as_ref()?);
        Some(format!("{kind}: {text}{}", about.unwrap_or_default()))
    }

    /// The same summary from the JSON of an entry, for a package whose entries are its own objects.
    #[doc(hidden)]
    pub fn summary_of_json(entry: &str) -> Result<String, String> {
        let entry: Self = serde_json::from_str(entry).map_err(|error| error.to_string())?;
        Ok(entry.summary())
    }

    /// Each use of the tier itself, once, and last whether a submission gives none. None when the
    /// service doesn't say.
    pub(super) fn own_uses(&self) -> Option<Vec<Cow<'_, str>>> {
        let statements = self.statements.as_deref()?.iter();
        let own = statements.filter(|one| one.text == self.text);
        let mut uses = Vec::new();
        let mut unsaid = false;
        for one in own {
            match one.plain_use() {
                Some(name) if !uses.contains(&name) => uses.push(name),
                Some(_) => {}
                None => unsaid = true,
            }
        }
        if unsaid || uses.is_empty() {
            uses.push(NO_USE.into());
        }
        Some(uses)
    }

    /// The same as a filter asks for it: each use by its own word and by its kind.
    pub(super) fn own_words(&self) -> Option<Vec<&str>> {
        let statements = self.statements.as_deref()?.iter();
        let own = statements.filter(|one| one.text == self.text);
        let mut words = Vec::new();
        for one in own {
            let Some(kind) = one.assertion_type.as_deref() else {
                words.push(NO_USE);
                continue;
            };
            words.extend(known_use(kind, one.clinical_significance.as_deref()));
            words.push(known_use(kind, None).unwrap_or(kind));
        }
        if words.is_empty() {
            words.push(NO_USE);
        }
        words.sort_unstable();
        words.dedup();
        Some(words)
    }
}
