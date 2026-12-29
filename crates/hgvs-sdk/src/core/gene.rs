//! A gene's totals in ClinVar, and its listed variants. Every part keeps the fields that this version
//! doesn't know in `more`, because the service's replies about genes are new and will grow.

use super::{
    ClinVarClassification, ClinVarStatement, ListedByName, SomaticOnly, Success,
    annotate::{Nullable, nullable_string},
    cells,
    info::known_releases,
    optional,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const COLUMNS: &[&str] = &[
    "input",
    "gene",
    "assembly",
    "canonical_set",
    "hgvs_g",
    "hgvs_g_on_y",
    "position",
    "transcript",
    "canonical",
    "hgvs_c",
    "protein.prediction",
    "protein.hgvs_p",
    "consequence",
    "so_terms",
    "location.region",
    "location.number",
    "location.total",
    "gene_from",
    "lies_in",
    "clinvar.variant_id",
    "clinvar.classifications",
    "clinvar.classifications.review_status",
    "clinvar.classifications.statements",
    "clinvar.classifications.submissions",
    "clinvar.submissions",
    "releases",
    "more",
];

/// A gene to ask for, by its symbol. Upper and lower case are the same.
#[derive(Clone, Debug)]
pub struct GeneRequest {
    /// The symbol, such as `BRCA1`. ClinVar's own symbol works too, when the service has another one.
    pub gene: String,
    /// Genome build. The client's own when absent.
    pub assembly: Option<String>,
}

impl GeneRequest {
    /// Ask for this gene on the client's own build.
    pub fn new(gene: impl Into<String>) -> Self {
        Self {
            gene: gene.into(),
            assembly: None,
        }
    }

    /// Ask on this build, `GRCh38` or `GRCh37`.
    pub fn assembly(mut self, assembly: impl Into<String>) -> Self {
        self.assembly = Some(assembly.into());
        self
    }
}

single_request_from!(GeneRequest);

/// A gene's totals, returned by `GET /gene/{gene}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneResponse {
    /// Always `ok`. A gene without a record in ClinVar is an answer too.
    pub status: Success,
    /// The totals.
    #[serde(flatten)]
    pub result: Gene,
}

/// What ClinVar holds for a gene on one build.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Gene {
    /// The gene as it was typed.
    #[serde(default)]
    pub input: String,
    /// The service's own symbol for it.
    pub gene: String,
    /// ClinVar's symbols for it, when they are others.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub clinvar_names: Option<Vec<String>>,
    /// Genome build.
    pub assembly: String,
    /// The rule that picked the default transcripts.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub canonical_set: Option<String>,
    /// Release of each source.
    #[serde(deserialize_with = "known_releases")]
    pub releases: BTreeMap<String, String>,
    /// How many variants the list of all has.
    pub variants: u32,
    /// Who puts them into this gene.
    pub gene_from: GeneOrigins,
    /// Those of them that lie in another gene and not in this one, when there are any.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "GeneNeighbors")]
    pub in_other_genes: Option<GeneNeighbors>,
    /// How many pages the list has.
    pub pages: u32,
    /// Classifications for inherited disease.
    pub inherited: GeneGroup,
    /// Classifications for tumors.
    pub tumor: GeneGroup,
    /// Listed variants that ClinVar classifies for neither.
    pub without_classification: u32,
    /// Records for this gene that the list can't have, by reason.
    pub not_listed: Vec<GeneReason>,
    /// Records of the whole release that name no gene in the service's data. Some may be about this gene.
    pub without_gene: Vec<GeneReason>,
    /// The address of the first page of all variants.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub all: Option<String>,
    /// The gene's transcripts, the default one first.
    pub transcripts: Vec<GeneTranscript>,
    /// Fields that this version doesn't know, as the service sent them.
    #[serde(flatten, deserialize_with = "super::tumor::gene_fields")]
    pub more: Map<String, Value>,
}

/// Who puts the listed variants into a gene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneOrigins {
    /// ClinVar names this gene.
    pub clinvar: u32,
    /// ClinVar names other genes, and a transcript of this gene holds the change.
    pub transcripts: u32,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Variants that ClinVar puts into a gene, and that lie in another one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneNeighbors {
    /// How many.
    pub variants: u32,
    /// How many of them are pathogenic or likely pathogenic for inherited disease.
    pub pathogenic: u32,
    /// The genes that hold them, the one with the most first.
    pub genes: Vec<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// A gene's variants by classification, and those to read first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneGroup {
    /// How many variants have each classification, in the service's order.
    pub counts: Vec<GeneCount>,
    /// The variants to read first, in the service's order.
    pub top: Vec<GeneVariant>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// How many variants of a gene have one classification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneCount {
    /// `germline`, `somatic_clinical_impact` or `oncogenicity`.
    #[serde(deserialize_with = "super::tumor::kind")]
    pub kind: String,
    /// The classification in ClinVar's words.
    pub text: String,
    /// How many variants have it.
    pub variants: u32,
    /// What a tumor tier is about. A variant with two uses is in both.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<GeneUse>")]
    pub uses: Option<Vec<GeneUse>>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// How many variants have a tumor tier for one use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneUse {
    /// ClinVar's word, such as `diagnostic`, `prognostic` or `therapeutic`. Absent when it gives none.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub assertion_type: Option<String>,
    /// What ClinVar says there, such as `poor outcome` or `resistance`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub clinical_significance: Option<String>,
    /// How many variants.
    pub variants: u32,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// How many of ClinVar's records are left out for one reason.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneReason {
    /// The service's word, such as `no_exact_place`. A newer service can have others.
    pub reason: String,
    /// How many records.
    pub variants: u32,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// A transcript of a gene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneTranscript {
    /// Accession with its version.
    pub transcript: String,
    /// Whether it is the gene's default transcript.
    pub canonical: bool,
    /// The catalog that it comes from, such as `refseq`.
    pub catalog: String,
    /// `+` or `-`.
    pub strand: String,
    /// What it is, such as `mane_select`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub label: Option<String>,
    /// Ensembl's transcript with the same bases, from MANE.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub mane_ensembl: Option<String>,
    /// Accession of its protein.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub protein: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One of a gene's variants, with its name on the gene's transcript and ClinVar's record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneVariant {
    /// The gene as it was typed. The list of all variants has it, and the four after it. For a
    /// variant to read first, the gene's own reply says them.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub input: Option<String>,
    /// The service's own symbol for the gene.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub gene: Option<String>,
    /// Genome build.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub assembly: Option<String>,
    /// The rule that picked the default transcripts.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub canonical_set: Option<String>,
    /// Release of each source.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "BTreeMap<String, String>")]
    pub releases: Option<BTreeMap<String, String>>,
    /// The variant on the genome.
    pub hgvs_g: String,
    /// The same change on Y, where X and Y are alike.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_g_on_y: Option<String>,
    /// The first position in `hgvs_g`.
    pub position: u32,
    /// The name on the gene's transcript. Absent when the change can't be named there.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "GeneVariantName")]
    pub name: Option<GeneVariantName>,
    /// Who puts the variant into this gene: `clinvar`, or `transcripts` when ClinVar doesn't.
    pub gene_from: String,
    /// The genes that hold this variant, when this gene doesn't.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub lies_in: Option<Vec<String>>,
    /// ClinVar's record.
    pub clinvar: GeneRecord,
    /// The service's address for everything about this variant.
    pub address: String,
    /// Fields that this version doesn't know, as the service sent them.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// A variant's name on a gene's transcript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneVariantName {
    /// Distance in bases when the service reports a nearby splice site.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u64")]
    pub from_splice_site: Option<u64>,
    /// Accession with its version.
    pub transcript: String,
    /// Whether it is the gene's default transcript.
    pub canonical: bool,
    /// The name, `c.` or `n.`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_c: Option<String>,
    /// The predicted protein change.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "GeneProtein")]
    pub protein: Option<GeneProtein>,
    /// What the change does, such as `missense`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub consequence: Option<String>,
    /// The same as Sequence Ontology accessions.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub so_terms: Option<Vec<String>>,
    /// The exon or intron.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "GeneLocation")]
    pub location: Option<GeneLocation>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// A predicted protein change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneProtein {
    /// `known`, `unknown`, `absent` or `refused`.
    pub prediction: String,
    /// The name, when there is one.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_p: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Where in a transcript a variant lies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneLocation {
    /// `exon` or `intron`.
    pub region: String,
    /// Which one, counted from 1.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u32")]
    pub number: Option<u32>,
    /// How many the transcript has.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u32")]
    pub total: Option<u32>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// ClinVar's record of one of a gene's variants.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneRecord {
    /// Findings from tumors filed under inherited disease.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "SomaticOnly")]
    pub somatic_only: Option<SomaticOnly>,
    /// Names that ClinVar lists for other records.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ListedByName>")]
    pub listed_by_name: Option<Vec<ListedByName>>,
    /// ClinVar's Variation ID.
    pub variant_id: u64,
    /// Its classifications.
    pub classifications: Vec<GeneClassification>,
    /// How many submissions the record has, of all kinds.
    pub submissions: u32,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One of ClinVar's classifications of a gene's variant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneClassification {
    /// `germline`, `somatic_clinical_impact`, `oncogenicity` or `no_classification`.
    #[serde(deserialize_with = "super::tumor::kind")]
    pub kind: String,
    /// ClinVar's own words, or `null` when it gives none.
    #[serde(deserialize_with = "nullable_string")]
    #[schemars(with = "Nullable<String>")]
    pub text: Option<String>,
    /// How well it was reviewed.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub review_status: Option<String>,
    /// What a tumor tier is about, from the submissions that give one.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<GeneStatement>")]
    pub statements: Option<Vec<GeneStatement>>,
    /// How many submissions are of this kind.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "u32")]
    pub submissions: Option<u32>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// How many submissions give a tumor tier for the same use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeneStatement {
    /// The tier, or `null` when ClinVar gives none.
    #[serde(deserialize_with = "nullable_string")]
    #[schemars(with = "Nullable<String>")]
    pub text: Option<String>,
    /// ClinVar's word for the use, such as `therapeutic`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub assertion_type: Option<String>,
    /// What it says there, such as `resistance`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub clinical_significance: Option<String>,
    /// How many submissions say this.
    pub submissions: u32,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// One page of a gene's variants, returned by `GET /gene/{gene}/variants/{page}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GenePage {
    /// Always `ok`.
    pub status: Success,
    /// The service's own symbol for the gene.
    pub gene: String,
    /// Genome build.
    pub assembly: String,
    /// The rule that picked the default transcripts.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub canonical_set: Option<String>,
    /// Release of each source.
    #[serde(deserialize_with = "known_releases")]
    pub releases: BTreeMap<String, String>,
    /// How many variants all pages have.
    pub variants: u32,
    /// Which page this is, counted from 1.
    pub page: u32,
    /// How many pages there are.
    pub pages: u32,
    /// How many variants a full page has.
    pub per_page: u32,
    /// The address of the next page.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub next: Option<String>,
    /// The address of the page before.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub previous: Option<String>,
    /// The variants, in the service's order.
    pub rows: Vec<GeneVariant>,
    /// Fields that this version doesn't know. Each variant of the page gets them as `envelope`.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl GeneCount {
    /// The classification with what a tumor tier is about, and how many variants have each use:
    /// `Tier I - Strong, for diagnosis (15), a poorer outlook (1)`.
    pub fn summary(&self) -> String {
        let uses = self.uses.as_ref().map(|uses| {
            let one = |one: &GeneUse| ClinVarStatement {
                text: Some(self.text.clone()),
                assertion_type: one.assertion_type.clone(),
                clinical_significance: one.clinical_significance.clone(),
                submissions: one.variants,
                more: Map::new(),
            };
            uses.iter().map(one).collect()
        });
        ClinVarClassification {
            kind: self.kind.clone(),
            text: Some(self.text.clone()),
            review_status: None,
            assertion_type: None,
            clinical_significance: None,
            statements: uses,
            more: Map::new(),
        }
        .summary()
    }
}

impl GeneClassification {
    /// The same classification as an annotation has it, without what only a gene's list says.
    pub fn plain(&self) -> ClinVarClassification {
        let statements = self.statements.as_ref().map(|all| {
            let one = |one: &GeneStatement| ClinVarStatement {
                text: one.text.clone(),
                assertion_type: one.assertion_type.clone(),
                clinical_significance: one.clinical_significance.clone(),
                submissions: one.submissions,
                more: Map::new(),
            };
            all.iter().map(one).collect()
        });
        ClinVarClassification {
            kind: self.kind.clone(),
            text: self.text.clone(),
            review_status: self.review_status.clone(),
            assertion_type: None,
            clinical_significance: None,
            statements,
            more: Map::new(),
        }
    }

    /// The classification in one line, with what a tumor tier is about:
    /// `Tier I - Strong, for resistance to a drug (1)`.
    pub fn summary(&self) -> String {
        self.plain().summary()
    }
}

impl GeneRecord {
    /// Add the service's warning only to a germline entry, including in the inherited group.
    pub fn qualify(&self, entry: &GeneClassification, text: String) -> String {
        match &self.somatic_only {
            Some(note) if entry.kind == "germline" => format!("{text} ({})", note.message),
            _ => text,
        }
    }
}

impl GeneVariant {
    /// The headers of a table of variants.
    pub fn table_header() -> &'static [&'static str] {
        COLUMNS
    }

    /// The same as JSON, or an empty text when there is no such field.
    pub fn unknown_text(&self) -> String {
        cells::unknown_text(self.unknown())
    }

    /// The transcript distance and the other records listed under this name.
    pub fn warnings(&self) -> impl Iterator<Item = String> {
        let site = self.name.as_ref().and_then(|name| name.from_splice_site);
        let listed = self.clinvar.listed_by_name.as_deref().unwrap_or_default();
        site.map(super::asides::splice_site)
            .into_iter()
            .chain(ListedByName::sentences(listed))
    }

    // These fields were in the last column before they had types. Keep their paths there.
    fn more_for_table(&self) -> String {
        let mut more = self.unknown();
        let mut keep = |part: &str, key: &str, value| {
            if let Value::Object(fields) = more
                .entry(part)
                .or_insert_with(|| Value::Object(Map::new()))
            {
                fields.insert(key.to_owned(), value);
            }
        };
        if let Some(n) = self.name.as_ref().and_then(|name| name.from_splice_site) {
            keep("name", "from_splice_site", n.into());
        }
        if let Some(note) = &self.clinvar.somatic_only {
            keep("clinvar", "somatic_only", serde_json::json!(note));
        }
        if let Some(found) = &self.clinvar.listed_by_name {
            keep("clinvar", "listed_by_name", serde_json::json!(found));
        }
        cells::unknown_text(more)
    }

    /// The cells of this variant's row, with the fields that have no column in the last one.
    pub fn table_line(&self, all_releases: bool) -> Vec<String> {
        let text = |text: Option<&String>| text.cloned().unwrap_or_default();
        let number = |number: Option<u32>| number.map(|n| n.to_string()).unwrap_or_default();
        let list = |list: Option<&Vec<String>>| {
            cells::joined(list.into_iter().flatten().map(String::as_str))
        };
        let name = self.name.as_ref();
        let protein = name.and_then(|name| name.protein.as_ref());
        let location = name.and_then(|name| name.location.as_ref());
        let record = &self.clinvar;
        // As in the other tables, `&` separates the classifications of a record.
        let entries = |cell: &dyn Fn(&GeneClassification) -> String| {
            let cells: Vec<_> = record.classifications.iter().map(cell).collect();
            if cells.iter().all(String::is_empty) {
                return String::new();
            }
            cells.join("&")
        };
        let releases = self.releases.as_ref().map(|all| {
            if all_releases {
                cells::releases(all)
            } else {
                cells::known_releases(all)
            }
        });
        let cells = [
            text(self.input.as_ref()),
            text(self.gene.as_ref()),
            text(self.assembly.as_ref()),
            text(self.canonical_set.as_ref()),
            self.hgvs_g.clone(),
            text(self.hgvs_g_on_y.as_ref()),
            self.position.to_string(),
            name.map(|name| name.transcript.clone()).unwrap_or_default(),
            name.map(|name| name.canonical.to_string())
                .unwrap_or_default(),
            text(name.and_then(|name| name.hgvs_c.as_ref())),
            protein.map(|p| p.prediction.clone()).unwrap_or_default(),
            text(protein.and_then(|protein| protein.hgvs_p.as_ref())),
            text(name.and_then(|name| name.consequence.as_ref())),
            list(name.and_then(|name| name.so_terms.as_ref())),
            location.map(|l| l.region.clone()).unwrap_or_default(),
            number(location.and_then(|location| location.number)),
            number(location.and_then(|location| location.total)),
            self.gene_from.clone(),
            list(self.lies_in.as_ref()),
            record.variant_id.to_string(),
            entries(&|one| format!("{}:{}", one.kind, one.text.as_deref().unwrap_or_default())),
            entries(&|one| text(one.review_status.as_ref())),
            entries(&|one| one.plain().about().unwrap_or_default()),
            entries(&|one| number(one.submissions)),
            record.submissions.to_string(),
            releases.unwrap_or_default(),
            self.more_for_table(),
        ];
        cells.iter().map(|cell| cells::sanitize(cell)).collect()
    }
}

impl GeneResponse {
    /// Whether this is an answer about a gene on this build, with the releases that it comes from.
    pub fn matches(&self, assembly: &str) -> bool {
        let gene = &self.result;
        gene.assembly == assembly
            && !gene.gene.is_empty()
            && gene.releases.contains_key("clinvar")
            && (gene.variants == 0) == (gene.pages == 0)
    }
}

impl GenePage {
    /// Whether this is the page that was asked for, and as long as its own numbers say.
    pub fn matches(&self, assembly: &str, page: u32) -> bool {
        let before = u64::from(page.saturating_sub(1)) * u64::from(self.per_page);
        let left = u64::from(self.variants).saturating_sub(before);
        let rows = u64::try_from(self.rows.len()).unwrap_or(u64::MAX);
        self.assembly == assembly
            && self.page == page
            && rows > 0
            && rows == left.min(self.per_page.into())
    }

    /// What is different from the gene's totals, in words. A list is whole only if nothing is.
    pub fn changed_since(&self, gene: &Gene) -> Option<String> {
        if self.releases != gene.releases {
            let (old, new) = (&gene.releases, &self.releases);
            let mut sources = old.iter().filter(|(name, was)| new.get(*name) != Some(was));
            return Some(match sources.next() {
                Some((name, was)) => {
                    let now = new.get(name).map_or("none", String::as_str);
                    let name = if name == "clinvar" { "ClinVar" } else { name };
                    format!(
                        "The service changed from {name} {was} to {now} in the middle of the list."
                    )
                }
                None => "The service got new data in the middle of the list.".to_owned(),
            });
        }
        let is_same = self.gene == gene.gene
            && self.canonical_set == gene.canonical_set
            && (self.variants, self.pages) == (gene.variants, gene.pages);
        (!is_same).then(|| "The service's list changed in the middle.".to_owned())
    }
}
