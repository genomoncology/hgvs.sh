//! Capabilities advertised by a deployment, independent of local annotation support.

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU64,
};

/// Active request limits reported by the service.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ServiceLimits {
    /// Maximum inputs per request.
    pub max_batch_size: NonZeroU64,
    /// Maximum HGVS expression length.
    pub max_hgvs_len: NonZeroU64,
    /// Maximum length of a reference interval in an indel.
    pub max_indel_span: NonZeroU64,
    /// Maximum length of an explicitly supplied insertion.
    pub max_literal_insert_len: NonZeroU64,
    /// Maximum request body length in bytes.
    pub max_body_bytes: NonZeroU64,
    /// Longest `transcripts` list in one request, when the service reports it.
    #[serde(
        default,
        deserialize_with = "super::optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "NonZeroU64")]
    pub max_transcripts: Option<NonZeroU64>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Capabilities advertised for one reference assembly.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct AssemblyInfo {
    /// Reference assembly name, e.g. GRCh38.
    pub name: String,
    /// Enabled sources in service order.
    pub sources: Vec<String>,
    /// Qualified annotation field names in service order.
    pub fields: Vec<String>,
    /// Release label for each enabled source.
    #[serde(deserialize_with = "releases")]
    pub releases: BTreeMap<String, String>,
    /// Available transcript catalogs, possibly empty.
    pub catalogs: Vec<String>,
    /// Whether the service can rank transcript hits.
    pub transcript_ranking: bool,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// The configured service's answer to an explicit GET /info.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ServiceInfo {
    /// Server software version.
    pub version: String,
    /// Available reference assemblies in service order, with the default build first.
    #[serde(deserialize_with = "super::objects")]
    #[schemars(length(min = 1))]
    pub assemblies: Vec<AssemblyInfo>,
    /// What each reply path means, also those that no build lists, such as `summary`.
    #[serde(
        default,
        deserialize_with = "super::optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "BTreeMap<String, String>")]
    pub fields: Option<BTreeMap<String, String>>,
    /// Available wire formats.
    pub transports: Vec<String>,
    /// Limits applied by this deployment.
    #[serde(deserialize_with = "super::object")]
    pub limits: ServiceLimits,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

pub(super) fn releases<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    read_releases(decoder, |_| true)
}

// The parts that a lookup can return must each have one release. A newer service may name others
// beside them, and only a text can stand among the releases.
pub(super) fn known_releases<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    read_releases(decoder, super::annotate::is_part)
}

// A plain map would silently keep the last of two conflicting release labels.
fn read_releases<'de, D: Deserializer<'de>>(
    decoder: D,
    is_known: fn(&str) -> bool,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct Releases(fn(&str) -> bool);
    impl<'de> de::Visitor<'de> for Releases {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("one release per source")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some(source) = entries.next_key::<String>()? {
                if !(self.0)(&source) {
                    if let Value::String(release) = entries.next_value()? {
                        values.insert(source, release);
                    }
                } else if values.insert(source, entries.next_value()?).is_some() {
                    return Err(de::Error::custom("duplicate release source"));
                }
            }
            Ok(values)
        }
    }
    decoder.deserialize_map(Releases(is_known))
}

// Keep single-line labels safe to display, including in a terminal.
fn label(value: &str) -> bool {
    !value.is_empty() && value == value.trim() && !value.contains(is_unsafe)
}

/// A sign that steers a terminal, breaks a line or turns the text around it.
pub(super) fn is_unsafe(sign: char) -> bool {
    sign.is_control()
        || matches!(
            sign,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

fn name(value: &str) -> bool {
    label(value) && !value.contains(char::is_whitespace)
}

fn names(values: &[String]) -> bool {
    let mut seen = BTreeSet::new();
    values.iter().all(|value| name(value) && seen.insert(value))
}

impl AssemblyInfo {
    /// Check that the advertised sources, fields and ranking agree for this build.
    pub fn consistent(&self) -> bool {
        name(&self.name)
            && !self.sources.is_empty()
            && names(&self.sources)
            && self.sources.len() == self.releases.len()
            && self
                .sources
                .iter()
                .all(|source| self.releases.get(source).is_some_and(|v| label(v)))
            && !self.fields.is_empty()
            && names(&self.fields)
            && self.fields.iter().all(|field| {
                field.split_once('.').is_some_and(|(source, field_name)| {
                    self.releases.contains_key(source)
                        && field_name.split('.').all(|part| !part.is_empty())
                })
            })
            && names(&self.catalogs)
            && (!self.transcript_ranking || !self.catalogs.is_empty())
    }
}

impl ServiceInfo {
    /// Whether it can tell that ClinVar has a change only together with others.
    #[doc(hidden)]
    pub fn has_combinations(&self) -> bool {
        self.more.get("clinvar_combinations") == Some(&Value::Bool(true))
    }

    /// Check that the advertised assemblies, sources, fields and ranking agree.
    pub fn consistent(&self) -> bool {
        let mut seen = BTreeSet::new();
        [
            self.limits.max_batch_size,
            self.limits.max_hgvs_len,
            self.limits.max_indel_span,
            self.limits.max_literal_insert_len,
            self.limits.max_body_bytes,
        ]
        .iter()
        .chain(&self.limits.max_transcripts)
        .all(|limit| limit.get() <= super::annotate::MAX_SAFE_INT)
            && label(&self.version)
            && !self.assemblies.is_empty()
            && self
                .assemblies
                .iter()
                .all(|assembly| assembly.consistent() && seen.insert(assembly.name.as_str()))
            && !self.transports.is_empty()
            && names(&self.transports)
    }
}
