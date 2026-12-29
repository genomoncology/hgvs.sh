//! Normalization responses carry a requested placement and a stable allele identity.

use super::{
    Success,
    annotate::{MAX_SAFE_I64, MAX_SAFE_INT, MIN_SAFE_INT, valid_genomic_hgvs},
    defaults, object, optional,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

wire_enum! {
    /// Requested genomic placement.
    enum Shift as "shift" {
        /// Rightmost equivalent placement.
        ThreePrime => "3prime",
        /// Leftmost equivalent placement.
        FivePrime => "5prime",
    }
}

wire_enum! {
    /// Kind of edit returned by the service.
    enum EditKind as "edit_kind" {
        /// Substitution.
        Substitution => "sub",
        /// Deletion.
        Deletion => "del",
        /// Insertion.
        Insertion => "ins",
        /// Duplication.
        Duplication => "dup",
        /// Inversion.
        Inversion => "inv",
        /// Deletion with insertion.
        Delins => "delins",
        /// Unchanged sequence.
        Identity => "identity",
    }
}

/// One expression submitted to POST /normalize.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NormalizeRequest")]
pub(crate) struct WireNormalizeRequest<'a> {
    /// Expression as entered.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Placement requested for the rendered description.
    pub(crate) shift: Shift,
}

/// Ordered expressions normalized together.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NormalizeBatchRequest")]
pub(crate) struct WireNormalizeBatchRequest<'a> {
    /// Expressions including duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Placement requested for all descriptions.
    pub(crate) shift: Shift,
}

/// One expression submitted to POST /normalize.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizeRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
    pub(crate) shift: Shift,
}

impl NormalizeRequest {
    /// Create a normalization request using the client's default assembly and 3-prime shifting.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
            shift: defaults::SHIFT,
        }
    }

    /// Override the reference assembly for this lookup.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set the shift direction for the rendered description.
    pub fn shift(mut self, shift: Shift) -> Self {
        self.shift = shift;
        self
    }
}

single_request_from!(NormalizeRequest);
delegate_schema!(NormalizeRequest => WireNormalizeRequest);

impl Serialize for NormalizeRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireNormalizeRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
            shift: self.shift,
        }
        .serialize(serializer)
    }
}

/// Ordered expressions normalized together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizeBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
    pub(crate) shift: Shift,
}

impl<I> NormalizeBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch normalization request using the client's default assembly and 3-prime shifting.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
            shift: defaults::SHIFT,
        }
    }

    /// Override the reference assembly for every variant in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set the shift direction for every rendered description in this batch.
    pub fn shift(mut self, shift: Shift) -> Self {
        self.shift = shift;
        self
    }
}

batch_request_from!(NormalizeBatchRequest);
delegate_schema!(batch NormalizeBatchRequest => WireNormalizeBatchRequest);

impl Serialize for NormalizeBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireNormalizeBatchRequest {
            variants: &self.variants,
            assembly: self.assembly.as_deref(),
            shift: self.shift,
        }
        .serialize(serializer)
    }
}

/// Placement-independent identity within an assembly.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct AlleleKey {
    /// Chromosome without a chr prefix (`MT` for the mitochondrial genome).
    #[schemars(length(min = 1))]
    pub chrom: String,
    /// Rightmost start or the left flank for an insertion.
    pub pos: u64,
    /// Replaced sequence, empty for insertions.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Replacement sequence, empty for deletions.
    pub alt: String,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

// These four fields alone say which allele it is. So a field that a newer service adds makes no other
// allele of it, and a program that compares alleles goes on finding the same ones.
impl PartialEq for AlleleKey {
    fn eq(&self, other: &Self) -> bool {
        (&self.chrom, self.pos, &self.reference, &self.alt)
            == (&other.chrom, other.pos, &other.reference, &other.alt)
    }
}

impl Eq for AlleleKey {}

impl AlleleKey {
    pub(super) fn well_formed(&self) -> bool {
        !self.chrom.is_empty()
            && !self.chrom.starts_with("chr")
            && self.pos <= MAX_SAFE_INT
            && (self.pos > 0 || self.reference.is_empty())
            && [
                self.chrom.as_str(),
                self.reference.as_str(),
                self.alt.as_str(),
            ]
            .iter()
            .all(|value| !value.chars().any(char::is_whitespace))
    }

    fn matches_edit(&self, kind: EditKind, width: u64) -> bool {
        if !self.well_formed() {
            return false;
        }
        let (reference, alt) = (self.reference.as_str(), self.alt.as_str());
        // The placement may be rendered as a duplication, but its key still
        // describes an insertion. Only insertions and deletions can slide.
        match kind {
            EditKind::Insertion | EditKind::Duplication => reference.is_empty() && !alt.is_empty(),
            EditKind::Deletion => !reference.is_empty() && alt.is_empty(),
            EditKind::Identity => width == 0 && reference == alt,
            EditKind::Substitution => {
                width == 0 && reference.len() == 1 && alt.len() == 1 && reference != alt
            }
            EditKind::Inversion | EditKind::Delins => {
                width == 0 && !reference.is_empty() && !alt.is_empty() && reference != alt
            }
        }
    }
}

/// A single successfully normalized expression.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct NormalizeResponse {
    /// Completion marker.
    pub status: Success,
    /// Normalization fields at the top level of the response.
    #[serde(flatten)]
    pub result: NormalizeResult,
}

flat_result_and_batch! {
    /// The requested placement and the allele key shared across placements.
    result NormalizeResult,
    /// One outcome inside a batch POST /normalize response.
    item NormalizeBatchItem,
    /// Wire response to a single accepted batch POST /normalize chunk.
    batch NormalizeBatchResponse,
    envelope {
        /// Requested assembly.
        assembly: String,
    },
    row {
        /// Original expression.
        input: String,
        /// Genomic spelling (`g.` for nuclear chromosomes and `m.` for the mitochondrial genome). With `5prime` this is a left-shifted spelling, not the HGVS name. HGVS shifts to the 3' end.
        #[schemars(length(min = 1))]
        hgvs_g: String,
        /// Path to the variant on the service, when supplied.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        address: Option<String>,
        /// Placement of the normalized description.
        shift: Shift,
        /// Rightmost allele identity even when left placement is requested.
        #[serde(deserialize_with = "object")]
        allele_key: AlleleKey,
        /// Service classification of the edit.
        edit_kind: EditKind,
        /// Signed displacement in bases, positive towards the right.
        moved_by: i64,
        /// Earliest equivalent start position.
        left_bound: u64,
        /// Latest equivalent start position.
        right_bound: u64,
        /// How the service read the protein beside a DNA name, when it needs an explanation.
        #[serde(default, deserialize_with = "super::annotate::optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "super::ReadAs")]
        read_as: Option<Box<super::ReadAs>>,
    }
}

fn check_normalize_row(row: &NormalizeResult, expected_shift: Shift) -> bool {
    let Some(width) = row.right_bound.checked_sub(row.left_bound) else {
        return false;
    };
    row.shift == expected_shift
        && valid_genomic_hgvs(&row.hgvs_g, Some(&row.allele_key.chrom))
        && row.left_bound <= MAX_SAFE_INT
        && row.right_bound <= MAX_SAFE_INT
        && (MIN_SAFE_INT..=MAX_SAFE_I64).contains(&row.moved_by)
        && row.allele_key.matches_edit(row.edit_kind, width)
        && row.allele_key.pos == row.right_bound
        && (row.left_bound > 0 || row.allele_key.reference.is_empty())
        && row.moved_by.unsigned_abs() <= width
        && match expected_shift {
            Shift::ThreePrime => row.moved_by >= 0,
            Shift::FivePrime => row.moved_by <= 0,
        }
}

impl NormalizeResult {
    /// Verify identity and coordinate consistency without interpreting HGVS.
    pub fn matches(&self, input: &str, assembly: &str, shift: Shift) -> bool {
        self.input == input && self.assembly == assembly && check_normalize_row(self, shift)
    }
}

impl NormalizeBatchResponse {
    /// Check the shared reply and replace each damaged row with a problem for its input.
    pub fn matches(&mut self, inputs: &[String], assembly: &str, shift: Shift) -> bool {
        self.assembly == assembly && self.check_rows(inputs, |row| check_normalize_row(row, shift))
    }
}
