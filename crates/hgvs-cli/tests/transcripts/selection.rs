//! Synthetic labels on the public overlap fixture check that readers keep any label text.

use super::{EMPTY, OVERLAP, WRONG, chunk, command, empty, overlap, refuse_placement, transcripts};
use hgvs_loopback::replay;
use serde_json::{Value, json};

const FIRST: &str = "NM_001304360.1";
const SECOND: &str = "NM_001304360.2";

#[test]
fn preserve_order_and_print_the_label_independently_of_canonical_status() {
    for label in [
        "mane_select",
        "mane_plus_clinical",
        "refseq_select",
        "listed",
        "future_label",
    ] {
        let mut answer = overlap();
        answer["names"][0]["label"] = label.into();
        answer["names"][1]["label"] = "listed".into();
        let reply = answer.to_string();
        let (out, calls) = replay(&mut transcripts(&[OVERLAP]), 200, &reply).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            answer
        );
        let (out, calls) = replay(command().args(["transcripts", OVERLAP]), 200, &reply).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!(
                "{OVERLAP} (GRCh38, 2026-12-23, canonical set mane)\n\
             {OVERLAP}\tCFAP74\t{SECOND}:c.-20+3701G>A\tintron 1/38\t[canonical, {label}]\tENST00000682832.2\n\
             {OVERLAP}\tCFAP74\t{FIRST}:c.-20+3701G>A\tintron 1/38\t[listed]\n"
            )
        );
    }
}

#[test]
fn distinguish_default_source_from_designation_in_every_format() {
    let mut private = overlap();
    private["canonical_set"] = "private".into();
    let mut listed = private.clone();
    listed["names"][1]["canonical"] = true.into();
    listed["names"][1]["label"] = "listed".into();
    listed["names"][0]["canonical"] = false.into();
    listed["names"].as_array_mut().unwrap().reverse();
    let mut disabled = overlap();
    disabled.as_object_mut().unwrap().remove("canonical_set");
    disabled["names"][0]["canonical"] = false.into();
    refuse_placement(&mut disabled["names"][1]);
    let mut missing = disabled.clone();
    missing["canonical_set"] = "mane".into();
    missing["genes_without_canonical"] = json!(["CFAP74"]);

    for (answer, set, chosen, label, genes) in [
        (overlap(), "mane", SECOND, "mane_select", ""),
        (private, "private", SECOND, "mane_select", ""),
        (listed, "private", FIRST, "listed", ""),
        (missing, "mane", "", "", "CFAP74"),
        (disabled, "", "", "", ""),
        (empty(), "mane", "", "", ""),
    ] {
        let input = answer["input"].as_str().unwrap();
        let run = |args: &[&str]| {
            let (out, calls) = replay(command().args(args), 200, &answer.to_string()).unwrap();
            assert_eq!(calls.len(), 1);
            assert!(out.status.success(), "{:?}", out.stderr);
            String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(
            serde_json::from_str::<Value>(&run(&["--json", "transcripts", input])).unwrap(),
            answer
        );
        let text = run(&["transcripts", input]);
        let source = if set.is_empty() { "none" } else { set };
        assert_eq!(text.matches("canonical set ").count(), 1);
        assert!(text.contains(&format!("canonical set {source})")), "{text}");
        assert_eq!(
            text.contains("genes without canonical: CFAP74"),
            !genes.is_empty()
        );
        assert_eq!(text.contains("no overlapping transcripts"), input == EMPTY);
        let selected = text.lines().find(|line| line.contains("[canonical"));
        if chosen.is_empty() {
            assert!(selected.is_none(), "unexpected default in {text}");
        } else {
            let line = selected.unwrap();
            assert!(
                line.contains(chosen) && line.contains(&format!("[canonical, {label}]")),
                "{line}"
            );
        }
        let tsv = run(&["--tsv", "transcripts", input]);
        let mut lines = tsv.lines();
        assert_eq!(
            lines.next().unwrap().split('\t').nth(3),
            Some("canonical_set")
        );
        let rows = lines
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), if input == EMPTY { 1 } else { 2 });
        assert_eq!(
            rows.iter().filter(|row| row[9] == "true").count(),
            usize::from(!chosen.is_empty())
        );
        for row in rows {
            assert_eq!(row[3], set);
            assert_eq!(row[21], if input == EMPTY { "0" } else { "2" });
            assert_eq!(row[22], genes);
            assert_eq!(row[9] == "true", !chosen.is_empty() && row[5] == chosen);
            if row[9] == "true" {
                assert_eq!(row[10], label);
            }
        }
    }
}

#[test]
fn mixed_batch_checks_every_canonical_row_before_emitting_a_chunk() {
    let inputs = [OVERLAP, WRONG, EMPTY, OVERLAP];
    let mut rows = [
        overlap(),
        crate::refusal_row(WRONG, "reference_mismatch", "Wrong base"),
        empty(),
        overlap(),
    ];
    let (out, calls) = replay(&mut transcripts(&inputs), 200, &chunk(&rows).to_string()).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":inputs,"assembly":"GRCh38"})
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stderr, b"{\"failed\":1}\n");
    let actual = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(actual, rows);
    rows[3]["names"][1]["canonical"] = true.into();
    let (out, _) = replay(&mut transcripts(&inputs), 200, &chunk(&rows).to_string()).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "unverified chunk escaped");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
        "invalid_response"
    );
}

#[test]
fn sdk_separates_canonical_status_from_placement_and_rejects_a_wrong_version() {
    use hgvs_sh::Client;
    let mut listed = overlap();
    listed["names"][0]["label"] = "listed".into();
    refuse_placement(&mut listed["names"][0]);
    let mut wrong = overlap();
    wrong["names"][0]["transcript"] = "NM_001304360.3".into();
    let bad = chunk(&[wrong]);
    let ((one, rows), calls) = hgvs_loopback::scripted(
        &[(200, &listed.to_string()), (200, &bad.to_string())],
        |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let answer = client.transcripts(OVERLAP);
            let rows = client
                .transcripts_batch([OVERLAP])
                .collect::<Result<Vec<_>, _>>();
            Ok((answer, rows))
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2);
    let result = one.unwrap().result;
    assert_eq!(result.names.as_ref().unwrap()[0].transcript, SECOND);
    let canonical = result.canonical().unwrap();
    assert_eq!(canonical.transcript, SECOND);
    assert_eq!(canonical.label.as_deref(), Some("listed"));
    assert_eq!(canonical.error.as_ref().unwrap().code, "mapping_failed");
    assert_eq!(rows.unwrap_err().code(), "invalid_response");
}
