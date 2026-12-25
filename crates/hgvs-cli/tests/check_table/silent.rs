//! An empty cell, an `ok` and silence each mean that we looked and nothing was wrong. Whatever
//! wasn't looked at, couldn't be looked up or couldn't be judged gets a word, in every mode.

use super::*;

const THREE: &str = "Gene\tTranscript\tcDNA\tProtein
KRAS\tNM_004985.5\tc.34G>A\tp.Gly12Ser
KRAS\tNM_004985.5\tc.35G>A\tp.Gly12Asp
BRCA2\tNM_000059.4\tc.68-7T>A\t
";
const PLACE: &str = "NC_000012.12:g.25245350C>T";

/// The recorded service, which fails with `code` on what `is` says about the path and the text.
pub(super) fn failing(
    code: &'static str,
    is: fn(&str, &str) -> bool,
) -> impl Fn(&Call) -> Reply + Send + Sync {
    move |call| {
        let (status, body, head) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        let asked = serde_json::from_str(&call.body).unwrap_or(Value::Null);
        let kind = recording(&call.path, &asked);
        for row in reply["results"].as_array_mut().into_iter().flatten() {
            let input = row["input"].as_str().unwrap().to_owned();
            if is(kind, &input) {
                *row = json!({"input": input, "status": "error", "error": {"code": code, "message": "No answer."}});
            }
        }
        (status, reply.to_string(), head)
    }
}

/// The status, the note and the frequency of each row.
pub(super) fn short(out: &Output) -> Vec<[String; 3]> {
    let cells = ["hgvs_status", "hgvs_note", "gnomad_frequency"];
    let found = rows(out, '\t').into_iter();
    found
        .map(|row| cells.map(|cell| row[cell].clone()))
        .collect()
}

#[test]
fn a_frequency_that_could_not_be_looked_up_is_no_empty_cell() {
    for (code, exit) in [
        ("timeout", 4),
        ("service_unavailable", 4),
        ("invalid_input", 0),
    ] {
        for more in [&[][..], &["-q"]] {
            let service = failing(code, |kind, text| kind == "annotate" && text == PLACE);
            let (out, _) = ask(service, &[more, &["-"]].concat(), THREE.as_bytes());
            let said = text(&out.stderr);
            assert_eq!(out.status.code(), Some(exit), "{code}: {said}");
            let found = short(&out);
            assert_eq!(
                (&*found[0][0], &*found[0][1], &*found[0][2]),
                ("ok", "", "0.00000342331")
            );
            assert_eq!(
                (&*found[1][0], &*found[1][2]),
                ("check", "couldn't be looked up")
            );
            assert!(
                found[1][1].contains("gnomAD couldn't be looked up"),
                "{found:?}"
            );
            assert_eq!((&*found[2][0], &*found[2][2]), ("ok", "0.00246904"));
            let is_said = said.contains("The service failed on 1 change, and its row says so.");
            assert_eq!(is_said, exit == 4, "{code} {more:?}: {said}");
        }
    }
}

#[test]
fn a_reply_that_is_cut_off_is_no_answer() {
    for path in ["/search", "/annotate"] {
        let service = |call: &Call| {
            let (status, body, head) = recorded(call);
            let end = if call.path == path {
                body.len() / 2
            } else {
                body.len()
            };
            (status, body[..end].to_owned(), head)
        };
        let args = ["-", "-q", "--max-retries", "0"];
        let (out, _) = ask(service, &args, THREE.as_bytes());
        let said = text(&out.stderr);
        assert_eq!(out.status.code(), Some(4), "{path}: {said}");
        assert_eq!(text(&out.stdout), "");
        assert!(said.contains("No table was written."), "{path}: {said}");
    }
}

#[test]
fn every_other_look_up_that_fails_is_said_and_counted() {
    // Only the protein change confirms the default transcript, and the gene has others.
    let typed = "Gene\tcDNA\tProtein\nPTEN\tc.560A>G\tp.(Asp187Gly)\n";
    let on_another = |kind: &str, text: &str| kind == "search" && text.starts_with("NM_");
    let calls = [
        failing("timeout", |kind, _| kind == "transcripts"),
        failing("timeout", on_another),
    ];
    for service in calls {
        let (out, _) = ask(service, &["-"], typed.as_bytes());
        let found = short(&out);
        assert_eq!(found[0][0], "check", "{found:?}");
        assert!(
            found[0][1].to_lowercase().contains("ask again"),
            "{found:?}"
        );
        assert_eq!(out.status.code(), Some(4), "{}", text(&out.stderr));
    }
    // The bases don't fit here, and whether they fit the other build is open.
    let place = "Gene\tPosition\nBRAF\tchr7:g.140453136A>T\n";
    let service = failing("timeout", |kind, _| kind == "on_grch37");
    let (out, _) = ask(service, &["-"], place.as_bytes());
    let found = short(&out);
    assert_eq!(found[0][0], "not_read");
    assert!(
        found[0][1].contains("Whether it fits GRCh37 couldn't be looked up, so ask again."),
        "{found:?}"
    );
    assert_eq!(out.status.code(), Some(4), "{}", text(&out.stderr));
}

#[test]
fn another_change_in_a_column_that_was_not_taken_is_never_ok() {
    let row = |head: &str, cells: &str| {
        let typed = format!(
            "Gene\tTranscript\tcDNA\tProtein\t{head}\nKRAS\tNM_004985.5\tc.34G>A\tp.Gly12Ser\t{cells}\n"
        );
        let (out, _) = ask(recorded, &["-", "-q"], typed.as_bytes());
        let [status, note, _] = short(&out).remove(0);
        (status, note, text(&out.stderr).to_owned())
    };
    for (head, same) in [
        ("HGVS", "c.34G>A"),
        ("HGVS", "NM_004985.5:c.34G>A"),
        ("AA change", "p.G12S"),
    ] {
        let (status, note, said) = row(head, same);
        assert_eq!((&*status, &*note), ("ok", ""), "{head} {same}");
        assert_eq!(
            said.contains("'HGVS' (5) also holds"),
            head == "HGVS",
            "{said}"
        );
    }
    for (head, other) in [
        ("HGVS", "c.35G>A"),
        ("HGVS", "NM_004985.4:c.35G>A"),
        ("AA change", "p.G12D"),
    ] {
        let (status, note, _) = row(head, other);
        assert_eq!(status, "check", "{head} {other}");
        assert!(note.contains(&format!("in '{head}'")), "{note}");
    }
    // On another transcript the same variant can have another name, so nobody can tell.
    let (status, note, said) = row("HGVS", "NM_033360.4:c.40G>A");
    assert_eq!((&*status, &*note), ("ok", ""));
    assert!(said.contains("they weren't looked up"), "{said}");
}

#[test]
fn quiet_hides_the_progress_and_no_missing_answer() {
    let (out, _) = ask(recorded, &["-", "-q"], THREE.as_bytes());
    assert_eq!(text(&out.stderr), "");
    let service = |call: &Call| {
        let (status, body, head) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        for build in reply["assemblies"].as_array_mut().into_iter().flatten() {
            build["releases"].as_object_mut().unwrap().remove("gnomad");
            for list in ["sources", "fields"] {
                let list = build[list].as_array_mut().unwrap();
                list.retain(|name| !name.as_str().unwrap().starts_with("gnomad"));
            }
        }
        (status, reply.to_string(), head)
    };
    let (out, _) = ask(service, &["-", "-q"], THREE.as_bytes());
    assert_eq!(
        text(&out.stderr),
        "The service has no gnomAD frequencies for GRCh38, so that column says \"not available\".\n"
    );
    let sheets = [
        (
            "One",
            book::rows(&[
                &["Gene", "cDNA"],
                &["KRAS", "c.34G>A"],
                &["KRAS", "c.35G>A"],
            ]),
        ),
        (
            "Two",
            book::rows(&[&["Gene", "cDNA"], &["KRAS", "c.34G>A"]]),
        ),
    ];
    let sheets: Vec<_> = sheets
        .iter()
        .map(|(name, rows)| (*name, rows.as_str()))
        .collect();
    let given = book::zipped(&book::parts(&sheets, "", ""));
    let (out, _) = ask(recorded, &["-", "-q"], &given);
    assert!(
        text(&out.stderr).contains("Sheet 'Two' also holds DNA changes"),
        "{}",
        text(&out.stderr)
    );
}
