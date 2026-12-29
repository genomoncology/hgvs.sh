//! A gene's totals and all its variants, on the recorded replies of a service.

use super::command;
use flate2::{Compression, write::GzEncoder};
use hgvs_loopback::{Action, Call, serve_calls};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    io::Write,
    process::{Output, Stdio},
    sync::LazyLock,
    time::Duration,
};

static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/gene/replies.json")).unwrap()
});

/// What the service said at this address.
pub(super) fn said(path: &str) -> &'static Value {
    let recorded = &RECORDED["replies"][path];
    assert!(recorded.is_object(), "{path} isn't recorded");
    recorded
}

fn reply(status: u16, body: &Value) -> Action {
    Action::Reply {
        status,
        body: body.to_string(),
    }
}

/// Answer as the service did.
pub(super) fn recorded(call: &Call) -> Action {
    assert_eq!((&*call.method, &*call.body), ("GET", ""));
    let one = said(&call.path);
    let status = one["http_status"].as_u64().unwrap();
    reply(u16::try_from(status).unwrap(), &one["reply"])
}

fn ask(mut service: impl FnMut(&Call) -> Action + Send, args: &[&str]) -> (Output, Vec<String>) {
    let (out, calls) = serve_calls(
        |_, call| service(call),
        |url| {
            let mut command = command();
            command.args(["--url", url]).args(args);
            command.stdin(Stdio::null()).output()
        },
    )
    .unwrap();
    (out, calls.into_iter().map(|call| call.path).collect())
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

fn rows(out: &Output) -> Vec<Value> {
    let lines = text(&out.stdout).lines();
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn error(out: &Output) -> Value {
    let lines: Vec<_> = text(&out.stderr).lines().collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    serde_json::from_str::<Value>(lines[0]).unwrap()["error"].take()
}

/// The rows of the recorded pages, with what the gene says for all of them.
fn expected(typed: &str, build: &str) -> Vec<Value> {
    let totals = &said(&format!("/gene/{typed}?assembly={build}"))["reply"];
    let gene = totals["gene"].as_str().unwrap();
    let mut rows = Vec::new();
    for page in 1..=totals["pages"].as_u64().unwrap() {
        // The recording asked by the name that was typed.
        let page = &said(&format!("/gene/{typed}/variants/{page}?assembly={build}"))["reply"];
        assert_eq!(page["gene"], gene);
        for row in page["rows"].as_array().unwrap() {
            let mut row = row.clone();
            row["input"] = typed.into();
            for shared in ["gene", "assembly", "canonical_set", "releases"] {
                row[shared] = totals[shared].clone();
            }
            rows.push(row);
        }
    }
    rows
}

/// `ASMT` with something else in place of its second page.
fn second_page(instead: impl Fn(Value) -> Action + Send) -> impl FnMut(&Call) -> Action + Send {
    move |call| {
        if call.path.starts_with("/gene/ASMT/variants/2?") {
            instead(said(&call.path)["reply"].clone())
        } else {
            recorded(call)
        }
    }
}

/// What a list of 109 looks like when its second page doesn't belong to it.
fn stops_after_the_first_page(
    instead: impl Fn(Value) -> Action + Send + Sync,
    code: &str,
) -> Value {
    let args = ["--json", "--max-retries", "0", "gene", "ASMT", "--all"];
    let (out, _) = ask(second_page(&instead), &args);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(rows(&out), expected("ASMT", "GRCh38")[..100]);
    let error = error(&out);
    assert_eq!(error["code"], code);
    let message = error["message"].as_str().unwrap();
    let far = " Stopped after 100 of 109 variants of ASMT.";
    assert!(message.ends_with(far), "{message}");
    assert_eq!(error["details"]["completed"], 100);
    assert_eq!(error["details"]["variants"], 109);
    // A person reads the same in words, and a table ends in the same place.
    let args = ["--max-retries", "0", "gene", "ASMT", "--all"];
    let (out, _) = ask(second_page(&instead), &args);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(text(&out.stderr), format!("{code}: {message}\n"));
    // The table has its header, and the text ClinVar's month.
    assert_eq!(text(&out.stdout).lines().count(), 101);
    let args = ["--max-retries", "0", "--tsv", "gene", "ASMT", "--all"];
    let (out, _) = ask(second_page(&instead), &args);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(text(&out.stdout).lines().count(), 101);
    error
}

#[test]
fn one_screen_about_a_gene_comes_from_one_request() {
    let (out, calls) = ask(recorded, &["gene", "H3-3A"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(calls, ["/gene/H3-3A?assembly=GRCh38"]);
    let screen = text(&out.stdout);
    let expected = include_str!("screen.txt");
    assert_eq!(screen, expected);
}

#[test]
fn the_totals_as_json_are_the_services_own() {
    for (path, one) in RECORDED["replies"].as_object().unwrap() {
        let Some((name, build)) = path
            .strip_prefix("/gene/")
            .and_then(|rest| rest.split_once("?assembly="))
        else {
            continue;
        };
        if name.contains('/') || one["http_status"] != 200 {
            continue;
        }
        let (out, _) = ask(recorded, &["--json", "gene", name, "--assembly", build]);
        assert_eq!(out.status.code(), Some(0), "{name}: {}", text(&out.stderr));
        let mut said = one["reply"].clone();
        said["input"] = name.into();
        assert_eq!(rows(&out), [said], "{name}");
    }
}

#[test]
fn all_variants_stand_in_the_services_order_each_once() {
    for (gene, build) in [
        ("H3-3A", "GRCh38"),
        ("ASMT", "GRCh38"),
        ("CRLF2", "GRCh38"),
        ("CRLF2", "GRCh37"),
        ("SMN2", "GRCh37"),
    ] {
        for parallel in ["1", "4"] {
            let args = ["--json", "--parallel", parallel, "gene", gene, "--all"];
            let (out, _) = ask(recorded, &[&args[..], &["--assembly", build]].concat());
            assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
            let gene_said = &said(&format!("/gene/{gene}?assembly={build}"))["reply"];
            let missing = &gene_said["not_listed"];
            let noted: Value = serde_json::from_slice(&out.stderr).unwrap_or(json!({}));
            let noted = noted.get("not_listed").cloned().unwrap_or(json!([]));
            assert_eq!(noted, *missing, "{gene}");
            let rows = rows(&out);
            assert_eq!(rows, expected(gene, build), "{gene} on {build}");
            let seen: HashSet<_> = rows.iter().map(|row| row["hgvs_g"].as_str()).collect();
            assert_eq!(seen.len(), rows.len());
        }
    }
}

#[test]
fn a_table_has_every_variant_and_both_places_on_x_and_y() {
    let (out, _) = ask(recorded, &["--tsv", "gene", "ASMT", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let mut lines = text(&out.stdout)
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let header = lines.next().unwrap();
    let place = |name: &str| header.iter().position(|cell| *cell == name).unwrap();
    let expected = expected("ASMT", "GRCh38");
    let lines: Vec<_> = lines.collect();
    assert_eq!(lines.len(), expected.len());
    for (cells, row) in lines.iter().zip(&expected) {
        assert_eq!(cells.len(), header.len());
        assert_eq!(cells[place("hgvs_g")], row["hgvs_g"]);
        assert_eq!(cells[place("hgvs_g_on_y")], row["hgvs_g_on_y"]);
        assert_eq!(cells[place("hgvs_c")], row["name"]["hgvs_c"]);
        assert_eq!(cells[place("more")], "");
        let id = &row["clinvar"]["variant_id"];
        assert_eq!(cells[place("clinvar.variant_id")], id.to_string());
    }
}

#[test]
fn a_line_names_the_variant_and_the_use_of_a_tumor_tier() {
    let (out, _) = ask(recorded, &["gene", "H3-3A", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let lines: Vec<_> = text(&out.stdout).lines().collect();
    assert_eq!((lines.len(), lines[0]), (63, "ClinVar May 2026"));
    let tier = lines.iter().find(|line| line.contains("Tier I")).unwrap();
    assert!(tier.contains("for diagnosis"), "{tier}");
}

#[test]
fn a_renamed_gene_shows_both_names() {
    let (out, _) = ask(recorded, &["gene", "H4-16"]);
    let screen = text(&out.stdout);
    assert!(
        screen.starts_with("H4-16 is called H4C16 here\n"),
        "{screen}"
    );
    // The pages are asked for by the service's own name.
    let own = |call: &Call| {
        let path = call.path.replace("/gene/H4C16/", "/gene/H4-16/");
        recorded(&Call {
            path,
            ..call.clone()
        })
    };
    let (out, calls) = ask(own, &["--json", "gene", "H4-16", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(calls[1], "/gene/H4C16/variants/1?assembly=GRCh38");
    assert_eq!(rows(&out), expected("H4-16", "GRCh38"));
}

#[test]
fn a_gene_without_a_variant_is_an_answer_with_its_transcripts() {
    for (gene, transcript) in [("OR4F29", "NM_001005221.2"), ("KRT87P", "NR_146088.1")] {
        let (out, _) = ask(recorded, &["gene", gene]);
        assert_eq!(out.status.code(), Some(0));
        let screen = text(&out.stdout);
        let first = format!("{gene}\n0 variants in ClinVar, release 2026_May, on GRCh38\n");
        assert!(screen.starts_with(&first), "{screen}");
        assert!(screen.contains(transcript), "{screen}");
        assert!(!screen.contains("--all"), "{screen}");
        for format in ["text", "json", "tsv"] {
            let (out, calls) = ask(recorded, &["--format", format, "gene", gene, "--all"]);
            assert_eq!(out.status.code(), Some(0));
            let header = usize::from(format == "tsv");
            assert_eq!(text(&out.stdout).lines().count(), header);
            assert_eq!(calls.len(), 1, "there is no page to ask for");
        }
    }
}

#[test]
fn a_gene_without_a_default_transcript_names_the_ones_it_has() {
    let args = ["gene", "CRLF2", "--assembly", "GRCh37"];
    let (out, _) = ask(recorded, &args);
    let screen = text(&out.stdout);
    let only = &said("/gene/CRLF2?assembly=GRCh37")["reply"]["transcripts"][0];
    let name = only["transcript"].as_str().unwrap();
    assert!(
        screen.contains(&format!("\nTranscripts\n  {name}")),
        "{screen}"
    );
    assert!(!screen.contains("--json lists"), "{screen}");
    // Of very many it names the first, in the service's order, and counts the others.
    let many = |call: &Call| {
        let mut body = said(&call.path)["reply"].clone();
        body["transcripts"] = (1..=13)
            .map(|number| {
                let mut one = only.clone();
                one["transcript"] = format!("NM_{number}.1").into();
                one
            })
            .collect();
        reply(200, &body)
    };
    let (out, _) = ask(many, &args);
    let screen = text(&out.stdout);
    let (_, list) = screen.split_once("\nTranscripts\n").unwrap();
    let list: Vec<_> = list.lines().take_while(|line| !line.is_empty()).collect();
    assert_eq!(list.len(), 11, "{screen}");
    for (at, line) in list.iter().take(10).enumerate() {
        assert!(line.starts_with(&format!("  NM_{}.1", at + 1)), "{line}");
    }
    assert_eq!(list[10], "  3 more, which --json lists");
}

#[test]
fn each_reason_for_a_record_that_is_not_listed_has_words() {
    let (out, _) = ask(recorded, &["gene", "SMN2", "--assembly", "GRCh37"]);
    let wanted = "\nNot listed\n  46 have no exact place, as is usual for gains and losses of long stretches\n  3 have an exact name in ClinVar but no place, so look them up by their names\n\n";
    let screen = text(&out.stdout);
    assert!(screen.contains(wanted), "{screen}");

    // The service has these two for RAG1, and nobody recorded it. The last one is made up.
    let others = |call: &Call| {
        let mut body = said(&call.path)["reply"].clone();
        body["not_listed"] = json!([
            {"reason": "as_haplotype", "variants": 1},
            {"reason": "as_haplotype", "variants": 2},
            {"reason": "only_by_name", "variants": 1},
            {"reason": "a_later_one", "variants": 4},
        ]);
        reply(200, &body)
    };
    let (out, _) = ask(others, &["gene", "SMN2", "--assembly", "GRCh37"]);
    let wanted = "\nNot listed\n  1 is in ClinVar as a haplotype of that change alone, so look it up by its name\n  2 are in ClinVar as haplotypes of one change alone, so look them up by their names\n  1 has an exact name in ClinVar but no place, so look it up by its name\n  4 are left out with the reason a_later_one\n\n";
    let screen = text(&out.stdout);
    assert!(screen.contains(wanted), "{screen}");
}

#[test]
fn an_empty_list_says_only_what_is_true() {
    let says = |gene: &str| {
        let (out, _) = ask(recorded, &["gene", gene, "--all"]);
        assert_eq!(out.status.code(), Some(0));
        text(&out.stderr).to_owned()
    };
    // Its records have no exact place, and the screen says so.
    assert_eq!(
        says("OR4F29"),
        "There is no variant to list. hgvs gene OR4F29 says why.\n"
    );
    assert_eq!(says("KRT87P"), "ClinVar has no record for KRT87P.\n");
}

/// A list without them would pass for all that ClinVar has.
#[test]
fn a_list_says_what_it_lacks_when_quiet_too() {
    let service = |call: &Call| {
        let one = said(&call.path);
        let mut body = one["reply"].clone();
        if !call.path.contains("/variants/") {
            body["not_listed"] = json!([{"reason": "no_exact_place", "variants": 3}, {"reason": "limit_exceeded", "variants": 1}]);
        }
        reply(200, &body)
    };
    for quiet in [&[][..], &["-q"]] {
        let args = [quiet, &["gene", "H3-3A", "--all"]].concat();
        let (out, _) = ask(service, &args);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(
            text(&out.stderr),
            "4 of ClinVar's records for H3-3A aren't in this list. hgvs gene H3-3A says why.\n"
        );
        let (out, _) = ask(service, &[&args[..], &["--json"]].concat());
        assert_eq!(
            serde_json::from_str::<Value>(text(&out.stderr)).unwrap(),
            json!({"not_listed": [{"reason": "no_exact_place", "variants": 3}, {"reason": "limit_exceeded", "variants": 1}]})
        );
    }
}

#[test]
fn a_command_to_run_next_asks_for_the_same_build() {
    let file = std::env::temp_dir().join(format!("hgvs-gene-{}.toml", std::process::id()));
    std::fs::write(&file, "[profiles.older]\nassembly = \"GRCh37\"\n").unwrap();
    let file = file.to_str().unwrap();
    // The build can come from the line itself, or from a profile that the line names.
    let ways: [&[&str]; 3] = [
        &["--assembly", "GRCh37"],
        &["--config", file, "--profile", "older"],
        &["--assembly", "GRCh38"],
    ];
    for way in ways {
        let build = if way[1] == "GRCh38" {
            "GRCh38"
        } else {
            "GRCh37"
        };
        let empty = |call: &Call| {
            assert!(call.path.ends_with(build), "{}", call.path);
            let mut body = said("/gene/OR4F29?assembly=GRCh38")["reply"].clone();
            body["assembly"] = build.into();
            reply(200, &body)
        };
        let (out, _) = ask(empty, &[&["gene", "OR4F29", "--all"], way].concat());
        let next = format!("hgvs gene OR4F29 --assembly {build} says why.\n");
        let list = text(&out.stderr);
        assert!(list.ends_with(&next), "{way:?} {list}");
        let (out, _) = ask(recorded, &[&["gene", "CRLF2"], way].concat());
        let next = format!("\n  hgvs gene CRLF2 --all --assembly {build}\n");
        let screen = text(&out.stdout);
        assert!(screen.ends_with(&next), "{way:?} {screen}");
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn a_rate_limit_in_the_middle_of_a_list_exits_with_3() {
    let busy = json!({"error": {"code": "rate_limited", "message": "Too many requests."}});
    let args = ["--json", "--max-retries", "0", "gene", "ASMT", "--all"];
    let (out, _) = ask(second_page(|_| reply(429, &busy)), &args);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(rows(&out).len(), 100);
    assert_eq!(error(&out)["details"]["completed"], 100);
}

#[test]
fn a_table_of_totals_is_refused_before_any_request() {
    let (out, calls) = ask(recorded, &["--tsv", "gene", "H3-3A"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty() && calls.is_empty());
    let error = error(&out);
    assert_eq!(error["code"], "usage");
    assert!(error["message"].as_str().unwrap().contains("--all"));
}

#[test]
fn an_unknown_name_an_older_service_and_one_without_lists_differ() {
    let (out, _) = ask(recorded, &["--json", "gene", "NOTAGENE"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(error(&out)["code"], "gene_not_found");
    let no_lists = json!({"error": {"code": "source_unavailable", "message": "This service has no gene lists."}});
    for all in [&[][..], &["--all"]] {
        let args = [&["--json", "gene", "H3-3A"], all].concat();
        let (out, _) = ask(|_| reply(422, &no_lists), &args);
        assert_eq!(out.status.code(), Some(4));
        assert_eq!(error(&out)["code"], "source_unavailable");
        let (out, _) = ask(|_| reply(404, &said("/no-such-address")["reply"]), &args);
        assert_eq!(out.status.code(), Some(4));
        let error = error(&out);
        assert_eq!(error["code"], "not_found_route");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("no gene lists yet"), "{message}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn a_name_goes_out_as_one_part_of_the_address() {
    let (_, calls) = ask(|_| reply(404, &json!({})), &["gene", " A/B?c "]);
    assert_eq!(calls, ["/gene/A%2FB%3Fc?assembly=GRCh38"]);
    for name in ["", " ", ".", ".."] {
        let (out, calls) = ask(recorded, &["gene", name]);
        assert_eq!(out.status.code(), Some(1), "{name:?}");
        assert!(calls.is_empty(), "{name:?}");
    }
}

#[test]
fn a_release_that_changes_on_the_second_page_ends_the_list() {
    let error = stops_after_the_first_page(
        |mut page| {
            page["releases"]["clinvar"] = "2026_June".into();
            reply(200, &page)
        },
        "list_changed",
    );
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("from ClinVar 2026_May to 2026_June"),
        "{message}"
    );
}

#[test]
fn another_list_under_the_same_release_ends_it_too() {
    type Change = fn(&mut Value);
    let first = said("/gene/ASMT/variants/1?assembly=GRCh38")["reply"]["rows"][0].clone();
    let changes: [Change; 3] = [
        |page| page["canonical_set"] = "another".into(),
        |page| page["gene"] = "ASMTL".into(),
        |page| {
            page["variants"] = 108.into();
            page["rows"].as_array_mut().unwrap().pop();
        },
    ];
    for change in changes {
        let changed = |mut page: Value| {
            change(&mut page);
            reply(200, &page)
        };
        stops_after_the_first_page(changed, "list_changed");
    }
    // A variant of the first page comes again, so one of the others is missing.
    let repeats = |mut page: Value| {
        page["rows"][3] = first.clone();
        reply(200, &page)
    };
    stops_after_the_first_page(repeats, "list_changed");
    // The service has fewer pages than it said, or no such gene any more.
    let gone = |_| reply(404, &said("/no-such-address")["reply"]);
    stops_after_the_first_page(gone, "list_changed");
    let no_gene = |_| reply(404, &said("/gene/NOTAGENE?assembly=GRCh38")["reply"]);
    stops_after_the_first_page(no_gene, "list_changed");
}

#[test]
fn a_list_that_ends_before_its_own_number_of_variants_is_not_whole() {
    // The service names one page too few, everywhere.
    let service = |call: &Call| {
        let mut said = said(&call.path)["reply"].clone();
        said["pages"] = 1.into();
        reply(200, &said)
    };
    let (out, _) = ask(service, &["--json", "gene", "ASMT", "--all"]);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(rows(&out).len(), 100);
    assert_eq!(error(&out)["code"], "invalid_response");
    assert_eq!(error(&out)["details"]["completed"], 100);
}

#[test]
fn a_page_that_fails_ends_the_list_and_says_how_far_it_got() {
    let broken = json!({"error": {"code": "internal", "message": "The service failed."}});
    stops_after_the_first_page(|_| reply(500, &broken), "internal");
    // A page that is shorter than it says isn't one.
    let short = |mut page: Value| {
        page["rows"].as_array_mut().unwrap().pop();
        reply(200, &page)
    };
    stops_after_the_first_page(short, "invalid_response");
    let other = |_| reply(200, &said("/gene/ASMT/variants/1?assembly=GRCh38")["reply"]);
    stops_after_the_first_page(other, "invalid_response");
}

#[test]
fn a_page_that_fails_once_is_asked_for_again() {
    let mut failed = false;
    let service = |call: &Call| {
        if call.path.contains("/variants/2?") && !failed {
            failed = true;
            return reply(503, &json!({}));
        }
        recorded(call)
    };
    let (out, _) = ask(service, &["--json", "gene", "ASMT", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(rows(&out), expected("ASMT", "GRCh38"));
}

#[test]
fn a_slow_page_keeps_its_place_and_one_that_never_comes_ends_the_list() {
    let slow = |call: &Call| match recorded(call) {
        Action::Reply { status, body } if call.path.contains("/variants/1?") => Action::Delayed {
            delay: Duration::from_millis(200),
            status,
            body,
        },
        other => other,
    };
    let (out, _) = ask(slow, &["--json", "gene", "ASMT", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(rows(&out), expected("ASMT", "GRCh38"));

    let stalled = second_page(|_| Action::Stall);
    let args = ["--json", "--timeout", "3000", "gene", "ASMT", "--all"];
    let (out, _) = ask(stalled, &args);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(rows(&out).len(), 100);
    let error = error(&out);
    assert_eq!(error["code"], "timeout");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.ends_with("Stopped after 100 of 109 variants of ASMT."),
        "{message}"
    );
}

/// Fields that no version knows. One has the name of our own map, and one steers an object in JavaScript.
pub(super) fn new_fields() -> Map<String, Value> {
    let fields = json!({"new_field": "new value", "more": {"depth": [1, null]}, "__proto__": 3});
    fields.as_object().unwrap().clone()
}

/// Put them into every object.
pub(super) fn add_everywhere(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            // The names of releases are data.
            for (name, value) in fields.iter_mut() {
                if name != "releases" {
                    add_everywhere(value);
                }
            }
            // A line of a summary has a `more` of its own.
            let is_line = fields.contains_key("about");
            let new = new_fields().into_iter();
            fields.extend(new.filter(|(name, _)| !is_line || name != "more"));
        }
        Value::Array(items) => items.iter_mut().for_each(add_everywhere),
        _ => {}
    }
}

#[test]
fn a_field_that_is_new_stays_in_every_format() {
    let newer = |call: &Call| {
        let mut said = said(&call.path)["reply"].clone();
        add_everywhere(&mut said);
        reply(200, &said)
    };
    // As JSON: every part has it, as the service sent it.
    let (out, _) = ask(newer, &["--json", "gene", "H3-3A"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let mut totals = said("/gene/H3-3A?assembly=GRCh38")["reply"].clone();
    add_everywhere(&mut totals);
    totals["input"] = "H3-3A".into();
    assert_eq!(rows(&out), [totals]);
    let (out, _) = ask(newer, &["--json", "gene", "H3-3A", "--all"]);
    let mut all = expected("H3-3A", "GRCh38");
    all.iter_mut().for_each(add_everywhere);
    for row in &mut all {
        // What stands beside the rows of a page.
        row["envelope"] = new_fields().into();
    }
    assert_eq!(rows(&out), all);
    // As text and as a table, with the place where it stood.
    let new = Value::from(new_fields()).to_string();
    let parts = [
        format!(r#""protein":{new}"#),
        format!(r#""location":{new}"#),
        format!(r#""statements":[{new}]"#),
        format!(r#""envelope":{new}"#),
    ];
    for format in ["text", "tsv"] {
        let (out, _) = ask(newer, &["--format", format, "gene", "H3-3A", "--all"]);
        let lines = text(&out.stdout);
        for part in &parts {
            assert!(lines.contains(part), "{format}: {part}");
        }
    }
    let (out, _) = ask(newer, &["gene", "H3-3A"]);
    let screen = text(&out.stdout);
    assert!(screen.contains("new to this version of hgvs"), "{screen}");
    for part in [
        "gene_from",
        "inherited",
        "tumor",
        "not_listed",
        "without_gene",
        "transcripts",
    ] {
        assert!(screen.contains(&format!("\"{part}\":")), "{part}");
    }
}

#[test]
fn a_reason_and_words_that_are_new_never_fail() {
    let newer = |call: &Call| {
        let mut said = said(&call.path)["reply"].clone();
        if call.path.contains("/variants/") {
            let row = &mut said["rows"][0];
            row["gene_from"] = "elsewhere".into();
            row["name"]["protein"] = json!({"prediction": "partial"});
            row["clinvar"]["classifications"][0]["kind"] = "pharmacogenomic".into();
        } else {
            said["not_listed"] = json!([{"reason": "too_new", "variants": 3}]);
        }
        reply(200, &said)
    };
    let (out, _) = ask(newer, &["gene", "H3-3A"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let screen = text(&out.stdout);
    assert!(
        screen.contains("3 are left out with the reason too_new"),
        "{screen}"
    );
    let (out, _) = ask(newer, &["gene", "H3-3A", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let first = text(&out.stdout).lines().nth(1).unwrap();
    for word in ["by its elsewhere", "protein partial", "pharmacogenomic: "] {
        assert!(first.contains(word), "{first}");
    }
}

fn packed(value: &[u8]) -> Vec<u8> {
    let mut packer = GzEncoder::new(Vec::new(), Compression::default());
    packer.write_all(value).unwrap();
    packer.finish().unwrap()
}

#[test]
fn packed_answers_are_asked_for_and_are_the_same() {
    let asks = |call: &Call| {
        let mut lines = call.head.lines();
        let asked = lines.any(|line| line.eq_ignore_ascii_case("accept-encoding: gzip"));
        assert!(asked, "{}", call.head);
    };
    let service = |call: &Call| {
        asks(call);
        Action::Packed {
            body: packed(said(&call.path)["reply"].to_string().as_bytes()),
        }
    };
    let (out, _) = ask(service, &["--json", "gene", "ASMT", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(rows(&out), expected("ASMT", "GRCh38"));
}

#[test]
fn a_packed_answer_that_is_too_large_or_cut_off_fails() {
    // 8 MiB is the limit for what it unpacks to. These few kilobytes hold a little more.
    let bomb = packed(&vec![b' '; 8 * 1024 * 1024 + 1]);
    assert!(bomb.len() < 16 * 1024);
    let args = ["--json", "--max-retries", "0", "gene", "ASMT", "--all"];
    let (out, _) = ask(
        second_page(|_| Action::Packed { body: bomb.clone() }),
        &args,
    );
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(error(&out)["code"], "response_too_large");
    assert_eq!(rows(&out).len(), 100);
    let cut = |page: Value| {
        let mut body = packed(page.to_string().as_bytes());
        body.truncate(body.len() / 2);
        Action::Packed { body }
    };
    let (out, _) = ask(second_page(cut), &args);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(error(&out)["code"], "invalid_response");
    assert_eq!(rows(&out).len(), 100);
}

#[test]
fn warnings_stay_in_the_inherited_group_and_with_the_record_in_the_list() {
    const NOTE: &str = "1 of 1 submission: somatic, not inherited";
    let service = |call: &Call| {
        let mut body = said(&call.path)["reply"].clone();
        // Model a service returning the same mixed record in both groups.
        let mut row = body["tumor"]["top"][1].clone();
        if let Some(rows) = body["rows"].as_array_mut() {
            let record = rows
                .iter_mut()
                .find(|r| r["clinvar"]["variant_id"] == 438766)
                .unwrap();
            record["clinvar"]["somatic_only"] = json!({"count":1,"total":1,"message":NOTE});
            record["name"]["from_splice_site"] = 2.into();
            record["clinvar"]["listed_by_name"] = json!([{"name":"c.103G>A","variant_id":123}]);
        } else {
            row["clinvar"]["somatic_only"] = json!({"count":1,"total":1,"message":NOTE});
            body["inherited"]["top"][0] = row.clone();
            body["tumor"]["top"][1] = row;
        }
        reply(200, &body)
    };
    for options in [&[][..], &["--all"], &["--all", "--tsv"]] {
        let (out, _) = ask(service, &[&["gene", "H3-3A"][..], options].concat());
        let output = text(&out.stdout);
        if options.contains(&"--all") {
            let line = output.lines().find(|line| line.contains(NOTE)).unwrap();
            if options.contains(&"--tsv") {
                let more: Value =
                    serde_json::from_str(line.split('\t').next_back().unwrap()).unwrap();
                assert!(!line.split('\t').take(26).any(|value| value.contains(NOTE)));
                assert_eq!(more["clinvar"]["somatic_only"]["message"], NOTE);
                assert_eq!(more["name"]["from_splice_site"], 2);
                assert_eq!(more["clinvar"]["listed_by_name"][0]["variant_id"], 123);
            } else {
                assert!(line.contains("2 bases from a splice site") && line.contains("record 123"));
            }
        }
        let mut lines = output.lines().filter(|line| line.contains(NOTE));
        assert!(
            lines
                .next()
                .is_some_and(|line| line.contains("c.103G>A") && line.contains("other"))
        );
        assert_eq!(lines.next(), None);
    }
}

#[test]
fn clinical_impact_counts_use_the_same_name_as_classifications() {
    let mut expected = said("/gene/H3-3A?assembly=GRCh38")["reply"].clone();
    expected["by_classification"] = json!({"somatic_clinical_impact": 4, "future": 7});
    expected["tumor"]["counts"][0]["kind"] = json!("somatic_clinical_impact");
    let mut old = expected.clone();
    old["by_classification"] = json!({"clinical_impact": 4, "future": 7});
    old["tumor"]["counts"][0]["kind"] = json!("somatic");
    for body in [old, expected.clone()] {
        let (out, _) = ask(|_| reply(200, &body), &["--json", "gene", "H3-3A"]);
        let answer = &rows(&out)[0];
        assert_eq!(answer["by_classification"], expected["by_classification"]);
        assert_eq!(
            answer["tumor"]["counts"][0]["kind"],
            "somatic_clinical_impact"
        );
    }
}
