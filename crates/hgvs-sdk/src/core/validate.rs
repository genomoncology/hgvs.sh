//! Completed checks are data, including when syntax or reference validation fails.

use super::{Success, defaults, object, optional, unfamiliar};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Single expression sent to POST /validate.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ValidationRequest")]
pub(crate) struct WireValidationRequest<'a> {
    /// Expression as written.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Request a reference comparison after the syntax check.
    pub(crate) check_ref: bool,
}

/// A batch of expressions sharing the same validation options.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ValidationBatchRequest")]
pub(crate) struct WireValidationBatchRequest<'a> {
    /// Expressions in caller order, including duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Compare against the reference for each syntactically valid input.
    pub(crate) check_ref: bool,
}

/// Single expression sent to POST /validate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
    pub(crate) check_ref: bool,
}

impl ValidationRequest {
    /// Create a validation request using the client's default assembly and reference checking enabled.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
            check_ref: defaults::CHECK_REF,
        }
    }

    /// Override the reference assembly for this lookup (for example `"GRCh37"` or `"GRCh38"`).
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to compare the stated reference sequence against the indexed assembly.
    pub fn check_ref(mut self, check_ref: bool) -> Self {
        self.check_ref = check_ref;
        self
    }
}

single_request_from!(ValidationRequest);
delegate_schema!(ValidationRequest => WireValidationRequest);

impl Serialize for ValidationRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireValidationRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
            check_ref: self.check_ref,
        }
        .serialize(serializer)
    }
}

/// A batch of expressions sharing the same validation options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
    pub(crate) check_ref: bool,
}

impl<I> ValidationBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch validation request using the client's default assembly and reference checking enabled.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
            check_ref: defaults::CHECK_REF,
        }
    }

    /// Override the reference assembly for every variant in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to compare stated reference sequences against the indexed assembly.
    pub fn check_ref(mut self, check_ref: bool) -> Self {
        self.check_ref = check_ref;
        self
    }
}

batch_request_from!(ValidationBatchRequest);
delegate_schema!(batch ValidationBatchRequest => WireValidationBatchRequest);

impl Serialize for ValidationBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireValidationBatchRequest {
            variants: &self.variants,
            assembly: self.assembly.as_deref(),
            check_ref: self.check_ref,
        }
        .serialize(serializer)
    }
}

/// A completed single check. Inspect the result to decide whether the input passed.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ValidationResponse {
    /// Completion marker, including for a negative check.
    pub status: Success,
    /// The completed check at the top level of a single response.
    #[serde(flatten)]
    pub result: ValidationResult,
}

/// A reference comparison has a boolean answer only when performed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ReferenceCheck {
    /// True for a match, false for a mismatch.
    Checked(bool),
    /// Explicit JSON null. Checking was disabled or syntax failed.
    Unchecked,
}

/// A finding on a completed check. Infrastructure failures are separate errors.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum ValidationIssue {
    /// The original input failed syntax validation.
    InvalidInput {
        /// Diagnostic from the service.
        #[schemars(length(min = 1))]
        message: String,
        /// Fields that this version doesn't know.
        #[serde(flatten)]
        more: Map<String, Value>,
    },
    /// The stated sequence differs from the indexed reference.
    ReferenceMismatch {
        /// Diagnostic from the service.
        #[schemars(length(min = 1))]
        message: String,
        /// Fields that this version doesn't know.
        #[serde(flatten)]
        more: Map<String, Value>,
    },
}

// When a containing result is buffered, Serde can decode an integer tag as
// an enum index. The service contract requires an explicit string code.
impl<'de> Deserialize<'de> for ValidationIssue {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Finding {
            code: String,
            message: String,
            #[serde(flatten)]
            more: Map<String, Value>,
        }

        let Finding {
            code,
            message,
            more,
        } = object(decoder)?;
        match code.as_str() {
            "invalid_input" => Ok(Self::InvalidInput { message, more }),
            "reference_mismatch" => Ok(Self::ReferenceMismatch { message, more }),
            other => Err(serde::de::Error::custom(unfamiliar("issue code", other))),
        }
    }
}

flat_result_and_batch! {
    /// Outcome shared by single checks and successful batch rows.
    result ValidationResult,
    /// One outcome inside a batch POST /validate response.
    item ValidationBatchItem,
    /// Wire response to a single accepted batch POST /validate chunk.
    batch ValidationBatchResponse,
    envelope {
        /// Assembly requested.
        assembly: String,
    },
    row {
        /// Expression as submitted.
        input: String,
        /// Whether the requested checks passed.
        valid: bool,
        /// Whether syntax passed.
        syntax_ok: bool,
        /// Required, even when no comparison took place.
        reference_ok: ReferenceCheck,
        /// Findings from the completed checks.
        issues: Vec<ValidationIssue>,
        /// Stated sequence on mismatch.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String", length(min = 1))]
        expected_ref: Option<String>,
        /// Indexed sequence on mismatch.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String", length(min = 1))]
        observed_ref: Option<String>,
        /// The other build, if the stated sequence fits there at the same number. It can fit by chance.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String")]
        matching_assembly: Option<String>,
        /// The name to send with that build, if it is the one that was meant.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String")]
        matching_name: Option<String>,
        /// How the service read the protein beside a DNA name, when it needs an explanation.
        #[serde(default, deserialize_with = "super::annotate::optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "super::ReadAs")]
        read_as: Option<Box<super::ReadAs>>,
    }
}

fn check_validation_row(row: &ValidationResult, check_ref: bool) -> bool {
    let no_bases = row.expected_ref.is_none() && row.observed_ref.is_none();
    if row.valid != row.issues.is_empty() {
        return false;
    }
    match (row.syntax_ok, check_ref, row.reference_ok) {
        (true, true, ReferenceCheck::Checked(true)) | (true, false, ReferenceCheck::Unchecked) => {
            row.valid && no_bases && row.input.split_once(':').is_none_or(|(name, change)| {
                !(change.starts_with("c.") || change.starts_with("n."))
                    || super::transcripts::transcript(name).is_some()
            })
        }
        // A syntactically sound name can still be refused before comparing bases.
        (false, _, ReferenceCheck::Unchecked) | (true, true, ReferenceCheck::Unchecked) => {
            !row.valid
                && no_bases
                && row.issues.iter().all(|issue| {
                    matches!(issue, ValidationIssue::InvalidInput { message, .. } if !message.is_empty())
                })
        }
        (true, true, ReferenceCheck::Checked(false)) => {
            let distinct = matches!(
                (row.expected_ref.as_deref(), row.observed_ref.as_deref()),
                (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() && a != b
            );
            !row.valid
                && distinct
                && row.issues.iter().all(|issue| match issue {
                    ValidationIssue::ReferenceMismatch { message, .. } => !message.is_empty(),
                    _ => false,
                })
        }
        _ => false,
    }
}

impl ValidationResult {
    /// Check the echoed request and reject incompatible states before exposing an answer.
    pub fn matches(&self, input: &str, assembly: &str, check_ref: bool) -> bool {
        self.input == input && self.assembly == assembly && check_validation_row(self, check_ref)
    }
}

impl ValidationBatchResponse {
    /// Check the shared reply and replace each damaged row with a problem for its input.
    pub fn matches(&mut self, inputs: &[String], assembly: &str, check_ref: bool) -> bool {
        self.assembly == assembly
            && self.check_rows(inputs, |row| check_validation_row(row, check_ref))
    }
}
