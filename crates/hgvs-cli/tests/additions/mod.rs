//! Replies from a service that has added a field or a value since this client was built.
//!
//! The tables in `conformance/additions/` change one thing in a good reply. The other
//! languages run the same tables.

use super::{
    annotate::{cli_args_for_request, load_fixture, mutate_value},
    command,
    gene::{add_everywhere, new_fields},
};
use hgvs_loopback::{replay, scripted};
use hgvs_sh::{
    Annotation, AnnotationBatchResponse, AnnotationRequest, BatchItem, BatchRequest,
    CToGBatchResponse, CToGResponse, CToPBatchResponse, CToPResponse, Client, ErrorEnvelope,
    Failure, GToCBatchResponse, GToCResponse, GenePage, GeneResponse, GeneVariant,
    NormalizeBatchResponse, NormalizeResponse, ParseBatchResponse, ParseResponse,
    SearchBatchResponse, SearchResponse, ServiceInfo, Transcripts, ValidationBatchResponse,
    ValidationResponse,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::{fs, path::Path, process::Output};

const EXTRA_FIELDS: &str = include_str!("../../../../conformance/additions/extra-fields.json");
const UNKNOWN_VALUES: &str = include_str!("../../../../conformance/additions/unknown-values.json");

struct Case {
    name: String,
    operation: String,
    request: Value,
    good: Value,
    changed: Value,
    path: Vec<Value>,
    added: Value,
    row: Option<usize>,
    message: Value,
}

fn cases(table: &str) -> Vec<Case> {
    let entries: Vec<Value> = serde_json::from_str(table).unwrap();
    assert!(!entries.is_empty(), "empty table");
    entries
        .into_iter()
        .map(|entry| {
            let good = load_fixture(entry["fixture"].as_str().unwrap());
            let mut changed = good.clone();
            let path = entry["path"].as_array().unwrap();
            mutate_value(
                &mut changed,
                entry["op"].as_str().unwrap_or("set"),
                path,
                entry.get("value"),
            );
            Case {
                name: entry["name"].as_str().unwrap().to_owned(),
                operation: entry["operation"].as_str().unwrap().to_owned(),
                request: entry["request"].clone(),
                good,
                changed,
                path: path.clone(),
                added: entry["value"].clone(),
                row: entry["row"].as_u64().map(|row| row as usize),
                message: entry["message"].clone(),
            }
        })
        .collect()
}

fn run(case: &Case, format: &str, reply: &Value) -> Output {
    let mut args = cli_args_for_request(&case.operation, &case.request);
    args[0] = format!("--format={format}");
    let (out, calls) = replay(command().args(args), 200, &reply.to_string()).unwrap();
    assert_eq!(calls.len(), 1, "{}", case.name);
    out
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    let read = |line: &str| {
        let read: Value = serde_json::from_str(line).unwrap();
        // A name that stands twice in an object would get lost here.
        assert_eq!(read.to_string().len(), line.len(), "{line}");
        read
    };
    let lines = std::str::from_utf8(bytes).unwrap().lines();
    lines.map(read).collect()
}

fn encoded<T: Serialize>(answer: &T) -> Value {
    serde_json::to_value(answer).unwrap()
}

// Ask through the Rust SDK and encode the typed answer.
fn ask(client: &Client, case: &Case) -> Result<Value, Failure> {
    let one = case.request["variant"].as_str();
    let many: Vec<&str> = case.request["variants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    macro_rules! either {
        ($single:ident, $batch:ident) => {
            match one {
                Some(variant) => client.$single(variant).map(|answer| encoded(&answer)),
                None => client
                    .$batch(many)
                    .collect::<Result<Vec<_>, _>>()
                    .map(|rows| encoded(&rows)),
            }
        };
    }
    match case.operation.as_str() {
        "info" => client.info().map(|answer| encoded(&answer)),
        "parse" => either!(parse, parse_batch),
        "validate" => either!(validate, validate_batch),
        "normalize" => either!(normalize, normalize_batch),
        "transcripts" => either!(transcripts, transcripts_batch),
        "g-to-c" => either!(g_to_c, g_to_c_batch),
        "c-to-g" => either!(c_to_g, c_to_g_batch),
        "c-to-p" => either!(c_to_p, c_to_p_batch),
        "search" => either!(search, search_batch),
        "annotate" => {
            let names = |key: &str| -> Option<Vec<String>> {
                serde_json::from_value(case.request[key].clone()).ok()
            };
            let fields =
                names("fields").unwrap_or_else(|| vec!["names".to_owned(), "clinvar".to_owned()]);
            let scope = names("transcripts").map_or(Transcripts::Canonical, Transcripts::list);
            match one {
                Some(variant) => client
                    .annotate(
                        AnnotationRequest::new(variant)
                            .transcripts(scope)
                            .fields(fields),
                    )
                    .map(|answer| encoded(&answer)),
                None => client
                    .annotate_batch(BatchRequest::new(many).transcripts(scope).fields(fields))
                    .collect::<Result<Vec<_>, _>>()
                    .map(|rows| encoded(&rows)),
            }
        }
        other => panic!("unsupported operation {other}"),
    }
}

fn ask_both(case: &Case) -> (Value, Result<Value, Failure>) {
    let replies = [case.good.to_string(), case.changed.to_string()];
    let ((good, changed), calls) = scripted(
        &[(200, replies[0].as_str()), (200, replies[1].as_str())],
        |url| {
            let client = Client::new(url)
                .map_err(std::io::Error::other)?
                .with_batch_size(100.try_into().unwrap());
            Ok((ask(&client, case), ask(&client, case)))
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2, "{}", case.name);
    (good.unwrap(), changed)
}

/// The answers to the good reply with the added field in its own place. Each answer of a list has what
/// stands beside the list, in an object of its own.
fn with_the_field(mut answers: Vec<Value>, case: &Case) -> Vec<Value> {
    let value = Some(&case.added);
    match case.path.as_slice() {
        [first, row, rest @ ..] if first == "results" => {
            let row = usize::try_from(row.as_u64().unwrap()).unwrap();
            mutate_value(&mut answers[row], "set", rest, value);
        }
        [name] if case.request["variants"].is_array() => {
            for answer in &mut answers {
                answer["envelope"] = json!({name.as_str().unwrap(): case.added});
            }
        }
        path => {
            for answer in &mut answers {
                if answer["status"] != "error" {
                    mutate_value(answer, "set", path, value);
                }
            }
        }
    }
    answers
}

#[test]
fn an_added_field_stands_in_the_json_and_changes_nothing_else() {
    let mut wrong = Vec::new();
    for case in cases(EXTRA_FIELDS) {
        for format in ["json", "text", "tsv"] {
            // gnomAD's groups have no place in a table.
            let has_groups =
                [json!(["gnomad"]), json!(["summary"])].contains(&case.request["fields"]);
            if (case.operation == "info" || has_groups) && format == "tsv" {
                continue;
            }
            let good = run(&case, format, &case.good);
            assert!(
                matches!(good.status.code(), Some(0 | 1)),
                "{}: the unchanged reply must be read as {format}",
                case.name
            );
            assert!(!good.stdout.is_empty(), "{}: no answer", case.name);
            let newer = run(&case, format, &case.changed);
            let is_right = if format == "json" {
                (newer.status, &newer.stderr) == (good.status, &good.stderr)
                    && lines(&newer.stdout) == with_the_field(lines(&good.stdout), &case)
            } else {
                newer == good
            };
            if !is_right {
                wrong.push(format!("{} as {format}", case.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}

#[test]
fn an_added_field_comes_through_the_rust_sdk() {
    let mut wrong = Vec::new();
    for case in cases(EXTRA_FIELDS) {
        let (good, newer) = ask_both(&case);
        let list = |answer: Value| match answer {
            Value::Array(rows) => rows,
            one => vec![one],
        };
        let expected = with_the_field(list(good), &case);
        if !newer.is_ok_and(|answer| list(answer) == expected) {
            wrong.push(case.name);
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}

/// In every part of a reply at once, for each kind of answer that a service gave.
#[test]
fn a_field_that_nobody_knows_comes_through_in_every_part() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let recorded = |file: &str| -> Value {
        serde_json::from_slice(&fs::read(root.join(file)).unwrap()).unwrap()
    };
    let read = std::cell::Cell::new(0);
    let see = |example: &str, reply: &Value| {
        assert_known(example, reply);
        let mut newer = reply.clone();
        add_everywhere(&mut newer);
        let (kept, unknown) = read_as_client(example, &newer);
        assert_eq!(unknown, unknown_in(&newer), "{example}");
        assert_eq!(kept, newer, "{example}");
        read.set(read.get() + 1);
    };
    let search = recorded("search/replies.json");
    for build in ["GRCh38", "GRCh37"] {
        for (name, one) in search[build]["single"].as_object().unwrap() {
            if one["http_status"] == 200 {
                see(&format!("search/{name}"), &one["reply"]);
            }
        }
        see(&format!("search/{build}"), &search[build]["paper"]["reply"]);
    }
    for file in ["notes", "listed", "elsewhere"] {
        let recorded = recorded(&format!("{file}/replies.json"));
        see(&format!("search/{file}"), &recorded["search"]["GRCh38"]);
        let annotated = &recorded["annotate"];
        let annotated = annotated.get("GRCh38").unwrap_or(annotated);
        see(&format!("annotate/{file}"), annotated);
    }
    let summaries = recorded("summary/replies.json");
    for (name, answer) in summaries["answers"].as_object().unwrap() {
        see(&format!("annotate/{name}"), &answer["reply"]);
    }
    see("annotate/summaries", &summaries["list"]);
    for file in ["tumor-tiers", "clinvar-evidence", "gnomad", "gnomad-batch"] {
        let example = format!("annotate/{file}.json");
        see(&example, &recorded(&example));
    }
    assert!(read.get() > 60, "read only {} replies", read.get());
}

/// Beside a list stands a field with a name that an answer has too, and in an answer one that stands
/// beside the list. A list in which everything was refused has them as well.
#[test]
fn a_new_field_never_takes_the_place_of_one_that_is_known() {
    let error = json!({"code": "invalid_input", "message": "Refused."});
    let refused = json!({"status": "error", "input": "b", "error": error, "new_field": 1});
    let mut good = load_fixture("normalize/shift-3prime.json");
    let assembly = good.as_object_mut().unwrap().remove("assembly").unwrap();
    good["input"] = "a".into();
    let mut newer = good.clone();
    newer["assembly"] = "new".into();
    newer["envelope"] = 2.into();
    let list =
        |rows: Value| json!({"assembly": assembly, "results": rows, "input": "all"}).to_string();
    let told = |names: &[&str], rows: Value| {
        let args = [&["--json", "normalize"], names].concat();
        let (out, _) = replay(command().args(args), 200, &list(rows)).unwrap();
        lines(&out.stdout)
    };
    let mut answer = good;
    answer["assembly"] = assembly.clone();
    answer["row"] = json!({"assembly": "new", "envelope": 2});
    answer["envelope"] = json!({"input": "all"});
    let mut failed = refused.clone();
    failed["envelope"] = json!({"input": "all"});
    assert_eq!(
        told(&["a", "b"], json!([newer, refused])),
        [answer, failed.clone()]
    );
    assert_eq!(
        told(&["b", "b"], json!([refused, refused])),
        [failed.clone(), failed]
    );
}

#[test]
fn a_field_that_nobody_knows_comes_through_in_a_refusal() {
    let sent = json!({"status": "error", "new_field": 1, "error":
        {"code": "invalid_input", "message": "Refused.", "new_field": {"depth": 1}}});
    let ask = |args: &[&str]| {
        replay(command().args(args), 422, &sent.to_string())
            .unwrap()
            .0
    };
    let out = ask(&["--json", "parse", "x"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(lines(&out.stderr), std::slice::from_ref(&sent));
    let out = ask(&["parse", "x"]);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "invalid_input: Refused.\n"
    );
}

#[test]
fn an_unfamiliar_value_fails_only_its_own_row() {
    for case in cases(UNKNOWN_VALUES) {
        let error = json!({"code": "invalid_response", "message": case.message});
        let out = run(&case, "json", &case.changed);
        assert_eq!(out.status.code(), Some(4), "{}", case.name);
        let (typed_good, typed) = ask_both(&case);
        let Some(row) = case.row else {
            assert!(out.stdout.is_empty(), "{}: printed an answer", case.name);
            let shown = &lines(&out.stderr)[0]["error"];
            assert_eq!(shown["code"], error["code"], "{}", case.name);
            assert_eq!(shown["message"], error["message"], "{}", case.name);
            assert_eq!(encoded(&typed.unwrap_err().body)["error"], error);
            continue;
        };
        let input = case.request["variants"][row].clone();
        let failed_row = json!({"status": "error", "input": input, "error": error});

        let mut expected = lines(&run(&case, "json", &case.good).stdout);
        expected[row] = failed_row.clone();
        assert_eq!(lines(&out.stdout), expected, "{}", case.name);
        let refused = expected
            .iter()
            .enumerate()
            .filter(|(idx, item)| *idx != row && item["status"] == "error")
            .count();
        assert_eq!(
            lines(&out.stderr),
            [json!({"failed": refused, "faults": 1})],
            "{}",
            case.name
        );

        let mut expected = typed_good;
        expected[row] = failed_row;
        assert_eq!(typed.unwrap(), expected, "{}", case.name);
    }
}

/// A reply that the client has read, as its answers.
trait Answers {
    /// The fields of each answer that the client doesn't know.
    fn unknown(self) -> Vec<Value>;
}

macro_rules! answers {
    ($($single:ident $batch:ident;)*) => {$(
        impl Answers for $single {
            fn unknown(mut self) -> Vec<Value> {
                let found = self.result.unknown();
                assert_eq!(self.result.take_unknown(), found);
                assert!(self.result.unknown().is_empty());
                vec![found.into()]
            }
        }

        impl Answers for $batch {
            fn unknown(self) -> Vec<Value> {
                let items = self.into_items().into_iter();
                let items = items.map(|item| match item {
                    BatchItem::Ok { result } => result.unknown(),
                    BatchItem::Error { error, more, .. } => {
                        ErrorEnvelope { status: None, error, more }.unknown()
                    }
                });
                items.map(Value::from).collect()
            }
        }
    )*};
}

answers! {
    Annotation AnnotationBatchResponse;
    CToGResponse CToGBatchResponse;
    CToPResponse CToPBatchResponse;
    GToCResponse GToCBatchResponse;
    NormalizeResponse NormalizeBatchResponse;
    ParseResponse ParseBatchResponse;
    SearchResponse SearchBatchResponse;
    ValidationResponse ValidationBatchResponse;
}

impl Answers for ServiceInfo {
    fn unknown(self) -> Vec<Value> {
        vec![ServiceInfo::unknown(&self).into()]
    }
}

/// The new fields of a value, each inside the part that it stands in. A list has `{}` for an entry
/// without one.
fn only_new(value: &Value) -> Value {
    let is_empty = |one: &Value| one.as_object().is_some_and(Map::is_empty);
    match value {
        Value::Object(fields) => {
            let fields = fields.iter().filter_map(|(name, value)| {
                let value = match name.as_str() {
                    // Their names are data.
                    "releases" | "details" => return None,
                    "more" if fields.contains_key("about") => return None,
                    name if new_fields().contains_key(name) => value.clone(),
                    _ => only_new(value),
                };
                let has_none = match &value {
                    Value::Array(all) => all.iter().all(is_empty),
                    one => is_empty(one),
                };
                (!has_none).then(|| (name.clone(), value))
            });
            Value::Object(fields.collect())
        }
        Value::Array(all) => all.iter().map(only_new).collect(),
        _ => json!({}),
    }
}

/// The new fields that the client has to find in each answer of a reply.
fn unknown_in(reply: &Value) -> Vec<Value> {
    let Some(rows) = reply["results"].as_array() else {
        return vec![only_new(reply)];
    };
    let mut beside = reply.clone();
    beside.as_object_mut().unwrap().remove("results");
    let mut beside = only_new(&beside);
    let shared = beside.as_object_mut().unwrap().remove("not_held");
    let row = |row: &Value| {
        let is_refused = row["status"] == "error";
        let mut row = only_new(row);
        // Each answer has what the whole list shares, so the new fields in it stand there.
        if let Some(shared) = shared.clone().filter(|_| !is_refused) {
            row["not_held"] = shared;
        }
        if beside != json!({}) {
            row["envelope"] = beside.clone();
        }
        row
    };
    rows.iter().map(row).collect()
}

/// A reply as the client reads it, and the fields that the client doesn't know in each of its answers.
fn read<T: DeserializeOwned + Serialize + Answers>(reply: &Value) -> (Value, Vec<Value>) {
    let read: T = serde_json::from_value(reply.clone()).unwrap();
    (encoded(&read), read.unknown())
}

fn reread<T: DeserializeOwned + Serialize>(reply: &Value) -> Value {
    encoded(&serde_json::from_value::<T>(reply.clone()).unwrap())
}

fn assert_known(example: &str, reply: &Value) {
    let (kept, unknown) = read_as_client(example, reply);
    assert_eq!(&kept, reply, "{example}");
    assert!(
        unknown.iter().all(|one| *one == json!({})),
        "{example}: {unknown:?}"
    );
}

fn read_as_client(example: &str, reply: &Value) -> (Value, Vec<Value>) {
    let (folder, file) = example.split_once(['/', '\\']).unwrap();
    let batch = reply.get("results").is_some();
    match (folder, batch) {
        ("info", _) => read::<ServiceInfo>(reply),
        ("annotate" | "transcripts" | "first-lookup", false) => read::<Annotation>(reply),
        ("annotate" | "transcripts", true) => read::<AnnotationBatchResponse>(reply),
        ("search", false) => read::<SearchResponse>(reply),
        ("search", true) => read::<SearchBatchResponse>(reply),
        ("parse", false) => read::<ParseResponse>(reply),
        ("parse", true) => read::<ParseBatchResponse>(reply),
        ("validate", false) => read::<ValidationResponse>(reply),
        ("validate", true) => read::<ValidationBatchResponse>(reply),
        ("normalize", false) => read::<NormalizeResponse>(reply),
        ("normalize", true) => read::<NormalizeBatchResponse>(reply),
        ("map", false) if file.starts_with("to-transcript") => read::<GToCResponse>(reply),
        ("map", true) if file.starts_with("to-transcript") => read::<GToCBatchResponse>(reply),
        ("map", false) if file.starts_with("to-genome") => read::<CToGResponse>(reply),
        ("map", true) if file.starts_with("to-genome") => read::<CToGBatchResponse>(reply),
        ("map", false) if file.starts_with("protein") => read::<CToPResponse>(reply),
        ("map", true) if file.starts_with("protein") => read::<CToPBatchResponse>(reply),
        _ => panic!("no reply type for {example}"),
    }
}

#[test]
fn every_example_holds_only_fields_the_client_knows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let mut read = 0;
    for folder in fs::read_dir(&root).unwrap() {
        let folder = folder.unwrap().path();
        // The table of classifications and the transport cases hold no service reply. The recorded
        // searches are one file of many replies, and
        // `search::json_holds_every_answer_and_refusal_as_the_service_gave_it` reads it. The genes
        // are such a file too, and the next test reads it. The test after that reads the notes and
        // the names that ClinVar lists in another record, and the test with new fields the summaries.
        let read_elsewhere = [
            "additions",
            "elsewhere",
            "files",
            "filter",
            "gene",
            "listed",
            "notes",
            "search",
            "summary",
            "transport",
        ];
        if !folder.is_dir() || read_elsewhere.iter().any(|name| folder.ends_with(name)) {
            continue;
        }
        for file in fs::read_dir(&folder).unwrap() {
            let file = file.unwrap().path();
            if file.ends_with("first-lookup/request.json") || file.ends_with("refusals.json") {
                continue;
            }
            let example = file.strip_prefix(&root).unwrap().to_str().unwrap();
            let reply: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert_known(example, &reply);
            let mut newer = reply.clone();
            if folder.ends_with("parse") {
                // The fields of a place and of a change are data there, with any name.
                newer["new_field"] = json!(true);
            } else {
                add_everywhere(&mut newer);
            }
            let unknown = unknown_in(&newer);
            assert_eq!(
                read_as_client(example, &newer),
                (newer, unknown),
                "{example}"
            );
            read += 1;
        }
    }
    assert!(read > 30, "read only {read} examples");
}

#[test]
fn the_recorded_notes_and_names_hold_only_fields_the_client_knows() {
    for (file, lookups) in [
        ("notes", &["annotate"][..]),
        ("listed", &["annotate", "clinvar"]),
    ] {
        let path = format!("../../conformance/{file}/replies.json");
        let recorded = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(path));
        let recorded: Value = serde_json::from_slice(&recorded.unwrap()).unwrap();
        for build in ["GRCh38", "GRCh37"] {
            for lookup in lookups {
                assert_known(&format!("annotate/{file}"), &recorded[lookup][build]);
            }
            assert_known(&format!("search/{file}"), &recorded["search"][build]);
        }
    }
}

/// A reply about a gene as the client reads it, and the fields that the client doesn't know in it.
fn read_as_gene(reply: &Value) -> (Value, Value) {
    if reply.get("error").is_some() {
        return (reread::<ErrorEnvelope>(reply), json!({}));
    }
    if reply.get("rows").is_none() {
        let read: GeneResponse = serde_json::from_value(reply.clone()).unwrap();
        let mut kept = encoded(&read);
        // The name as it was typed. The service doesn't send it, and the client fills it in later.
        let typed = kept.as_object_mut().unwrap().remove("input");
        assert_eq!(typed, Some(json!("")));
        return (kept, read.result.unknown().into());
    }
    let read: GenePage = serde_json::from_value(reply.clone()).unwrap();
    let mut unknown = read.more.clone();
    let rows: Vec<_> = read.rows.iter().map(GeneVariant::unknown).collect();
    if rows.iter().any(|row| !row.is_empty()) {
        unknown.insert("rows".into(), json!(rows));
    }
    (encoded(&read), unknown.into())
}

#[test]
fn every_reply_about_changes_without_a_record_of_their_own_comes_through() {
    let file = &super::elsewhere::RECORDED;
    let told = |reply: &Value| -> Vec<Value> {
        let rows = reply["results"].as_array().unwrap().iter();
        rows.map(|row| json!([row["clinvar"], row["read_as"], row["changes"]]))
            .collect()
    };
    let annotated = &file["annotate"];
    assert_eq!(
        told(&reread::<AnnotationBatchResponse>(annotated)),
        told(annotated)
    );
    for (build, found) in file["search"].as_object().unwrap() {
        assert_eq!(
            told(&reread::<SearchBatchResponse>(found)),
            told(found),
            "{build}"
        );
    }
}

// About a gene the client keeps a field that it doesn't know. So nothing may get lost, and the
// client has to tell which fields those are. The recorded replies may hold none.
#[test]
fn every_gene_example_holds_only_fields_the_client_knows() {
    let file: Value =
        serde_json::from_str(include_str!("../../../../conformance/gene/replies.json")).unwrap();
    let (mut totals, mut pages) = (0, 0);
    for (address, recorded) in file["replies"].as_object().unwrap() {
        let reply = &recorded["reply"];
        assert_eq!(read_as_gene(reply), (reply.clone(), json!({})), "{address}");
        if recorded["http_status"] != 200 {
            continue;
        }
        let mut newer = reply.clone();
        add_everywhere(&mut newer);
        let (kept, noticed) = read_as_gene(&newer);
        assert_eq!(kept, newer, "{address}");
        assert_eq!(noticed, only_new(&newer), "{address}");
        if address.contains("/variants/") {
            pages += 1;
        } else {
            totals += 1;
        }
    }
    assert!(
        totals > 5 && pages > 5,
        "read {totals} totals and {pages} pages"
    );
}

fn check_schema_objects_open(node: &Value, where_at: &str) {
    let Some(map) = node.as_object() else {
        return;
    };
    if let Some(Value::Object(props)) = map.get("properties") {
        assert_eq!(
            map.get("additionalProperties"),
            Some(&json!(true)),
            "{where_at} has properties without additionalProperties: true (missing `more`?)"
        );
        for (name, child) in props {
            check_schema_objects_open(child, &format!("{where_at}.{name}"));
        }
    }
    if let Some(items) = map.get("items") {
        check_schema_objects_open(items, &format!("{where_at}[]"));
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(Value::Array(branches)) = map.get(key) {
            for (idx, branch) in branches.iter().enumerate() {
                check_schema_objects_open(branch, &format!("{where_at}[{key}:{idx}]"));
            }
        }
    }
    if let Some(Value::Object(defs)) = map.get("$defs") {
        for (name, def) in defs {
            check_schema_objects_open(def, &format!("{where_at}/$defs/{name}"));
        }
    }
}

fn deref<'a>(node: &'a Value, defs: &'a Map<String, Value>) -> &'a Value {
    let Some(target) = node.get("$ref").and_then(Value::as_str) else {
        return node;
    };
    let name = target
        .strip_prefix("#/$defs/")
        .unwrap_or_else(|| panic!("unexpected $ref {target}"));
    defs.get(name)
        .unwrap_or_else(|| panic!("missing $defs entry {name}"))
}

fn non_null_branches(node: &Value) -> Option<Vec<&Value>> {
    let branches = node
        .get("oneOf")
        .or_else(|| node.get("anyOf"))
        .and_then(Value::as_array)?;
    let kept: Vec<_> = branches
        .iter()
        .filter(|b| b.get("type") != Some(&json!("null")))
        .collect();
    Some(kept)
}

fn is_empty_unknown(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.is_empty(),
        Value::Array(items) => items.iter().all(is_empty_unknown),
        _ => false,
    }
}

/// Build a synthetic JSON value from a schema node, putting a unique unknown probe into every
/// object with `properties`, and return `(sample, expected_unknown)`.
fn synth_from_schema(
    node: &Value,
    defs: &Map<String, Value>,
    pass: usize,
    next_probe: &mut usize,
    max_branches: &mut usize,
) -> (Value, Value) {
    let node = deref(node, defs);
    if let Some(val) = node.get("const") {
        return (val.clone(), json!({}));
    }
    if let Some(Value::Array(vals)) = node.get("enum") {
        return (vals[0].clone(), json!({}));
    }
    if let Some(branches) = non_null_branches(node) {
        *max_branches = (*max_branches).max(branches.len());
        return synth_from_schema(
            branches[pass % branches.len()],
            defs,
            pass,
            next_probe,
            max_branches,
        );
    }
    let kind = match node.get("type") {
        Some(Value::String(kind)) => Some(kind.as_str()),
        Some(Value::Array(kinds)) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|k| *k != "null"),
        _ => None,
    };
    match kind {
        None => (json!({"k": 1}), json!({})),
        Some("string") => (json!("a"), json!({})),
        Some("integer") => {
            let min = node.get("minimum").and_then(Value::as_i64).unwrap_or(0);
            (json!(min.max(1)), json!({}))
        }
        Some("number") => (json!(0.5), json!({})),
        Some("boolean") => (json!(true), json!({})),
        Some("array") => {
            let items = deref(&node["items"], defs);
            let built: Vec<_> = match non_null_branches(items) {
                Some(branches)
                    if branches
                        .iter()
                        .any(|b| deref(b, defs).get("properties").is_some()) =>
                {
                    branches
                        .into_iter()
                        .map(|b| synth_from_schema(b, defs, pass, next_probe, max_branches))
                        .collect()
                }
                _ => vec![synth_from_schema(
                    items,
                    defs,
                    pass,
                    next_probe,
                    max_branches,
                )],
            };
            let (samples, unknowns): (Vec<_>, Vec<_>) = built.into_iter().unzip();
            let unknown = if unknowns.iter().all(is_empty_unknown) {
                json!({})
            } else {
                Value::Array(unknowns)
            };
            (Value::Array(samples), unknown)
        }
        Some("object") => {
            let Some(Value::Object(props)) = node.get("properties") else {
                let string_map = node.get("additionalProperties").and_then(|v| v.get("type"))
                    == Some(&json!("string"));
                let sample = if string_map {
                    json!({"names": "1"})
                } else {
                    json!({"k": 1})
                };
                return (sample, json!({}));
            };
            assert_eq!(node.get("additionalProperties"), Some(&json!(true)));
            *next_probe += 1;
            let probe = *next_probe;
            let key = format!("z_probe_{probe}");
            let mut sample = Map::new();
            let mut unknown = Map::new();
            sample.insert(key.clone(), json!(probe));
            unknown.insert(key, json!(probe));
            for (name, prop) in props {
                let (val, prop_unknown) =
                    synth_from_schema(prop, defs, pass, next_probe, max_branches);
                sample.insert(name.clone(), val);
                if !is_empty_unknown(&prop_unknown) {
                    unknown.insert(name.clone(), prop_unknown);
                }
            }
            (Value::Object(sample), Value::Object(unknown))
        }
        Some(other) => panic!("unsupported schema type {other}"),
    }
}

fn expected_unknown_rows(root_unknown: Value, sample: &Value, is_batch: bool) -> Vec<Value> {
    if !is_batch {
        return vec![root_unknown];
    }
    let mut envelope = root_unknown.as_object().unwrap().clone();
    let rows = envelope.remove("results").unwrap();
    // Each answer has what the whole list shares, so the new fields in it stand there.
    let shared = envelope.remove("not_held");
    let envelope = Value::Object(envelope);
    rows.as_array()
        .unwrap()
        .iter()
        .cloned()
        .enumerate()
        .map(|(at, mut row)| {
            let is_refused = sample["results"][at]["status"] == "error";
            if let Some(shared) = shared.clone().filter(|_| !is_refused) {
                row["not_held"] = shared;
            }
            if !is_empty_unknown(&envelope) {
                row.as_object_mut()
                    .unwrap()
                    .insert("envelope".into(), envelope.clone());
            }
            row
        })
        .collect()
}

fn read_schema_reply(file: &str, reply: &Value) -> (Value, Vec<Value>) {
    match file {
        "info.json" => read::<ServiceInfo>(reply),
        "annotation.json" | "transcripts-response.json" => read::<Annotation>(reply),
        "batch-response.json" | "transcripts-batch-response.json" => {
            read::<AnnotationBatchResponse>(reply)
        }
        "parse-response.json" => read::<ParseResponse>(reply),
        "parse-batch-response.json" => read::<ParseBatchResponse>(reply),
        "validation-response.json" => read::<ValidationResponse>(reply),
        "validation-batch-response.json" => read::<ValidationBatchResponse>(reply),
        "normalize-response.json" => read::<NormalizeResponse>(reply),
        "normalize-batch-response.json" => read::<NormalizeBatchResponse>(reply),
        "search-response.json" => read::<SearchResponse>(reply),
        "search-batch-response.json" => read::<SearchBatchResponse>(reply),
        "g-to-c-response.json" => read::<GToCResponse>(reply),
        "g-to-c-batch-response.json" => read::<GToCBatchResponse>(reply),
        "c-to-g-response.json" => read::<CToGResponse>(reply),
        "c-to-g-batch-response.json" => read::<CToGBatchResponse>(reply),
        "c-to-p-response.json" => read::<CToPResponse>(reply),
        "c-to-p-batch-response.json" => read::<CToPBatchResponse>(reply),
        "error.json" => {
            let mut parsed: ErrorEnvelope = serde_json::from_value(reply.clone()).unwrap();
            let kept = encoded(&parsed);
            let found = parsed.unknown();
            assert_eq!(parsed.take_unknown(), found);
            assert!(parsed.unknown().is_empty());
            (kept, vec![found.into()])
        }
        "gene-response.json" => {
            let mut parsed: GeneResponse = serde_json::from_value(reply.clone()).unwrap();
            let kept = encoded(&parsed);
            let found = parsed.result.unknown();
            assert_eq!(parsed.result.take_unknown(), found);
            assert!(parsed.result.unknown().is_empty());
            (kept, vec![found.into()])
        }
        "gene-variants-response.json" => {
            let (kept, unknown) = read_as_gene(reply);
            (kept, vec![unknown])
        }
        other => panic!("response schema {other} has no Rust type mapped in this test"),
    }
}

/// Walk the generated response schemas — by types, not by examples — put an unknown field into
/// every object with `additionalProperties: true`, and assert that deserializing and `.unknown()`
/// keep and find every single one. Adding a new reply struct tomorrow and forgetting `more` or
/// `parts!` turns this test red.
#[test]
fn every_schema_part_reports_its_unknown_fields() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "json")
                && !path
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .ends_with("-request.json")
        })
        .collect();
    files.sort();
    assert!(
        files.len() >= 22,
        "expected all response schemas, found {}",
        files.len()
    );
    let empty_defs = Map::new();
    let mut total_probes = 0;
    for path in files {
        let name = path.file_name().unwrap().to_str().unwrap();
        let schema: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        check_schema_objects_open(&schema, name);
        let defs = schema
            .get("$defs")
            .and_then(Value::as_object)
            .unwrap_or(&empty_defs);
        let is_batch = schema
            .get("properties")
            .and_then(Value::as_object)
            .is_some_and(|props| props.contains_key("results"));
        let mut pass = 0;
        let mut max_branches = 1;
        while pass < max_branches {
            let mut next_probe = 0;
            let (sample, root_unknown) =
                synth_from_schema(&schema, defs, pass, &mut next_probe, &mut max_branches);
            assert!(next_probe > 0, "{name} pass {pass} placed no probes");
            let expected = expected_unknown_rows(root_unknown, &sample, is_batch);
            let (kept, found) = read_schema_reply(name, &sample);
            assert_eq!(kept, sample, "{name} pass {pass}: round-trip dropped data");
            assert_eq!(
                found, expected,
                "{name} pass {pass}: unknown() missed a part"
            );
            total_probes += next_probe;
            pass += 1;
        }
    }
    assert!(
        total_probes > 200,
        "expected deep coverage across all schemas, placed only {total_probes} probes"
    );
}

fn recorded(operation: &str, fixture: &str) -> Case {
    let good = load_fixture(fixture);
    Case {
        name: fixture.into(),
        operation: operation.into(),
        request: json!({"variant": good["input"]}),
        good,
        changed: Value::Null,
        path: vec![],
        added: Value::Null,
        row: None,
        message: Value::Null,
    }
}

fn check_recording(case: &Case, words: &[&[&str]]) {
    for format in ["text", "tsv"] {
        let out = run(case, format, &case.good);
        let shown = String::from_utf8(out.stdout).unwrap();
        let mut rows = shown.lines();
        if format == "tsv" {
            assert!(rows.next().unwrap().starts_with("input\tstatus\t"));
        } else if case.operation == "search" {
            assert_eq!(rows.next(), Some("ClinVar May 2026"));
            if let Some(all) = case.good["combinations"].as_array() {
                let note = rows.next().unwrap();
                assert!(note.contains(&format!("\tnote: {} ClinVar records of ", all.len())));
            }
        }
        let rows: Vec<_> = rows.collect();
        assert_eq!(rows.len(), words.len(), "{format}: {shown}");
        for (line, expected) in rows.iter().zip(words) {
            for word in *expected {
                assert!(line.contains(word), "{format}: {word} missing in {line}");
            }
        }
    }
    assert_eq!(
        lines(&run(case, "json", &case.good).stdout),
        std::slice::from_ref(&case.good)
    );
}

#[test]
fn recorded_projection() {
    check_recording(
        &recorded("c-to-p", "map/protein-gene.json"),
        &[&["NP_004324.2:p.(Val600Glu)"]],
    );
}

#[test]
fn recorded_wrong_gene() {
    let case = recorded("validate", "validate/wrong-gene.json");
    check_recording(
        &case,
        &[&["NM_004333.6 is a transcript of BRAF, not TP53."]],
    );
    let out = run(&case, "text", &case.good);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("reference unchecked")
    );
}

#[test]
fn recorded_number() {
    check_recording(
        &recorded("search", "search/number.json"),
        &[
            &[
                "rs334",
                "HBB",
                "NM_000518.5:c.20A>C",
                "NP_000509.1:p.(Glu7Ala)",
                "Likely benign",
                "15175",
            ],
            &[
                "rs334",
                "HBB",
                "NM_000518.5:c.20A>T",
                "NP_000509.1:p.(Glu7Val)",
                "Pathogenic",
                "15333",
            ],
        ],
    );
}

/// What `hgvs search` says of a number that only dbSNP lists, or that it merged into another.
#[test]
fn recorded_number_of_dbsnp() {
    for (name, rows) in [
        (
            "number-dbsnp",
            [
                "DYNLRB2-AS1\tNR_120307.1:n.252+87922G>C\tNC_000016.10:g.80440720C>G\tClinVar no match",
                "DYNLRB2-AS1\tNR_120307.1:n.252+87922G>A\tNC_000016.10:g.80440720C>T\tClinVar no match",
            ],
        ),
        (
            "number-merged",
            [
                "NC_000007.14:g.155125952A>G\tClinVar no match",
                "NC_000007.14:g.155125952A>C\tClinVar no match",
            ],
        ),
        (
            "number-dbsnp-record",
            [
                "HIF1AN\tNM_017902.3:c.121C>G\tNP_060372.2:p.(Pro41Ala)\tNC_000010.11:g.100536079C>G\tClinVar 4683534",
                "HIF1AN\tNM_017902.3:c.121C>T\tNP_060372.2:p.(Pro41Ser)\tNC_000010.11:g.100536079C>T\tClinVar no match",
            ],
        ),
    ] {
        let case = recorded("search", &format!("search/{name}.json"));
        let out = run(&case, "text", &case.good);
        let shown = String::from_utf8(out.stdout).unwrap();
        for row in rows {
            assert!(shown.contains(row), "{row} missing in {shown}");
        }
        assert_eq!(shown.lines().count(), 3, "{shown}");
        let out = run(&case, "tsv", &case.good);
        let shown = String::from_utf8(out.stdout).unwrap();
        for (line, row) in shown.lines().skip(1).zip(rows) {
            let place = row.split('\t').find(|word| word.starts_with("NC_"));
            assert!(line.contains(place.unwrap()), "{row} missing in {line}");
        }
        assert_eq!(shown.lines().count(), 3, "{shown}");
        assert_eq!(
            lines(&run(&case, "json", &case.good).stdout),
            std::slice::from_ref(&case.good)
        );
        rust_recording(case);
    }
}

/// Without a record, a change has to have a name, and a merge has to name the number that was sent.
#[test]
fn damaged_number_of_dbsnp() {
    let mut case = recorded("search", "search/number-dbsnp.json");
    let row = case.good["variants"][0].as_object_mut().unwrap();
    row.remove("hgvs_g");
    row.remove("hgvs_c");
    rejected(case);
    let mut case = recorded("search", "search/number-merged.json");
    retarget(&mut case, "rs113488022");
    rejected(case);
    let mut case = recorded("search", "search/number-merged.json");
    case.good["number"] = json!("rs334");
    rejected(case);
}

#[test]
fn recorded_rust_number() {
    let case = recorded("search", "search/number.json");
    scripted(&[(200, &case.good.to_string())], |url| {
        let client = Client::new(url).unwrap();
        let result = client.search("rs334").unwrap().result;
        assert_eq!(result.kind().to_string(), "number");
        let rows = result.table_lines(true);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].contains(&"NM_000518.5:c.20A>C".to_owned()));
        assert!(rows[1].contains(&"NM_000518.5:c.20A>T".to_owned()));
        Ok(())
    })
    .unwrap();
}

fn rust_recording(case: Case) {
    scripted(&[(200, &case.good.to_string())], |url| {
        let client = Client::new(url).unwrap();
        assert_eq!(ask(&client, &case).unwrap(), case.good);
        Ok(())
    })
    .unwrap();
}

#[test]
fn recorded_rust_gene() {
    rust_recording(recorded("validate", "validate/wrong-gene.json"));
}

#[test]
fn recorded_rust_projection() {
    rust_recording(recorded("c-to-p", "map/protein-gene.json"));
}

#[test]
fn recorded_hundred_names() {
    let mut case = recorded("parse", "parse/mixed-batch.json");
    let mut rows = Vec::new();
    let mut names = Vec::new();
    for number in 1..=100 {
        let mut row = case.good["results"][0].clone();
        let name = format!("NC_000001.11:g.{number}A>T");
        row["input"] = json!(name);
        row["hgvs"] = json!(name);
        row["location"]["point"]["anchor"]["number"] = json!(number);
        rows.push(row);
        names.push(name);
    }
    case.request = json!({"variants":names});
    case.good = json!({"results":rows});
    case.changed = case.good.clone();
    case.changed["results"][49]
        .as_object_mut()
        .unwrap()
        .remove("edit");
    rows[49] = crate::damaged(&names[49]);
    let args = cli_args_for_request("parse", &case.request);
    let (out, calls) = replay(
        command().env("HGVS_BATCH_SIZE", "100").args(args),
        200,
        &case.changed.to_string(),
    )
    .unwrap();
    assert_eq!(calls.len(), 1, "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(lines(&out.stdout), rows);
    assert_eq!(ask_both(&case).1.unwrap(), json!(rows));
}

fn rejected(mut case: Case) {
    let out = run(&case, "json", &case.good);
    assert_eq!(out.status.code(), Some(4), "{:?}", case.request);
    assert_eq!(lines(&out.stderr)[0]["error"]["code"], "invalid_response");
    let input = case.good["input"].as_str().unwrap();
    case.request = json!({"variants":[input, "bad"]});
    let other = crate::refusal_row("bad", "invalid_input", "Bad name.");
    crate::assert_rows(
        &run(
            &case,
            "json",
            &crate::chunk(&[case.good.clone(), other.clone()]),
        ),
        &[crate::damaged(input), other],
    );
}

#[test]
fn damaged_number_records() {
    let mut case = recorded("search", "search/number.json");
    let rows = &mut case.good["variants"];
    let other = rows[0]["clinvar"].take();
    rows[0]["clinvar"] = rows[1]["clinvar"].take();
    rows[1]["clinvar"] = other;
    rejected(case);
}

fn retarget(case: &mut Case, input: &str) {
    case.good["input"] = json!(input);
    case.request["variant"] = json!(input);
}

#[test]
fn damaged_number_identity() {
    for name in ["rs113488022", "dbSNP: RS 03340", "HBB (rs3340)"] {
        let mut case = recorded("search", "search/number.json");
        retarget(&mut case, name);
        rejected(case);
    }
}

#[test]
fn qualified_number_identity() {
    for name in [
        "rs334",
        "dbSNP: RS 0334",
        "HBB (rs334)",
        "rs３３４",
        "https://www.ncbi.nlm.nih.gov/snp/rs334",
    ] {
        let mut case = recorded("search", "search/number.json");
        retarget(&mut case, name);
        assert_eq!(lines(&run(&case, "json", &case.good).stdout), [case.good]);
    }
}

fn projection(name: &str, transcript: &str) -> Case {
    let mut case = recorded("c-to-p", "map/protein-gene.json");
    retarget(&mut case, &format!("{name}:c.1799T>A"));
    case.good["transcript"] = json!(transcript);
    case
}

#[test]
fn damaged_chromosome() {
    rejected(projection("NC_000007.14(NM_004333)", "NC_000007.14"));
}

#[test]
fn damaged_empty_gene() {
    rejected(projection("NM_004333.6()", "NM_004333.6"));
}

#[test]
fn damaged_dotted_gene() {
    rejected(projection("NM_004333.6(BRAF.1)", "BRAF.1"));
}

#[test]
fn qualified_dotted_gene() {
    for name in ["NM_004333.6(BRAF.1)", "NC_000007.14(NM_004333.6)"] {
        let case = projection(name, "NM_004333.6");
        assert_eq!(lines(&run(&case, "json", &case.good).stdout), [case.good]);
    }
}

#[test]
fn damaged_validation() {
    let mut case = recorded("validate", "validate/wrong-gene.json");
    retarget(&mut case, "NM_004333.6():c.1799T>A");
    case.good["valid"] = json!(true);
    case.good["reference_ok"] = json!(true);
    case.good["issues"] = json!([]);
    rejected(case);
}

#[test]
fn qualified_transcript_name() {
    let mut case = recorded("g-to-c", "map/to-transcript.json");
    for name in ["NM_004333.6(BRAF.1)", "NC_000007.14(NM_004333.6)"] {
        case.good["hgvs_c"] = json!(format!("{name}:c.1799T>A"));
        assert_eq!(
            lines(&run(&case, "json", &case.good).stdout),
            [case.good.clone()]
        );
    }
}

#[test]
fn damaged_number_in_a_link() {
    let mut case = recorded("search", "search/number.json");
    retarget(
        &mut case,
        "https://www.ncbi.nlm.nih.gov/snp/rs113488022#see/rs334",
    );
    rejected(case);
}

mod sources;
