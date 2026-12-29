#![doc = include_str!("../README.md")]

// The browser builds the core without the file driver's private entry points.
macro_rules! native_only {
    ($($item:item)*) => { $($item)* };
}

mod client;
#[cfg(windows)]
#[doc(hidden)]
pub use client::{disk_path, same_file};
mod core;

#[cfg(feature = "excel")]
#[doc(hidden)]
pub use client::file_worker;
#[doc(hidden)]
pub use client::rough_time;
pub use client::vcf_stream::{AltEntry, VcfRow, VcfStream};
#[cfg(feature = "excel")]
#[doc(hidden)]
pub use client::{AboutTable, Asking, TableView};
pub use client::{
    BatchQueue, Client, ClientOptions, Failure, GeneVariants, Opened, OutputFormat,
    ResolvedSettings, RetryPolicy, SettingFailure, SettingOrigin,
};
pub use client::{
    BeforeSaving, Cancel, LookUps, LookingUp, PedFile, SaveAs, SaveFormat, SaveWhat, Saved,
    SavingNow, Selection, Vcf, VcfAbout, VcfError, VcfProgress, VcfRows, VcfView, ViewRow,
};
#[cfg(feature = "excel")]
pub use client::{Table, TableCommand, TableError, TableOptions};
#[doc(hidden)]
pub use client::{tsv, vcf_stream};
#[cfg(feature = "excel")]
#[doc(hidden)]
pub use core::excel;
pub use core::vcf::Roles;
pub use core::{
    AlleleKey, AlsoListed, Annotation, AnnotationBatchItem, AnnotationBatchResponse,
    AnnotationRequest, AnnotationResult, AsHaplotype, AssemblyInfo, AtPlace, BatchItem,
    BatchRequest, CToGBatchItem, CToGBatchRequest, CToGBatchResponse, CToGRequest, CToGResponse,
    CToGResult, CToPBatchItem, CToPBatchRequest, CToPBatchResponse, CToPRequest, CToPResponse,
    Candidates, CanonicalHas, ClinVar, ClinVarClassification, ClinVarCombination, ClinVarCondition,
    ClinVarPartner, ClinVarRecord, ClinVarStatement, ClinVarSubmission, DnaChange, EditKind,
    ErrorEnvelope, GToCBatchItem, GToCBatchRequest, GToCBatchResponse, GToCRequest, GToCResponse,
    GToCResult, Gene, GeneClassification, GeneCount, GeneGroup, GeneLocation, GeneNeighbors,
    GeneOrigins, GenePage, GeneProtein, GeneReason, GeneRecord, GeneRequest, GeneResponse,
    GeneStatement, GeneTranscript, GeneUse, GeneVariant, GeneVariantName, Gnomad, GnomadGroup,
    GnomadStatus, ListedByName, Misfits, NAMED_ONLY_FIELDS, NameLocation, NameNote, NamePrediction,
    NoMatch, NormalizeBatchItem, NormalizeBatchRequest, NormalizeBatchResponse, NormalizeRequest,
    NormalizeResponse, NormalizeResult, NotHeld, NumberedVariant, OlderCount, OnlyTogether,
    OpenWith, OtherAssembly, OtherPlace, OtherPlaces, ParChromosome, ParseBatchItem,
    ParseBatchRequest, ParseBatchResponse, ParseRequest, ParseResponse, ParseResult, Prediction,
    Problem, ProjectedProtein, ProteinPrediction, ProteinProjectionResult, ReadAs, Reading,
    ReferenceCheck, Region, SameNumber, SearchBatchItem, SearchBatchRequest, SearchBatchResponse,
    SearchKind, SearchRequest, SearchResponse, SearchResult, ServiceInfo, ServiceLimits, Shift,
    SomaticOnly, StandsOut, Strand, Success, SummaryLine, TranscriptName, Transcripts,
    TranscriptsBatchRequest, TranscriptsRequest, VALID_FIELDS, ValidationBatchItem,
    ValidationBatchRequest, ValidationBatchResponse, ValidationIssue, ValidationRequest,
    ValidationResponse, ValidationResult, WrongBases, cells, clinvar_month, excerpt, filter,
    limits, shown_path, table, vcf, wants_path,
};
#[doc(hidden)]
pub use core::{Apart, Aside, Way, grouped};
