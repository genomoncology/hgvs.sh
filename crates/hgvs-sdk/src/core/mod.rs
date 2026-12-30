//! Service wire types. No network, environment or filesystem access.

// Declare spellings once for JSON, schema generation and the CLI. Deserializing
// through a string also rejects numeric variant indexes in buffered batch rows.
// The text after `as` names the field in the message about an unfamiliar value.
macro_rules! wire_enum {
    ($(#[$doc:meta])* enum $name:ident as $field:literal { $($(#[$info:meta])* $variant:ident => $tag:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
        pub enum $name {
            $($(#[$info])* #[serde(rename = $tag)] $variant),+
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(match self {
                    $(Self::$variant => $tag,)+
                })
            }
        }

        impl std::str::FromStr for $name {
            type Err = &'static str;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                match value {
                    $($tag => Ok(Self::$variant),)+
                    _ => Err(concat!("invalid ", stringify!($name))),
                }
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
                let value = String::deserialize(decoder)?;
                value
                    .parse()
                    .map_err(|_| serde::de::Error::custom(super::unfamiliar($field, &value)))
            }
        }
    };
}

// Bindings validate overrides before scheduling a lookup. Preserve an absent override.
macro_rules! assembly_if_named {
    () => {
        /// Use this assembly if supplied, otherwise keep the client's settings.
        #[doc(hidden)]
        pub fn assembly_if_named(mut self, assembly: Option<&str>) -> Self {
            self.assembly = assembly.map(str::to_owned);
            self
        }
    };
}

// The same for the reply's fields.
macro_rules! fields_if_named {
    () => {
        /// Ask for these reply paths if supplied, otherwise keep the client's settings.
        #[doc(hidden)]
        pub fn fields_if_named(mut self, fields: Option<Vec<String>>) -> Self {
            self.fields = fields;
            self
        }
    };
}

macro_rules! single_request_from {
    ($ty:ident) => {
        impl From<&str> for $ty {
            fn from(variant: &str) -> Self {
                Self::new(variant)
            }
        }

        impl From<String> for $ty {
            fn from(variant: String) -> Self {
                Self::new(variant)
            }
        }

        impl From<&String> for $ty {
            fn from(variant: &String) -> Self {
                Self::new(variant)
            }
        }
    };
}

macro_rules! batch_request_from {
    ($ty:ident) => {
        impl<I> From<I> for $ty<I>
        where
            I: IntoIterator,
            I::Item: AsRef<str>,
        {
            fn from(variants: I) -> Self {
                Self::new(variants)
            }
        }
    };
}

macro_rules! delegate_schema {
    ($ty:ident => $wire:ident) => {
        impl schemars::JsonSchema for $ty {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                <$wire<'static> as schemars::JsonSchema>::schema_name()
            }

            fn schema_id() -> std::borrow::Cow<'static, str> {
                <$wire<'static> as schemars::JsonSchema>::schema_id()
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                <$wire<'static> as schemars::JsonSchema>::json_schema(generator)
            }
        }
    };
    (batch $ty:ident => $wire:ident) => {
        impl<I> schemars::JsonSchema for $ty<I> {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                <$wire<'static> as schemars::JsonSchema>::schema_name()
            }

            fn schema_id() -> std::borrow::Cow<'static, str> {
                <$wire<'static> as schemars::JsonSchema>::schema_id()
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                <$wire<'static> as schemars::JsonSchema>::json_schema(generator)
            }
        }
    };
}

/// The unknown fields of a row, with those that stood beside the list in an object of their own,
/// `envelope`. A row's field never takes the place of a `shared` one of the whole list. It goes into
/// `row` then.
pub(crate) fn with_envelope(
    mut row: Map<String, Value>,
    envelope: &Map<String, Value>,
    shared: &[&str],
) -> Map<String, Value> {
    if !row.is_empty() {
        let names = shared.iter().chain(&["envelope", "row"]);
        let own: Map<_, _> = names.filter_map(|name| row.remove_entry(*name)).collect();
        if !own.is_empty() {
            row.insert("row".into(), own.into());
        }
    }
    if !envelope.is_empty() {
        row.insert("envelope".into(), envelope.clone().into());
    }
    row
}

macro_rules! flat_result_and_batch {
    (
        $(#[$res_meta:meta])*
        result $res:ident,
        $(#[$item_meta:meta])*
        item $item:ident $(read by $read:ident)?,
        $(#[$batch_meta:meta])*
        batch $batch:ident,
        envelope {
            $( $(#[$env_meta:meta])* $env_field:ident : $env_ty:ty ),* $(,)?
        },
        row {
            $( $(#[$row_meta:meta])* $row_field:ident : $row_ty:ty ),+ $(,)?
        }
    ) => {
        $(#[$res_meta])*
        #[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
        pub struct $res {
            $( $(#[$env_meta])* pub $env_field: $env_ty, )*
            $( $(#[$row_meta])* pub $row_field: $row_ty, )+
            /// Fields that this version doesn't know.
            #[serde(flatten)]
            pub more: super::Map<String, super::Value>,
        }

        $(#[$item_meta])*
        #[derive(Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(tag = "status", rename_all = "snake_case")]
        pub enum $item {
            /// A successful lookup outcome.
            Ok {
                $( $(#[$row_meta])* $row_field: $row_ty, )+
                /// Fields that this version doesn't know.
                #[serde(flatten)]
                more: super::Map<String, super::Value>,
            },
            /// A refused input.
            Error {
                /// Input as submitted.
                input: String,
                /// The original refusal and its details.
                #[serde(deserialize_with = "super::object")]
                #[schemars(with = "super::Problem")]
                error: super::Problem,
                /// Fields that this version doesn't know.
                #[serde(flatten)]
                more: super::Map<String, super::Value>,
            },
        }

        $(#[$batch_meta])*
        #[derive(Debug, Serialize, Deserialize, JsonSchema)]
        pub struct $batch {
            $( $(#[$env_meta])* pub $env_field: $env_ty, )*
            /// One outcome per input position.
            #[serde(deserialize_with = "super::rows")]
            pub results: Vec<$item>,
            /// Fields that this version doesn't know. Each answer gets them as `envelope`.
            #[serde(flatten)]
            pub more: super::Map<String, super::Value>,
        }

        impl super::Row for $item {
            fn unreadable(input: String, error: super::Problem) -> Self {
                Self::Error { input, error, more: super::Map::new() }
            }

            $(fn read(json: &str) -> serde_json::Result<Self> {
                $read(json)
            })?
        }

        impl $batch {
            // Each ok row is checked as the single reply it stands for.
            fn check_rows(
                &mut self,
                inputs: &[String],
                mut check_ok: impl FnMut(&$res) -> bool,
            ) -> bool {
                if self.results.len() != inputs.len() {
                    return false;
                }
                for (item, expected) in self.results.iter_mut().zip(inputs) {
                    let valid = match item {
                        $item::Ok { $( $row_field, )+ more } => {
                            let row = $res {
                                $( $env_field: self.$env_field.clone(), )*
                                $( $row_field: $row_field.clone(), )+
                                more: std::mem::take(more),
                            };
                            let valid = row.input == *expected && check_ok(&row);
                            *more = row.more;
                            valid
                        }
                        $item::Error { input, error, .. } => {
                            input == expected && super::annotate::valid_problem(error)
                        }
                    };
                    if !valid {
                        *item = super::Row::unreadable(expected.clone(), super::unreadable_answer());
                    }
                }
                true
            }

            /// Expand this validated chunk into uniform `BatchItem` entries.
            pub fn into_items(self) -> Vec<super::BatchItem<$res>> {
                $( let $env_field = self.$env_field; )*
                let shared = self.more;
                self.results
                    .into_iter()
                    .map(|item| match item {
                        $item::Ok { $( $row_field, )+ more } => super::BatchItem::Ok {
                            result: $res {
                                $( $env_field: $env_field.clone(), )*
                                $( $row_field, )+
                                more: super::with_envelope(
                                    more,
                                    &shared,
                                    &[$( stringify!($env_field) ),*],
                                ),
                            },
                        },
                        $item::Error { input, error, more } => {
                            let more = super::with_envelope(more, &shared, &[]);
                            super::BatchItem::Error { input, error, more }
                        }
                    })
                    .collect()
            }
        }
    };
}

#[macro_use]
mod parts;
pub mod cells;
#[cfg(feature = "excel")]
#[doc(hidden)]
pub mod excel;
pub mod filter;
pub mod limits;
pub(crate) mod other_build;
pub mod table;
pub mod vcf;
pub(crate) mod xlsx;
pub use other_build::{Misfits, OtherAssembly, WrongBases};
pub(crate) mod words;
pub use words::{excerpt, shown_path};
pub(crate) mod annotate;
pub use annotate::{
    Annotation, AnnotationBatchItem, AnnotationBatchResponse, AnnotationRequest, AnnotationResult,
    BatchRequest, ClinVar, ClinVarClassification, ClinVarCondition, ClinVarRecord,
    ClinVarSubmission, NAMED_ONLY_FIELDS, NameLocation, NamePrediction, ProteinPrediction,
    TranscriptName, Transcripts, VALID_FIELDS, wants_path,
};
mod asides;
pub use asides::{Apart, Aside, NameNote, SameNumber, SomaticOnly, Way};
pub(crate) mod defaults;
mod gene;
pub(crate) mod glance;
pub use glance::{NotHeld, OpenWith, SummaryLine};
mod gnomad;
mod together;
pub use together::grouped;
mod tumor;
pub use gene::{
    Gene, GeneClassification, GeneCount, GeneGroup, GeneLocation, GeneNeighbors, GeneOrigins,
    GenePage, GeneProtein, GeneReason, GeneRecord, GeneRequest, GeneResponse, GeneStatement,
    GeneTranscript, GeneUse, GeneVariant, GeneVariantName,
};
pub use gnomad::{Gnomad, GnomadGroup, GnomadStatus};
pub use together::{
    AsHaplotype, AtPlace, ClinVarCombination, ClinVarPartner, ListedByName, OnlyTogether,
    clinvar_month,
};
pub use tumor::ClinVarStatement;
mod info;
pub use info::{AssemblyInfo, ServiceInfo, ServiceLimits};
pub(crate) mod protein;
pub use protein::{
    CToPBatchItem, CToPBatchRequest, CToPBatchResponse, CToPRequest, CToPResponse, Prediction,
    ProjectedProtein, ProteinProjectionResult,
};
pub(crate) mod mapping;
pub use mapping::{
    CToGBatchItem, CToGBatchRequest, CToGBatchResponse, CToGRequest, CToGResponse, CToGResult,
    GToCBatchItem, GToCBatchRequest, GToCBatchResponse, GToCRequest, GToCResponse, GToCResult,
    ParChromosome,
};
pub(crate) mod transcripts;
pub use transcripts::{Region, Strand, TranscriptsBatchRequest, TranscriptsRequest};
pub(crate) mod normalize;
pub use normalize::{
    AlleleKey, EditKind, NormalizeBatchItem, NormalizeBatchRequest, NormalizeBatchResponse,
    NormalizeRequest, NormalizeResponse, NormalizeResult, Shift,
};
pub(crate) mod validate;
pub use validate::{
    ReferenceCheck, ValidationBatchItem, ValidationBatchRequest, ValidationBatchResponse,
    ValidationIssue, ValidationRequest, ValidationResponse, ValidationResult,
};
pub(crate) mod search;
pub use search::{
    AlsoListed, CanonicalHas, DnaChange, NumberedVariant, OlderCount, OtherPlace, OtherPlaces,
    ReadAs, Reading, SearchBatchItem, SearchBatchRequest, SearchBatchResponse, SearchKind,
    SearchRequest, SearchResponse, SearchResult, StandsOut,
};
mod search_table;
pub use search_table::Candidates;
pub(crate) mod parse;
pub use parse::{
    ParseBatchItem, ParseBatchRequest, ParseBatchResponse, ParseRequest, ParseResponse, ParseResult,
};

use schemars::JsonSchema;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, DeserializeOwned, IgnoredAny},
};
use serde_json::{Map, Value, value::RawValue};

pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> serde_json::Result<T> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let reply = object(&mut decoder)?;
    decoder.end()?;
    Ok(reply)
}

// An answer never carries an error beside it, so `error` isn't a field to ignore.
pub(crate) fn decode_answer<T: DeserializeOwned>(bytes: &[u8]) -> serde_json::Result<T> {
    #[derive(Deserialize)]
    struct Head {
        error: Option<IgnoredAny>,
    }
    if decode::<Head>(bytes)?.error.is_some() {
        return Err(de::Error::custom("an answer carries an error"));
    }
    decode(bytes)
}

// Missing fields are omitted. Explicit null would lose information on re-encoding.
pub(crate) fn optional<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(decoder).map(Some)
}

// Serde also decodes structs from positional arrays. The wire contract
// requires named fields, so only pass maps through to the derived decoder.
pub(crate) fn object<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    decoder: D,
) -> Result<T, D::Error> {
    struct Object<T>(std::marker::PhantomData<T>);

    impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(de::value::MapAccessDeserializer::new(map))
        }
    }

    decoder.deserialize_map(Object(std::marker::PhantomData))
}

// Require named fields for every entry of a list too.
pub(crate) fn objects<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Vec<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(bound(deserialize = "T: Deserialize<'de>"))]
    struct Named<T>(#[serde(deserialize_with = "object")] T);

    Ok(Vec::<Named<T>>::deserialize(decoder)?
        .into_iter()
        .map(|item| item.0)
        .collect())
}

const UNFAMILIAR: &str = "The service sent an unfamiliar ";
pub(crate) const UPDATE: &str = "Update the client to read it.";
pub(crate) const NEW_TERM: &str = "If the term is new, update hgvs.";

/// Describe a value that is missing from a known list. Shows only a short, plain value.
pub(crate) fn unfamiliar(field: &str, value: &str) -> String {
    let plain = (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if plain {
        format!("{UNFAMILIAR}{field}, '{value}'. {UPDATE}")
    } else {
        format!("{UNFAMILIAR}{field}. {UPDATE}")
    }
}

/// Recover the text of `unfamiliar` from a decoding error. Serde carries only text, and
/// adds the position after it.
pub(crate) fn unfamiliar_message(error: &serde_json::Error) -> Option<String> {
    let text = error.to_string();
    let (message, _) = text.split_once(UPDATE)?;
    message
        .starts_with(UNFAMILIAR)
        .then(|| format!("{message}{UPDATE}"))
}

/// A batch row that can report its own decoding failure.
pub(crate) trait Row: DeserializeOwned {
    fn unreadable(input: String, error: Problem) -> Self;

    fn read(json: &str) -> serde_json::Result<Self> {
        object(&mut serde_json::Deserializer::from_str(json))
    }
}

fn unreadable_answer() -> Problem {
    ErrorEnvelope::new("invalid_response", &unfamiliar("answer", "")).error
}

// Decode separately so even a row of the wrong JSON type occupies its original position.
// The request check supplies the input if the echo is missing or wrong.
pub(crate) fn rows<'de, T: Row, D: Deserializer<'de>>(decoder: D) -> Result<Vec<T>, D::Error> {
    let raw = Vec::<Box<RawValue>>::deserialize(decoder)?;
    Ok(raw.iter().map(|json| row(json.get())).collect())
}

fn row<T: Row>(json: &str) -> T {
    #[derive(Deserialize)]
    struct Head {
        input: String,
        status: String,
        error: Option<IgnoredAny>,
    }

    let Ok(head) = object::<Head, _>(&mut serde_json::Deserializer::from_str(json)) else {
        return T::unreadable(String::new(), unreadable_answer());
    };
    let message = match head.status.as_str() {
        "ok" if head.error.is_some() => None,
        "ok" | "error" => match T::read(json) {
            Ok(row) => return row,
            Err(error) => unfamiliar_message(&error),
        },
        other => Some(unfamiliar("status", other)),
    };
    let error = message.map_or_else(unreadable_answer, |text| {
        ErrorEnvelope::new("invalid_response", &text).error
    });
    T::unreadable(head.input, error)
}

/// Marker for a successfully completed lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub enum Success {
    /// Lookup completed, even if a selected source had no match.
    #[serde(rename = "ok")]
    Ok,
}

impl<'de> Deserialize<'de> for Success {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        match String::deserialize(decoder)?.as_str() {
            "ok" => Ok(Self::Ok),
            "error" => Err(de::Error::custom("expected status ok")),
            other => Err(de::Error::custom(unfamiliar("status", other))),
        }
    }
}

/// A completed search that returned no matching record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub enum NoMatch {
    /// No record on this genome build in the queried release.
    #[serde(rename = "no_match")]
    NoMatch,
}

impl<'de> Deserialize<'de> for NoMatch {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        match String::deserialize(decoder)?.as_str() {
            "no_match" => Ok(Self::NoMatch),
            other => Err(de::Error::custom(unfamiliar("status", other))),
        }
    }
}

/// Details of a service refusal or a local failure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Problem {
    /// Machine-readable reason.
    pub code: String,
    /// Diagnostic for the caller.
    pub message: String,
    /// Optional structured context, such as ambiguous candidate IDs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    /// Correlation identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Link to the service's error reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl<'de> Deserialize<'de> for Problem {
    // Every refusal comes in here: alone, in a batch or inside a transcript's row, in the clients
    // and in a web page. So all of them name the other genome build.
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            code: String,
            message: String,
            details: Option<serde_json::Value>,
            request_id: Option<String>,
            docs_url: Option<String>,
            #[serde(flatten)]
            more: Map<String, Value>,
        }

        let wire = Wire::deserialize(decoder)?;
        let mut problem = Self {
            code: wire.code,
            message: wire.message,
            details: wire.details,
            request_id: wire.request_id,
            docs_url: wire.docs_url,
            more: wire.more,
        };
        problem.name_fitting_assembly();
        Ok(problem)
    }
}

impl Problem {
    /// Whether the service failed, rather than refused.
    pub fn is_service_fault(&self) -> bool {
        matches!(
            self.code.as_str(),
            "internal_error" | "service_unavailable" | "timeout"
        )
    }

    /// Whether one input of several failed for a reason other than the input itself. That
    /// includes an answer that can't be read.
    pub fn is_row_fault(&self) -> bool {
        self.code == "invalid_response" || self.is_service_fault()
    }
}

/// Structured diagnostic printed on stderr in JSON mode.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ErrorEnvelope {
    /// Optional service status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Diagnostic body.
    #[serde(deserialize_with = "object")]
    pub error: Problem,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl ErrorEnvelope {
    /// Construct a diagnostic without including raw input or credentials.
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            status: Some("error".into()),
            error: Problem {
                code: code.into(),
                message: message.into(),
                details: None,
                request_id: None,
                docs_url: None,
                more: Map::new(),
            },
            more: Map::new(),
        }
    }
}

/// One outcome at the same position as its input.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum BatchItem<T = AnnotationResult> {
    /// A successful lookup, including an explicit no-match.
    Ok {
        /// Requested result fields.
        #[serde(flatten)]
        result: T,
    },
    /// A refused input. Continue processing the remaining positions.
    Error {
        /// Input as submitted.
        input: String,
        /// The original refusal and its details.
        error: Problem,
        /// Fields that this version doesn't know.
        #[serde(flatten)]
        more: Map<String, Value>,
    },
}

// Which fields of an answer hold parts, whose unknown fields have to be found.
parts! {
    AlleleKey; AsHaplotype; AssemblyInfo; AtPlace; CanonicalHas; NotHeld; OpenWith; SummaryLine open; ClinVarCondition; ClinVarPartner;
    ClinVarStatement; GToCResult location read_as; GeneLocation; GeneNeighbors; GeneOrigins; GeneProtein;
    GeneReason; GeneStatement; GeneTranscript; GeneUse; GnomadGroup; ListedByName; NameLocation;
    NameNote; ParseResult; Problem; ProjectedProtein; SameNumber; SomaticOnly; ServiceLimits; StandsOut; OtherPlace;

    AlsoListed clinvar; OlderCount clinvar; DnaChange clinvar error; NumberedVariant clinvar; GeneVariant name clinvar;
    ClinVarClassification statements; ClinVarSubmission classifications; OnlyTogether combinations;
    ClinVarRecord classifications conditions submissions somatic_only; ClinVarCombination with;
    GeneClassification statements; GeneRecord classifications somatic_only listed_by_name; GeneCount uses; GeneGroup counts top;
    Gene gene_from in_other_genes inherited tumor not_listed without_gene transcripts;
    TranscriptName error note protein location; GeneVariantName protein location;
    ProteinPrediction error; ErrorEnvelope error; ServiceInfo assemblies limits; ReadAs also_listed other_places;
    OtherPlaces first;
    ValidationResult issues read_as; Gnomad highest groups; ProteinProjectionResult protein location read_as;
    AnnotationResult summary nothing_found not_held names clinvar gnomad same_number_on_other_build read_as;
    NormalizeResult allele_key read_as; CToGResult allele_key read_as;
    Reading canonical_has older_count also_listed changes;
    SearchResult variants answer canonical_has older_count also_listed changes readings read_as names clinvar
        same_number_on_other_build;
}
