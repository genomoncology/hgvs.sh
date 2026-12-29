//! What a name from a paper or a protein change can mean, on the recorded replies of a service.

use super::command;
use hgvs_loopback::{Action, Call, serve, serve_matching};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io;
use std::process::{Output, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

const BUILDS: [&str; 2] = ["GRCh38", "GRCh37"];

static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/search/replies.json")).unwrap()
});

type Reply = (u16, String, Vec<(String, String)>);

pub(super) fn single(name: &str, build: &str) -> &'static Value {
    let recorded = &RECORDED[build]["single"][name];
    assert!(recorded.is_object(), "{name} isn't recorded");
    recorded
}

/// Answer as the service did.
pub(super) fn recorded(call: &Call) -> Reply {
    assert_eq!((&*call.method, &*call.path), ("POST", "/search"));
    let asked: Value = serde_json::from_str(&call.body).unwrap();
    let build = asked["assembly"].as_str().unwrap_or("GRCh38");
    let Some(name) = asked["variant"].as_str() else {
        let paper = &RECORDED[build]["paper"];
        let rows = paper["reply"]["results"].as_array().unwrap();
        let mut reply = paper["reply"].clone();
        // A client may send the list in parts.
        let asked = asked["variants"].as_array().unwrap().iter();
        let row = |name: &Value| rows.iter().find(|row| row["input"] == *name).unwrap();
        reply["results"] = asked.map(|name| row(name).clone()).collect();
        return (200, reply.to_string(), Vec::new());
    };
    let recorded = single(name, build);
    let status = u16::try_from(recorded["http_status"].as_u64().unwrap()).unwrap();
    (status, recorded["reply"].to_string(), Vec::new())
}

fn ask(service: impl Fn(&Call) -> Reply + Send + Sync, args: &[&str], typed: &str) -> Output {
    let (out, _) = serve(service, |url| {
        let mut child = command()
            .args(["--url", url])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        // The command may stop before it has read everything.
        drop(io::Write::write_all(&mut stdin, typed.as_bytes()));
        drop(stdin);
        child.wait_with_output()
    })
    .unwrap();
    out
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// What stands above every text output with an answer of ClinVar's.
const CLINVAR: &str = "ClinVar May 2026";

/// The lines about a name, below ClinVar's month.
fn lines(name: &str, build: &str) -> Vec<String> {
    let out = ask(recorded, &["search", name, "--assembly", build], "");
    assert_eq!(out.status.code(), Some(0), "{name}: {}", text(&out.stderr));
    let shown = text(&out.stdout);
    let mut lines = shown.lines();
    // It stands there only if ClinVar was looked up.
    if shown.contains("\tClinVar ") {
        assert_eq!(lines.next(), Some(CLINVAR));
    }
    lines.map(str::to_owned).collect()
}

/// The lines of a table by the names of its columns.
fn table(out: &Output) -> Vec<Value> {
    let text = text(&out.stdout);
    let mut lines = text.lines().map(|line| line.split('\t'));
    let header: Vec<&str> = lines.next().unwrap().collect();
    let row = |cells: std::str::Split<'_, char>| -> Value {
        let cells: Vec<&str> = cells.collect();
        assert_eq!(cells.len(), header.len(), "{cells:?}");
        header
            .iter()
            .zip(cells)
            .map(|(name, cell)| ((*name).to_owned(), json!(cell)))
            .collect()
    };
    lines.map(row).collect()
}

#[test]
fn json_holds_every_answer_and_refusal_as_the_service_gave_it() {
    for build in BUILDS {
        for (name, recorded_one) in RECORDED[build]["single"].as_object().unwrap() {
            if name.trim() != name || name.is_empty() {
                continue;
            }
            let out = ask(
                recorded,
                &["--json", "search", name, "--assembly", build],
                "",
            );
            let reply = &recorded_one["reply"];
            if recorded_one["http_status"] == 200 {
                assert_eq!(out.status.code(), Some(0), "{name}: {}", text(&out.stderr));
                assert_eq!(
                    &serde_json::from_slice::<Value>(&out.stdout).unwrap(),
                    reply,
                    "{name}"
                );
            } else {
                assert_eq!(out.status.code(), Some(1), "{name}");
                assert!(out.stdout.is_empty(), "{name}");
                let said: Value = serde_json::from_slice(&out.stderr).unwrap();
                assert_eq!(said["error"]["code"], reply["error"]["code"], "{name}");
                assert_eq!(
                    said["error"]["details"], reply["error"]["details"],
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn text_lists_every_dna_change_with_what_clinvar_says() {
    assert_eq!(
        lines("BRAF V600E", "GRCh38"),
        [
            "BRAF V600E\tBRAF\tNM_004333.6:c.1799T>A\tNP_004324.2:p.(Val600Glu)\tNC_000007.14:g.140753336A>T\tClinVar 13961\t[germline: \"Conflicting classifications of pathogenicity\" (\"criteria provided, conflicting classifications\"), somatic_clinical_impact: \"Tier I - Strong\", for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5) (\"criteria provided, multiple submitters\"), oncogenicity: \"Oncogenic\" (\"criteria provided, single submitter\")]\t45 submissions\tanswer: the only change of a single base, and ClinVar has a record of it",
            "BRAF V600E\tBRAF\tNM_004333.6:c.1799_1800delinsAA\tNP_004324.2:p.(Val600Glu)\tNC_000007.14:g.140753335_140753336delinsTT\tClinVar no match",
        ]
    );
    let on_both = lines("SHOX R168W", "GRCh38");
    assert_eq!(on_both.len(), 1);
    assert!(
        on_both[0].contains("\tNC_000023.11:g.640836C>T\tNC_000024.10:g.640836C>T\tClinVar 9879\t")
    );
    // A change without one place on the genome says so, and is still listed.
    let split = lines("TP53 G187S", "GRCh38");
    assert_eq!(split.len(), 6);
    assert_eq!(
        split[1],
        "TP53 G187S\tTP53\tNM_000546.6:c.559_560delinsTC\tNP_000537.3:p.(Gly187Ser)\tunsupported_syntax: This change sits between two exons, so it has no single place on the genome."
    );
    // GRCh37 itself has the changed base, so ClinVar wasn't asked.
    assert_eq!(
        lines("F5 R534Q", "GRCh37")[0],
        "F5 R534Q\tF5\tNM_000130.5:c.1601G>A\tNP_000121.2:p.(Arg534Gln)\tNC_000001.10:g.169519049=\tthis genome already has 1 of the new bases, so ClinVar wasn't looked up"
    );
}

#[test]
fn text_says_what_else_the_name_can_mean() {
    let other = lines("BRAF V640E", "GRCh38");
    assert_eq!(
        other[0],
        "BRAF V640E\tnote: not on the default transcript NM_004333.6, which has Tyr there"
    );
    assert_eq!(other.len(), 3);
    let older = lines("SOD1 V119L", "GRCh38");
    assert_eq!(
        older[0],
        "SOD1 V119L\tnote: a paper with an older count may mean SOD1 V120L (ClinVar: germline:Pathogenic/Likely pathogenic)"
    );
    assert_eq!(older.len(), 7);
    let either = lines("KRAS G12X", "GRCh38");
    let any = "KRAS G12X\tnote: X may mean any change there. These are the changes for KRAS G12:";
    let stop = "KRAS G12X\tnote: X may mean a stop. These are the changes for KRAS G12*:";
    assert_eq!(either.iter().position(|line| line == any), Some(0));
    assert_eq!(either.iter().position(|line| line == stop), Some(8));
    assert_eq!(either.len(), 12);
    assert_eq!(
        lines("PALB2 W1038X", "GRCh38")[0],
        "PALB2 W1038X\tnote: X may mean a stop. These are the changes for PALB2 W1038*:"
    );
}

#[test]
fn text_says_how_a_papers_spelling_was_read() {
    let paper = "KCND3:c.1798G>A (p.Gly600Arg)";
    let read = lines(paper, "GRCh38");
    assert_eq!(
        read[..2],
        [
            format!(
                "{paper}\tread as NM_001378969.1:c.1798G>A on GRCh38\tthe gene's default transcript, and the paper may mean another\tthe protein name agrees"
            ),
            format!(
                "{paper}\tKCND3\tNM_001378969.1:c.1798G>A\tNP_001365898.1:p.(Gly600Arg)\texon 8/8\t[canonical, mane_select]\tENST00000302127.5"
            ),
        ]
    );
    assert!(read[2].starts_with(&format!("{paper}\tClinVar 192254\t[germline: ")));
    let labelled = "chr9:95458026 G>A (hg38)";
    assert_eq!(
        lines(labelled, "GRCh38")[0],
        format!("{labelled}\tread as chr9|95458026|G|A on GRCh38, as written")
    );
    let exact = "NM_004333.6:c.1799T>A";
    assert_eq!(
        lines(exact, "GRCh37")[0],
        format!("{exact}\tread as {exact} on GRCh37")
    );
}

/// What the command says about a refused name.
fn refusal(name: &str, build: &str) -> String {
    let out = ask(recorded, &["search", name, "--assembly", build], "");
    assert_eq!(out.status.code(), Some(1), "{name}");
    assert!(out.stdout.is_empty(), "{name}");
    text(&out.stderr)
}

#[test]
fn text_names_each_other_variant_with_the_name_once() {
    let protein = lines("F7 R304Q", "GRCh38");
    assert_eq!(protein.len(), 3);
    assert_eq!(
        protein[0],
        "F7 R304Q\tnote: ClinVar also lists R304Q as another name for NM_019616.4:c.1025G>A (p.Arg342Gln)\tClinVar 420159\t[germline: \"Pathogenic/Likely pathogenic; other\" (\"criteria provided, multiple submitters, no conflicts\")]\t13 submissions"
    );
    let dna = lines("BRCA2 c.6174delT", "GRCh38");
    assert_eq!(
        dna[..2],
        [
            "BRCA2 c.6174delT\tnote: ClinVar also lists 6174delT as another name for NM_000059.4:c.5946del (p.Ser1982fs)\tClinVar 9325\t[germline: \"Pathogenic\" (\"reviewed by expert panel\")]\t84 submissions",
            "BRCA2 c.6174delT\tread as NM_000059.4:c.6174delT on GRCh38\tthe gene's default transcript, and the paper may mean another",
        ]
    );
    // Only one meaning of the X has such a name, and the note stands with that one.
    let either = lines("SERPINA1 K217X", "GRCh38");
    let start = "SERPINA1 K217X\tnote: ";
    assert_eq!(
        either[..2],
        [
            format!("{start}X may mean a stop. These are the changes for SERPINA1 K217*:"),
            format!(
                "{start}a paper with an older count may mean SERPINA1 K241* (ClinVar: germline:Pathogenic)"
            ),
        ]
    );
    assert!(
        either[2].starts_with(&format!("{start}ClinVar also lists K217* as another name for NM_000295.4:c.721A>T (p.Lys241Ter)\tClinVar 17977\t[germline: ")),
        "{}",
        either[2]
    );
    let reason = "\tanswer: by today's numbers, the only change of a single base, and ClinVar has a record of it. ClinVar also lists R304Q as another name for F7 R342Q";
    let shown = protein.join("\n");
    assert_eq!(shown.matches(reason).count(), 1);
    assert_eq!(shown.replace(reason, "").matches("also lists").count(), 1);
    for lines in [dna, either] {
        assert_eq!(lines.join("\n").matches("also lists").count(), 1);
    }
    assert_eq!(
        lines("BRCA2 6174delT", "GRCh38")[0],
        "BRCA2 6174delT\tread as NC_000013.11:g.32340301del on GRCh38\tClinVar lists 6174delT as another name for it\tby today's numbers the text would mean NM_000059.4:c.6174delT"
    );
}

#[test]
fn a_refusal_says_once_what_the_other_build_can_answer() {
    assert_eq!(
        refusal("LENG8 c.678_679del", "GRCh37"),
        "unsupported_syntax: On GRCh37 the genome has other bases here than NM_052925.4, so our answer would be another change than yours. On GRCh38 we can answer. Send `NM_052925.4:c.678_679del` with assembly GRCh38.\n"
    );
    // An older service refuses this one, and has no other build to offer.
    let older = |_: &Call| {
        let message = "On GRCh38 the genome has other bases here than NM_000083.2, so our answer would be another change than yours. `/map/c-to-p` still gives the protein.";
        let error = json!({"code": "unsupported_syntax", "details": {}, "message": message});
        let reply = json!({"status": "error", "error": error});
        (422, reply.to_string(), Vec::new())
    };
    let out = ask(older, &["search", "NM_000083.2:c.352del"], "");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        text(&out.stderr),
        "unsupported_syntax: On GRCh38 the genome has other bases here than NM_000083.2, so our answer would be another change than yours. `hgvs c-to-p` still gives the protein.\n"
    );
    assert_eq!(
        refusal("7:140453136:A:T", "GRCh38"),
        "reference_mismatch: You wrote A. The reference here is T. On GRCh37, position 140453136 has the base you wrote, perhaps by chance. If you mean GRCh37, send `NC_000007.13:g.140453136A>T` with assembly GRCh37.\n"
    );
}

/// The bases of such a change are right, so it says nothing about the build that a list is on.
#[test]
fn a_change_that_only_the_other_build_can_place_is_no_misfit() {
    let service = |call: &Call| {
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let names = asked["variants"].as_array().unwrap().iter();
        let row = |name: &Value| {
            let mut row = single(name.as_str().unwrap(), "GRCh37")["reply"].clone();
            row["input"] = name.clone();
            row["status"] = json!(if row["error"].is_null() {
                "ok"
            } else {
                "error"
            });
            row
        };
        let rows: Vec<_> = names.map(row).collect();
        let reply = json!({"assembly": "GRCh37", "canonical_set": "mane",
            "releases": {"names": "1", "clinvar": "1"}, "results": rows});
        (200, reply.to_string(), Vec::new())
    };
    let args = ["search", "-", "--assembly", "GRCh37"];
    let said = |list: &str| text(&ask(service, &args, list).stderr);
    let misfit = said("chr7|140753336|A|T\nBRAF V600E\n");
    assert!(misfit.contains("1 of 2 variants"), "{misfit}");
    let unplaced = said("LENG8 c.678_679del\nBRAF V600E\n");
    assert!(unplaced.contains("On GRCh38 we can answer."), "{unplaced}");
    assert!(!unplaced.contains("of 2 variants"), "{unplaced}");
}

#[test]
fn a_table_names_the_other_variants_too() {
    let first = |name: &str| {
        let out = ask(recorded, &["--tsv", "search", name], "");
        table(&out).remove(0)
    };
    let protein = first("F7 R304Q");
    for (column, cell) in [
        ("hgvs_c", "NM_019616.4:c.911G>A"),
        ("also_listed.name", "R304Q"),
        ("also_listed.variant", "NM_019616.4:c.1025G>A"),
        ("also_listed.protein", "p.Arg342Gln"),
        ("also_listed.clinvar.records.variant_id", "420159"),
        (
            "also_listed.clinvar.records.classifications",
            "germline:Pathogenic/Likely pathogenic; other",
        ),
        (
            "also_listed.clinvar.records.classifications.review_status",
            "criteria provided, multiple submitters, no conflicts",
        ),
    ] {
        assert_eq!(protein[column], cell, "{column}");
    }
    let out = ask(recorded, &["--tsv", "search", "SERPINA1 K217X"], "");
    for row in table(&out) {
        let listed = if row["means"] == "stop" {
            "NM_000295.4:c.721A>T"
        } else {
            ""
        };
        assert_eq!(row["also_listed.variant"], listed, "{row}");
    }
    let dna = first("BRCA2 c.6174delT");
    assert_eq!(dna["also_listed.variant"], "NM_000059.4:c.5946del");
    let old = first("BRCA2 6174delT");
    assert_eq!(old["read_as.old_name"], "6174delT");
    assert_eq!(old["read_as.by_todays_numbers"], "NM_000059.4:c.6174delT");
    assert_eq!(old["also_listed.variant"], "");
}

/// The parts that a service adds only for some texts.
#[test]
fn text_says_what_disagrees_and_what_was_not_compared() {
    let mut reply = single("BRCA2 c.5946delT", "GRCh38")["reply"].clone();
    let name = reply["input"].as_str().unwrap().to_owned();
    let said = |reply: &Value| {
        let service = |_: &Call| (200, reply.to_string(), Vec::new());
        let out = ask(service, &["search", &name], "");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let lines = text(&out.stdout);
        let lines = lines
            .lines()
            .skip(1)
            .take_while(|line| !line.contains("\tBRCA2\t"));
        lines.map(str::to_owned).collect::<Vec<_>>()
    };
    let start = "BRCA2 c.5946delT\tread as NM_000059.4:c.5946delT on GRCh38\tthe gene's default transcript, and the paper may mean another";
    assert_eq!(said(&reply), [start]);
    reply["read_as"]["rsid_agrees"] = json!(false);
    reply["read_as"]["also_fits"] = json!("GRCh37");
    reply["read_as"]["not_compared"] = json!(["*4", "exon 11"]);
    assert_eq!(
        said(&reply),
        [
            "BRCA2 c.5946delT\tnote: ClinVar gives another rs number.".to_owned(),
            format!(
                "{start}\tthis number also fits on GRCh37, so check the paper's build\tnot compared: *4; exon 11"
            )
        ]
    );
    reply["read_as"]["rsid_agrees"] = json!(true);
    assert!(said(&reply)[0].contains("\tthe rs number agrees\t"));
}

#[test]
fn a_table_has_columns_for_where_else_a_name_fits() {
    let reply = include_str!("../../../../conformance/additions/other-places.json");
    let names = "BRCA1 c.1573G>A p.(Val525Ile)\nKRAS c.34G>A p.Gly12Ser\nNM_004985.5:c.34G>A\n";
    let service = |_: &Call| (200, reply.to_owned(), Vec::new());
    let out = ask(service, &["--format", "tsv", "search", "-"], names);
    let rows = table(&out);
    let first = |row: &Value| {
        [
            "count",
            "first.name",
            "first.hgvs_g",
            "first.classification",
        ]
        .map(|part| {
            row[&format!("read_as.other_places.{part}")]
                .as_str()
                .unwrap()
                .to_owned()
        })
    };
    let place = "NC_000017.11:g.43057108C>T";
    let class = "Conflicting classifications of pathogenicity";
    assert_eq!(
        first(&rows[0]),
        ["2", "NM_001408508.1:c.1573G>A", place, class]
    );
    assert_eq!(first(&rows[1]), ["0", "", "", ""]);
    // This one states its transcript, so nobody compared.
    assert_eq!(first(&rows[2]), [""; 4]);
}

/// A recorded reply with the service's own sentences, which were added by hand, because no service
/// sends them yet.
const WITH_SENTENCES: &str = include_str!("../../../../conformance/additions/read-as.json");

#[test]
fn the_services_sentences_about_the_reading_stand_before_the_answer_with_what_they_leave_out() {
    let mut reply: Value = serde_json::from_str(WITH_SENTENCES).unwrap();
    let name = "BRCA2 6174delT";
    let show = |reply: &Value, format: &str| {
        let service = |_: &Call| (200, reply.to_string(), Vec::new());
        let out = ask(service, &["--format", format, "search", name], "");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        out
    };
    let read = |reply: &Value| text(&show(reply, "text").stdout);
    let first = "ClinVar lists 6174delT as another name for this variant.";
    let second = "By today's numbers 6174delT would be another variant.";
    // The service's sentence doesn't say which variant, so ours stays.
    let ours = "By today's numbers the text would mean NM_000059.4:c.6174delT.";
    let said = read(&reply);
    let answer = said
        .strip_prefix(&format!(
            "{CLINVAR}\n{name}\tnote: {first}\n{name}\tnote: {second}\n{name}\tnote: {ours}\n"
        ))
        .unwrap_or_else(|| panic!("{said}"));
    assert!(
        answer.starts_with(&format!("{name}\tBRCA2\tNM_000059.4:c.5946del\t")),
        "{answer}"
    );
    let table = &table(&show(&reply, "tsv"))[0];
    assert_eq!(table["note"], format!("{first} {second}"));
    assert_eq!(table["read_as.old_name"], "6174delT");

    // A sentence can't steer the terminal.
    reply["read_as"]["said"] = json!(["\u{1b}[31mred"]);
    assert!(!read(&reply).contains('\u{1b}'));
    assert!(!text(&show(&reply, "tsv").stdout).contains('\u{1b}'));
    // Without a sentence of the service, or with an empty one, ours say all that it sent.
    for nothing in [json!([]), json!(["", " "])] {
        reply["read_as"]["said"] = nothing;
        let ours = format!("{name}\tnote: {ours}\n{name}\tnote: {first}\n");
        assert_eq!(read(&reply), format!("{CLINVAR}\n{ours}{answer}"));
    }
    // Which other variants have that name is a fact of its own.
    let other = single("BRCA2 c.6174delT", "GRCh38")["reply"].clone();
    let mut newer = reply.clone();
    newer["read_as"]["also_listed"] = other["read_as"]["also_listed"].clone();
    assert_eq!(
        read(&newer).matches("\tnote: ClinVar also lists ").count(),
        1
    );
    // A service from before says nothing itself, so ours stay.
    reply["read_as"].as_object_mut().unwrap().remove("said");
    let ours = "read as NC_000013.11:g.32340301del on GRCh38\tClinVar lists 6174delT as another name for it\tby today's numbers the text would mean NM_000059.4:c.6174delT";
    assert_eq!(read(&reply), format!("{CLINVAR}\n{name}\t{ours}\n{answer}"));
}

const PAPER: &str = "BRAF V600E\n KCND3:c.1798G>A (p.Gly600Arg) \nCFTR F508del\n\nCYP2D6*4\nBRCA2 c.5946delT\nTP53 R175H\nKRAS G12X\nrs113488022\nPALB2 W1038X\nBRAF V600E\n";

#[test]
fn a_papers_list_keeps_its_order_with_each_refusal_in_its_place() {
    for build in BUILDS {
        let args = ["--json", "search", "-", "--assembly", build];
        let out = ask(recorded, &args, PAPER);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let rows: Vec<Value> = text(&out.stdout)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let wanted = RECORDED[build]["paper"]["reply"]["results"]
            .as_array()
            .unwrap();
        assert_eq!(rows.len(), 10);
        let typed = PAPER.lines().filter(|line| !line.is_empty());
        for ((row, wanted), typed) in rows.iter().zip(wanted).zip(typed) {
            assert_eq!(row["input"], typed);
            assert_eq!(row["status"], wanted["status"]);
            for kind in ["changes", "readings", "read_as"] {
                assert_eq!(row[kind], wanted[kind], "{}", row["input"]);
            }
        }
    }
}

#[test]
fn a_table_has_a_row_for_each_candidate_and_repeats_what_was_typed() {
    let out = ask(recorded, &["--tsv", "search", "-"], PAPER);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let rows = table(&out);
    let of =
        |input: &str| -> Vec<&Value> { rows.iter().filter(|row| row["input"] == input).collect() };
    assert_eq!(
        of("BRAF V600E").len(),
        4,
        "asked twice, with two answers each"
    );
    let first = of("BRAF V600E")[0];
    for (column, cell) in [
        ("status", "ok"),
        ("assembly", "GRCh38"),
        ("canonical_set", "mane"),
        ("kind", "changes"),
        ("gene", "BRAF"),
        ("transcript", "NM_004333.6"),
        ("canonical", "true"),
        ("hgvs_c", "NM_004333.6:c.1799T>A"),
        ("hgvs_p", "NP_004324.2:p.(Val600Glu)"),
        ("hgvs_g", "NC_000007.14:g.140753336A>T"),
        ("bases_changed", "1"),
        ("clinvar.records.variant_id", "13961"),
        ("clinvar.records.submission_count", "45"),
        ("releases", "clinvar=2026_May|names=2026-12-23"),
        ("means", ""),
        ("error_code", ""),
    ] {
        assert_eq!(first[column], cell, "{column}");
    }
    assert_eq!(of("BRAF V600E")[1]["clinvar.status"], "no_match");
    let either = of("KRAS G12X");
    assert_eq!(either.len(), 10);
    assert_eq!(either[0]["means"], "any_change");
    assert_eq!(either[0]["read_as.name"], "KRAS G12");
    assert_eq!(either[7]["means"], "stop");
    assert_eq!(either[7]["read_as.name"], "KRAS G12*");
    let paper = of(" KCND3:c.1798G>A (p.Gly600Arg) ");
    assert_eq!(paper.len(), 1);
    assert_eq!(paper[0]["read_as.name"], "NM_001378969.1:c.1798G>A");
    assert_eq!(paper[0]["read_as.chose_default_transcript"], "true");
    assert_eq!(paper[0]["read_as.protein_agrees"], "true");
    assert_eq!(paper[0]["hgvs_g"], "NC_000001.11:g.111776247C>T");
    assert_eq!(paper[0]["hgvs_p"], "NP_001365898.1:p.(Gly600Arg)");
    assert_eq!(of("rs113488022")[0]["error_code"], "unsupported_syntax");
    assert_eq!(of("rs113488022")[0]["status"], "error");
}

/// `SOD1 D90A` read as D91A, with what a reading of `means` says about it.
fn read_as_another(means: &str, more: Value) -> Value {
    let mut reply = single("SOD1 V119L", "GRCh38")["reply"].clone();
    let fields = reply.as_object_mut().unwrap();
    let mut reading = json!({"means": means, "variant": "SOD1 D91A"});
    for name in ["gene", "fits_canonical", "changes"] {
        reading[name] = fields.remove(name).unwrap();
    }
    fields.remove("older_count");
    fields.insert("input".into(), json!("SOD1 D90A"));
    let more = more.as_object().unwrap().clone();
    reading.as_object_mut().unwrap().extend(more);
    fields.insert("readings".into(), json!([reading]));
    reply
}

#[test]
fn a_name_in_another_count_never_passes_for_todays() {
    for (means, more, said) in [
        (
            "another_count",
            json!({"left_out": 1, "clinvar_lists": "D90A"}),
            "This number isn't today's. Counted without the first amino acid, the name is SOD1 D91A, and ClinVar lists it so.",
        ),
        (
            "another_count",
            json!({"left_out": 20}),
            "ClinVar doesn't list that name, so check the number in your source. It isn't today's. Counted without the first 20 amino acids, the name is SOD1 D91A.",
        ),
        (
            "another_count",
            json!({"clinvar_lists": "D90A"}),
            "This number isn't today's. ClinVar lists D90A as another name for SOD1 D91A.",
        ),
        (
            "another_count",
            json!({}),
            "This number isn't today's. The name is SOD1 D91A today.",
        ),
        // What a later service says about a name, and this version can't read.
        (
            "older_gene",
            json!({}),
            "This name was read as another one, SOD1 D91A (older_gene).",
        ),
    ] {
        let reply = read_as_another(means, more.clone());
        let service = |_: &Call| (200, reply.to_string(), Vec::new());
        let out = ask(service, &["search", "SOD1 D90A"], "");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let first = text(&out.stdout).lines().nth(1).unwrap().to_owned();
        assert_eq!(
            first,
            format!("SOD1 D90A\tnote: {said} These are the changes for SOD1 D91A:")
        );
        let rows = table(&ask(service, &["--tsv", "search", "SOD1 D90A"], ""));
        assert!(!rows.is_empty());
        for row in rows {
            assert_eq!(row["means"], means);
            assert_eq!(row["read_as.name"], "SOD1 D91A");
            assert_eq!(
                row["read_as.old_name"],
                more["clinvar_lists"].as_str().unwrap_or("")
            );
            assert!(row["note"].as_str().unwrap().starts_with(said), "{row}");
        }
        let out = ask(service, &["--json", "search", "SOD1 D90A"], "");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
    }
}

/// Whoever types both numbers has seen today's, so there's no slip to look for.
#[test]
fn both_numbers_need_no_check() {
    for (typed, is_beside) in [
        ("SOD1 D90A (p.Asp91Ala)", true),
        ("SOD1 p.D91A (D90A)", true),
        ("SOD1 D90A", false),
        ("SOD1 p.Asp90Ala", false),
    ] {
        let mut reply = read_as_another("another_count", json!({"left_out": 1}));
        reply["input"] = json!(typed);
        let service = |_: &Call| (200, reply.to_string(), Vec::new());
        let out = ask(service, &["search", typed], "");
        let asks = text(&out.stdout).contains("check the number in your source");
        assert_eq!(asks, !is_beside, "{typed}");
    }
}

/// An older service sends no records with an older count.
#[test]
fn an_older_service_gives_the_older_count_as_before() {
    let mut reply = single("SOD1 V119L", "GRCh38")["reply"].clone();
    let older = reply["older_count"][0].as_object_mut().unwrap();
    assert!(older.remove("clinvar").is_some());
    let service = |_: &Call| (200, reply.to_string(), Vec::new());
    let out = ask(service, &["search", "SOD1 V119L"], "");
    assert_eq!(
        text(&out.stdout).lines().nth(1).unwrap(),
        "SOD1 V119L\tnote: a paper with an older count may mean SOD1 V120L"
    );
    for row in table(&ask(service, &["--tsv", "search", "SOD1 V119L"], "")) {
        assert_eq!(
            (&row["older_count"], &row["note"]),
            (&json!("SOD1 V120L"), &json!(""))
        );
    }
}

/// A later service may answer in a way that this version has never seen.
#[test]
fn an_answer_of_an_unknown_kind_is_shown_and_never_fails() {
    let mut reply = single("BRAF V600E", "GRCh38")["reply"].clone();
    let fields = reply.as_object_mut().unwrap();
    fields.remove("changes");
    fields.remove("answer");
    fields.insert("fusions".into(), json!([{"with": "KIAA1549"}]));
    let service = |_: &Call| (200, reply.to_string(), Vec::new());
    let out = ask(service, &["--json", "search", "BRAF V600E"], "");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
    let more = r#"{"fits_canonical":true,"fusions":[{"with":"KIAA1549"}],"gene":"BRAF"}"#;
    let out = ask(service, &["search", "BRAF V600E"], "");
    assert_eq!(
        text(&out.stdout),
        format!(
            "BRAF V600E\tnote: this kind of answer is newer than this version of hgvs\t{more}\n"
        )
    );
    let out = ask(service, &["--tsv", "search", "BRAF V600E"], "");
    let rows = table(&out);
    assert_eq!(rows[0]["more"], more);
    assert_eq!(rows[0]["kind"], "unknown");
    // A field with a known name may hold something else in a new kind of answer.
    assert_eq!(rows[0]["gene"], "");

    // A field that is new beside a known kind stands there as it came, as everywhere.
    let mut reply = single("BRAF V600E", "GRCh38")["reply"].clone();
    reply["popularity"] = json!(3);
    let out = ask(
        |_: &Call| (200, reply.to_string(), Vec::new()),
        &["--json", "search", "BRAF V600E"],
        "",
    );
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
}

/// A new kind of answer may use a known name for something else.
#[test]
fn a_new_kind_of_answer_or_a_damaged_row_never_costs_another_row() {
    let good = single("BRAF V600E", "GRCh38")["reply"].clone();
    let shared = json!({"status": "ok", "assembly": "GRCh38", "releases": {"names": "1"}});
    let row = |input: &str, fields: Value| {
        let mut row = json!({"status": "ok", "input": input});
        let fields = fields.as_object().unwrap().clone();
        row.as_object_mut().unwrap().extend(fields);
        row
    };
    let new_kinds = [
        ("no names", json!({"hgvs_g": "NC_000007.14:g.140753336A>T"})),
        (
            "names in words",
            json!({"hgvs_g": "NC_000007.14:g.140753336A>T", "names": "BRAF V600E"}),
        ),
        (
            "two genes",
            json!({"gene": ["BRAF", "KIAA1549"], "fits_canonical": "partly"}),
        ),
        (
            "another clinvar",
            json!({"clinvar": [{"variant_id": 13961}], "read_as": 1}),
        ),
    ];
    for (name, fields) in &new_kinds {
        let mut reply = row(name, fields.clone());
        reply
            .as_object_mut()
            .unwrap()
            .extend(shared.as_object().unwrap().clone());
        let service = |_: &Call| (200, reply.to_string(), Vec::new());
        let out = ask(service, &["--json", "search", name], "");
        assert_eq!(out.status.code(), Some(0), "{name}: {}", text(&out.stderr));
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), reply);
        let out = ask(service, &["--tsv", "search", name], "");
        let [line] = &table(&out)[..] else {
            panic!("{name}");
        };
        assert_eq!(line["kind"], "unknown", "{name}");
        let more: Value = serde_json::from_str(line["more"].as_str().unwrap()).unwrap();
        assert_eq!(more, *fields, "{name}");
    }

    // These are of a known kind, and can't be read.
    let mut elsewhere = good["changes"][0].clone();
    elsewhere["transcript"] = json!("NM_000000.1");
    let damaged = [
        (
            "changes in words",
            json!({"gene": "BRAF", "changes": "two"}),
        ),
        (
            "another transcript",
            json!({"gene": "BRAF", "changes": [elsewhere]}),
        ),
    ];
    let mut rows = vec![good.clone()];
    rows.extend(
        new_kinds
            .iter()
            .chain(&damaged)
            .map(|(name, fields)| row(name, fields.clone())),
    );
    rows.push(good);
    for row in &mut rows {
        let row = row.as_object_mut().unwrap();
        for envelope in ["assembly", "canonical_set", "releases"] {
            row.remove(envelope);
        }
    }
    let names: Vec<_> = rows
        .iter()
        .map(|row| row["input"].as_str().unwrap())
        .collect();
    let reply = json!({"assembly": "GRCh38", "releases": {"names": "1"}, "results": rows});
    let service = |_: &Call| (200, reply.to_string(), Vec::new());
    let out = ask(service, &["--tsv", "search", "-"], &names.join("\n"));
    let kinds: Vec<_> = table(&out)
        .iter()
        .map(|row| {
            let [input, kind, error] = ["input", "kind", "error_code"].map(|name| &row[name]);
            format!("{input} {kind} {error}").replace('"', "")
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "BRAF V600E changes ",
            "BRAF V600E changes ",
            "no names unknown ",
            "names in words unknown ",
            "two genes unknown ",
            "another clinvar unknown ",
            "changes in words  invalid_response",
            "another transcript  invalid_response",
            "BRAF V600E changes ",
            "BRAF V600E changes ",
        ],
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_name_comes_back_as_it_was_typed() {
    let sent = |call: &Call| {
        assert!(!call.body.contains("\" "), "{}", call.body);
        recorded(call)
    };
    let typed = " BRAF V600E  ";
    let out = ask(sent, &["--json", "search", typed], "");
    let row: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(row["input"], typed, "{}", text(&out.stderr));
    let file = " CFTR F508del\r\nBRAF V600E  \n\nBRAF V600E\n";
    let out = ask(sent, &["--tsv", "search", " BRAF V600E", "-"], file);
    let mut names: Vec<_> = table(&out).iter().map(|row| row["input"].clone()).collect();
    names.dedup();
    let typed = [" BRAF V600E", " CFTR F508del", "BRAF V600E  ", "BRAF V600E"];
    assert_eq!(names, typed, "{}", text(&out.stderr));
}

#[test]
fn a_message_names_the_command_and_not_an_address() {
    let refusal = json!({"status": "error", "error": {"code": "unsupported_syntax",
        "message": "Several DNA changes can give one protein change. Send this to `/search` to list them.",
        "details": {"send_to": "/search"}}});
    let service = |_: &Call| (422, refusal.to_string(), Vec::new());
    for command in ["annotate", "transcripts", "normalize", "g-to-c", "c-to-p"] {
        let out = ask(service, &[command, "BRAF V600E"], "");
        assert_eq!(out.status.code(), Some(1), "{command}");
        assert_eq!(
            text(&out.stderr),
            "unsupported_syntax: Several DNA changes can give one protein change. Send this to `hgvs search` to list them.\n"
        );
    }
    let batch = json!({"assembly": "GRCh38", "releases": {"names": "1", "clinvar": "1"}, "results":
        [{"status": "error", "input": "BRAF V600E", "error": refusal["error"]}]});
    let service = |_: &Call| (200, batch.to_string(), Vec::new());
    let out = ask(service, &["--json", "annotate", "-"], "BRAF V600E\n");
    let row: Value = serde_json::from_slice(&out.stdout).unwrap();
    let said = row["error"]["message"].as_str().unwrap();
    assert!(said.contains("`hgvs search`"), "{said}");
    let valid = json!({"assembly": "GRCh38", "input": "BRAF V600E", "status": "ok", "valid": false,
        "syntax_ok": false, "reference_ok": null, "issues": [{"code": "invalid_input",
        "message": refusal["error"]["message"]}]});
    let service = |_: &Call| (200, valid.to_string(), Vec::new());
    let out = ask(service, &["--json", "validate", "BRAF V600E"], "");
    let row: Value = serde_json::from_slice(&out.stdout).unwrap();
    let said = row["issues"][0]["message"].as_str().unwrap();
    assert!(said.contains("`hgvs search`"), "{said}");
    // The search in turn points to the lookup.
    let out = ask(recorded, &["search", "BRCA2 S1982fs"], "");
    assert!(
        text(&out.stderr).contains("to `hgvs annotate`, such as"),
        "{}",
        text(&out.stderr)
    );
    // The address of a gene holds its name.
    let out = ask(recorded, &["search", "BRAF"], "");
    let said = "For every variant of the gene, ask `hgvs gene BRAF`.\n";
    assert!(text(&out.stderr).ends_with(said), "{}", text(&out.stderr));
}

#[test]
fn a_service_without_a_search_is_named_as_the_reason() {
    let service = |_: &Call| {
        let error = json!({"error": {"code": "not_found_route", "message": "Nothing is here."}});
        (404, error.to_string(), Vec::new())
    };
    let said = "not_found_route: This service has no search yet. Ask whoever runs it for an update, or send exact names to `hgvs annotate`.\n";
    let out = ask(service, &["search", "BRAF V600E"], "");
    assert_eq!(text(&out.stderr), said);
    assert_eq!(out.status.code(), Some(4));
    let out = ask(service, &["search", "-"], "BRAF V600E\nCFTR F508del\n");
    assert!(
        text(&out.stderr).contains(said.trim_end()),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(4));
}

#[test]
fn spaces_around_a_name_are_not_sent_and_an_empty_one_is_called_empty() {
    let parsed = |call: &Call| {
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let name = asked["variant"].as_str().unwrap();
        (200, super::parse_ok_row(name).to_string(), Vec::new())
    };
    let out = ask(parsed, &["--json", "parse", " NM_004333.6:c.1799T>A\t"], "");
    let row: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(row["hgvs"], "NM_004333.6:c.1799T>A");

    // Nothing is sent for an empty name.
    let unasked = |call: &Call| panic!("{}", call.body);
    let out = ask(unasked, &["--json", "parse", "  "], "");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("Variant argument 1 is empty"));
}

#[test]
fn the_prompt_takes_a_name_with_spaces_as_it_stands() {
    let typed = "search KCND3:c.1798G>A (p.Gly600Arg)\n:verb search\nBRAF V600E\nsearch 'BRAF V600E' 'CFTR F508del'\n";
    let out = ask(recorded, &["shell", "--force-interactive"], typed);
    let shown = text(&out.stdout);
    let starts: Vec<_> = shown
        .lines()
        .map(|line| line.split('\t').next().unwrap())
        .collect();
    let paper = "KCND3:c.1798G>A (p.Gly600Arg)";
    let (braf, cftr) = ("BRAF V600E", "CFTR F508del");
    assert_eq!(
        starts,
        [
            CLINVAR, paper, paper, paper, braf, braf, braf, braf, cftr, cftr
        ],
        "{shown}"
    );
}

/// Each request that finds no idle connection opens another one. The replies wait a moment, so
/// that four requests are under way together. A slow machine can only open fewer connections.
#[test]
fn a_batch_opens_no_more_connections_than_it_sends_requests_at_once() {
    let names: Vec<_> = (1..=1000)
        .map(|i| format!("NC_000001.11:g.{i}A>T"))
        .collect();
    let answer = |_: usize, body: &str| {
        let asked: Value = serde_json::from_str(body).unwrap();
        let names = asked["variants"].as_array().unwrap().iter();
        let rows: Vec<_> = names
            .map(|name| super::parse_ok_row(name.as_str().unwrap()))
            .collect();
        Action::Delayed {
            delay: Duration::from_millis(20),
            status: 200,
            body: super::chunk(&rows).to_string(),
        }
    };
    let args = ["--batch-size", "25", "--parallel", "4"];
    let (out, calls) = serve_matching(answer, |url| {
        command()
            .args(["--url", url, "--json", "parse"])
            .args(args)
            .args(&names)
            .output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(calls.len(), 40);
    let ports: BTreeSet<_> = calls.iter().map(|call| call.peer_port).collect();
    assert!(
        ports.len() <= 4,
        "{} connections for 40 requests, 4 at once",
        ports.len()
    );
}

#[test]
fn a_tab_after_the_name_moves_no_column_of_the_plain_text() {
    for name in ["BRAF V600E", "KCND3:c.1798G>A (p.Gly600Arg)"] {
        let plain = |typed: &str| {
            let out = ask(recorded, &["search", typed], "");
            String::from_utf8(out.stdout).unwrap()
        };
        let clean = plain(name);
        assert!(clean.starts_with(&format!("{CLINVAR}\n{name}")), "{clean}");
        let spaced = clean.replace(&format!("{name}\t"), &format!("{name} \t"));
        assert_eq!(plain(&format!("{name}\t")), spaced);
        assert_eq!(plain(&format!("{name}\n")), spaced);
    }
}

#[test]
fn only_the_service_marks_a_change_even_among_readings() {
    let counted = lines("HBB E6V", "GRCh38");
    let marked: Vec<_> = counted
        .iter()
        .filter(|line| line.contains("\tanswer: "))
        .collect();
    assert_eq!(marked.len(), 1);
    assert!(marked[0].contains("NC_000011.10:g.5227002T>A"));
    assert!(marked[0].ends_with("\tanswer: read as HBB E7V: the only change of a single base, and ClinVar has a record of it"));
    for name in ["PTEN K183*", "MECP2 Arg306Cys"] {
        assert!(!lines(name, "GRCh38").join("\n").contains("\tanswer: "));
    }

    let mut reply = single("BRAF V600E", "GRCh38")["reply"].clone();
    let show = |body: &Value| {
        let out = ask(
            |_| (200, body.to_string(), Vec::new()),
            &["search", "BRAF V600E"],
            "",
        );
        assert!(out.status.success());
        text(&out.stdout)
    };
    reply.as_object_mut().unwrap().remove("answer");
    let old = show(&reply);
    assert!(!old.contains("\tanswer: "));
    reply["answer"] =
        json!({"address": reply["changes"][1]["address"], "because": "other\u{1b}reason"});
    assert_eq!(
        show(&reply),
        format!("{}\tanswer: other\\u{{1b}}reason\n", old.trim_end())
    );
}

#[test]
fn rust_exposes_the_answer_beside_changes_or_readings() {
    let read = |reply: Value| {
        serde_json::from_value::<hgvs_sh::SearchResponse>(reply)
            .unwrap()
            .result
    };
    let mut reply = single("BRAF V600E", "GRCh38")["reply"].clone();
    let found = read(reply.clone());
    let answer = found.answer.unwrap();
    assert_eq!(answer.address, "/variant/GRCh38-7-140753336-A-T");
    assert_eq!(
        answer.because,
        "the only change of a single base, and ClinVar has a record of it"
    );
    reply.as_object_mut().unwrap().remove("answer");
    assert!(read(reply).answer.is_none());
    let search = |name| read(single(name, "GRCh38")["reply"].clone());
    assert!(search("PTEN K183*").answer.is_none());
    let multiple = search("MECP2 Arg306Cys");
    assert_eq!(multiple.readings.unwrap().len(), 2);
    assert!(multiple.answer.is_none());
    let older = search("HBB E6V");
    assert_eq!(
        older.answer.unwrap().address,
        "/variant/GRCh38-11-5227002-T-A"
    );
}
