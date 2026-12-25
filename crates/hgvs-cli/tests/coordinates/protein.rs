//! Protein spelling is requested from the service. Unknown and absent are successful outcomes.

use super::{C, SETTINGS, call, command};
use hgvs_loopback::replay;
use serde_json::{Value, json};

const KNOWN: &str = include_str!("../../../../conformance/map/protein.json");
const UNKNOWN: &str = "NM_004333.6:c.1A>G";
const SPLICE_SITE: &str = "NM_004333.6:c.1860+1G>A";
const ABSENT: &str = "NM_001304360.2:c.-20+3701G>A";
const WRONG: &str = "NM_004333.6:c.1799A>T";

fn request(input: &str, three_letter: bool, predicted: bool) -> Value {
    json!({"variant":input,"assembly":"GRCh38","three_letter":three_letter,"predicted":predicted})
}

fn unknown() -> Value {
    serde_json::from_str(include_str!(
        "../../../../conformance/map/protein-unknown.json"
    ))
    .unwrap()
}

/// An older service names nothing but the unknown effect here.
fn older_unknown() -> Value {
    let mut body = unknown();
    body["protein"]["hgvs_p"] = json!("NP_004324.2:p.?");
    body
}

fn splice_site() -> Value {
    serde_json::from_str(include_str!(
        "../../../../conformance/map/protein-splice-site.json"
    ))
    .unwrap()
}

/// An older service gives no protein here.
fn older_splice_site() -> Value {
    let mut body = splice_site();
    body["protein"] = json!({"prediction": "absent"});
    body
}

fn absent() -> Value {
    json!({"status":"ok","input":ABSENT,"assembly":"GRCh38","releases":{"names":"2026-12-23"},
        "transcript":"NM_001304360.2","protein":{"prediction":"absent"},
        "consequence":"intronic","so_terms":["SO:0001627"],
        "location":{"region":"intron","number":1,"total":38}})
}

fn refusal() -> Value {
    json!({"code":"reference_mismatch","message":"Wrong base","details":{"expected_ref":"A","observed_ref":"T"}})
}

#[test]
fn spelling_controls_are_independent() {
    for (args, three_letter, predicted, description) in [
        (&[C][..], true, true, "NP_004324.2:p.(Val600Glu)"),
        (&[C, "--one-letter"], false, true, "NP_004324.2:p.(V600E)"),
        (
            &[C, "--no-predicted"],
            true,
            false,
            "NP_004324.2:p.Val600Glu",
        ),
        (
            &[C, "--one-letter", "--no-predicted"],
            false,
            false,
            "NP_004324.2:p.V600E",
        ),
    ] {
        let mut body: Value = serde_json::from_str(KNOWN).unwrap();
        body["protein"]["hgvs_p"] = description.into();
        let out = call(
            "c-to-p",
            args,
            200,
            &body,
            request(C, three_letter, predicted),
        )
        .unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), body);
    }
}

#[test]
fn unknown_absent_and_refused() {
    for (input, body) in [
        (UNKNOWN, older_unknown()),
        (SPLICE_SITE, splice_site()),
        (SPLICE_SITE, older_splice_site()),
        (ABSENT, absent()),
    ] {
        let out = call(
            "c-to-p",
            &[input, "--one-letter", "--no-predicted"],
            200,
            &body,
            request(input, false, false),
        )
        .unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), body);
        assert!(out.stderr.is_empty(), "uncertainty is a completed result");
    }
    let error = json!({"error":refusal()});
    let out = call("c-to-p", &[WRONG], 422, &error, request(WRONG, true, true)).unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty(), "refusal produced a protein");
    assert_eq!(serde_json::from_slice::<Value>(&out.stderr).unwrap(), error);

    let mut cmd = command();
    cmd.args(["--config", SETTINGS, "--json", "c-to-p", C]);
    let (out, calls) = replay(&mut cmd, 503, "unavailable").unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "failed request produced a protein");
}

#[test]
fn mixed_batch_does_not_emit_an_inconsistent_chunk() {
    let inputs = [C, UNKNOWN, WRONG, ABSENT, C];
    let request =
        json!({"variants":inputs,"assembly":"GRCh38","three_letter":true,"predicted":true});
    let result: Value = serde_json::from_str(KNOWN).unwrap();
    let mut rows = [
        result.clone(),
        unknown(),
        json!({"status":"error","input":WRONG,"error":refusal()}),
        absent(),
        result,
    ];
    let out = call(
        "c-to-p",
        &inputs,
        200,
        &crate::chunk(&rows),
        request.clone(),
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stderr, b"{\"failed\":1}\n");
    let actual = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(actual, rows);
    rows[4]["protein"]["prediction"] = json!(0);
    let out = call("c-to-p", &inputs, 200, &crate::chunk(&rows), request).unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "partial chunk escaped");
}

#[test]
fn rejects_inconsistent_predictions() {
    for (field, value) in [
        ("input", json!(WRONG)),
        ("assembly", json!("GRCh37")),
        ("releases", json!({"names":""})),
        ("transcript", json!("NM_004333.5")),
        ("hgvs_p", json!("NP_004324:p.(Val600Glu)")),
        ("hgvs_p", json!("NP_004324.2:p.?")),
        ("hgvs_p", json!("NP_004324.2:p.(?)")),
        ("hgvs_p", json!("NP_004324.2:p.()")),
        ("hgvs_p", Value::Null),
        ("status", json!({"ok":null})),
        ("prediction", json!("unknown")),
        ("prediction", json!("absent")),
        ("location", json!({"region":"intron","number":2,"total":1})),
        ("codon", json!(0)),
        ("location", Value::Null),
        ("so_terms", json!([0])),
    ] {
        let mut body: Value = serde_json::from_str(KNOWN).unwrap();
        if matches!(field, "prediction" | "hgvs_p") {
            body["protein"][field] = value;
        } else {
            body[field] = value;
        }
        let out = call("c-to-p", &[C], 200, &body, request(C, true, true)).unwrap();
        assert_eq!(out.status.code(), Some(4), "{field}");
        assert!(out.stdout.is_empty(), "malformed result escaped");
    }
    let out = call(
        "c-to-p",
        &[C],
        422,
        &json!({"error":["invalid_input","bad"]}),
        request(C, true, true),
    )
    .unwrap();
    assert!(out.stdout.is_empty(), "positional refusal escaped");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
        "invalid_response"
    );
}

#[test]
fn sdk_preserves_synonymous_stop_frameshift_and_missing_positions() {
    use hgvs_sh::{CToPBatchRequest, Client, Prediction};
    let inputs = [
        "NM_999999999.1:c.540C>T",
        "NM_999999999.1:c.1471C>T",
        "NM_999999999.1:c.1066_1067dup",
    ];
    let cases = [
        ("N180=", "synonymous", 180),
        ("Q491*", "nonsense", 491),
        ("S357Dfs*8", "frameshift", 357),
    ];
    let rows = inputs
        .iter()
        .zip(cases)
        .map(|(input, (spelling, consequence, codon))| {
            json!({"status":"ok",
                "input":input,"assembly":"GRCh38","releases":{"names":"example"},
                "transcript":"NM_999999999.1",
                "protein":{"prediction":"known","hgvs_p":format!("NP_999999999.1:p.({spelling})")},
                "consequence":consequence,"so_terms":[],"codon":codon
            })
        })
        .collect::<Vec<_>>();
    let batch = crate::chunk(&rows).to_string();
    let ((single, outcomes), calls) =
        hgvs_loopback::scripted(&[(200, KNOWN), (200, &batch)], |url| {
            let client = Client::new(url).map_err(std::io::Error::other)?;
            let single = client.c_to_p(C);
            let outcomes = client
                .c_to_p_batch(CToPBatchRequest::new(inputs).three_letter(false))
                .collect::<Result<Vec<_>, _>>();
            Ok((single, outcomes))
        })
        .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(single.unwrap().result.protein.prediction, Prediction::Known);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[1].body).unwrap(),
        json!({"variants":inputs,"assembly":"GRCh38","three_letter":false,"predicted":true})
    );
    assert_eq!(
        serde_json::to_value(outcomes.unwrap()).unwrap(),
        json!(rows)
    );
}

/// HGVS writes a changed start codon as `p.(Met1?)`, and what follows from it is still unknown:
/// <https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/>. A service that
/// calls it known is read too. No other name is unknown.
#[test]
fn a_changed_start_codon_has_a_name_and_an_unknown_effect() {
    let answer = |prediction: &str, change: &str, options: &[&str]| {
        let mut body = unknown();
        body["protein"] =
            json!({"prediction": prediction, "hgvs_p": format!("NP_004324.2:p.{change}")});
        let args: Vec<_> = [&[UNKNOWN], options].concat();
        let sent = request(
            UNKNOWN,
            !options.contains(&"--one-letter"),
            !options.contains(&"--no-predicted"),
        );
        let out = call("c-to-p", &args, 200, &body, sent).unwrap();
        if out.status.code() == Some(0) {
            assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), body);
        }
        out.status.code()
    };
    let bare = &["--no-predicted"][..];
    let short = &["--one-letter"][..];
    let both = &["--one-letter", "--no-predicted"][..];
    for prediction in ["unknown", "known"] {
        for (change, options) in [
            ("(Met1?)", &[][..]),
            ("Met1?", bare),
            ("(M1?)", short),
            ("M1?", both),
        ] {
            assert_eq!(answer(prediction, change, options), Some(0), "{change}");
        }
        for (change, options) in [("Met1?", &[][..]), ("(Met1?)", bare), ("M1?", short)] {
            assert_eq!(answer(prediction, change, options), Some(4), "{change}");
        }
    }
    for change in [
        "(Met1Val)",
        "(Met2?)",
        "(Met1=)",
        "(Met1ext-5)",
        "(?)",
        "(Met1??)",
        "(Val600Glu)",
    ] {
        assert_eq!(answer("unknown", change, &[]), Some(4), "{change}");
    }
}

#[test]
fn only_absence_can_omit_the_accession() {
    for (input, mut result, bare) in [
        (
            C,
            serde_json::from_str::<Value>(KNOWN).unwrap(),
            "p.(Val600Glu)",
        ),
        (UNKNOWN, unknown(), "p.(Met1?)"),
        (SPLICE_SITE, splice_site(), "p.?"),
    ] {
        result["protein"]["hgvs_p"] = bare.into();
        let out = call("c-to-p", &[input], 200, &result, request(input, true, true)).unwrap();
        assert_eq!(out.status.code(), Some(4));
        assert!(out.stdout.is_empty(), "unqualified protein escaped");
    }
    let body = absent();
    let out = call("c-to-p", &[ABSENT], 200, &body, request(ABSENT, true, true)).unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), body);
}

#[test]
fn text_rejects_malformed_accessions_and_control_characters() {
    for (accession, spelling) in [
        ("NP_004324.2\nBAD.2", "Val600Glu"),
        ("NP 004324.2", "Val600Glu"),
        ("NP:004324.2", "Val600Glu"),
        ("NP_004324.2.1", "Val600Glu"),
        ("NP_004324.2", "Val600Glu\u{1b}"),
    ] {
        let mut body: Value = serde_json::from_str(KNOWN).unwrap();
        body["protein"]["hgvs_p"] = format!("{accession}:p.({spelling})").into();
        let mut cmd = command();
        cmd.args(["c-to-p", C]);
        let (out, _) = replay(&mut cmd, 200, &body.to_string()).unwrap();
        assert_eq!(out.status.code(), Some(4));
        assert!(out.stdout.is_empty(), "invalid protein reached text output");
    }
}

#[test]
fn text_keeps_uncertainty_distinct_from_absence() {
    for (input, body, expected) in [
        (UNKNOWN, unknown(), "NP_004324.2:p.(Met1?)".to_owned()),
        (UNKNOWN, older_unknown(), "NP_004324.2:p.?".to_owned()),
        (SPLICE_SITE, splice_site(), "NP_004324.2:p.?".to_owned()),
        (ABSENT, absent(), format!("{ABSENT}\tno protein prediction")),
    ] {
        let mut cmd = command();
        cmd.args(["c-to-p", input]);
        let (out, calls) = replay(&mut cmd, 200, &body.to_string()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(out.stdout, format!("{expected}\n").as_bytes());
        assert!(out.stderr.is_empty(), "unexpected diagnostic");
    }
}
