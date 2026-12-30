//! A saved selection stays local. Only its resolved fields go on the wire.

use super::command;
use hgvs_loopback::replay;
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/profiles");
const CONFIG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/profiles/hgvs/config.toml"
);
const BAD: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/profiles/bad.toml");

fn identifier_single() -> Value {
    json!({
        "status": "ok",
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "input": "test",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "clinvar": {"records": [{"variant_id": 123}]}
    })
}

type Case<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)]);

#[test]
fn cli_resolves_selection_before_sending_one_request() {
    let cases: &[Case<'_>] = &[
        (
            &["--config", CONFIG, "--profile", "identifier"],
            &[("HGVS_CONFIG", BAD), ("HGVS_PROFILE", "protein")],
        ),
        (
            &[
                "--profile",
                "protein",
                "--fields",
                "clinvar.records.variant_id",
            ],
            &[("HGVS_CONFIG", CONFIG)],
        ),
        (&[], &[("XDG_CONFIG_HOME", ROOT)]),
        (
            &[
                "--profile",
                "both",
                "--fields",
                "clinvar.records.variant_id",
            ],
            &[("HGVS_CONFIG", CONFIG)],
        ),
        (
            &["--config", CONFIG, "--profile", "both"],
            &[("HGVS_FIELDS", "clinvar.records.variant_id")],
        ),
        (
            &["--fields", "clinvar.records.variant_id"],
            &[("HGVS_FIELDS", "names.protein.hgvs_p")],
        ),
        (
            &[],
            &[
                ("HGVS_CONFIG", CONFIG),
                ("HGVS_PROFILE", "protein"),
                ("HGVS_FIELDS", "clinvar.records.variant_id"),
            ],
        ),
    ];
    let reply = identifier_single();
    for &(args, vars) in cases {
        let mut cmd = command();
        cmd.args(["--json", "annotate", "test"])
            .args(args)
            .envs(vars.iter().copied());
        let (output, calls) = replay(&mut cmd, 200, &reply.to_string()).unwrap();
        assert_eq!(calls.len(), 1, "arguments {args:?} and variables {vars:?}");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body).unwrap(),
            json!({"variant":"test","transcripts":"canonical","fields":["clinvar.records.variant_id"]})
        );
        assert!(output.status.success(), "selection failed");
        assert!(output.stderr.is_empty(), "unexpected diagnostic");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            reply
        );
    }
}

#[test]
fn protein_profile_alone_selects_only_names_protein() {
    let mut cmd = command();
    cmd.args([
        "--json",
        "--config",
        CONFIG,
        "--profile",
        "protein",
        "annotate",
        "test",
    ]);
    let reply = json!({
        "status": "ok",
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "example"},
        "input": "test",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "names": [{
            "transcript": "NM_999999999.1",
            "gene": "SYNGENE",
            "canonical": true,
            "hgvs_c": "NM_999999999.1:c.4G>A",
            "protein": {"prediction": "known", "hgvs_p": "NP_999999999.1:p.(Ala2Thr)"}
        }],
        "names_available": 1
    });
    let (output, calls) = replay(&mut cmd, 200, &reply.to_string()).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variant":"test","transcripts":"canonical","fields":["names.protein.hgvs_p"]})
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        reply
    );
    assert!(output.status.success(), "protein profile failed");
}

#[test]
fn sdk_resolves_explicit_settings_without_discovery() {
    use hgvs_sh::ClientOptions;
    let config = || ClientOptions {
        config: Some(CONFIG.into()),
        ..Default::default()
    };
    let saved = config().resolve().unwrap();
    assert_eq!(
        saved.fields,
        ["clinvar.records.variant_id"],
        "saved fields mismatch"
    );
    let overridden = ClientOptions {
        profile: Some("both".into()),
        fields: Some(vec!["names".into()]),
        ..config()
    }
    .resolve()
    .unwrap();
    assert_eq!(overridden.fields, ["names"], "overridden fields mismatch");
    let builtin = ClientOptions::default().resolve().unwrap();
    assert_eq!(
        builtin.fields,
        ["names", "clinvar"],
        "default fields mismatch"
    );
}

#[test]
fn bad_configuration_sends_nothing() {
    type BadConfigCase<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)], i32, &'a [&'a str]);
    let cases: &[BadConfigCase<'_>] = &[
        (
            &["--config", CONFIG, "--profile", "missing-profile"],
            &[],
            2,
            &["missing-profile"],
        ),
        (&["--config", BAD], &[], 5, &[]),
        (
            &["--config", "missing-config-file.toml"],
            &[],
            5,
            &["missing-config-file.toml"],
        ),
        (&["--fields", "unknown.field"], &[], 2, &["unknown.field"]),
        (&["--fields", "names,names"], &[], 2, &["names"]),
        (
            &[],
            &[("HGVS_FIELDS", "unknown.field")],
            5,
            &["unknown.field"],
        ),
        (&[], &[("HGVS_FIELDS", "clinvar,")], 5, &[]),
    ];
    for &(args, vars, expected_code, must_contain) in cases {
        let mut cmd = command();
        cmd.args(["--json", "annotate", "test"])
            .args(args)
            .envs(vars.iter().copied());
        let (output, calls) = replay(&mut cmd, 200, "{}").unwrap();
        assert_eq!(
            calls.len(),
            usize::from(must_contain.contains(&"unknown.field"))
        );
        assert!(calls.iter().all(|call| call.path == "/info"));
        assert_eq!(
            output.status.code(),
            Some(expected_code),
            "arguments {args:?} and variables {vars:?}"
        );
        assert!(output.stdout.is_empty(), "diagnostic on stdout");
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["error"]["code"], "invalid_config");
        let message = error["error"]["message"].as_str().unwrap_or_default();
        for needle in must_contain {
            assert!(
                message.contains(needle),
                "message {message:?} missing {needle:?} for {args:?} {vars:?}"
            );
        }
    }
}

#[test]
fn mixed_batch_uses_the_selected_profile() {
    let mut cmd = command();
    cmd.args([
        "--json",
        "--config",
        CONFIG,
        "--profile",
        "identifier",
        "annotate",
        "test",
        "bad",
    ]);
    let reply = json!({
        "assembly": "GRCh38",
        "releases": {"clinvar": "example"},
        "results": [
            {
                "status": "ok",
                "input": "test",
                "hgvs_g": "NC_000007.14:g.140753336A>T",
                "clinvar": {"records": [{"variant_id": 123}]}
            },
            {
                "status": "error",
                "input": "bad",
                "error": {"code": "invalid_input", "message": "Invalid"}
            }
        ]
    });
    let (output, calls) = replay(&mut cmd, 200, &reply.to_string()).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].body).unwrap(),
        json!({"variants":["test","bad"],"transcripts":"canonical","fields":["clinvar.records.variant_id"]})
    );
    assert!(output.status.success(), "mixed batch failed");
    let rows = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter::<Value>()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], identifier_single());
    assert_eq!(rows[1], reply["results"][1]);
}

#[test]
fn unchosen_profile_with_other_settings_is_allowed() {
    let dir =
        std::env::temp_dir().join(format!("hgvs-cli-unchosen-profile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shared = dir.join("shared.toml");
    std::fs::write(
        &shared,
        r#"
[profiles.python_only]
url = "https://private-sentinel.invalid"
assembly = "GRCh37"
batch_size = 17

[profiles.cli_safe]
fields = ["clinvar.records.variant_id"]
"#,
    )
    .unwrap();
    let shared_s = shared.to_str().unwrap();
    let reply = identifier_single();
    let mut cmd = command();
    cmd.args([
        "--json",
        "--config",
        shared_s,
        "--profile",
        "cli_safe",
        "annotate",
        "test",
    ]);
    let (output, calls) = replay(&mut cmd, 200, &reply.to_string()).unwrap();
    assert_eq!(calls.len(), 1);
    assert!(
        output.status.success(),
        "unchosen profile must not fail cli_safe"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
