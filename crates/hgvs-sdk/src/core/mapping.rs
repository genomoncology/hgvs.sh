//! Coordinate requests and consistency checks for service-provided projections.

use super::{
    AlleleKey, NameLocation, Strand, Success, TranscriptName,
    annotate::{check_names_releases, optional_object, transcripts_fields, valid_genomic_hgvs},
    defaults,
    info::known_releases,
    object, optional,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;

wire_enum! {
    /// Explicit chromosome for a pseudoautosomal mapping.
    enum ParChromosome as "chromosome" {
        /// Map to X.
        X => "X",
        /// Map to Y.
        Y => "Y",
    }
}

/// Map one genomic expression to a transcript.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "GToCRequest")]
pub(crate) struct WireGToCRequest<'a> {
    /// Original genomic expression.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Request normalization by the service.
    pub(crate) normalize: bool,
    /// Exact versioned accession, or omit for automatic selection.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String", default)]
    pub(crate) transcript: Option<&'a str>,
}

/// Ordered genomic inputs sharing the same mapping options.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "GToCBatchRequest")]
pub(crate) struct WireGToCBatchRequest<'a> {
    /// Original expressions including duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Request normalization by the service.
    pub(crate) normalize: bool,
    /// Exact transcript for all rows if provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String", default)]
    pub(crate) transcript: Option<&'a str>,
}

/// Map one genomic expression to a transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GToCRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
    pub(crate) normalize: bool,
    pub(crate) transcript: Option<String>,
}

impl GToCRequest {
    /// Create a genomic-to-transcript mapping request using the client's default assembly and normalization enabled.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
            normalize: defaults::NORMALIZE,
            transcript: None,
        }
    }

    /// Override the reference assembly for this lookup.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to request normalization by the service.
    pub fn normalize(mut self, normalize: bool) -> Self {
        self.normalize = normalize;
        self
    }

    /// Request an exact versioned transcript accession instead of automatic selection.
    pub fn transcript(mut self, transcript: impl AsRef<str>) -> Self {
        self.transcript = Some(transcript.as_ref().to_owned());
        self
    }
}

single_request_from!(GToCRequest);
delegate_schema!(GToCRequest => WireGToCRequest);

impl Serialize for GToCRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireGToCRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
            normalize: self.normalize,
            transcript: self.transcript.as_deref(),
        }
        .serialize(serializer)
    }
}

/// Ordered genomic inputs sharing the same mapping options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GToCBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
    pub(crate) normalize: bool,
    pub(crate) transcript: Option<String>,
}

impl<I> GToCBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch genomic-to-transcript mapping request using the client's default assembly and normalization enabled.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
            normalize: defaults::NORMALIZE,
            transcript: None,
        }
    }

    /// Override the reference assembly for every variant in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to request normalization by the service.
    pub fn normalize(mut self, normalize: bool) -> Self {
        self.normalize = normalize;
        self
    }

    /// Request an exact versioned transcript accession for every variant in this batch.
    pub fn transcript(mut self, transcript: impl AsRef<str>) -> Self {
        self.transcript = Some(transcript.as_ref().to_owned());
        self
    }
}

batch_request_from!(GToCBatchRequest);
delegate_schema!(batch GToCBatchRequest => WireGToCBatchRequest);

impl Serialize for GToCBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireGToCBatchRequest {
            variants: &self.variants,
            assembly: self.assembly.as_deref(),
            normalize: self.normalize,
            transcript: self.transcript.as_deref(),
        }
        .serialize(serializer)
    }
}

/// A completed genomic to transcript mapping.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct GToCResponse {
    /// Completion marker.
    pub status: Success,
    /// Top-level projection fields.
    #[serde(flatten)]
    pub result: GToCResult,
}

flat_result_and_batch! {
    /// Service-provided transcript placement in the style of a one-call record row.
    result GToCResult,
    /// One outcome inside a batch POST /map/g-to-c response.
    item GToCBatchItem,
    /// Wire response to a single accepted batch POST /map/g-to-c chunk.
    batch GToCBatchResponse,
    envelope {
        /// Reference assembly.
        assembly: String,
        /// Canonical transcript set used by the service, when the assembly has one.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String", length(min = 1))]
        canonical_set: Option<String>,
        /// Data releases keyed by part (`names`).
        #[serde(deserialize_with = "known_releases")]
        releases: BTreeMap<String, String>,
    },
    row {
        /// Original expression.
        input: String,
        /// Normalized genomic HGVS description (`g.` for nuclear chromosomes and `m.` for the mitochondrial genome).
        hgvs_g: String,
        /// Path to the variant on the service, when supplied.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        address: Option<String>,
        /// Versioned transcript accession.
        transcript: String,
        /// Transcript catalog, e.g. `refseq`.
        #[schemars(length(min = 1))]
        catalog: String,
        /// Gene symbol, e.g. `BRAF`.
        #[schemars(length(min = 1))]
        gene: String,
        /// Today's symbol when it differs from the transcript's gene.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        gene_today: Option<String>,
        /// Distance in bases when the service reports a nearby splice site.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "u64")]
        from_splice_site: Option<u64>,
        /// Transcript orientation.
        strand: Strand,
        /// Whether this row is the canonical transcript for its gene.
        canonical: bool,
        /// Selection designation. Fixed values in priority order: `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical), `refseq_select` (NCBI's RefSeq Select, for a transcript that MANE doesn't name), `listed` (on the list that the operator of a private service supplied). Any other text is kept as-is.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String", length(min = 1))]
        label: Option<String>,
        /// Paired MANE Ensembl transcript accession when known, e.g. `ENST00000646891.2`.
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String", length(min = 1))]
        mane_ensembl: Option<String>,
        /// NCBI's chosen transcript version when the service holds another version of the same accession (only with `canonical: true`).
        #[serde(
            default,
            deserialize_with = "optional",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "String", length(min = 1))]
        chosen_version: Option<String>,
        /// Transcript-level HGVS description (`c.` for coding and `n.` for noncoding transcripts).
        #[schemars(length(min = 1))]
        hgvs_c: String,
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

fn check_g_to_c_row(row: &GToCResult, requested_transcript: Option<&str>) -> bool {
    valid_genomic_hgvs(&row.hgvs_g, None)
        && requested_transcript.is_none_or(|asked| row.transcript == asked)
        && row.name().matches(&transcripts_fields())
}

impl GToCResult {
    /// The transcript fields as one `names` row of an annotation record.
    pub fn name(&self) -> TranscriptName {
        TranscriptName {
            transcript: self.transcript.clone(),
            catalog: Some(self.catalog.clone()),
            gene: self.gene.clone(),
            gene_today: self.gene_today.clone(),
            from_splice_site: self.from_splice_site,
            strand: Some(self.strand),
            canonical: self.canonical,
            label: self.label.clone(),
            mane_ensembl: self.mane_ensembl.clone(),
            chosen_version: self.chosen_version.clone(),
            hgvs_c: Some(self.hgvs_c.clone()),
            error: None,
            note: None,
            protein: None,
            consequence: None,
            so_terms: None,
            location: self.location.clone(),
            more: self.more.clone(),
        }
    }

    /// Check the echoed request, accession, description and optional numbered region.
    pub fn matches(&self, input: &str, assembly: &str, transcript: Option<&str>) -> bool {
        self.input == input
            && self.assembly == assembly
            && self
                .canonical_set
                .as_deref()
                .is_none_or(|s| !s.trim().is_empty())
            && check_names_releases(&self.releases, true)
            && check_g_to_c_row(self, transcript)
    }
}

impl GToCBatchResponse {
    /// Check the shared reply and replace each damaged row with a problem for its input.
    pub fn matches(&mut self, inputs: &[String], assembly: &str, transcript: Option<&str>) -> bool {
        let mut has_ok = false;
        self.assembly == assembly
            && self
                .canonical_set
                .as_deref()
                .is_none_or(|s| !s.trim().is_empty())
            && self.check_rows(inputs, |row| {
                has_ok = true;
                check_g_to_c_row(row, transcript)
            })
            && check_names_releases(&self.releases, has_ok)
    }
}

/// Map one transcript expression to the reference genome.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CToGRequest")]
pub(crate) struct WireCToGRequest<'a> {
    /// Original transcript expression.
    pub(crate) variant: &'a str,
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Request normalization by the service.
    pub(crate) normalize: bool,
    /// Optional pseudoautosomal chromosome choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ParChromosome", default)]
    pub(crate) in_par: Option<ParChromosome>,
}

/// Ordered transcript inputs sharing the same mapping options.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CToGBatchRequest")]
pub(crate) struct WireCToGBatchRequest<'a> {
    /// Original expressions including duplicates.
    pub(crate) variants: &'a [String],
    /// Reference assembly.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, with = "String")]
    pub(crate) assembly: Option<&'a str>,
    /// Request normalization by the service.
    pub(crate) normalize: bool,
    /// Optional pseudoautosomal chromosome choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ParChromosome", default)]
    pub(crate) in_par: Option<ParChromosome>,
}

/// Map one transcript expression to the reference genome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CToGRequest {
    pub(crate) variant: String,
    pub(crate) assembly: Option<String>,
    pub(crate) normalize: bool,
    pub(crate) in_par: Option<ParChromosome>,
}

impl CToGRequest {
    /// Create a transcript-to-genome mapping request using the client's default assembly and normalization enabled.
    pub fn new(variant: impl AsRef<str>) -> Self {
        Self {
            variant: variant.as_ref().to_owned(),
            assembly: None,
            normalize: defaults::NORMALIZE,
            in_par: None,
        }
    }

    /// Override the reference assembly for this lookup.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to request normalization by the service.
    pub fn normalize(mut self, normalize: bool) -> Self {
        self.normalize = normalize;
        self
    }

    /// Choose X or Y for a pseudoautosomal placement.
    pub fn in_par(mut self, in_par: ParChromosome) -> Self {
        self.in_par = Some(in_par);
        self
    }
}

single_request_from!(CToGRequest);
delegate_schema!(CToGRequest => WireCToGRequest);

impl Serialize for CToGRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireCToGRequest {
            variant: self.variant.trim(),
            assembly: self.assembly.as_deref(),
            normalize: self.normalize,
            in_par: self.in_par,
        }
        .serialize(serializer)
    }
}

/// Ordered transcript inputs sharing the same mapping options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CToGBatchRequest<I = Vec<String>> {
    pub(crate) variants: I,
    pub(crate) assembly: Option<String>,
    pub(crate) normalize: bool,
    pub(crate) in_par: Option<ParChromosome>,
}

impl<I> CToGBatchRequest<I>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    /// Create a batch transcript-to-genome mapping request using the client's default assembly and normalization enabled.
    pub fn new(variants: I) -> Self {
        Self {
            variants,
            assembly: None,
            normalize: defaults::NORMALIZE,
            in_par: None,
        }
    }

    /// Override the reference assembly for every variant in this batch.
    pub fn assembly(mut self, assembly: impl AsRef<str>) -> Self {
        self.assembly = Some(assembly.as_ref().to_owned());
        self
    }

    assembly_if_named!();

    /// Set whether to request normalization by the service.
    pub fn normalize(mut self, normalize: bool) -> Self {
        self.normalize = normalize;
        self
    }

    /// Choose X or Y for pseudoautosomal placements in this batch.
    pub fn in_par(mut self, in_par: ParChromosome) -> Self {
        self.in_par = Some(in_par);
        self
    }
}

batch_request_from!(CToGBatchRequest);
delegate_schema!(batch CToGBatchRequest => WireCToGBatchRequest);

impl Serialize for CToGBatchRequest<Vec<String>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireCToGBatchRequest {
            variants: &self.variants,
            assembly: self.assembly.as_deref(),
            normalize: self.normalize,
            in_par: self.in_par,
        }
        .serialize(serializer)
    }
}

/// A completed transcript to genomic mapping.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct CToGResponse {
    /// Completion marker.
    pub status: Success,
    /// Top-level projection fields.
    #[serde(flatten)]
    pub result: CToGResult,
}

flat_result_and_batch! {
    /// Genomic projection and its canonical allele key.
    result CToGResult,
    /// One outcome inside a batch POST /map/c-to-g response.
    item CToGBatchItem,
    /// Wire response to a single accepted batch POST /map/c-to-g chunk.
    batch CToGBatchResponse,
    envelope {
        /// Reference assembly.
        assembly: String,
        /// Data releases keyed by part (`names`).
        #[serde(deserialize_with = "known_releases")]
        releases: BTreeMap<String, String>,
    },
    row {
        /// Original expression.
        input: String,
        /// Versioned genomic HGVS description (`g.` for nuclear chromosomes and `m.` for the mitochondrial genome).
        hgvs_g: String,
        /// Path to the variant on the service, when supplied.
        #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "String")]
        address: Option<String>,
        /// Canonical identity on this assembly.
        #[serde(deserialize_with = "object")]
        allele_key: AlleleKey,
        /// How the service read the protein beside a DNA name, when it needs an explanation.
        #[serde(default, deserialize_with = "super::annotate::optional_object", skip_serializing_if = "Option::is_none")]
        #[schemars(with = "super::ReadAs")]
        read_as: Option<Box<super::ReadAs>>,
    }
}

fn check_c_to_g_row(row: &CToGResult, in_par: Option<ParChromosome>) -> bool {
    let chrom_ok = match in_par {
        Some(ParChromosome::X) => row.allele_key.chrom == "X",
        Some(ParChromosome::Y) => row.allele_key.chrom == "Y",
        None => true,
    };
    chrom_ok
        && row.allele_key.well_formed()
        && valid_genomic_hgvs(&row.hgvs_g, Some(&row.allele_key.chrom))
}

impl CToGResult {
    /// Chromosome of the canonical allele.
    pub fn chrom(&self) -> &str {
        &self.allele_key.chrom
    }
    /// Start position, or left flank for an insertion.
    pub fn pos(&self) -> u64 {
        self.allele_key.pos
    }
    /// Replaced bases, empty on insertion.
    pub fn reference(&self) -> &str {
        &self.allele_key.reference
    }
    /// Alternate bases, empty on deletion.
    pub fn alt(&self) -> &str {
        &self.allele_key.alt
    }

    /// Check request identity, key shape, explicit chromosome choice and genomic notation.
    pub fn matches(&self, input: &str, assembly: &str, in_par: Option<ParChromosome>) -> bool {
        self.input == input
            && self.assembly == assembly
            && check_names_releases(&self.releases, true)
            && check_c_to_g_row(self, in_par)
    }
}

impl CToGBatchResponse {
    /// Check the shared reply and replace each damaged row with a problem for its input.
    pub fn matches(
        &mut self,
        inputs: &[String],
        assembly: &str,
        in_par: Option<ParChromosome>,
    ) -> bool {
        let mut has_ok = false;
        self.assembly == assembly
            && self.check_rows(inputs, |row| {
                has_ok = true;
                check_c_to_g_row(row, in_par)
            })
            && check_names_releases(&self.releases, has_ok)
    }
}
