#![doc = include_str!("../README.md")]

mod client;
mod core;

pub use client::{
    BatchQueue, Client, ClientOptions, Failure, GeneVariants, OutputFormat, ResolvedSettings,
    RetryPolicy, SettingFailure, SettingOrigin,
};
pub use core::{
    AlleleKey, AlsoListed, Annotation, AnnotationBatchItem, AnnotationBatchResponse,
    AnnotationRequest, AnnotationResult, AsHaplotype, AssemblyInfo, BatchItem, BatchRequest,
    CToGBatchItem, CToGBatchRequest, CToGBatchResponse, CToGRequest, CToGResponse, CToGResult,
    CToPBatchItem, CToPBatchRequest, CToPBatchResponse, CToPRequest, CToPResponse, Candidates,
    CanonicalHas, ClinVar, ClinVarClassification, ClinVarCombination, ClinVarCondition,
    ClinVarPartner, ClinVarRecord, ClinVarStatement, ClinVarSubmission, DnaChange, EditKind,
    ErrorEnvelope, GToCBatchItem, GToCBatchRequest, GToCBatchResponse, GToCRequest, GToCResponse,
    GToCResult, Gene, GeneClassification, GeneCount, GeneGroup, GeneLocation, GeneNeighbors,
    GeneOrigins, GenePage, GeneProtein, GeneReason, GeneRecord, GeneRequest, GeneResponse,
    GeneStatement, GeneTranscript, GeneUse, GeneVariant, GeneVariantName, Gnomad, GnomadGroup,
    GnomadStatus, ListedByName, Misfits, NAMED_ONLY_FIELDS, NameLocation, NameNote, NamePrediction,
    NoMatch, NormalizeBatchItem, NormalizeBatchRequest, NormalizeBatchResponse, NormalizeRequest,
    NormalizeResponse, NormalizeResult, OlderCount, OnlyTogether, OtherAssembly, ParChromosome,
    ParseBatchItem, ParseBatchRequest, ParseBatchResponse, ParseRequest, ParseResponse,
    ParseResult, Prediction, Problem, ProjectedProtein, ProteinPrediction, ProteinProjectionResult,
    ReadAs, Reading, ReferenceCheck, Region, SameNumber, SearchBatchItem, SearchBatchRequest,
    SearchBatchResponse, SearchKind, SearchRequest, SearchResponse, SearchResult, ServiceInfo,
    ServiceLimits, Shift, Strand, Success, TranscriptName, Transcripts, TranscriptsBatchRequest,
    TranscriptsRequest, VALID_FIELDS, ValidationBatchItem, ValidationBatchRequest,
    ValidationBatchResponse, ValidationIssue, ValidationRequest, ValidationResponse,
    ValidationResult, WrongBases, cells, clinvar_month, excerpt, filter, limits, shown_path, table,
    vcf, wants_path,
};
