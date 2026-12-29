//! A service that stands in for the real one, for the tests of the screen and of the whole command.

use hgvs_loopback::{Action, Call, serve_calls};
use hgvs_sh::wants_path;
use serde_json::{Value, json};
use std::{fs, path::Path, sync::LazyLock};

static CASES: LazyLock<Value> = LazyLock::new(|| {
    let text = include_str!("../../../../../conformance/files/service.json");
    serde_json::from_str(text).unwrap()
});

/// What the service has.
fn info() -> Value {
    CASES["tables"][0]["response"].clone()
}

/// An answer about a variant that is made up from its position: every fifth is pathogenic, and a
/// third of them is common, a third rare, and a third not seen.
pub(super) fn made(name: &str, at: usize) -> Value {
    let clinvar = match at % 5 {
        0 => {
            json!({"records": [{"variant_id": at + 1, "classifications": [{"kind": "germline", "text": "Pathogenic", "review_status": "reviewed by expert panel"}]}]})
        }
        _ => json!({"status": "no_match"}),
    };
    let seen = |count: u64, share: f64| {
        let group = json!({"group": "nfe", "allele_count": count, "allele_number": 100_000, "frequency": share, "homozygotes": 0});
        json!({"status": "seen", "allele_count": count, "allele_number": 100_000, "frequency": share, "homozygotes": 0, "highest": group, "groups": [group], "warnings": []})
    };
    let gnomad = match at % 3 {
        0 => json!({"status": "not_seen"}),
        1 => seen(2_000, 0.02),
        _ => seen(40, 0.0004),
    };
    let transcript = |name: &str, is_canonical: bool| {
        json!({"transcript": name, "gene": format!("GENE{}", at % 7), "canonical": is_canonical, "catalog": "refseq", "strand": "+",
        "hgvs_c": format!("{name}:c.{at}G>A"), "consequence": "missense", "so_terms": ["SO:0001583"],
        "protein": {"prediction": "known", "hgvs_p": format!("NP_000001.1:p.(Gly{at}Asp)")},
        "location": {"region": "exon", "number": 1, "total": 9}})
    };
    json!({"input": name, "status": "ok", "hgvs_g": format!("NC_000001.11:g.{at}G>A"), "names_available": 2,
        "names": [transcript("NM_000001.1", true), transcript("NM_000002.1", false)], "clinvar": clinvar, "gnomad": gnomad})
}

/// Leave out what a request doesn't ask for.
fn asked_for(mut row: Value, body: &Value) -> Value {
    let fields = body["fields"].as_array().unwrap().iter();
    let fields: Vec<String> = fields
        .map(|field| field.as_str().unwrap().to_owned())
        .collect();
    let keep = |part: &mut Value, path: &str| {
        let Some(part) = part.as_object_mut() else {
            return;
        };
        let always = [
            "transcript",
            "gene",
            "canonical",
            "hgvs_c",
            "error",
            "variant_id",
            "kind",
            "text",
            "status",
            "prediction",
            "somatic_only",
        ];
        part.retain(|name, _| {
            always.contains(&name.as_str()) || wants_path(&fields, &format!("{path}.{name}"))
        });
    };
    let has = |part: &str| wants_path(&fields, part);
    let Some(parts) = row.as_object_mut() else {
        return row;
    };
    parts.retain(|name, _| match name.as_str() {
        "names" | "clinvar" | "gnomad" => has(name),
        "names_available" => has("names"),
        _ => true,
    });
    if let Some(gnomad) = parts.get_mut("gnomad") {
        keep(gnomad, "gnomad");
    }
    if let Some(names) = parts.get_mut("names").and_then(Value::as_array_mut) {
        if body["transcripts"] == "canonical" {
            names.retain(|name| name["canonical"] == true);
        }
        for name in names {
            keep(name, "names");
            if let Some(protein) = name.get_mut("protein") {
                keep(protein, "names.protein");
            }
        }
    }
    let clinvar = parts.get_mut("clinvar");
    let records = clinvar.and_then(|one| one.get_mut("records")?.as_array_mut());
    for record in records.into_iter().flatten() {
        if has("clinvar.records.submissions")
            && fields.iter().any(|field| field.ends_with("submissions"))
        {
            record["submissions"] = json!([]);
        }
        keep(record, "clinvar.records");
        let entries = record
            .get_mut("classifications")
            .and_then(Value::as_array_mut);
        for entry in entries.into_iter().flatten() {
            keep(entry, "clinvar.records.classifications");
        }
    }
    row
}

/// The reply to a request, with this for each variant.
pub(super) fn reply(call: &Call, one: impl Fn(&str, usize) -> Value) -> Action {
    if call.path.ends_with("/info") {
        let body = info().to_string();
        return Action::Reply { status: 200, body };
    }
    let body: Value = serde_json::from_str(&call.body).unwrap();
    let names = body["variants"].as_array().unwrap().iter();
    let rows: Vec<_> = names
        .map(|name| {
            let name = name.as_str().unwrap();
            // Whatever is sent gets an answer, so that a test can say what it was.
            let at = name.split('|').nth(1).and_then(|at| at.parse().ok());
            let at = at.unwrap_or_default();
            asked_for(one(name, at), &body)
        })
        .collect();
    let mut releases = json!({"names": "test", "clinvar": "2026_May", "gnomad": "4.1 exomes"});
    let asked = body["fields"].to_string();
    let releases_of = releases.as_object_mut().unwrap();
    releases_of.retain(|part, _| asked.contains(&format!("\"{part}")));
    let body = json!({"assembly": body["assembly"], "releases": releases, "results": rows});
    Action::Reply {
        status: 200,
        body: body.to_string(),
    }
}

/// The invented answers of a shared case.
pub(super) fn case(name: &str) -> (String, Value) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/files");
    let read = |path: &str| fs::read_to_string(folder.join(path)).unwrap();
    let [text, replies] = match name {
        "states" | "two_hits" | "pc" => [format!("{name}.vcf"), format!("{name}.json")],
        _ => [
            format!("{name}/variants.vcf"),
            format!("{name}/replies.json"),
        ],
    }
    .map(|path| read(&path));
    (text, serde_json::from_str(&replies).unwrap())
}

pub(super) fn from_case(replies: &Value) -> impl Fn(&str, usize) -> Value {
    move |name, at| {
        let key = name.strip_suffix("|GRCh38").unwrap_or(name);
        // The case has answers only for the rows that it asks about.
        let Some(mut row) = replies.get(key).cloned() else {
            return made(name, at);
        };
        row["input"] = json!(name);
        if row["status"] == "ok" && row.get("gnomad").is_none() {
            row["gnomad"] = json!({"status": "not_covered", "reason": "Low coverage"});
        }
        row
    }
}

/// Try it with this stand-in. Gives back what came to it.
pub(super) fn with(
    answer: impl FnMut(usize, &Call) -> Action + Send,
    look: impl FnOnce(&str) + Send,
) -> Vec<Call> {
    let run = |url: &str| {
        look(url);
        Ok(())
    };
    serve_calls(answer, run).unwrap().1
}
