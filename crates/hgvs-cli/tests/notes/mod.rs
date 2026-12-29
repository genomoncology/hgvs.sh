//! What the service adds to an answer in a sentence: that a position without its genome build is
//! another place on the other build, and that a transcript has other bases than the genome. The
//! replies are a real service's.

use super::command;
use super::elsewhere::{ask, asked_fields, leave_out, table};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::sync::LazyLock;

static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/notes/replies.json")).unwrap()
});

type Reply = (u16, String, Vec<(String, String)>);

const TP53: &str = "Read on GRCh38. On GRCh37 the same number is TP53 c.743G>A.";
const EIF4A1: &str = "Read on GRCh37. On GRCh38 the same number is EIF4A1 c.769-31C>T.";
pub(super) const RECQL4: &str = "On GRCh37 the genome has other bases here than NM_004260.4, so a paper can have another name for this change.";
const SHIFTED: &str = "On GRCh37 the genome has more or fewer bases here than NM_004260.4. They can shift the reading frame or undo a shift, so our protein name could be wrong.";
pub(super) const ATM: &str = "On GRCh37 the genome has other bases here than NM_000051.4, so our name on it would be another change.";
/// A place that fits both builds, one that fits only this build, one of the other build, and one
/// that fits neither.
pub(super) const VCF: &str = "##fileformat=VCFv4.2
##reference=GRCh38
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO
17\t7577538\tboth\tC\tT\t.\t.\t.
17\t7674220\tthis\tC\tT\t.\t.\t.
7\t140453136\tother\tA\tT\t.\t.\t.
17\t7577538\tneither\tA\tT\t.\t.\t.
";
/// ATM, ZAN and RECQL4, where GRCh37 has other bases than the transcript.
pub(super) const VCF_37: &str = "##fileformat=VCFv4.2
##reference=GRCh37
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO
11\t108183165\tunnamed\tG\tGA\t.\t.\t.
7\t100371474\tnamed\tG\tGT\t.\t.\t.
8\t145738769\tno_protein\tGC\tG\t.\t.\t.
17\t7577538\tboth\tC\tT\t.\t.\t.
";

/// Answer as the service did, and with one variant alone if a client asks for one.
pub(super) fn recorded(call: &Call) -> Reply {
    answer(&RECORDED, call)
}

/// The same from any file with replies for each path and build.
pub(super) fn answer(recorded: &Value, call: &Call) -> Reply {
    if call.path == "/info" {
        return (200, recorded["info"].to_string(), Vec::new());
    }
    let asked: Value = serde_json::from_str(&call.body).unwrap();
    let of_clinvar = asked["fields"] == json!(["clinvar"]) && recorded["clinvar"].is_object();
    let part = if of_clinvar {
        "clinvar"
    } else {
        &call.path[1..]
    };
    let mut reply = recorded[part][asked["assembly"].as_str().unwrap_or("GRCh38")].clone();
    let rows = reply["results"].take();
    let row = |name: &Value| {
        let row = rows.as_array().unwrap().iter();
        let row = row.clone().find(|row| row["input"] == *name);
        row.unwrap_or_else(|| panic!("{name} isn't recorded"))
            .clone()
    };
    if let Some(names) = asked["variants"].as_array() {
        reply["results"] = names.iter().map(row).collect();
    } else {
        let mut row = row(&asked["variant"]);
        if row["status"] == "error" {
            row.as_object_mut().unwrap().remove("input");
            return (422, row.to_string(), Vec::new());
        }
        reply.as_object_mut().unwrap().remove("results");
        for (key, value) in row.as_object().unwrap() {
            reply[key] = value.clone();
        }
    }
    if call.path == "/annotate" {
        leave_out(&mut reply, &asked_fields(&asked));
    }
    (200, reply.to_string(), Vec::new())
}

/// A service that reads no row with its build, and has neither of the two notes.
pub(super) fn older(call: &Call) -> Reply {
    before_builds(call, false)
}

/// A service that doesn't take a build beside a row, with or without its notes on names.
fn before_builds(call: &Call, has_notes: bool) -> Reply {
    let (status, body, headers) = recorded(call);
    let mut reply: Value = serde_json::from_str(&body).unwrap();
    for row in reply["results"].as_array_mut().into_iter().flatten() {
        if row["input"].as_str().unwrap().matches('|').count() == 4 {
            let error = json!({"code": "unsupported_syntax", "message": "Too many parts."});
            *row = json!({"status": "error", "input": row["input"], "error": error});
            continue;
        }
        let row = row.as_object_mut().unwrap();
        row.remove("same_number_on_other_build");
        let names = row.get_mut("names").and_then(Value::as_array_mut);
        for name in names.into_iter().flatten().filter(|_| !has_notes) {
            name.as_object_mut().unwrap().remove("note");
        }
    }
    (status, reply.to_string(), headers)
}

fn told(args: &[&str], typed: &str) -> String {
    let (out, _) = ask(recorded, args, typed);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn json_of(args: &[&str]) -> Value {
    serde_json::from_str(&told(&[&["--json"], args].concat(), "")).unwrap()
}

/// The lines with a note, without the name in front.
fn notes(told: &str) -> Vec<&str> {
    let notes = told.lines().filter_map(|line| line.split_once("\tnote: "));
    notes.map(|(_, note)| note).collect()
}

const LOOKUPS: [[&str; 2]; 3] = [
    ["annotate", "17|7577538|C|T"],
    ["search", "17|7577538|C|T"],
    ["search", "17:7577538 C>T"],
];

#[test]
fn a_position_without_its_build_names_the_place_that_it_is_on_the_other_one() {
    for lookup in LOOKUPS {
        assert_eq!(notes(&told(&lookup, "")), [TP53], "{lookup:?}");
        let there = json!({
            "assembly": "GRCh37", "hgvs_g": "NC_000017.10:g.7577538C>T", "gene": "TP53",
            "hgvs_c": "NM_000546.6:c.743G>A", "message": TP53,
        });
        assert_eq!(json_of(&lookup)["same_number_on_other_build"], there);
        // A search has no column for a gene that got no name.
        let rows = told(&[&["--tsv"][..], &lookup].concat(), "");
        let left_out = " The service has no canonical transcript of SENP3-EIF4A1.";
        let left_out = if lookup[0] == "search" { left_out } else { "" };
        assert_eq!(table(&rows)[0]["note"], format!("{TP53}{left_out}"));
    }
    // No default transcript lies at the other place, so the note gives the place alone.
    let found = json_of(&["search", "chr8:g.128000000del"]);
    let there = &found["same_number_on_other_build"];
    assert!(there["gene"].is_null() && there["hgvs_c"].is_null());
    assert_eq!(there["hgvs_g"], "NC_000008.10:g.128000002del");
}

#[test]
fn a_position_with_its_build_gets_no_such_note() {
    for lookup in LOOKUPS {
        for more in [["--assembly", "GRCh38"], ["--assembly", "GRCh37"]] {
            let args = [&lookup[..], &more].concat();
            assert_eq!(notes(&told(&args, "")), [""; 0], "{args:?}");
            assert!(json_of(&args)["same_number_on_other_build"].is_null());
        }
    }
    for name in [
        "17:7577538 C>T (GRCh38)",
        "NC_000017.11:g.7577538C>T",
        "17:7674220 C>T",
    ] {
        assert_eq!(notes(&told(&["search", name], "")), [""; 0], "{name}");
    }
}

#[test]
fn a_list_has_each_note_once_behind_its_own_name() {
    let list = "17|7577538|C|T\nchr17|7674220|C|T\nNC_000017.11:g.7577538C>T\n17|7577538|C|T\n";
    let found = told(&["annotate", "-"], list);
    assert_eq!(notes(&found), [TP53; 2]);
    let noted = format!("17|7577538|C|T\tnote: {TP53}\n");
    assert_eq!(found.matches(&noted).count(), 2, "{found}");
    let named = told(&["annotate", "-", "--assembly", "GRCh38"], list);
    assert_eq!(notes(&named), [""; 0]);
}

/// A build in the settings is what this person always starts with, and says nothing about this
/// position.
#[test]
fn a_build_from_the_settings_keeps_the_note() {
    let (out, _) = hgvs_loopback::serve(recorded, |url| {
        command()
            .env("HGVS_ASSEMBLY", "GRCh37")
            .args(["--url", url, "search", "17:7577538 C>T"])
            .output()
    })
    .unwrap();
    assert_eq!(notes(&String::from_utf8(out.stdout).unwrap()), [EIF4A1]);
}

#[test]
fn the_prompt_leaves_the_note_out_once_somebody_chose_a_build_there() {
    let typed = "17|7577538|C|T\n:assembly GRCh37\n17|7577538|C|T\n:quit\n";
    assert_eq!(
        notes(&told(&["shell", "--force-interactive"], typed)),
        [TP53]
    );
}

#[test]
fn a_name_where_the_genome_has_other_bases_says_so_once() {
    let on_37 = ["--assembly", "GRCh37"];
    for lookup in [
        ["annotate", "chr8|145738769|GC|G"],
        ["search", "chr8:g.145738770del p.Leu765fs"],
    ] {
        let args = [&lookup[..], &on_37].concat();
        assert_eq!(notes(&told(&args, "")), [RECQL4], "{lookup:?}");
        let note = json!({"code": "other_bases", "message": RECQL4});
        assert_eq!(json_of(&args)["names"][0]["note"], note);
        let rows = told(&[&["--tsv"][..], &args].concat(), "");
        // The text has the reason without a protein name on the line of the transcript.
        assert_eq!(table(&rows)[0]["note"], format!("{RECQL4} {SHIFTED}"));
    }
}

#[test]
fn a_name_that_is_not_placed_for_that_reason_says_so_once() {
    for lookup in [
        ["annotate", "chr11|108183165|G|GA"],
        ["search", "NC_000011.9:g.108183167dup"],
    ] {
        let args = [&lookup[..], &["--assembly", "GRCh37"]].concat();
        let found = told(&args, "");
        assert_eq!(found.matches(ATM).count(), 1, "{found}");
        assert_eq!(json_of(&args)["names"][0]["error"]["message"], ATM);
        let rows = told(&[&["--tsv"][..], &args].concat(), "");
        // A search says it on each of its rows, as it does the ClinVar records.
        let first = &table(&rows)[0];
        let said: Vec<_> = first.values().filter(|cell| cell.contains(ATM)).collect();
        let left_out = " The service has no canonical transcript of C11orf65.";
        let left_out = if lookup[0] == "search" { left_out } else { "" };
        assert_eq!(said, [&format!("{ATM}{left_out}")]);
    }
}

fn vcf_as(
    service: impl Fn(&Call) -> Reply + Send + Sync,
    vcf: &str,
    args: &[&str],
) -> (String, String, Vec<Value>) {
    let (out, calls) = ask(service, &[&["vcf", "-"], args].concat(), vcf);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let calls = calls.iter().filter(|call| call.path == "/annotate");
    let sent = calls.map(|call| {
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        asked["variants"].clone()
    });
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(out.stdout), text(out.stderr), sent.collect())
}

/// No service says whether a row that has its build beside it fits the other build. So the command
/// asks about a refused row without it.
#[test]
fn a_vcf_sends_each_row_with_its_build_and_a_refused_one_again_without() {
    let (_, noted, sent) = vcf_as(recorded, VCF, &[]);
    assert_eq!(
        sent,
        [
            json!([
                "chr17|7577538|C|T|GRCh38",
                "chr17|7674220|C|T|GRCh38",
                "chr7|140453136|A|T|GRCh38",
                "chr17|7577538|A|T|GRCh38"
            ]),
            json!(["chr7|140453136|A|T", "chr17|7577538|A|T"]),
        ]
    );
    assert!(noted.contains("GRCh37"), "{noted}");
}

/// The older service answers every row as it was asked before this command sent builds. What the
/// service says about a transcript stays, because the rows go on without our page.
#[test]
fn a_vcf_comes_out_as_it_did_before() {
    for (vcf, build) in [(VCF, "GRCh38"), (VCF_37, "GRCh37")] {
        for args in [
            &[][..],
            &["--tsv"],
            &["--out-format", "vcf"],
            &["--fields", "names"],
            &["--filter", "gene = EIF4A1"],
            &["--tsv", "--columns", "id,gene,hgvs_c,protein,clinvar"],
        ] {
            let args = &[&["--assembly", build], args].concat();
            let (rows, noted, _) = vcf_as(recorded, vcf, args);
            let (before, noted_before, _) = vcf_as(|call| before_builds(call, true), vcf, args);
            assert_eq!(rows, before, "{args:?}");
            assert_eq!(noted, noted_before, "{args:?}");
            let all = rows + &noted;
            for never in ["same number", "|GRCh3"] {
                assert!(!all.contains(never), "{never} in {all}");
            }
            // Where the columns leave the warnings out, stderr gives an example.
            let is_noted = build == "GRCh37" && !args.contains(&"--filter");
            let said = all
                .replace("%20", " ")
                .contains("genome has other bases here than");
            assert_eq!(said, is_noted, "{args:?}: {all}");
        }
    }
}

fn address_reply(call: &Call, cases: &[(&str, &str, &str)]) -> Reply {
    let request: Value = serde_json::from_str(&call.body).unwrap();
    let mut answer = json!({"releases":{"names":"1","clinvar":"1"}});
    let mut row = |input: &Value| {
        let (_, build, change) = cases.iter().find(|(name, _, _)| input == name).unwrap();
        answer["assembly"] = json!(build);
        json!({"status":"ok","input":input,"hgvs_g":change,"names":[],"names_available":0,"clinvar":{"status":"no_match"},"address":format!("/variant/{build}-17-7577094-G-A")})
    };
    if let Some(names) = request["variants"].as_array() {
        let rows: Value = names.iter().map(row).collect();
        answer["results"] = rows;
    } else {
        let one = row(&request["variant"]);
        answer
            .as_object_mut()
            .unwrap()
            .extend(one.as_object().unwrap().clone());
    }
    (200, answer.to_string(), Vec::new())
}

#[test]
fn printed_addresses_keep_their_own_build_and_order() {
    use hgvs_loopback::serve;
    use hgvs_sh::{BatchItem, Client};
    const OLD: &str = "GRCh37-17-7577094-G-A";
    const NEW: &str = "GRCh38-17-7577094-G-A";
    const ALIAS: &str = "hg19–chr17–7577094–g–a";
    const OLD_G: &str = "NC_000017.10:g.7577094G>A";
    const NEW_G: &str = "NC_000017.11:g.7577094G>A";
    let cases = [
        (OLD, "GRCh37", OLD_G),
        (NEW, "GRCh38", NEW_G),
        ("17-7577094-G-A", "GRCh38", NEW_G),
        (ALIAS, "GRCh37", OLD_G),
        (OLD_G, "GRCh37", OLD_G),
        (NEW_G, "GRCh38", NEW_G),
        (OLD, "GRCh37", OLD_G),
    ];
    let reply = |call: &Call| address_reply(call, &cases);
    let ((), calls) = serve(reply, |url| {
        let client = Client::new(url).unwrap();
        let names = cases.map(|(name, _, _)| name);
        let results: Vec<_> = client.annotate_batch(names).collect();
        assert_eq!(results.len(), cases.len());
        for ((name, build, change), item) in cases.into_iter().zip(results) {
            let BatchItem::Ok { result } = item.unwrap() else {
                panic!("refused {name}")
            };
            assert_eq!(result.input, name);
            assert_eq!(result.assembly, build);
            assert_eq!(result.hgvs_g, change);
            assert!(result.unknown().is_empty(), "{result:?}");
            let mut cli = command();
            cli.args(["--url", url, "--json"]);
            if name.starts_with("NC_") {
                cli.arg("annotate");
            }
            let out = cli.arg(name).output()?;
            assert!(out.status.success(), "{out:?}");
            let row: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(row["assembly"], build);
            assert_eq!(row["hgvs_g"], change);
            assert_eq!(row["address"], format!("/variant/{build}-17-7577094-G-A"));
        }
        let invalid = command().args(["--url", url, "config", OLD]).output()?;
        assert_eq!(invalid.status.code(), Some(2));
        Ok(())
    })
    .unwrap();
    for wrong_build in [false, true] {
        let wrong = |call: &Call| {
            let (status, text, headers) = reply(call);
            let mut body: Value = serde_json::from_str(&text).unwrap();
            if wrong_build {
                body["assembly"] = json!("GRCh38");
            } else {
                body["results"][0]["input"] = json!(NEW);
            }
            (status, body.to_string(), headers)
        };
        serve(wrong, |url| {
            let client = Client::new(url).unwrap();
            let reply = client.annotate_batch([OLD]).next().unwrap();
            if wrong_build {
                assert_eq!(reply.unwrap_err().body.error.code, "invalid_response");
            } else {
                assert_eq!(
                    serde_json::to_value(reply.unwrap()).unwrap(),
                    crate::damaged(OLD)
                );
            }
            Ok(())
        })
        .unwrap();
    }
    for call in calls {
        let request: Value = serde_json::from_str(&call.body).unwrap();
        let name = request.get("variant").unwrap_or(&request["variants"][0]);
        let label = match name.as_str().unwrap() {
            OLD | ALIAS | OLD_G => Some("GRCh37"),
            NEW => Some("GRCh38"),
            _ => None,
        };
        assert_eq!(
            request.get("assembly").and_then(Value::as_str),
            label,
            "{request}"
        );
    }
}

/// Give the same explanation beside different kinds of answer. Only the service knows what to say.
#[test]
fn protein_beside_a_name_is_explained_once_on_each_answer() {
    const TITLE: &str = "NM_000518.5:c.118C>T (p.Gln40X)";
    const STOP: &str = "X was read as a stop.";
    const OTHER: &str = "p.V640E is what this change gives on NM_001374244.1.";
    for (command, sample) in [
        ("annotate", super::RESPONSE),
        (
            "transcripts",
            include_str!("../../../../conformance/transcripts/overlap.json"),
        ),
        (
            "validate",
            include_str!("../../../../conformance/validate/mismatch.json"),
        ),
        (
            "normalize",
            include_str!("../../../../conformance/normalize/shift-3prime.json"),
        ),
        (
            "c-to-p",
            include_str!("../../../../conformance/map/protein.json"),
        ),
        (
            "c-to-g",
            include_str!("../../../../conformance/map/to-genome.json"),
        ),
        (
            "g-to-c",
            include_str!("../../../../conformance/map/to-transcript.json"),
        ),
    ] {
        let mut answer: Value = serde_json::from_str(sample).unwrap();
        let explained = |name: &str, sentence: &str| {
            let mut row = answer.clone();
            if command == "c-to-p" {
                row["transcript"] = json!(name.split_once(':').unwrap().0);
            }
            row["input"] = json!(name);
            row["read_as"] = json!({
                "name": name, "assembly":"GRCh38", "assembly_from":"request",
                "chose_default_transcript":false, "said":[sentence, " ", sentence]
            });
            row
        };
        let other = "NM_004333.6:c.1799T>A (p.V640E)";
        let first = explained(TITLE, STOP);
        let last = explained(other, OTHER);
        let plain = answer["input"].as_str().unwrap().to_owned();
        let batch = super::chunk(&[answer.clone(), last.clone(), answer.clone()]);
        let run = |reply: &Value, args: &[&str], typed: &str| {
            let (out, _) = ask(|_| (200, reply.to_string(), vec![]), args, typed);
            assert_eq!(
                out.status.code(),
                Some(i32::from(command == "validate" && typed.is_empty())),
                "{command}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            (
                String::from_utf8(out.stdout).unwrap(),
                String::from_utf8(out.stderr).unwrap(),
            )
        };
        let typed = format!("{plain}\n{other}\n{plain}\n");
        let (single, err) = run(&first, &[command, TITLE], "");
        let (list, errors) = run(&batch, &[command, "-"], &typed);
        let (tsv, diagnostic) = run(&first, &[command, TITLE, "--tsv"], "");
        assert_eq!(diagnostic, "");
        if matches!(command, "annotate" | "transcripts") {
            assert_eq!(notes(&single), [STOP], "{command}: {single}");
            assert_eq!(notes(&list), [OTHER], "{command}: {list}");
            assert!(list.contains(&format!("{other}\tnote: {OTHER}\n")));
            assert_eq!((err.as_str(), errors.as_str()), ("", ""));
            assert_eq!(table(&tsv)[0]["note"], STOP);
        } else {
            assert_eq!(
                list.lines().count(),
                typed.lines().count(),
                "{command}: {list}"
            );
            assert_eq!(err, format!("input 1 '{TITLE}': note: {STOP}\n"));
            assert_eq!(errors, format!("input 2 '{other}': note: {OTHER}\n"));
            let mut middle = last;
            middle.as_object_mut().unwrap().remove("read_as");
            let old = super::chunk(&[answer.clone(), middle, answer.clone()]);
            assert_eq!(list, run(&old, &[command, "-"], &typed).0);
            answer = first.clone();
            answer.as_object_mut().unwrap().remove("read_as");
            assert_eq!(single, run(&answer, &[command, TITLE], "").0);
            // The table has it in the last column.
            let plain = run(&answer, &[command, TITLE, "--tsv"], "").0;
            assert_eq!(
                tsv,
                format!("{}{STOP}\n", plain.strip_suffix('\n').unwrap())
            );
        }
        let (json, diagnostic) = run(&first, &[command, TITLE, "--json"], "");
        assert_eq!(diagnostic, "");
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), first);
    }
}
