//! Transcript overlap requests reusing the one-call annotation record reply.

use schemars::JsonSchema;
use serde::{Serialize, Serializer};

wire_enum! {
    /// Transcript orientation on the reference.
    enum Strand as "strand" {
        /// Plus strand.
        Plus => "+",
        /// Minus strand.
        Minus => "-",
    }
}

wire_enum! {
    /// Region containing the whole edit.
    enum Region as "region" {
        /// Exonic.
        Exon => "exon",
        /// Intronic.
        Intron => "intron",
    }
}

/// In NC_...(NM_...) the transcript is inside. In NM_...(gene) it is outside,
/// even if the gene itself ends in a dot and digits.
pub(super) fn transcript(name: &str) -> Option<&str> {
    let Some((outer, rest)) = name.split_once('(') else {
        return (!name.contains(')')).then_some(name);
    };
    let inner = rest.strip_suffix(')')?;
    if inner.trim().is_empty() || inner.contains(['(', ')']) || outer.is_empty() {
        return None;
    }
    if outer.starts_with("NC_") || outer.starts_with("NG_") || outer.starts_with("chr") {
        Some(inner)
    } else {
        Some(outer)
    }
}

pub(super) fn versioned(accession: &str) -> bool {
    accession.split_once('.').is_some_and(|(name, version)| {
        !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !version.is_empty()
            && version.bytes().all(|b| b.is_ascii_digit())
    })
}

/// A single expression submitted to POST /transcripts.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "TranscriptsRequest")]
pub(crate) struct WireTranscriptsRequest<'a> {
    /// Original expression.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
}

/// An ordered chunk sharing one assembly.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "TranscriptsBatchRequest")]
pub(crate) struct WireTranscriptsBatchRequest<'a> {
    /// Expressions including duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
}

/// A single expression submitted to POST /transcripts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptsRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
}

impl TranscriptsRequest {
    /// Create a transcript overlap request using the client's default assembly.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
        }
    }

    /// Override the reference assembly for this lookup.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();
}

single_request_from!(TranscriptsRequest);
delegate_schema!(TranscriptsRequest => WireTranscriptsRequest);

impl Serialize for TranscriptsRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireTranscriptsRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
        }
        .serialize(serializer)
    }
}

/// An ordered batch sharing one assembly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptsBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
}

impl<I> TranscriptsBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch transcript overlap request using the client's default assembly.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
        }
    }

    /// Override the reference assembly for every variant in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();
}

batch_request_from!(TranscriptsBatchRequest);
delegate_schema!(batch TranscriptsBatchRequest => WireTranscriptsBatchRequest);

impl Serialize for TranscriptsBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireTranscriptsBatchRequest {
            variants: &self.variants,
            assembly: self.assembly.as_deref(),
        }
        .serialize(serializer)
    }
}
