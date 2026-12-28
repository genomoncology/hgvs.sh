//! A completed projection can be known, uncertain or absent. Refusals travel separately.

use super::{
    NameLocation, Success,
    annotate::{check_names_releases, optional_object},
    defaults,
    info::known_releases,
    object, optional,
    transcripts::versioned,
};
use schemars::JsonSchema;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, IgnoredAny},
};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, num::NonZeroU32};

wire_enum! {
    /// What `POST /map/c-to-p` can report about the protein (never `refused`).
    enum Prediction as "prediction" {
        /// A specific change or a synonymous prediction.
        Known => "known",
        /// The effect can't be predicted. The service reports a qualified `p.?`, or `p.(Met1?)` for a changed start codon.
        Unknown => "unknown",
        /// No protein description was supplied.
        Absent => "absent",
    }
}

/// Protein outcome for `POST /map/c-to-p`. Unlike `annotate`, `prediction` is never `refused`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ProjectedProtein {
    /// Whether the service supplied a known, unknown or absent prediction.
    pub prediction: Prediction,
    /// Qualified protein description, omitted for an absent prediction.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String", default, length(min = 1))]
    pub hgvs_p: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

// Here a refusal fails the call, so an `error` contradicts the prediction. Ignoring it as
// an added field would show a refusal as "no protein".
impl<'de> Deserialize<'de> for ProjectedProtein {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Fields {
            prediction: Prediction,
            #[serde(default, deserialize_with = "optional")]
            hgvs_p: Option<String>,
            error: Option<IgnoredAny>,
            #[serde(flatten)]
            more: Map<String, Value>,
        }
        let Fields {
            prediction,
            hgvs_p,
            error,
            more,
        } = object(decoder)?;
        if error.is_some() {
            return Err(de::Error::custom("a prediction carries an error"));
        }
        Ok(Self {
            prediction,
            hgvs_p,
            more,
        })
    }
}

impl ProjectedProtein {
    fn matches(&self, predicted: bool) -> bool {
        let Some(hgvs) = self.hgvs_p.as_deref() else {
            return self.prediction == Prediction::Absent;
        };
        valid_protein(hgvs, self.prediction, Some(predicted))
    }
}

// Annotation accepts either spelling. A projection must match the requested parentheses.
pub(super) fn valid_protein(hgvs: &str, prediction: Prediction, predicted: Option<bool>) -> bool {
    let Some((accession, change)) = hgvs.split_once(":p.") else {
        return false;
    };
    if !versioned(accession) {
        return false;
    }
    let inner = change.strip_prefix('(').and_then(|s| s.strip_suffix(')'));
    let spelling = inner.unwrap_or(change);
    let is_as_asked = predicted.is_none_or(|expected| expected == inner.is_some());
    match prediction {
        Prediction::Absent => false,
        // HGVS names a changed start codon and still says that nobody can predict what follows:
        // https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/
        Prediction::Unknown => change == "?" || is_as_asked && matches!(spelling, "Met1?" | "M1?"),
        Prediction::Known => {
            is_as_asked
                && !spelling.is_empty()
                && spelling != "?"
                && !spelling.contains(['(', ')', ':'])
                && !spelling
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control())
        }
    }
}

/// Request a protein description for a coding input.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CToPRequest")]
pub(crate) struct WireCToPRequest<'a> {
    /// Original expression.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Request three-letter amino acid names.
    pub(crate) three_letter: bool,
    /// Enclose known predictions in parentheses.
    pub(crate) predicted: bool,
}

/// Ordered coding inputs sharing one assembly and display choice.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CToPBatchRequest")]
pub(crate) struct WireCToPBatchRequest<'a> {
    /// Original expressions including duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Request three-letter amino acid names.
    pub(crate) three_letter: bool,
    /// Enclose known predictions in parentheses.
    pub(crate) predicted: bool,
}

/// Request a protein description for a coding input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CToPRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
    pub(crate) three_letter: bool,
    pub(crate) predicted: bool,
}

impl CToPRequest {
    /// Create a coding-to-protein projection request using the client's default assembly,
    /// three-letter amino acid names, and predicted parentheses.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
            three_letter: defaults::THREE_LETTER,
            predicted: defaults::PREDICTED,
        }
    }

    /// Override the reference assembly for this lookup.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to use three-letter (`true`) or one-letter (`false`) amino acid names.
    pub fn three_letter(mut self, three_letter: bool) -> Self {
        self.three_letter = three_letter;
        self
    }

    /// Set whether to enclose known protein predictions in parentheses.
    pub fn predicted(mut self, predicted: bool) -> Self {
        self.predicted = predicted;
        self
    }
}

single_request_from!(CToPRequest);
delegate_schema!(CToPRequest => WireCToPRequest);

impl Serialize for CToPRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireCToPRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
            three_letter: self.three_letter,
            predicted: self.predicted,
        }
        .serialize(serializer)
    }
}

/// Ordered coding inputs sharing one assembly and display choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CToPBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
    pub(crate) three_letter: bool,
    pub(crate) predicted: bool,
}

impl<I> CToPBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch coding-to-protein projection request using the client's default assembly,
    /// three-letter amino acid names, and predicted parentheses.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
            three_letter: defaults::THREE_LETTER,
            predicted: defaults::PREDICTED,
        }
    }

    /// Override the reference assembly for every variant in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to use three-letter (`true`) or one-letter (`false`) amino acid names.
    pub fn three_letter(mut self, three_letter: bool) -> Self {
        self.three_letter = three_letter;
        self
    }

    /// Set whether to enclose known protein predictions in parentheses.
    pub fn predicted(mut self, predicted: bool) -> Self {
        self.predicted = predicted;
        self
    }
}

batch_request_from!(CToPBatchRequest);
delegate_schema!(batch CToPBatchRequest => WireCToPBatchRequest);

impl Serialize for CToPBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireCToPBatchRequest {
            variants: &self.variants,
            assembly: self.assembly.as_deref(),
            three_letter: self.three_letter,
            predicted: self.predicted,
        }
        .serialize(serializer)
    }
}

/// Completed single coding-to-protein projection.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct CToPResponse {
    /// Successful request, including when no protein description is available.
    pub status: Success,
    /// Top-level projection fields.
    #[serde(flatten)]
    pub result: ProteinProjectionResult,
}

flat_result_and_batch! {
    /// Projection returned by the service, without local translation.
    result ProteinProjectionResult,
    /// One outcome inside a batch POST /map/c-to-p response.
    item CToPBatchItem,
    /// Wire response to a single accepted batch POST /map/c-to-p chunk.
    batch CToPBatchResponse,
    envelope {
        /// Requested assembly.
        assembly: String,
        /// Data releases keyed by part (`names`).
        #[serde(deserialize_with = "known_releases")]
        releases: BTreeMap<String, String>,
    },
    row {
        /// Original expression.
        input: String,
        /// Versioned transcript used for the projection.
        transcript: String,
        /// Protein prediction and optional qualified protein description.
        #[serde(deserialize_with = "object")]
        protein: ProjectedProtein,
        /// Consequence reported by the service.
        #[schemars(length(min = 1))]
        consequence: String,
        /// Sequence Ontology identifiers in service order, possibly empty.
        so_terms: Vec<String>,
        /// One-based codon when the service identifies a single site.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "NonZeroU32")]
        codon: Option<NonZeroU32>,
        /// Exon or intron position, when assigned.
        #[serde(
            default,
            deserialize_with = "optional_object",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "NameLocation")]
        location: Option<NameLocation>,
        /// How the service read the protein beside a DNA name, when it needs an explanation.
        #[serde(default, deserialize_with = "super::annotate::optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "super::ReadAs")]
        read_as: Option<Box<super::ReadAs>>,
    }
}

fn check_c_to_p_row(row: &ProteinProjectionResult, predicted: bool) -> bool {
    let expected_tx = row.input.split_once(":c.").map(|(name, _)| {
        name.strip_suffix(')')
            .and_then(|part| part.rsplit_once('('))
            .map_or(name, |(_, tx)| tx)
    });
    expected_tx == Some(row.transcript.as_str())
        && versioned(&row.transcript)
        && !row.consequence.trim().is_empty()
        && row.so_terms.iter().all(|term| !term.trim().is_empty())
        && row.location.as_ref().is_none_or(NameLocation::is_complete)
        && row.protein.matches(predicted)
}

impl ProteinProjectionResult {
    /// Check request identity and the service's presentation without computing a prediction.
    pub fn matches(&self, input: &str, assembly: &str, predicted: bool) -> bool {
        self.input == input
            && self.assembly == assembly
            && check_names_releases(&self.releases, true)
            && check_c_to_p_row(self, predicted)
    }
}

impl CToPBatchResponse {
    /// Verify the entire chunk before releasing any outcomes.
    pub fn matches(&self, inputs: &[String], assembly: &str, predicted: bool) -> bool {
        let mut has_ok = false;
        self.assembly == assembly
            && self.check_rows(inputs, |row| {
                has_ok = true;
                check_c_to_p_row(row, predicted)
            })
            && check_names_releases(&self.releases, has_ok)
    }
}
