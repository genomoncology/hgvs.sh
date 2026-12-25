//! People join an answer to their own table by the name they sent, so it comes back as typed.

use super::command;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Output, Stdio};

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../../../conformance/", $name, ".json"))
    };
}

/// Every command that takes a list, with an answer of the service.
const COMMANDS: [(&str, &str); 8] = [
    ("parse", fixture!("parse/genomic")),
    ("validate", fixture!("validate/mismatch")),
    ("normalize", fixture!("normalize/shift-3prime")),
    ("transcripts", fixture!("transcripts/overlap")),
    ("g-to-c", fixture!("map/to-transcript")),
    ("c-to-g", fixture!("map/to-genome")),
    ("c-to-p", fixture!("map/protein")),
    ("annotate", fixture!("first-lookup/response")),
];

fn read(answer: &str) -> Value {
    serde_json::from_str(answer).unwrap()
}

/// Give this answer for its own name and refuse every other one. No name comes with spaces.
fn service(answer: &Value, call: &Call) -> (u16, String, Vec<(String, String)>) {
    let asked: Value = serde_json::from_str(&call.body).unwrap();
    let row = |name: &Value| {
        let name = name.as_str().unwrap();
        assert_eq!(name, name.trim());
        if answer["input"] == name {
            return answer.clone();
        }
        let mut refused = super::refusal_row(name, "invalid_input", "This is no name.");
        refused["error"]["details"] = json!({"span": {"start": 4, "end": 6}});
        refused
    };
    if let Some(name) = asked.get("variant") {
        let mut row = row(name);
        let status = if row["status"] == "ok" { 200 } else { 422 };
        if status == 422 {
            row.as_object_mut().unwrap().remove("input");
        }
        return (status, row.to_string(), Vec::new());
    }
    let mut rows: Vec<Value> = asked["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(row)
        .collect();
    let mut reply = json!({});
    for part in ["assembly", "canonical_set", "releases"] {
        if let Some(value) = answer.get(part) {
            reply[part] = value.clone();
        }
        for row in &mut rows {
            row.as_object_mut().unwrap().remove(part);
        }
    }
    reply["results"] = json!(rows);
    (200, reply.to_string(), Vec::new())
}

fn ask(answer: &str, args: &[&str], typed: &str) -> Output {
    let answer = read(answer);
    let (out, _) = serve(
        |call| service(&answer, call),
        |url| {
            let mut child = command()
                .args(["--url", url])
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            child.stdin.take().unwrap().write_all(typed.as_bytes())?;
            child.wait_with_output()
        },
    )
    .unwrap();
    out
}

fn inputs(out: &Output) -> Vec<String> {
    let text = String::from_utf8(out.stdout.clone()).unwrap();
    let rows = text.lines().map(read);
    rows.map(|row| row["input"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn every_command_gives_a_name_back_as_it_was_typed() {
    let mut missed = BTreeMap::new();
    for (name, answer) in COMMANDS {
        let known = read(answer)["input"].as_str().unwrap().to_owned();
        let spaced = format!(" {known} ");
        let alone = ask(answer, &["--json", name, &spaced], "");
        let list = format!(" {known}\r\n{known}\t\n\n{known}\n  not a name\n");
        let listed = ask(answer, &["--json", name, &spaced, "-"], &list);
        let wanted = [
            spaced.clone(),
            format!(" {known}"),
            format!("{known}\t"),
            known,
            "  not a name".to_owned(),
        ];
        let got = [inputs(&alone), inputs(&listed)].concat();
        if got != [&[spaced][..], &wanted].concat() {
            missed.insert(name, got);
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
}

/// A name can end in a tab, as a spreadsheet leaves it, or in a line break.
#[test]
fn a_name_stays_in_its_own_column_of_the_plain_text() {
    let shape = |out: Output| {
        let text = String::from_utf8(out.stdout).unwrap();
        let lines = text.lines();
        lines
            .map(|line| line.split('\t').count())
            .collect::<Vec<_>>()
    };
    let mut broken = Vec::new();
    for (name, answer) in COMMANDS {
        let known = read(answer)["input"].as_str().unwrap().to_owned();
        let clean = shape(ask(answer, &[name, &known], ""));
        assert!(!clean.is_empty(), "{name}");
        for typed in [format!("{known}\t"), format!("{known}\r\n")] {
            let alone = shape(ask(answer, &[name, &typed], ""));
            let listed = shape(ask(answer, &[name, "-"], &typed));
            if alone != clean || listed != clean {
                broken.push((name, typed));
            }
        }
    }
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
fn the_faulty_part_is_counted_in_the_name_as_it_was_typed() {
    let part = |bytes: &[u8]| {
        let refused: Value = serde_json::from_slice(bytes).unwrap();
        let span = &refused["error"]["details"]["span"];
        (span["start"].clone(), span["end"].clone())
    };
    let answer = COMMANDS[0].1;
    // A space that doesn't break has two bytes.
    for (typed, start, end) in [
        ("no name", 4, 6),
        ("  no name ", 6, 8),
        ("\u{a0}no name", 6, 8),
    ] {
        let alone = ask(answer, &["--json", "parse", typed], "");
        assert_eq!(part(&alone.stderr), (json!(start), json!(end)), "{typed:?}");
        let listed = ask(answer, &["--json", "parse", "-"], typed);
        assert_eq!(
            part(&listed.stdout),
            (json!(start), json!(end)),
            "{typed:?}"
        );
    }
}
