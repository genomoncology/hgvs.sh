//! Generate or check the JSON schemas for the client contract.

use hgvs_sh::{
    Annotation, AnnotationBatchResponse, AnnotationRequest, BatchRequest, CToGBatchRequest,
    CToGBatchResponse, CToGRequest, CToGResponse, CToPBatchRequest, CToPBatchResponse, CToPRequest,
    CToPResponse, ErrorEnvelope, GToCBatchRequest, GToCBatchResponse, GToCRequest, GToCResponse,
    GenePage, GeneResponse, NormalizeBatchRequest, NormalizeBatchResponse, NormalizeRequest,
    NormalizeResponse, ParseBatchRequest, ParseBatchResponse, ParseRequest, ParseResponse,
    SearchBatchRequest, SearchBatchResponse, SearchRequest, SearchResponse, ServiceInfo,
    TranscriptsBatchRequest, TranscriptsRequest, ValidationBatchRequest, ValidationBatchResponse,
    ValidationRequest, ValidationResponse,
};
use hgvs_sh::{
    VcfError, VcfProgress, VcfRow,
    vcf::{Choices, DiagramData, Note, NoteCounts, Shown, Unreadables},
};
use schemars::{Schema, schema_for};
use serde_json::{Value, json};
use std::{env, fs, io, path::Path};

fn field<'a>(schema: &'a mut Value, path: &str) -> io::Result<&'a mut Value> {
    schema
        .pointer_mut(path)
        .ok_or_else(|| io::Error::other(format!("Missing schema field {path}")))
}

// Both endpoints decode into Annotation. Only /annotate can request other sources, protein or
// consequence.
fn transcripts(mut schema: Value, batch: bool) -> io::Result<Schema> {
    let defs = field(&mut schema, "/$defs")?
        .as_object_mut()
        .ok_or(io::ErrorKind::InvalidData)?;
    for key in [
        // ReadAs can still refer to ClinVar through also_listed.
        "Gnomad",
        "GnomadGroup",
        "GnomadStatus",
        "SameNumber",
        "NamePrediction",
        "ProteinPrediction",
    ] {
        defs.remove(key);
    }
    let title = if batch {
        "TranscriptsBatchResponse"
    } else {
        "TranscriptsResponse"
    };
    for (path, text) in [
        ("/title", title),
        (
            "/description",
            "Transcript overlaps returned by POST /transcripts.",
        ),
        (
            "/properties/canonical_set/description",
            "Canonical transcript set when the service chooses defaults.",
        ),
        (
            "/properties/releases/description",
            "Release of the names data.",
        ),
        (
            "/$defs/TranscriptName/description",
            "One transcript placement or placement error. Unplaced and non-overlapping rows keep `catalog`, `strand`, `label` and `mane_ensembl` when requested and available.",
        ),
    ] {
        *field(&mut schema, path)? = text.into();
    }
    let name = field(&mut schema, "/$defs/TranscriptName/properties")?
        .as_object_mut()
        .ok_or(io::ErrorKind::InvalidData)?;
    for key in ["protein", "consequence", "so_terms"] {
        name.remove(key);
    }
    let row = if batch {
        let item = field(&mut schema, "/$defs/AnnotationBatchItem")?;
        *field(item, "/description")? =
            "One outcome inside a batch POST /transcripts response.".into();
        field(item, "/oneOf/0")?
    } else {
        &mut schema
    };
    let parts = field(row, "/properties")?
        .as_object_mut()
        .ok_or(io::ErrorKind::InvalidData)?;
    for key in ["clinvar", "gnomad", "same_number_on_other_build"] {
        parts.remove(key);
    }
    *field(row, "/properties/names/description")? =
        "Transcript placements in service order.".into();
    *field(row, "/properties/names_available/description")? =
        "Total overlapping transcripts available.".into();
    field(row, "/required")?
        .as_array_mut()
        .ok_or(io::ErrorKind::InvalidData)?
        .extend([json!("names"), json!("names_available")]);
    Schema::try_from(schema).map_err(io::Error::other)
}

// Local file types describe the JSON returned to callers, including omitted fields.
fn output<T: schemars::JsonSchema>() -> Schema {
    schemars::generate::SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>()
}

fn frame_schema() -> Schema {
    use hgvs_sh::vcf::TableColumn;
    let mut fields = serde_json::Map::new();
    for c in TableColumn::all() {
        let kind = c.values().kind();
        let mut names = vec![c.name().to_string()];
        let meaning = match c {
            TableColumn::Field(f) | TableColumn::Of(f, _) => {
                names.extend(f.owners.iter().map(|o| format!("{}.{}", o.name, f.name)));
                f.meaning
            }
            TableColumn::Only(f) => f.meaning,
        };
        for name in names {
            fields.insert(name, json!({"type":[kind,"null"],"description":meaning}));
        }
    }
    schemars::json_schema!({"title":"VcfColumns","type":"object","properties":fields})
}

fn file_schemas() -> impl Iterator<Item = (&'static str, Schema)> {
    #[cfg(feature = "excel")]
    use hgvs_sh::{TableError, table};
    #[cfg(feature = "excel")]
    let tables = [
        ("table/plan", output::<table::Plan>()),
        ("table/row", output::<table::OneRow>()),
        ("table/rows", output::<Vec<table::OneRow>>()),
        ("table/page", output::<table::Rows>()),
        ("table/reasons", output::<Vec<table::OneReason>>()),
        ("table/differences", output::<Vec<table::Difference>>()),
        ("table/summary", output::<table::Summary>()),
        ("table/saved", output::<table::Saved>()),
        ("table/error", output::<TableError>()),
    ];
    #[cfg(not(feature = "excel"))]
    let tables: [(&str, Schema); 0] = [];
    tables.into_iter().chain([
        ("vcf/columns", frame_schema()),
        ("vcf/row", output::<VcfRow>()),
        ("vcf/allele", output::<Shown>()),
        ("vcf/choices", output::<Choices>()),
        ("vcf/diagram", output::<DiagramData>()),
        ("vcf/note", output::<Note>()),
        ("vcf/note-counts", output::<NoteCounts>()),
        ("vcf/progress", output::<VcfProgress>()),
        ("vcf/unreadable", output::<Unreadables>()),
        ("vcf/error", output::<VcfError>()),
    ])
}

fn main() -> io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let check = env::args().nth(1).as_deref() == Some("--check");
    if !check {
        fs::create_dir_all(dir.join("vcf"))?;
        fs::create_dir_all(dir.join("table"))?;
    }
    for (name, mut schema) in [
        ("info", schema_for!(ServiceInfo)),
        ("annotation-request", schema_for!(AnnotationRequest)),
        ("annotation", schema_for!(Annotation)),
        ("batch-request", schema_for!(BatchRequest)),
        ("batch-response", schema_for!(AnnotationBatchResponse)),
        ("parse-request", schema_for!(ParseRequest)),
        ("parse-response", schema_for!(ParseResponse)),
        ("parse-batch-request", schema_for!(ParseBatchRequest)),
        ("parse-batch-response", schema_for!(ParseBatchResponse)),
        ("validation-request", schema_for!(ValidationRequest)),
        ("validation-response", schema_for!(ValidationResponse)),
        (
            "validation-batch-request",
            schema_for!(ValidationBatchRequest),
        ),
        (
            "validation-batch-response",
            schema_for!(ValidationBatchResponse),
        ),
        ("normalize-request", schema_for!(NormalizeRequest)),
        ("normalize-response", schema_for!(NormalizeResponse)),
        (
            "normalize-batch-request",
            schema_for!(NormalizeBatchRequest),
        ),
        (
            "normalize-batch-response",
            schema_for!(NormalizeBatchResponse),
        ),
        ("transcripts-request", schema_for!(TranscriptsRequest)),
        (
            "transcripts-response",
            transcripts(schema_for!(Annotation).to_value(), false)?,
        ),
        (
            "transcripts-batch-request",
            schema_for!(TranscriptsBatchRequest),
        ),
        (
            "transcripts-batch-response",
            transcripts(schema_for!(AnnotationBatchResponse).to_value(), true)?,
        ),
        ("search-request", schema_for!(SearchRequest)),
        ("search-response", schema_for!(SearchResponse)),
        ("search-batch-request", schema_for!(SearchBatchRequest)),
        ("search-batch-response", schema_for!(SearchBatchResponse)),
        ("gene-response", schema_for!(GeneResponse)),
        ("gene-variants-response", schema_for!(GenePage)),
        ("g-to-c-request", schema_for!(GToCRequest)),
        ("g-to-c-response", schema_for!(GToCResponse)),
        ("g-to-c-batch-request", schema_for!(GToCBatchRequest)),
        ("g-to-c-batch-response", schema_for!(GToCBatchResponse)),
        ("c-to-g-request", schema_for!(CToGRequest)),
        ("c-to-g-response", schema_for!(CToGResponse)),
        ("c-to-g-batch-request", schema_for!(CToGBatchRequest)),
        ("c-to-g-batch-response", schema_for!(CToGBatchResponse)),
        ("c-to-p-request", schema_for!(CToPRequest)),
        ("c-to-p-response", schema_for!(CToPResponse)),
        ("c-to-p-batch-request", schema_for!(CToPBatchRequest)),
        ("c-to-p-batch-response", schema_for!(CToPBatchResponse)),
        ("error", schema_for!(ErrorEnvelope)),
    ]
    .into_iter()
    .chain(file_schemas())
    {
        let reading = if name.starts_with("table/") {
            "A result from the local table reader."
        } else if name.starts_with("vcf/") {
            "A result from the local VCF reader."
        } else if name.ends_with("request") {
            "This schema is closed: send only the fields it lists."
        } else {
            "This schema is open: the service may add fields, so ignore any that it doesn't list. An unfamiliar value in a fixed list is an error, in its own row of a batch."
        };
        schema.insert("$comment".into(), reading.into());
        let path = dir.join(format!("{name}.json"));
        let json = serde_json::to_string_pretty(&schema)? + "\n";
        if check {
            if fs::read_to_string(&path)? != json {
                return Err(io::Error::other(format!("Regenerate {}", path.display())));
            }
        } else {
            fs::write(path, json)?;
        }
    }
    Ok(())
}
