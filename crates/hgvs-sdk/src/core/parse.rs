//! Syntax results come from the service. No local parsing or reference checks.

use super::{Success, annotate::safe_json_numbers};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;

/// One written variant for POST /parse.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ParseRequest")]
pub(crate) struct WireParseRequest<'a> {
    /// Original expression.
    pub(crate) variant: &'a str,
}

/// A chunk of expressions, in caller order.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ParseBatchRequest")]
pub(crate) struct WireParseBatchRequest<'a> {
    /// Expressions including any duplicates.
    pub(crate) variants: &'a [String],
}

/// One written variant for POST /parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseRequest {
    pub(crate) variant: String,
}

impl ParseRequest {
    /// Create a parse request for one variant expression.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
        }
    }
}

single_request_from!(ParseRequest);
delegate_schema!(ParseRequest => WireParseRequest);

impl Serialize for ParseRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireParseRequest {
            variant: self.variant.trim(),
        }
        .serialize(serializer)
    }
}

/// A batch of expressions for POST /parse, in caller order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
}

impl<I> ParseBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch parse request from any iterator yielding variant strings.
    pub fn new(variants: I) -> Self {
        Self { variants }
    }
}

batch_request_from!(ParseBatchRequest);
delegate_schema!(batch ParseBatchRequest => WireParseBatchRequest);

impl Serialize for ParseBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireParseBatchRequest {
            variants: &self.variants,
        }
        .serialize(serializer)
    }
}

/// A successful single syntax request.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ParseResponse {
    /// Successful parse marker.
    pub status: Success,
    /// Parsed fields at the top level of the response.
    #[serde(flatten)]
    pub result: ParseResult,
}

flat_result_and_batch! {
    /// The service's description of a written change, before reference validation.
    result ParseResult,
    /// One outcome inside a batch POST /parse response.
    item ParseBatchItem,
    /// Wire response to a single accepted batch POST /parse chunk.
    batch ParseBatchResponse,
    envelope {},
    row {
        /// Expression exactly as submitted.
        input: String,
        /// Notation family, for example hgvs.g.
        #[schemars(length(min = 1))]
        syntax: String,
        /// Expanded HGVS spelling of this expression.
        #[schemars(length(min = 1))]
        hgvs: String,
        /// Reference identifier when given.
        #[serde(skip_serializing_if = "Option::is_none")]
        accession: Option<String>,
        /// Molecule named by the expression.
        #[schemars(length(min = 1))]
        molecule: String,
        /// Structured coordinates when separate from the edit.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(extend("minProperties" = 1))]
        location: Option<BTreeMap<String, serde_json::Value>>,
        /// Structured change, including any embedded protein site.
        #[schemars(extend("minProperties" = 1))]
        edit: BTreeMap<String, serde_json::Value>,
        /// Whether the change was marked as predicted.
        predicted: bool,
    }
}

fn check_parse_row(row: &ParseResult) -> bool {
    !row.syntax.is_empty()
        && !row.hgvs.is_empty()
        && !row.molecule.is_empty()
        && !row.edit.is_empty()
        && row.edit.values().all(safe_json_numbers)
        && row.location.as_ref().is_none_or(|coordinates| {
            !coordinates.is_empty() && coordinates.values().all(safe_json_numbers)
        })
}

impl ParseResult {
    /// Verify identity and required fields without interpreting the syntax.
    pub fn matches(&self, input: &str) -> bool {
        self.input == input && check_parse_row(self)
    }
}

impl ParseBatchResponse {
    /// Check the shared reply and replace each damaged row with a problem for its input.
    pub fn matches(&mut self, inputs: &[String]) -> bool {
        self.check_rows(inputs, check_parse_row)
    }
}
