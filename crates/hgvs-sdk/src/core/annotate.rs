//! One-call annotation request and reply types with per-field validation.

use super::tumor::ClinVarStatement;
use super::{
    AsHaplotype, AtPlace, Gnomad, ListedByName, NameNote, NoMatch, NotHeld, OnlyTogether, Problem,
    Region, SameNumber, SomaticOnly, Strand, Success, SummaryLine, defaults, info::known_releases,
    object, objects, optional, together::is_safe, transcripts::versioned,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    num::{NonZeroU32, NonZeroU64},
};

/// A dotted path that can also stand as one word in a printed command.
pub(crate) fn field_path(path: &str) -> bool {
    !path.starts_with('-')
        && path.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
}

/// Paths this client can request without asking the service for its list.
pub const VALID_FIELDS: &[&str] = &[
    SUMMARY,
    "hgvs_g",
    "address",
    "names",
    "names.transcript",
    "names.catalog",
    "names.gene",
    "names.gene_today",
    "names.from_splice_site",
    "names.strand",
    "names.canonical",
    "names.label",
    "names.mane_ensembl",
    "names.chosen_version",
    "names.hgvs_c",
    "names.protein",
    "names.protein.prediction",
    "names.protein.hgvs_p",
    "names.consequence",
    "names.so_terms",
    "names.location",
    "names.location.region",
    "names.location.number",
    "names.location.total",
    "clinvar",
    "clinvar.records",
    "clinvar.records.variant_id",
    "clinvar.records.classifications",
    "clinvar.records.classifications.kind",
    "clinvar.records.classifications.text",
    "clinvar.records.classifications.review_status",
    "clinvar.records.somatic_only",
    "clinvar.listed_by_name",
    CONDITIONS,
    SUBMISSIONS,
    "gnomad",
    "gnomad.status",
    "gnomad.reason",
    "gnomad.allele_count",
    "gnomad.allele_number",
    "gnomad.frequency",
    "gnomad.homozygotes",
    "gnomad.hemizygotes",
    "gnomad.highest",
    "gnomad.groups",
    "gnomad.warnings",
];

/// The parts that a reply names a release for.
pub(super) const PARTS: [&str; 3] = ["names", "clinvar", "gnomad"];

/// Whether this client knows the part. A newer service can name the release of another.
pub(super) fn is_part(name: &str) -> bool {
    PARTS.contains(&name)
}

/// What the variant's page says at a glance. No build lists it, because it reads every source.
const SUMMARY: &str = "summary";
const CONDITIONS: &str = "clinvar.records.conditions";
const SUBMISSIONS: &str = "clinvar.records.submissions";

/// The paths that only their own name selects. One variant can have hundreds of submissions, and
/// `clinvar` is in every default request, so no parent path brings these lists.
pub const NAMED_ONLY_FIELDS: &[&str] = &[CONDITIONS, SUBMISSIONS];

/// The `names` paths that `POST /transcripts` and `POST /map/g-to-c` return: all except
/// `protein`, `consequence` and `so_terms`.
pub(crate) fn transcripts_fields() -> Vec<String> {
    VALID_FIELDS
        .iter()
        .filter(|path| {
            path.starts_with("names.")
                && !path.starts_with("names.protein")
                && !matches!(**path, "names.consequence" | "names.so_terms")
        })
        .map(|path| (*path).to_owned())
        .collect()
}

/// Return whether `fields` selects `path`, an ancestor of `path`, or a descendant of `path`.
pub fn wants_path(fields: &[String], path: &str) -> bool {
    fields.iter().any(|field| {
        field == path
            || path
                .strip_prefix(field.as_str())
                .is_some_and(|rest| rest.starts_with('.'))
            || field
                .strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('.'))
    })
}

pub(super) const MAX_SAFE_INT: u64 = 9_007_199_254_740_991;
pub(super) const MAX_SAFE_I64: i64 = 9_007_199_254_740_991;
pub(super) const MIN_SAFE_INT: i64 = -9_007_199_254_740_991;

pub(super) fn safe_json_numbers(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Number(num) => {
            if let Some(u) = num.as_u64() {
                u <= MAX_SAFE_INT
            } else if let Some(i) = num.as_i64() {
                (MIN_SAFE_INT..=MAX_SAFE_I64).contains(&i)
            } else {
                true
            }
        }
        serde_json::Value::Array(items) => items.iter().all(safe_json_numbers),
        serde_json::Value::Object(map) => map.values().all(safe_json_numbers),
        _ => true,
    }
}

pub(super) fn valid_problem(error: &Problem) -> bool {
    !error.code.trim().is_empty()
        && !error.message.trim().is_empty()
        && error.details.as_ref().is_none_or(safe_json_numbers)
}

pub(super) fn optional_object<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<T>, D::Error> {
    object(decoder).map(Some)
}

pub(super) fn optional_objects<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<Vec<T>>, D::Error> {
    objects(decoder).map(Some)
}

pub(super) fn valid_genomic_hgvs(hgvs: &str, chrom: Option<&str>) -> bool {
    hgvs.split_once(':').is_some_and(|(accession, rest)| {
        versioned(accession)
            && chrom.is_none_or(|c| (c == "MT") == rest.starts_with("m."))
            && rest
                .strip_prefix("g.")
                .or_else(|| rest.strip_prefix("m."))
                .is_some_and(|change| !change.trim().is_empty())
    })
}

pub(super) fn valid_transcript_hgvs(transcript: &str, hgvs: &str) -> bool {
    hgvs.split_once(':').is_some_and(|(accession, rest)| {
        super::transcripts::transcript(accession) == Some(transcript)
            && !(transcript.starts_with("NM_") && rest.starts_with("n."))
            && !(transcript.starts_with("NR_") && rest.starts_with("c."))
            && rest
                .strip_prefix("c.")
                .or_else(|| rest.strip_prefix("n."))
                .is_some_and(|change| !change.trim().is_empty())
    })
}

fn valid_chosen_version(transcript: &str, canonical: bool, chosen_version: Option<&str>) -> bool {
    let Some(chosen) = chosen_version else {
        return true;
    };
    if !canonical || !versioned(chosen) {
        return false;
    }
    match (transcript.split_once('.'), chosen.split_once('.')) {
        (Some((tx_acc, tx_ver)), Some((chosen_acc, chosen_ver))) => {
            tx_acc == chosen_acc && tx_ver != chosen_ver
        }
        _ => false,
    }
}

pub(super) fn check_names_releases(
    releases: &BTreeMap<String, String>,
    require_names: bool,
) -> bool {
    releases
        .iter()
        .all(|(part, release)| !is_part(part) || part == "names" && !release.trim().is_empty())
        && (!require_names || releases.contains_key("names"))
}

pub(super) fn nullable_string<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(decoder)
}

/// The text of a classification. An empty one or one of spaces is none, for everybody who reads it.
pub(super) fn classification_text<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<String>, D::Error> {
    Ok(nullable_string(decoder)?.filter(|text| !text.trim().is_empty()))
}

fn nullable_strings<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<Vec<String>>, D::Error> {
    Option::deserialize(decoder)
}

/// The schema of a field that always comes and can be `null`.
pub(super) struct Nullable<T>(std::marker::PhantomData<T>);

impl<T: JsonSchema> JsonSchema for Nullable<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Nullable{}", T::schema_name()).into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Option::<T>::json_schema(generator)
    }
}

/// Which transcripts to include in an annotation lookup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Transcripts {
    /// Only the canonical transcript per gene (default).
    #[default]
    Canonical,
    /// Every overlapping transcript.
    All,
    /// Specific transcript accessions.
    List(Vec<String>),
}

impl Transcripts {
    /// Request an explicit list of transcript accessions.
    pub fn list<I>(accessions: I) -> Self
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        Self::List(
            accessions
                .into_iter()
                .map(|acc| acc.as_ref().to_owned())
                .collect(),
        )
    }

    /// Validate that an explicit transcript list is non-empty and contains printable identifiers.
    pub fn check(&self) -> Result<(), &'static str> {
        let Self::List(items) = self else {
            return Ok(());
        };
        if items.is_empty() {
            return Err("transcripts list must not be empty");
        }
        for item in items {
            if item.is_empty()
                || item != item.trim()
                || item.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                return Err("transcript accessions must be non-empty printable identifiers");
            }
            if matches!(item.as_str(), "canonical" | "all") {
                return Err("pass 'canonical' or 'all' alone, not inside an accession list");
            }
            if !versioned(item) {
                return Err("Give each transcript with its version, such as NM_004333.6.");
            }
        }
        Ok(())
    }
}

impl fmt::Display for Transcripts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Canonical => f.write_str("canonical"),
            Self::All => f.write_str("all"),
            Self::List(items) => f.write_str(&items.join(",")),
        }
    }
}

impl std::str::FromStr for Transcripts {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let trimmed = value.trim();
        let parsed = match trimmed {
            "canonical" => Self::Canonical,
            "all" => Self::All,
            "" => {
                return Err(
                    "transcripts must be canonical, all, or a comma-separated accession list",
                );
            }
            other => Self::List(other.split(',').map(|s| s.trim().to_owned()).collect()),
        };
        parsed.check()?;
        Ok(parsed)
    }
}

impl Serialize for Transcripts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Canonical => serializer.serialize_str("canonical"),
            Self::All => serializer.serialize_str("all"),
            Self::List(items) => items.serialize(serializer),
        }
    }
}

impl JsonSchema for Transcripts {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Transcripts".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "Which transcripts to include: \"canonical\", \"all\", or a list of accessions.",
            "oneOf": [
                { "const": "canonical", "type": "string" },
                { "const": "all", "type": "string" },
                {
                    "type": "array",
                    "items": { "type": "string", "minLength": 1 },
                    "minItems": 1
                }
            ]
        })
    }
}

/// A single POST /annotate wire request.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AnnotationRequest")]
pub(crate) struct WireAnnotationRequest<'a> {
    /// Input as entered by the caller.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Transcript scope: canonical, all, or specific accessions.
    pub(crate) transcripts: &'a Transcripts,
    /// Reply paths to return, e.g. `summary`, `names`, `clinvar`, `names.protein.hgvs_p`. Without them the service decides: the summary, the names and ClinVar.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "Vec<String>")]
    pub(crate) fields: Option<&'a [String]>,
}

/// A single POST /annotate selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnotationRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
    pub(crate) transcripts: Transcripts,
    pub(crate) fields: Option<Vec<String>>,
}

impl AnnotationRequest {
    /// Create an annotation request using the client's default assembly, canonical transcripts, and fields.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
            transcripts: Transcripts::Canonical,
            fields: None,
        }
    }

    /// Override the reference assembly for this lookup.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Override which transcripts to include (`canonical`, `all`, or an accession list).
    pub fn transcripts(mut self, transcripts: Transcripts) -> Self {
        self.transcripts = transcripts;
        self
    }

    /// Override the requested reply field paths (for example `["names", "clinvar"]`). Without them
    /// the answer also has the [`summary`](AnnotationResult::summary), if the service has one.
    pub fn fields<I>(mut self, fields: I) -> Self
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        self.fields = Some(fields.into_iter().map(|f| f.as_ref().to_owned()).collect());
        self
    }

    fields_if_named!();
}

single_request_from!(AnnotationRequest);
delegate_schema!(AnnotationRequest => WireAnnotationRequest);

impl Serialize for AnnotationRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireAnnotationRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
            transcripts: &self.transcripts,
            fields: self.fields.as_deref(),
        }
        .serialize(serializer)
    }
}

/// A batch POST /annotate wire request.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "BatchRequest")]
pub(crate) struct WireBatchRequest<'a> {
    /// Input positions, including any duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly for all inputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Transcript scope: canonical, all, or specific accessions.
    pub(crate) transcripts: &'a Transcripts,
    /// Reply paths shared by all inputs.
    pub(crate) fields: &'a [String],
}

/// A batch annotation selection. Only the current chunk is serialized for each request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
    pub(crate) transcripts: Transcripts,
    pub(crate) fields: Option<Vec<String>>,
}

impl<I> BatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch annotation request using the client's default assembly, canonical transcripts, and fields.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
            transcripts: Transcripts::Canonical,
            fields: None,
        }
    }

    /// Override the reference assembly for every variant in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Override which transcripts to include for every variant in this batch.
    pub fn transcripts(mut self, transcripts: Transcripts) -> Self {
        self.transcripts = transcripts;
        self
    }

    /// Override the requested reply field paths for every variant in this batch.
    pub fn fields<F>(mut self, fields: F) -> Self
    where
        F: IntoIterator,
        F::Item: AsRef<str>,
    {
        self.fields = Some(fields.into_iter().map(|f| f.as_ref().to_owned()).collect());
        self
    }

    fields_if_named!();
}

batch_request_from!(BatchRequest);
delegate_schema!(batch BatchRequest => WireBatchRequest);

impl Serialize for BatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let default_fields = defaults::fields();
        WireBatchRequest {
            variants: &self.variants,
            assembly: self.assembly.as_deref(),
            transcripts: &self.transcripts,
            fields: self.fields.as_deref().unwrap_or(&default_fields),
        }
        .serialize(serializer)
    }
}

wire_enum! {
    /// What the service can report about a transcript's protein in an annotation reply.
    enum NamePrediction as "prediction" {
        /// A specific change or a synonymous prediction.
        Known => "known",
        /// The effect can't be predicted. The service reports a qualified `p.?`, or `p.(Met1?)` for a changed start codon.
        Unknown => "unknown",
        /// No protein description was supplied.
        Absent => "absent",
        /// Protein projection failed for this transcript; `error` explains why.
        Refused => "refused",
    }
}

/// Protein prediction for one transcript name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProteinPrediction {
    /// Whether the service supplied a known, unknown, absent or refused prediction. Always present inside `protein`.
    pub prediction: NamePrediction,
    /// Qualified protein description. Present only when requested and `prediction` is `known` or `unknown`; omitted for `absent` and `refused`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub hgvs_p: Option<String>,
    /// Per-transcript protein refusal when `prediction` is `refused` (required with `refused`, omitted otherwise). Returned with `names.protein` or any path under it.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Problem")]
    pub error: Option<Problem>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl ProteinPrediction {
    fn matches(&self, fields: &[String]) -> bool {
        if self.prediction == NamePrediction::Refused {
            return self.hgvs_p.is_none() && self.error.as_ref().is_some_and(valid_problem);
        }
        if self.error.is_some() {
            return false;
        }
        let want_hgvs_p = wants_path(fields, "names.protein.hgvs_p");
        let Some(hgvs) = self.hgvs_p.as_deref() else {
            return self.prediction == NamePrediction::Absent || !want_hgvs_p;
        };
        if !want_hgvs_p {
            return false;
        }
        let prediction = match self.prediction {
            NamePrediction::Absent | NamePrediction::Refused => return false,
            NamePrediction::Unknown => super::Prediction::Unknown,
            NamePrediction::Known => super::Prediction::Known,
        };
        super::protein::valid_protein(hgvs, prediction, None)
    }
}

/// Exon or intron position for one transcript name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NameLocation {
    /// Type of region (`exon` or `intron`), when requested.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Region")]
    pub region: Option<Region>,
    /// One-based region number, when requested.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "NonZeroU32")]
    pub number: Option<NonZeroU32>,
    /// Total regions of this type, when requested.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "NonZeroU32")]
    pub total: Option<NonZeroU32>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl NameLocation {
    pub(super) fn is_complete(&self) -> bool {
        matches!(
            (self.region, self.number, self.total),
            (Some(_), Some(number), Some(total)) if number <= total
        )
    }

    fn matches(&self, fields: &[String]) -> bool {
        let want_region = wants_path(fields, "names.location.region");
        let want_number = wants_path(fields, "names.location.number");
        let want_total = wants_path(fields, "names.location.total");
        self.region.is_some() == want_region
            && self.number.is_some() == want_number
            && self.total.is_some() == want_total
            && match (self.number, self.total) {
                (Some(number), Some(total)) => number <= total,
                _ => true,
            }
    }
}

/// One transcript placement with optional protein prediction and location. Always carries `transcript`, `gene`, `canonical`, and either `hgvs_c` or `error` (plus `chosen_version` when applicable); other fields appear only when requested. Unplaced and non-overlapping rows keep `catalog`, `strand`, `label` and `mane_ensembl` when requested and available.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct TranscriptName {
    /// Versioned transcript accession, e.g. `NM_004333.6`. Always present on a `names` row.
    pub transcript: String,
    /// Transcript catalog, e.g. `refseq`. Present only when requested.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub catalog: Option<String>,
    /// Gene symbol, e.g. `BRAF`. Always present on a `names` row.
    pub gene: String,
    /// Today's symbol when it differs from the transcript's gene.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub gene_today: Option<String>,
    /// Distance in bases when the service reports a nearby splice site.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub from_splice_site: Option<u64>,
    /// Transcript orientation on the reference. Present only when requested.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Strand")]
    pub strand: Option<Strand>,
    /// Whether this row is the canonical transcript for its gene. Always present on a `names` row.
    pub canonical: bool,
    /// Selection designation. Fixed values in priority order: `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical), `refseq_select` (NCBI's RefSeq Select, for a transcript that MANE doesn't name), `listed` (on the list that the operator of a private service supplied). Any other text is kept as-is. Present only when requested and assigned.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub label: Option<String>,
    /// Paired MANE Ensembl transcript accession when known, e.g. `ENST00000646891.2`. Present only when requested (`names` or `names.mane_ensembl`) and the transcript has a partner.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub mane_ensembl: Option<String>,
    /// NCBI's chosen transcript version when the service holds another version of the same accession (only with `canonical: true`, returned with any `names` path).
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub chosen_version: Option<String>,
    /// Transcript-level HGVS description (`c.` for coding and `n.` for noncoding transcripts). Always present unless placement failed (then `error` is set).
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub hgvs_c: Option<String>,
    /// Per-transcript refusal when placement failed (`hgvs_c` is absent). Always present when placement failed.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Problem")]
    pub error: Option<Problem>,
    /// What to know about the name, such as that the genome has other bases there than this transcript. Sent with any `names` path.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "NameNote")]
    pub note: Option<NameNote>,
    /// Protein prediction. Present only when requested and available.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "ProteinPrediction")]
    pub protein: Option<ProteinPrediction>,
    /// Consequence reported by the service, as in `POST /map/c-to-p`. Present only when requested (`names` or `names.consequence`) and sent by the service.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub consequence: Option<String>,
    /// Sequence Ontology identifiers in service order, as in `POST /map/c-to-p`. An empty list means the consequence has no matching term. Present only when requested (`names` or `names.so_terms`) and sent by the service.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub so_terms: Option<Vec<String>>,
    /// Exon or intron position. Present only when requested and assigned.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "NameLocation")]
    pub location: Option<NameLocation>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl TranscriptName {
    /// The symbol on this transcript and the current one, when the service supplies it.
    pub(super) fn gene_names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.gene.as_str()).chain(self.gene_today.as_deref())
    }

    pub(super) fn has_gene(&self, gene: &str) -> bool {
        self.gene_names()
            .any(|name| name.eq_ignore_ascii_case(gene))
    }

    fn keep_only(&mut self, fields: &[String]) {
        let unless = |path: &str| !wants_path(fields, path);
        if unless("names.from_splice_site")
            && unless("names.consequence")
            && unless("names.protein")
        {
            self.from_splice_site = None;
        }
        if unless("names.catalog") {
            self.catalog = None;
        }
        if unless("names.strand") {
            self.strand = None;
        }
        if unless("names.label") {
            self.label = None;
        }
        if unless("names.mane_ensembl") {
            self.mane_ensembl = None;
        }
        if unless("names.consequence") {
            self.consequence = None;
        }
        if unless("names.so_terms") {
            self.so_terms = None;
        }
        if unless("names.location") {
            self.location = None;
        }
        if let Some(location) = &mut self.location {
            location.region = location.region.filter(|_| !unless("names.location.region"));
            location.number = location.number.filter(|_| !unless("names.location.number"));
            location.total = location.total.filter(|_| !unless("names.location.total"));
        }
        if !wants_path(fields, "names.protein") {
            self.protein = None;
        } else if !wants_path(fields, "names.protein.hgvs_p")
            && let Some(protein) = &mut self.protein
        {
            protein.hgvs_p = None;
        }
    }

    pub(super) fn matches(&self, fields: &[String]) -> bool {
        let want_catalog = wants_path(fields, "names.catalog");
        let want_strand = wants_path(fields, "names.strand");
        if !versioned(&self.transcript)
            || self.gene.trim().is_empty()
            || !valid_chosen_version(
                &self.transcript,
                self.canonical,
                self.chosen_version.as_deref(),
            )
            || self.catalog.as_deref().is_some_and(|c| c.trim().is_empty())
            || self.catalog.is_some() != want_catalog
            || self.strand.is_some() != want_strand
            || self.label.as_deref().is_some_and(|l| l.trim().is_empty())
            || (self.label.is_some() && !wants_path(fields, "names.label"))
            || self.mane_ensembl.as_deref().is_some_and(|e| !versioned(e))
            || (self.mane_ensembl.is_some() && !wants_path(fields, "names.mane_ensembl"))
            || self
                .consequence
                .as_deref()
                .is_some_and(|c| c.trim().is_empty())
            || (self.consequence.is_some() && !wants_path(fields, "names.consequence"))
            || self
                .so_terms
                .iter()
                .flatten()
                .any(|term| term.trim().is_empty())
            || (self.so_terms.is_some() && !wants_path(fields, "names.so_terms"))
        {
            return false;
        }
        match (&self.hgvs_c, &self.error) {
            (Some(hgvs), None) => {
                if !valid_transcript_hgvs(&self.transcript, hgvs) {
                    return false;
                }
            }
            (None, Some(error)) => {
                if !valid_problem(error)
                    || self.protein.is_some()
                    || self.consequence.is_some()
                    || self.so_terms.is_some()
                    || self.location.is_some()
                {
                    return false;
                }
            }
            _ => return false,
        }
        if let Some(protein) = &self.protein
            && (!wants_path(fields, "names.protein") || !protein.matches(fields))
        {
            return false;
        }
        if let Some(location) = &self.location
            && (!wants_path(fields, "names.location") || !location.matches(fields))
        {
            return false;
        }
        true
    }
}

/// One ClinVar classification entry. Always carries `kind` and `text`; `review_status` appears only when requested and present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClinVarClassification {
    /// Classification kind, e.g. `germline`, `somatic_clinical_impact` or `oncogenicity`.
    #[serde(deserialize_with = "super::tumor::kind")]
    pub kind: String,
    /// Classification text as sent by the service, or `null` when missing. Always present inside a classification.
    #[serde(deserialize_with = "classification_text")]
    #[schemars(with = "Nullable<String>")]
    pub text: Option<String>,
    /// Review status as sent by the service. Present only when requested and available.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub review_status: Option<String>,
    /// What the tier of one submission is about in ClinVar's word, such as `therapeutic`. Only a
    /// submission has it.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub assertion_type: Option<String>,
    /// What that submission says there in ClinVar's words, such as `resistance`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1))]
    pub clinical_significance: Option<String>,
    /// What the submissions behind a tumor tier are about. Only a `somatic_clinical_impact` summary has it, and
    /// only from a service that says so. See [`ClinVarClassification::about`].
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ClinVarStatement>")]
    pub statements: Option<Vec<ClinVarStatement>>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One condition that ClinVar lists for a variant, with the kinds of classification it has there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClinVarCondition {
    /// ClinVar RCV accession.
    #[schemars(length(min = 1))]
    pub accession: String,
    /// Classification kinds that the variant has for this condition, e.g. `germline`.
    #[serde(deserialize_with = "super::tumor::kinds")]
    pub kinds: Vec<String>,
    /// Condition names as ClinVar writes them.
    pub names: Vec<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl ClinVarCondition {
    fn is_valid(&self) -> bool {
        !self.accession.trim().is_empty()
            && self.kinds.iter().all(|kind| !kind.trim().is_empty())
            && self.names.iter().all(|name| !name.trim().is_empty())
    }
}

/// What one submitter told ClinVar about a variant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClinVarSubmission {
    /// Submitter name, or `null` when ClinVar gives none. Always present inside a submission.
    #[serde(deserialize_with = "nullable_string")]
    #[schemars(with = "Nullable<String>")]
    pub submitter: Option<String>,
    /// The submitter's own classifications.
    #[serde(deserialize_with = "objects")]
    pub classifications: Vec<ClinVarClassification>,
    /// Origins of the alleles that the submitter saw, e.g. `somatic`.
    pub origins: Vec<String>,
    /// Conditions of the submission, by the names that ClinVar matched to them. `null` when the
    /// service can't tell them from what the submitter saw in its patients.
    #[serde(deserialize_with = "nullable_strings")]
    #[schemars(with = "Nullable<Vec<String>>")]
    pub conditions: Option<Vec<String>>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl ClinVarSubmission {
    fn is_valid(&self) -> bool {
        self.submitter
            .as_deref()
            .is_none_or(|name| !name.trim().is_empty())
            && self.classifications.iter().all(|item| item.is_valid(true))
            && self
                .origins
                .iter()
                .chain(self.conditions.iter().flatten())
                .all(|text| !text.trim().is_empty())
    }
}

/// One ClinVar record in ascending VariationID order. Always carries `variant_id`; each list appears only when requested.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClinVarRecord {
    /// Findings from tumors filed under inherited disease.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "SomaticOnly")]
    pub somatic_only: Option<SomaticOnly>,
    /// Positive ClinVar VariationID. Always present on a ClinVar record.
    pub variant_id: NonZeroU64,
    /// Classifications in service order. Present only when requested.
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ClinVarClassification>")]
    pub classifications: Option<Vec<ClinVarClassification>>,
    /// Conditions in service order. Present only when `clinvar.records.conditions` is requested by name.
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ClinVarCondition>")]
    pub conditions: Option<Vec<ClinVarCondition>>,
    /// Submissions in service order. Present only when `clinvar.records.submissions` is requested by name.
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ClinVarSubmission>")]
    pub submissions: Option<Vec<ClinVarSubmission>>,
    /// How many submissions ClinVar has for the variant. Only a search gives it.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u32")]
    pub submission_count: Option<u32>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl ClinVarClassification {
    fn is_valid(&self, want_review: bool) -> bool {
        !self.kind.trim().is_empty()
            && self
                .review_status
                .as_deref()
                .is_none_or(|text| want_review && !text.trim().is_empty())
            && [&self.assertion_type, &self.clinical_significance]
                .into_iter()
                .flatten()
                .all(|text| !text.trim().is_empty())
            && self
                .statements
                .iter()
                .flatten()
                .all(ClinVarStatement::is_valid)
    }
}

/// Whether a list came exactly when it was asked for, with only valid entries.
fn list_matches<T>(list: Option<&[T]>, wanted: bool, valid: impl Fn(&T) -> bool) -> bool {
    list.map_or(!wanted, |list| wanted && list.iter().all(valid))
}

/// A requested ClinVar result. An omitted source is represented separately.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ClinVar {
    /// One or more exact matches in ascending VariationID order.
    Records {
        /// Distinct records in ascending VariationID order.
        #[schemars(length(min = 1))]
        records: Vec<ClinVarRecord>,
        /// A haplotype or a genotype with others, in which ClinVar has the variant too.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(with = "OnlyTogether", default)]
        only_together: Option<Box<OnlyTogether>>,
        /// A named haplotype of this change alone, as which ClinVar has the variant too.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(with = "AsHaplotype", default)]
        as_haplotype: Option<Box<AsHaplotype>>,
        /// Other records that ClinVar lists under a name of the variant.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        #[schemars(length(min = 1), default)]
        listed_by_name: Vec<ListedByName>,
        /// Fields that this version doesn't know.
        #[serde(flatten)]
        more: Map<String, Value>,
    },
    /// A successful search with no record that classifies the variant.
    Empty {
        /// Explicit empty result.
        status: NoMatch,
        /// ClinVar has the variant only in a haplotype or a genotype with others.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(with = "OnlyTogether", default)]
        only_together: Option<Box<OnlyTogether>>,
        /// ClinVar has the variant only as a named haplotype of this change alone.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(with = "AsHaplotype", default)]
        as_haplotype: Option<Box<AsHaplotype>>,
        /// Why the record at this genomic place may describe another change.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(with = "AtPlace", default)]
        at_place: Option<Box<AtPlace>>,
        /// Records that ClinVar lists under a name of the variant.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        #[schemars(length(min = 1), default)]
        listed_by_name: Vec<ListedByName>,
        /// Fields that this version doesn't know.
        #[serde(flatten)]
        more: Map<String, Value>,
    },
}

// Only one of the two shapes has records, and only the other has a status.
impl<'de> Deserialize<'de> for ClinVar {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Fields {
            #[serde(default, deserialize_with = "optional_objects")]
            records: Option<Vec<ClinVarRecord>>,
            #[serde(default, deserialize_with = "optional")]
            status: Option<NoMatch>,
            #[serde(default, deserialize_with = "optional_object")]
            only_together: Option<Box<OnlyTogether>>,
            #[serde(default, deserialize_with = "optional_object")]
            as_haplotype: Option<Box<AsHaplotype>>,
            #[serde(default, deserialize_with = "objects")]
            listed_by_name: Vec<ListedByName>,
            #[serde(flatten)]
            more: Map<String, Value>,
        }
        match object(decoder)? {
            Fields {
                records: Some(records),
                status: None,
                only_together,
                as_haplotype,
                listed_by_name,
                more,
            } => Ok(Self::Records {
                records,
                only_together,
                as_haplotype,
                listed_by_name,
                more,
            }),
            Fields {
                records: None,
                status: Some(status),
                only_together,
                as_haplotype,
                listed_by_name,
                mut more,
            } => {
                let at_place = more
                    .remove("at_place")
                    .map(object)
                    .transpose()
                    .map_err(de::Error::custom)?;
                Ok(Self::Empty {
                    status,
                    only_together,
                    as_haplotype,
                    listed_by_name,
                    at_place,
                    more,
                })
            }
            _ => Err(de::Error::custom("expected either records or a status")),
        }
    }
}

impl ClinVar {
    fn matches(&self, fields: &[String]) -> bool {
        let want_classifications = wants_path(fields, "clinvar.records.classifications");
        let want_review = wants_path(fields, "clinvar.records.classifications.review_status");
        let named = |path: &str| fields.iter().any(|field| field == path);
        let (together, haplotype, listed, _) = self.beside();
        if !listed.iter().all(ListedByName::is_valid)
            || !together.as_ref().is_none_or(|found| found.is_valid())
            || !haplotype
                .as_ref()
                .is_none_or(|found| is_safe(found.variant_id))
        {
            return false;
        }
        match self {
            Self::Records { records, .. } => {
                !records.is_empty()
                    && records.is_sorted_by(|a, b| a.variant_id < b.variant_id)
                    && records.iter().all(|rec| {
                        rec.variant_id.get() <= MAX_SAFE_INT
                            && list_matches(
                                rec.classifications.as_deref(),
                                want_classifications,
                                |item| item.is_valid(want_review),
                            )
                            && list_matches(
                                rec.conditions.as_deref(),
                                named(CONDITIONS),
                                ClinVarCondition::is_valid,
                            )
                            && list_matches(
                                rec.submissions.as_deref(),
                                named(SUBMISSIONS),
                                ClinVarSubmission::is_valid,
                            )
                    })
            }
            Self::Empty { .. } => true,
        }
    }
}

/// Successful response to a single POST /annotate call.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Annotation {
    /// Successful lookup marker.
    pub status: Success,
    /// Record fields, including assembly, optional canonical_set and releases.
    #[serde(flatten)]
    pub result: AnnotationResult,
}

impl Annotation {
    /// Return the single canonical transcript row, or `None` when there is none or more than one.
    pub fn canonical(&self) -> Option<&TranscriptName> {
        self.result.canonical()
    }
}

flat_result_and_batch! {
    /// One annotated variant record with its assembly, optional canonical set and releases.
    result AnnotationResult,
    /// One outcome inside a batch POST /annotate response.
    item AnnotationBatchItem,
    /// Wire response to a single accepted batch POST /annotate chunk.
    batch AnnotationBatchResponse,
    envelope {
        /// Reference assembly. Always present.
        assembly: String,
        /// Canonical transcript set used by the service. Returned with any `names` path when the assembly has one; omitted when `clinvar` alone is requested.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String", length(min = 1))]
        canonical_set: Option<String>,
        /// Data releases keyed by part (`names`, `clinvar`, `gnomad`). Always present.
        #[serde(deserialize_with = "known_releases")]
        releases: BTreeMap<String, String>,
        /// What the service doesn't have, so nobody looked for it. Comes with a `summary`.
        #[serde(
            default,
            deserialize_with = "optional_objects",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Vec<NotHeld>")]
        not_held: Option<Vec<NotHeld>>,
    },
    row {
        /// Variant as submitted. Always present.
        input: String,
        /// Normalized genomic HGVS description (`g.` for nuclear chromosomes and `m.` for the mitochondrial genome). Always present on an `ok` row.
        hgvs_g: String,
        /// Path to the variant on the service, when supplied.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        address: Option<String>,
        /// What the variant's page says at a glance, one line for each kind of evidence. A single variant has it unless the request names its `fields` or all transcripts. A list has it when `summary` is requested. Missing from an older service.
        #[serde(
            default,
            deserialize_with = "optional_objects",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Vec<SummaryLine>")]
        summary: Option<Vec<SummaryLine>>,
        /// The sources that were searched without finding anything. Comes with a `summary`. One that couldn't tell has a line there instead.
        #[serde(
            default,
            deserialize_with = "optional_objects",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Vec<SummaryLine>")]
        nothing_found: Option<Vec<SummaryLine>>,
        /// Transcript placements. Present when any `names` path is requested.
        #[serde(
            default,
            deserialize_with = "optional_objects",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Vec<TranscriptName>")]
        names: Option<Vec<TranscriptName>>,
        /// Total overlapping transcripts available. Returned with any `names` path; omitted when `clinvar` alone is requested.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "u64")]
        names_available: Option<u64>,
        /// Overlapping genes with no canonical transcript, when any. Returned only when a `names` path is requested.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Vec<String>")]
        genes_without_canonical: Option<Vec<String>>,
        /// ClinVar records or explicit no-match. Present when any `clinvar` path is requested.
        #[serde(
            default,
            deserialize_with = "optional_object",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "ClinVar")]
        clinvar: Option<ClinVar>,
        /// How common the variant is in gnomAD's exomes. Present when any `gnomad` path is requested.
        #[serde(
            default,
            deserialize_with = "optional_object",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Gnomad")]
        gnomad: Option<Box<Gnomad>>,
        /// Another place that the variant can mean, when it's a position without its genome build that fits the other build too. Left out when the request names the build.
        #[serde(
            default,
            deserialize_with = "optional_object",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "SameNumber")]
        same_number_on_other_build: Option<Box<SameNumber>>,
        /// How the service read the protein beside a DNA name, when it needs an explanation.
        #[serde(default, deserialize_with = "super::annotate::optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "super::ReadAs")]
        read_as: Option<Box<super::ReadAs>>,
    }
}

fn check_requested_transcripts(transcripts: &Transcripts, rows: &[TranscriptName]) -> bool {
    let Transcripts::List(asked) = transcripts else {
        return true;
    };
    let mut expected: Vec<&str> = Vec::with_capacity(asked.len());
    for acc in asked {
        if !expected.contains(&acc.as_str()) {
            expected.push(acc.as_str());
        }
    }
    rows.len() == expected.len()
        && rows
            .iter()
            .zip(expected.iter())
            .all(|(row, &acc)| row.transcript == acc)
}

native_only! {
    impl AnnotationResult {
        pub(crate) fn note_absent(&mut self, fields: &[String]) {
            for source in other_sources(fields) {
                self.more.entry(source).or_insert_with(|| {
                    Value::from("The service sent nothing from this source.")
                });
            }
        }
    }
}

/// Even when the source has no value for this change, its release must come back.
fn other_sources(fields: &[String]) -> impl Iterator<Item = &str> {
    fields.iter().filter_map(|field| {
        let source = field.split('.').next()?;
        (!VALID_FIELDS.contains(&source)).then_some(source)
    })
}

pub(super) fn check_row(
    row: &AnnotationResult,
    transcripts: &Transcripts,
    fields: &[String],
) -> bool {
    if !valid_genomic_hgvs(&row.hgvs_g, None) {
        return false;
    }
    let want_names = wants_path(fields, "names");
    let want_clinvar = wants_path(fields, "clinvar");
    if row.names.is_some() != want_names
        || row.names_available.is_some() != want_names
        || row.clinvar.is_some() != want_clinvar
        || row.gnomad.is_some() != wants_path(fields, "gnomad")
    {
        return false;
    }
    let lines = || [&row.summary, &row.nothing_found].into_iter().flatten();
    if wants_path(fields, SUMMARY) {
        if row.summary.is_none()
            || !lines().flatten().all(SummaryLine::is_valid)
            || !row.not_held.iter().flatten().all(NotHeld::is_valid)
        {
            return false;
        }
    } else if lines().next().is_some() || row.not_held.is_some() {
        return false;
    }
    if !want_names && row.genes_without_canonical.is_some() {
        return false;
    }
    if let (Some(rows), Some(avail)) = (row.names.as_deref(), row.names_available) {
        if avail > MAX_SAFE_INT || !check_requested_transcripts(transcripts, rows) {
            return false;
        }
        let mut canonical_genes = BTreeSet::new();
        for name_row in rows {
            if !name_row.matches(fields) {
                return false;
            }
            if name_row.canonical && !canonical_genes.insert(name_row.gene.as_str()) {
                return false;
            }
        }
        if let Some(missing_genes) = row.genes_without_canonical.as_deref() {
            let mut seen = BTreeSet::new();
            for gene in missing_genes {
                if gene.trim().is_empty()
                    || !seen.insert(gene.as_str())
                    || canonical_genes.contains(gene.as_str())
                {
                    return false;
                }
            }
        }
    }
    row.clinvar.as_ref().is_none_or(|hit| hit.matches(fields))
        && row.gnomad.as_ref().is_none_or(|hit| hit.matches(fields))
}

pub(super) fn check_envelope_meta(
    assembly: &str,
    expected_assembly: &str,
    canonical_set: Option<&str>,
    releases: &BTreeMap<String, String>,
    fields: &[String],
    has_ok: bool,
) -> bool {
    let want_names = wants_path(fields, "names");
    // A summary reads every source that the build has.
    let may_come = |part: &str| wants_path(fields, part) || wants_path(fields, SUMMARY);
    assembly == expected_assembly
        && canonical_set.is_none_or(|s| want_names && !s.trim().is_empty())
        && releases
            .iter()
            .all(|(part, release)| !is_part(part) || may_come(part) && !release.trim().is_empty())
        && (!has_ok
            || PARTS
                .into_iter()
                .filter(|part| wants_path(fields, part))
                .chain(other_sources(fields))
                .all(|part| {
                    releases
                        .get(part)
                        .is_some_and(|date| !date.trim().is_empty())
                }))
}

impl AnnotationResult {
    native_only! {
        /// Without a field selection, validate each part the service chose as a full part.
        pub(crate) fn returned_fields(&self) -> Vec<String> {
            let mut fields = Vec::new();
            for (field, present) in [
                ("names", self.names.is_some()),
                ("clinvar", self.clinvar.is_some()),
                ("gnomad", self.gnomad.is_some()),
                (SUMMARY, self.summary.is_some()),
            ] {
                if present {
                    fields.push(field.to_owned());
                }
            }
            if let Some(ClinVar::Records { records, .. }) = &self.clinvar {
                if records.iter().any(|record| record.conditions.is_some()) {
                    fields.push(CONDITIONS.to_owned());
                }
                if records.iter().any(|record| record.submissions.is_some()) {
                    fields.push(SUBMISSIONS.to_owned());
                }
            }
            fields
        }
    }

    /// Drop what a request for `fields` alone would not have returned.
    pub fn keep_only(&mut self, fields: &[String]) {
        let wants = |path: &str| wants_path(fields, path);
        if !wants(SUMMARY) {
            self.releases
                .retain(|part, _| !is_part(part) || wants(part));
            self.summary = None;
            self.nothing_found = None;
            self.not_held = None;
        }
        if !wants("clinvar") {
            self.clinvar = None;
        }
        if !wants("gnomad") {
            self.gnomad = None;
        }
        if let Some(gnomad) = &mut self.gnomad {
            gnomad.keep_only(fields);
        }
        if !wants("names") {
            self.canonical_set = None;
            self.names = None;
            self.names_available = None;
            self.genes_without_canonical = None;
        }
        for name in self.names.iter_mut().flatten() {
            name.keep_only(fields);
        }
        if let Some(ClinVar::Records { records, .. }) = &mut self.clinvar {
            for record in records {
                if !wants("clinvar.records.classifications") {
                    record.classifications = None;
                    if !wants("clinvar.records.somatic_only") {
                        record.somatic_only = None;
                    }
                }
                for entry in record.classifications.iter_mut().flatten() {
                    entry.review_status = entry
                        .review_status
                        .take()
                        .filter(|_| wants("clinvar.records.classifications.review_status"));
                    // It comes with the whole classification, and has no name to ask by.
                    entry.statements = entry
                        .statements
                        .take()
                        .filter(|_| wants("clinvar.records.classifications.statements"));
                }
            }
        }
    }

    /// Drop the transcripts that a request for the canonical ones would not have returned. It
    /// returns every transcript of a gene that has no canonical one.
    pub fn keep_canonical(&mut self) {
        let without = self.genes_without_canonical.as_deref().unwrap_or_default();
        if let Some(names) = &mut self.names {
            names.retain(|row| row.canonical || without.contains(&row.gene));
        }
    }

    /// Return the index of the single canonical transcript row, or `None` when there is none or more than one.
    pub fn canonical_index(&self) -> Option<usize> {
        let names = self.names.as_deref()?;
        let mut iter = names
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| row.canonical.then_some(idx));
        let first = iter.next()?;
        if iter.next().is_some() {
            return None;
        }
        Some(first)
    }

    /// Return the single canonical transcript row, or `None` when there is none or more than one.
    pub fn canonical(&self) -> Option<&TranscriptName> {
        let idx = self.canonical_index()?;
        self.names.as_deref()?.get(idx)
    }

    /// Check that the reply matches the requested input, assembly, transcripts, fields and invariants.
    pub fn matches(
        &self,
        input: &str,
        assembly: &str,
        transcripts: &Transcripts,
        fields: &[String],
    ) -> bool {
        self.input == input
            && check_row(self, transcripts, fields)
            && check_envelope_meta(
                &self.assembly,
                assembly,
                self.canonical_set.as_deref(),
                &self.releases,
                fields,
                true,
            )
    }
}

impl AnnotationBatchResponse {
    /// Check the shared reply and replace each damaged row with a problem for its input.
    pub fn matches(
        &mut self,
        inputs: &[String],
        assembly: &str,
        transcripts: &Transcripts,
        fields: &[String],
    ) -> bool {
        let mut has_ok = false;
        self.check_rows(inputs, |row| {
            has_ok = true;
            check_row(row, transcripts, fields)
        }) && check_envelope_meta(
            &self.assembly,
            assembly,
            self.canonical_set.as_deref(),
            &self.releases,
            fields,
            has_ok,
        )
    }
}
