//! What a protein change or a name from a paper can mean.

use super::{
    AnnotationResult, ClinVar, Problem, SameNumber, Success, TranscriptName, Transcripts,
    annotate::{
        check_envelope_meta, check_row, optional_object, optional_objects, valid_transcript_hgvs,
    },
    defaults,
    info::known_releases,
    object, objects, optional,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// One name submitted to POST /search.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SearchRequest")]
pub(crate) struct WireSearchRequest<'a> {
    /// Gene and protein change, or a variant as a paper writes it.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
}

/// An ordered chunk of names sharing one assembly.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SearchBatchRequest")]
pub(crate) struct WireSearchBatchRequest<'a> {
    /// Names including duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
}

/// One name to search for, such as `BRAF V600E`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
}

impl SearchRequest {
    /// Create a search using the client's default assembly.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
        }
    }

    /// Override the reference assembly for this search.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();
}

single_request_from!(SearchRequest);
delegate_schema!(SearchRequest => WireSearchRequest);

impl Serialize for SearchRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireSearchRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
        }
        .serialize(serializer)
    }
}

/// An ordered list of names sharing one assembly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
}

impl<I> SearchBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch search using the client's default assembly.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
        }
    }

    /// Override the reference assembly for every name in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();
}

batch_request_from!(SearchBatchRequest);
delegate_schema!(batch SearchBatchRequest => WireSearchBatchRequest);

/// The names as they are sent.
pub(super) fn trimmed(typed: &[String]) -> Vec<String> {
    typed.iter().map(|name| name.trim().to_owned()).collect()
}

impl Serialize for SearchBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let variants = trimmed(&self.variants);
        WireSearchBatchRequest {
            variants: &variants,
            assembly: self.assembly.as_deref(),
        }
        .serialize(serializer)
    }
}

/// The change the service singles out and its reason.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct StandsOut {
    /// Path of the change in the list, including any transcript query.
    pub address: String,
    /// Why this change stands out, in the service's words.
    pub because: String,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One change among several that ClinVar or dbSNP lists under a number.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct NumberedVariant {
    /// ClinVar record that has the number for this change. Missing when only dbSNP lists it.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "std::num::NonZeroU64")]
    pub variant_id: Option<std::num::NonZeroU64>,
    /// Gene symbol.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub gene: Option<String>,
    /// Genomic name on this build.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_g: Option<String>,
    /// Path to the change on this build.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub address: Option<String>,
    /// Path to its second place on Y.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub address_on_y: Option<String>,
    /// Genomic name on Y.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_g_on_y: Option<String>,
    /// Name on the default transcript.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_c: Option<String>,
    /// Protein name.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_p: Option<String>,
    /// Name supplied by ClinVar.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub clinvar_name: Option<String>,
    /// Other build when this one has no place for the change.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub only_on: Option<String>,
    /// ClinVar records of this change.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "ClinVar")]
    pub clinvar: Option<ClinVar>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One DNA change that gives the protein change.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct DnaChange {
    /// Distance in bases when the service reports a nearby splice site.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub from_splice_site: Option<u64>,
    /// How many bases differ from the transcript.
    pub bases_changed: u32,
    /// Versioned transcript accession, e.g. `NM_004333.6`.
    pub transcript: String,
    /// Whether that is the gene's default transcript.
    pub canonical: bool,
    /// The change on the transcript.
    pub hgvs_c: String,
    /// The change of the protein.
    pub hgvs_p: String,
    /// The change on the genome. Missing when it has no single place there.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_g: Option<String>,
    /// Path to the variant on the service, when supplied.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub address: Option<String>,
    /// Path to the same change on Y when it lies on both X and Y.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub address_on_y: Option<String>,
    /// The same change on Y, for a gene that is on both X and Y.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_g_on_y: Option<String>,
    /// How many of the new bases this genome already has. ClinVar isn't looked up then.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u32")]
    pub bases_in_reference: Option<u32>,
    /// ClinVar records or an explicit no-match.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "ClinVar")]
    pub clinvar: Option<ClinVar>,
    /// Why the change has no place on the genome.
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

/// What the default transcript has where the name fits only on another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CanonicalHas {
    /// The gene's default transcript.
    pub transcript: String,
    /// Its amino acid at that number. Missing when its protein is shorter.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub amino_acid: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// The same name in an older count, which left out the first amino acids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OlderCount {
    /// How many amino acids that count left out.
    pub left_out: u32,
    /// The name in today's count, ready to search for.
    pub variant: String,
    /// ClinVar's records of that change. Missing when it has none.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "ClinVar")]
    pub clinvar: Option<ClinVar>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Another variant that ClinVar lists under the name that was sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AlsoListed {
    /// The name, as ClinVar lists it.
    pub name: String,
    /// The exact name of today, ready to send.
    pub variant: String,
    /// Its protein change today, as ClinVar writes it.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub protein: Option<String>,
    /// Its ClinVar records.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "ClinVar")]
    pub clinvar: Option<ClinVar>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One of several meanings of a name, as for the `X` in `KRAS G12X`, or the only one of a name in
/// another count: `SOD1 D90A` is D91A today.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Reading {
    /// What the name means here: `stop` or `any_change` for an `X`, `another_count` for a number that
    /// isn't today's, or a word that is newer.
    pub means: String,
    /// The name with only this meaning, ready to search for.
    pub variant: String,
    /// How many amino acids the count of the name leaves out, for `another_count`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u32")]
    pub left_out: Option<u32>,
    /// The name as ClinVar lists it for this change, for `another_count`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub clinvar_lists: Option<String>,
    /// Gene symbol.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub gene: Option<String>,
    /// Whether the name fits on the gene's default transcript.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub fits_canonical: Option<bool>,
    /// What the default transcript has there, when the name doesn't fit on it.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "CanonicalHas")]
    pub canonical_has: Option<CanonicalHas>,
    /// What a paper with an older count may mean.
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<OlderCount>")]
    pub older_count: Option<Vec<OlderCount>>,
    /// Other variants that ClinVar lists under this name.
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<AlsoListed>")]
    pub also_listed: Option<Vec<AlsoListed>>,
    /// The DNA changes of this meaning.
    #[serde(default, deserialize_with = "objects")]
    pub changes: Vec<DnaChange>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Where else the DNA change of a name fits, on other transcripts of its gene.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OtherPlaces {
    /// How many other places ClinVar lists. If the name has a protein change, it agrees there too. Zero
    /// means that the service compared and found none.
    pub count: u32,
    /// The first of them, the one with the most severe classification.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "OtherPlace")]
    pub first: Option<OtherPlace>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// The same DNA change on another transcript, at another place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OtherPlace {
    /// The name on the other transcript.
    pub name: String,
    /// Its place on the genome.
    pub hgvs_g: String,
    /// Where the service has its page.
    pub address: String,
    /// ClinVar's classification, if it has one.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub classification: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// How a name from a paper was read, and what in it agrees or wasn't compared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReadAs {
    /// The exact name that was looked up.
    pub name: String,
    /// The reference assembly it was looked up on.
    pub assembly: String,
    /// Where the assembly comes from: `text` when the name states it, or `request`.
    pub assembly_from: String,
    /// Whether the name states no transcript, so that the gene's default one was taken.
    pub chose_default_transcript: bool,
    /// Where else the change fits. It's missing if the name states a transcript, or if the service
    /// didn't compare.
    #[serde(
        default,
        deserialize_with = "optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "OtherPlaces")]
    pub other_places: Option<OtherPlaces>,
    /// The protein change in the text agrees. A text whose protein change disagrees is refused.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub protein_agrees: Option<bool>,
    /// A transcript on which the protein change agrees, when the gene's default one has another
    /// there. Others can give it too.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub protein_agrees_on: Option<String>,
    /// Whether ClinVar gives the rs number in the text.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub rsid_agrees: Option<bool>,
    /// Another assembly on which the same position and bases fit.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub also_fits: Option<String>,
    /// Parts of the text that nobody compared with the variant.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub not_compared: Option<Vec<String>>,
    /// The text as ClinVar lists it, if it's an older name of this variant.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub old_name: Option<String>,
    /// What an older name would mean by today's numbers: another variant than this one.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub by_todays_numbers: Option<String>,
    /// Other variants that ClinVar lists under the text.
    #[serde(
        default,
        deserialize_with = "optional_objects",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<AlsoListed>")]
    pub also_listed: Option<Vec<AlsoListed>>,
    /// What the service says about this reading, in sentences for people.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub said: Option<Vec<String>>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Which kind of answer a search gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKind {
    /// The DNA changes that give a protein change, in `changes`.
    Changes,
    /// Several meanings with their own DNA changes, in `readings`.
    Readings,
    /// One variant, with `read_as` beside it.
    Variant,
    /// Several changes under one number, in `variants`.
    Number,
    /// A kind that is newer than this client. Its fields are in `more`.
    Unknown,
}

impl std::fmt::Display for SearchKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Changes => "changes",
            Self::Readings => "readings",
            Self::Variant => "variant",
            Self::Number => "number",
            Self::Unknown => "unknown",
        })
    }
}

/// A successful search.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SearchResponse {
    /// Completion marker.
    pub status: Success,
    /// What the name can mean.
    #[serde(flatten, deserialize_with = "read_result")]
    pub result: SearchResult,
}

flat_result_and_batch! {
    /// What a name can mean: DNA changes in `changes`, several `readings`, or one variant with `read_as`.
    result SearchResult,
    /// One outcome inside a batch POST /search response.
    item SearchBatchItem read by read_row,
    /// Wire response to a single accepted batch POST /search chunk.
    batch SearchBatchResponse,
    envelope {
        /// Reference assembly.
        assembly: String,
        /// Canonical transcript set of the service, when the assembly has one.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String")]
        canonical_set: Option<String>,
        /// Data releases keyed by part (`names`, `clinvar`).
        #[serde(deserialize_with = "known_releases")]
        releases: BTreeMap<String, String>,
    },
    row {
        /// Name as you typed it, with the spaces around it.
        input: String,
        /// Number shared by several changes.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        number: Option<Box<str>>,
        /// Each change that ClinVar or dbSNP lists under this number, in service order.
        #[serde(default, deserialize_with = "numbered_variants", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<NumberedVariant>", length(min = 2))]
        variants: Option<Box<[NumberedVariant]>>,
        /// ClinVar records of combinations that also have the number.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<u64>")]
        combinations: Option<Box<[u64]>>,
        /// The change the service singles out among `changes` or `readings`, if any.
        #[serde(default, deserialize_with = "optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "StandsOut")]
        answer: Option<Box<StandsOut>>,
        /// Gene symbol of `changes`.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        gene: Option<String>,
        /// Today's symbol when it differs from the transcript's gene.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        gene_today: Option<String>,
        /// Whether the name fits on the gene's default transcript. Missing for a gene without one.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "bool")]
        fits_canonical: Option<bool>,
        /// What the default transcript has there, when the name doesn't fit on it.
        #[serde(default, deserialize_with = "optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "CanonicalHas")]
        canonical_has: Option<Box<CanonicalHas>>,
        /// What a paper with an older count may mean.
        #[serde(default, deserialize_with = "optional_objects", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<OlderCount>")]
        older_count: Option<Vec<OlderCount>>,
        /// Other variants that ClinVar lists under this name.
        #[serde(default, deserialize_with = "optional_objects", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<AlsoListed>")]
        also_listed: Option<Vec<AlsoListed>>,
        /// The DNA changes that give the protein change.
        #[serde(default, deserialize_with = "optional_objects", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<DnaChange>")]
        changes: Option<Vec<DnaChange>>,
        /// Several meanings of the name, each with its own DNA changes.
        #[serde(default, deserialize_with = "optional_objects", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<Reading>")]
        readings: Option<Vec<Reading>>,
        /// How the name of one variant was read.
        #[serde(default, deserialize_with = "optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "ReadAs")]
        read_as: Option<Box<ReadAs>>,
        /// That variant on the genome.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        hgvs_g: Option<String>,
        /// Path to the variant on the service, when supplied.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        address: Option<String>,
        /// Its canonical transcript placements.
        #[serde(default, deserialize_with = "optional_objects", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<TranscriptName>")]
        names: Option<Vec<TranscriptName>>,
        /// Total overlapping transcripts available.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "u64")]
        names_available: Option<u64>,
        /// Overlapping genes with no canonical transcript, when any.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<String>")]
        genes_without_canonical: Option<Vec<String>>,
        /// ClinVar records of that variant, or an explicit no-match.
        #[serde(default, deserialize_with = "optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "ClinVar")]
        clinvar: Option<Box<ClinVar>>,
        /// Another place that the name can mean, when it's a position without its genome build that fits the other build too. Left out when the request names the build.
        #[serde(default, deserialize_with = "optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "SameNumber")]
        same_number_on_other_build: Option<Box<SameNumber>>,
    }
}

// These three fields are absent from most searches. Fixed-length slices keep each batch item small.
fn numbered_variants<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<Box<[NumberedVariant]>>, D::Error> {
    objects(decoder).map(|variants| Some(variants.into_boxed_slice()))
}

/// Whether an answer has one of the kinds that this client knows.
fn is_known(row: &Map<String, Value>) -> bool {
    let has_names = || {
        let names = row.get("names").map(objects::<TranscriptName, _>);
        names.is_some_and(|names| names.is_ok())
    };
    row.contains_key("changes")
        || row.contains_key("readings")
        || (row.contains_key("number") && row.contains_key("variants"))
        || (row.get("hgvs_g").is_some_and(Value::is_string) && has_names())
}

/// The fields to read, and those to keep as they came. A new kind of answer may use a known name
/// for something else, so none of its fields is read.
fn split(mut row: Map<String, Value>) -> (Map<String, Value>, Map<String, Value>) {
    if is_known(&row) {
        return (row, Map::new());
    }
    let shared = ["status", "input", "assembly", "canonical_set", "releases"];
    let shared = shared.into_iter().filter_map(|name| row.remove_entry(name));
    (shared.collect(), row)
}

fn read_result<'de, D: Deserializer<'de>>(decoder: D) -> Result<SearchResult, D::Error> {
    let (known, more) = split(Map::deserialize(decoder)?);
    let mut result: SearchResult =
        serde_json::from_value(Value::Object(known)).map_err(de::Error::custom)?;
    result.more.extend(more);
    Ok(result)
}

/// Read one row of a list. A row that can't be read is refused alone.
fn read_row(json: &str) -> serde_json::Result<SearchBatchItem> {
    let row: Map<String, Value> = serde_json::from_str(json)?;
    if row.get("status").is_none_or(|status| status != "ok") {
        return object(&mut serde_json::Deserializer::from_str(json));
    }
    let (known, rest) = split(row);
    let mut item = serde_json::from_value(Value::Object(known))?;
    if let SearchBatchItem::Ok { more, .. } = &mut item {
        more.extend(rest);
    }
    Ok(item)
}

fn check_changes(changes: &[DnaChange]) -> bool {
    changes
        .iter()
        .all(|change| valid_transcript_hgvs(&change.transcript, &change.hgvs_c))
}

impl DnaChange {
    /// The distance the service gave for this candidate.
    pub fn splice_site(&self) -> Option<String> {
        self.from_splice_site.map(super::asides::splice_site)
    }
}

impl ReadAs {
    /// The service's sentences, in order, without blanks or repetitions.
    pub fn sentences(&self) -> Option<Vec<&str>> {
        self.said.as_deref().map(super::asides::once)
    }
}

impl SearchResult {
    /// Which kind of answer this is.
    pub fn kind(&self) -> SearchKind {
        if self.readings.is_some() {
            SearchKind::Readings
        } else if self.changes.is_some() {
            SearchKind::Changes
        } else if self.variants.is_some() && self.number.is_some() {
            SearchKind::Number
        } else if self.hgvs_g.is_some() {
            SearchKind::Variant
        } else {
            SearchKind::Unknown
        }
    }

    /// The one variant that the name means, as an annotation gives it.
    pub fn record(&self) -> Option<AnnotationResult> {
        if self.kind() != SearchKind::Variant {
            return None;
        }
        Some(AnnotationResult {
            assembly: self.assembly.clone(),
            canonical_set: self.canonical_set.clone(),
            releases: self.releases.clone(),
            not_held: None,
            input: self.input.clone(),
            hgvs_g: self.hgvs_g.clone()?,
            address: self.address.clone(),
            summary: None,
            nothing_found: None,
            names: self.names.clone(),
            names_available: self.names_available,
            genes_without_canonical: self.genes_without_canonical.clone(),
            clinvar: self.clinvar.as_deref().cloned(),
            gnomad: None,
            // Search gives the reading separately, before the record.
            read_as: None,
            same_number_on_other_build: self.same_number_on_other_build.clone(),
            more: self.more.clone(),
        })
    }

    /// The service's sentences about how it read the name, each once and none that is empty. `None` if it
    /// sends no list, and then a caller has only the fields to go by.
    pub fn said(&self) -> Option<Vec<&str>> {
        self.read_as.as_ref()?.sentences()
    }

    /// Check that the reply answers this name on this assembly.
    pub fn matches(&self, input: &str, assembly: &str) -> bool {
        self.input == input && self.assembly == assembly && check_search_row(self)
    }
}

// dbSNP merges numbers. The service then answers with today's, and its label names both.
fn number_fits(row: &SearchResult, number: &str) -> bool {
    let label = row.more.get("label").and_then(Value::as_str);
    let is_asked = |word: &str| word.starts_with("rs") && number_matches(&row.input, word);
    number_matches(&row.input, number)
        || label.is_some_and(|label| {
            let mut words = label.split(|c: char| !c.is_ascii_alphanumeric());
            number_matches(label, number) && words.any(is_asked)
        })
}

// The service echoes the requested rs numbers, unless dbSNP merged them. It
// folds full-width characters, drops leading zeroes and joins IDs with " and ".
// A gene, change or label beside the number isn't part of the echo.
fn number_matches(input: &str, number: &str) -> bool {
    let folded: String = input
        .chars()
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
            _ => c,
        })
        .collect();
    let folded = folded.to_ascii_lowercase();
    // A link asks about the first ID in the path, never its query or fragment.
    let text = folded
        .split_once("ncbi.nlm.nih.gov/")
        .and_then(|(_, path)| {
            let id = path
                .strip_prefix("snp/")
                .or_else(|| path.strip_prefix("clinvar/"))?;
            id.split(['/', '?', '#']).next()
        })
        .unwrap_or(&folded);
    let mut asked = text.match_indices("rs").filter_map(|(at, _)| {
        let (before, rest) = text.split_at(at);
        if !before.is_empty()
            && !before.ends_with(|c: char| c.is_whitespace() || ",;:()[]_-".contains(c))
        {
            return None;
        }
        let rest = rest.strip_prefix("rs")?.trim_start();
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (digits, after) = rest.split_at(end);
        if digits.is_empty() || after.starts_with(char::is_alphanumeric) {
            return None;
        }
        let short = digits.trim_start_matches('0');
        Some(if short.is_empty() { "0" } else { short })
    });
    let mut ids = number
        .split(" and ")
        .filter_map(|id| id.strip_prefix("rs"))
        .peekable();
    if ids.peek().is_none() {
        return !number.trim().is_empty() && asked.next().is_none();
    }
    ids.all(|id| asked.clone().any(|digits| digits == id))
}

fn check_search_row(row: &SearchResult) -> bool {
    let fields = defaults::fields();
    match row.kind() {
        SearchKind::Changes => row.changes.as_deref().is_some_and(check_changes),
        SearchKind::Readings => row
            .readings
            .iter()
            .flatten()
            .all(|reading| check_changes(&reading.changes)),
        SearchKind::Variant => row.record().is_some_and(|record| {
            check_row(&record, &Transcripts::Canonical, &fields)
                && check_envelope_meta(
                    &record.assembly,
                    &row.assembly,
                    record.canonical_set.as_deref(),
                    &record.releases,
                    &fields,
                    true,
                )
        }),
        SearchKind::Number => {
            row.number
                .as_ref()
                .is_some_and(|number| number_fits(row, number))
                && row.variants.as_ref().is_some_and(|variants| {
                    variants.len() >= 2
                        && variants.iter().all(|v| {
                            let Some(id) = v.variant_id else {
                                return v.hgvs_g.is_some() || v.hgvs_c.is_some();
                            };
                            super::together::is_safe(id)
                                && match &v.clinvar {
                                    Some(ClinVar::Records { records, .. }) => {
                                        records.iter().any(|record| record.variant_id == id)
                                    }
                                    _ => true,
                                }
                        })
                })
                && row
                    .combinations
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .all(|id| (1..=super::annotate::MAX_SAFE_INT).contains(id))
        }
        SearchKind::Unknown => true,
    }
}

impl SearchBatchResponse {
    /// Check the shared reply and replace each damaged row with a problem for its input.
    pub fn matches(&mut self, inputs: &[String], assembly: &str) -> bool {
        self.assembly == assembly && self.check_rows(inputs, check_search_row)
    }
}
