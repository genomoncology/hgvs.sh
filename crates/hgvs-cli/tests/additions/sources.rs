//! A made-up service adds a source after this client ships.
use super::{AnnotationRequest, BatchRequest, Client, Value, command, json};
use hgvs_loopback::{Call, serve};
use std::process::Output;

const NAME: &str = "NC_000007.14:g.140753336A>T";

fn service(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let mut reply = json!({"assembly":"GRCh38","releases":{"newsource":"2026-12-01"}});
    let row = json!({"input":NAME,"hgvs_g":NAME,"status":"ok",
        "newsource":{"first_seen":7,"warnings":["Provisional"]}});
    if call.path == "/info" {
        reply = json!({"fields":{"newsource":"Evidence","newsource.first_seen":"First"},
            "limits":{"max_batch_size":50}});
    } else {
        let request: Value = serde_json::from_str(&call.body).unwrap();
        if let Some(list) = request["variants"].as_array() {
            reply["results"] = json!(vec![row; list.len()]);
        } else {
            reply
                .as_object_mut()
                .unwrap()
                .extend(row.as_object().unwrap().clone());
        }
    }
    (200, reply.to_string(), Vec::new())
}

fn run(args: &[&str], env: &str) -> (Output, Vec<Call>) {
    serve(service, |url| {
        let mut cmd = command();
        if !env.is_empty() {
            cmd.env("HGVS_FIELDS", env);
        }
        cmd.env("HGVS_URL", url)
            .args(["annotate", NAME])
            .args(args)
            .output()
    })
    .unwrap()
}

#[test]
fn new_source_in_text_json_and_columns() {
    for format in ["text", "json", "tsv"] {
        let (out, calls) = run(&["--format", format], "newsource");
        assert!(out.status.success(), "{out:?}");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].path, "/info");
        assert_eq!(
            serde_json::from_str::<Value>(&calls[1].body).unwrap()["fields"],
            json!(["newsource"])
        );
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("2026-12-01"), "{text}");
        let value = match format {
            "text" => {
                for word in ["newsource", "first_seen 7", "warnings [\"Provisional\"]"] {
                    assert!(text.contains(word), "{text}");
                }
                continue;
            }
            "tsv" => {
                let mut lines = text.lines();
                let at = lines
                    .next()
                    .unwrap()
                    .split('\t')
                    .position(|h| h == "more")
                    .unwrap();
                lines.next().unwrap().split('\t').nth(at).unwrap()
            }
            _ => &text,
        };
        assert_eq!(
            serde_json::from_str::<Value>(value).unwrap()["newsource"],
            json!({"first_seen":7,"warnings":["Provisional"]})
        );
    }
}

#[test]
fn new_source_typo_sends_no_variant() {
    let (out, calls) = run(&["--fields", "newsource.first_sen"], "");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Did you mean 'newsource.first_seen'"),
        "{out:?}"
    );
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].path, "/info");
}

#[test]
fn new_source_rust_shares_discovery_with_long_lists() {
    let ((), calls) = serve(service, |url| {
        let client = Client::new(url).unwrap();
        let one = client
            .annotate(AnnotationRequest::new(NAME).fields(["newsource"]))
            .unwrap();
        assert_eq!(
            one.result.more["newsource"]["warnings"],
            json!(["Provisional"])
        );
        let list = BatchRequest::new([NAME; 101]).fields(["newsource.first_seen"]);
        let rows = client
            .annotate_batch(list)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(rows.len(), 101);
        for row in rows {
            assert_eq!(
                serde_json::to_value(row).unwrap()["newsource"]["first_seen"],
                7
            );
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(calls.iter().filter(|c| c.path == "/info").count(), 1);
    assert_eq!(calls.len(), 5);
}

#[test]
fn new_source_marks_survive_a_narrow_request() {
    for mark in [
        json!({"status":"not_covered","reason":"Too few reads"}),
        json!({"status":"zero","warnings":["AC0"],"counted_on":"X"}),
    ] {
        let reply = json!({"assembly":"GRCh38","releases":{"gnomad":"4"},"status":"ok","input":NAME,"hgvs_g":NAME,"gnomad":mark});
        for format in ["json", "text", "tsv"] {
            let mut cmd = command();
            cmd.args([
                "annotate",
                NAME,
                "--fields",
                "gnomad.status",
                "--format",
                format,
            ]);
            let (out, _) = hgvs_loopback::replay(&mut cmd, 200, &reply.to_string()).unwrap();
            assert!(out.status.success(), "{out:?}");
            let text = String::from_utf8(out.stdout).unwrap();
            if format == "json" {
                assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), reply);
            } else if mark["status"] == "zero" {
                let said = format!("{text}{}", String::from_utf8_lossy(&out.stderr));
                assert!(
                    text.contains("AC0") && said.contains("gnomAD counts this part on X."),
                    "{said}"
                );
            } else {
                assert!(text.contains("Too few reads"), "{text}");
            }
        }
    }
}

#[test]
fn new_source_needs_a_release_but_can_have_no_value() {
    for (format, released) in [
        ("json", false),
        ("text", true),
        ("tsv", true),
        ("json", true),
    ] {
        let handler = |call: &Call| {
            let body = if call.path == "/info" {
                json!({"fields":{"gnomad_mt":"Mitochondrial counts"}})
            } else {
                let releases = if released {
                    json!({"gnomad_mt":"3.1","clinvar":"May"})
                } else {
                    json!({"clinvar":"May"})
                };
                json!({"status":"ok","input":NAME,"assembly":"GRCh38","hgvs_g":NAME,"releases":releases,"clinvar":{"status":"no_match"}})
            };
            (200, body.to_string(), vec![])
        };
        let (out, _) = serve(handler, |url| {
            command()
                .env("HGVS_URL", url)
                .args([
                    "--format",
                    format,
                    "annotate",
                    NAME,
                    "--fields",
                    "clinvar,gnomad_mt",
                ])
                .output()
        })
        .unwrap();
        if !released {
            assert_eq!(out.status.code(), Some(4), "{out:?}");
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["code"],
                "invalid_response"
            );
            continue;
        }
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("gnomad_mt") && text.contains("3.1"), "{text}");
        if format == "json" {
            assert_eq!(
                serde_json::from_str::<Value>(&text).unwrap()["clinvar"]["status"],
                "no_match"
            );
        } else {
            assert!(
                text.contains("The service sent nothing from this source."),
                "{text}"
            );
        }
    }
}

#[test]
fn new_source_in_a_file_and_a_pipe() {
    use crate::elsewhere::ask;
    let typed = format!("{NAME}\n{NAME}\n");
    let (out, calls) = ask(
        service,
        &["--json", "annotate", "-", "--fields", "newsource"],
        &typed,
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(calls.iter().filter(|c| c.path == "/info").count(), 1);
    let lines = super::lines(&out.stdout);
    assert_eq!(lines.len(), 2);
    for row in lines {
        assert_eq!(row["newsource"]["first_seen"], 7);
        assert_eq!(row["releases"]["newsource"], "2026-12-01");
    }
    let vcf = "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n7\t140753336\t.\tA\tT\t.\tPASS\t.\n";
    for format in ["tsv", "vcf", "ndjson"] {
        let (out, calls) = ask(
            |call| {
                let (code, body, headers) = service(call);
                if call.path == "/info" {
                    return (code, body, headers);
                }
                let input =
                    serde_json::from_str::<Value>(&call.body).unwrap()["variants"][0].clone();
                let mut reply = serde_json::from_str::<Value>(&body).unwrap();
                reply["results"][0]["input"] = input;
                (code, reply.to_string(), headers)
            },
            &[
                "vcf",
                "-",
                "--assembly",
                "GRCh38",
                "--fields",
                "newsource",
                "--out-format",
                format,
            ],
            vcf,
        );
        assert!(out.status.success(), "{out:?}");
        assert_eq!(calls.iter().filter(|c| c.path == "/info").count(), 1);
        let text = String::from_utf8(out.stdout).unwrap();
        let line = text.lines().last().unwrap();
        for word in ["newsource", "first_seen", "Provisional", "2026-12-01"] {
            assert!(line.contains(word), "{format}: {text}");
        }
    }
}

#[test]
fn new_source_requires_the_service_to_name_it() {
    for info in [json!({}), json!({"fields":{"hgvs_g":"Place"}})] {
        let (out, calls) = serve(
            |_| (200, info.to_string(), vec![]),
            |url| {
                command()
                    .env("HGVS_URL", url)
                    .env("HGVS_FIELDS", "newsource")
                    .args(["annotate", NAME])
                    .output()
            },
        )
        .unwrap();
        assert_eq!(out.status.code(), Some(5), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("Unknown field 'newsource'"));
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].path, "/info");
    }
}

#[test]
fn new_source_after_explicit_info_uses_its_batch_limit() {
    let ((),calls) = serve(|call| {
        if call.path != "/info" { return service(call); }
        let info = json!({"version":"1","transports":["json"],
            "fields":{"newsource":"Evidence"},
            "assemblies":[{"name":"GRCh38","sources":["newsource"],"fields":["newsource.first_seen"],
                "releases":{"newsource":"May"},"catalogs":[],"transcript_ranking":false}],
            "limits":{"max_batch_size":50,"max_body_bytes":100000,"max_hgvs_len":500,
                "max_indel_span":500,"max_literal_insert_len":500}});
        (200, info.to_string(),vec![])
    }, |url| {
        let client = Client::new(url).unwrap();
        client.info().unwrap();
        let rows = client.annotate_batch(BatchRequest::new([NAME;101]).fields(["newsource"]));
        for row in rows {
            assert_eq!(serde_json::to_value(row.unwrap()).unwrap()["newsource"]["first_seen"],7);
        }
        Ok(())
    }).unwrap();
    assert_eq!(calls.iter().filter(|c| c.path == "/info").count(), 1);
    let mut sizes = calls
        .iter()
        .filter(|c| c.path != "/info")
        .map(|c| {
            serde_json::from_str::<Value>(&c.body).unwrap()["variants"]
                .as_array()
                .unwrap()
                .len()
        })
        .collect::<Vec<_>>();
    sizes.sort_unstable();
    assert_eq!(sizes, [1, 50, 50]);
}

#[test]
fn new_source_discovery_keeps_service_errors_and_retries() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for (status, code, exit) in [
        (503, "unavailable", 4),
        (500, "internal", 4),
        (401, "unauthorized", 3),
        (429, "rate_limited", 3),
    ] {
        let count = AtomicUsize::new(0);
        let handler = |call: &Call| {
            if call.path == "/info" && count.fetch_add(1, Ordering::SeqCst) < 2 {
                (
                    status,
                    json!({"status":"error","error":{"code":code,"message":"Try again later."}})
                        .to_string(),
                    vec![],
                )
            } else {
                service(call)
            }
        };
        let ((), calls) = serve(handler, |url| {
            let out = command()
                .env("HGVS_URL", url)
                .args(["--json", "annotate", NAME, "--fields", "newsource"])
                .output()?;
            assert_eq!(out.status.code(), Some(exit), "{out:?}");
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"]["message"],
                "Try again later."
            );
            let client = Client::new(url).unwrap();
            let ask = || client.annotate(AnnotationRequest::new(NAME).fields(["newsource"]));
            assert_eq!(ask().unwrap_err().status(), Some(status));
            assert_eq!(ask().unwrap().result.more["newsource"]["first_seen"], 7);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            calls.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
            ["/info", "/info", "/info", "/annotate"]
        );
    }
}

#[test]
fn new_source_can_appear_between_calls() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for explicit in [true, false] {
        let first = AtomicBool::new(true);
        let ((), calls) = serve(
            |call| {
                if call.path != "/info" {
                    return service(call);
                }
                let mut info = super::super::elsewhere::RECORDED["info"].clone();
                info["fields"] = if first.swap(false, Ordering::SeqCst) {
                    json!({"hgvs_g":"place"})
                } else {
                    json!({"newsource":"Evidence"})
                };
                (200, info.to_string(), vec![])
            },
            |url| {
                let client = Client::new(url).unwrap();
                let ask = || client.annotate(AnnotationRequest::new(NAME).fields(["newsource"]));
                assert_eq!(ask().unwrap_err().code(), "invalid_config");
                if explicit {
                    client.info().unwrap();
                }
                assert_eq!(ask().unwrap().result.more["newsource"]["first_seen"], 7);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            calls.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
            ["/info", "/info", "/annotate"]
        );
    }
}

#[test]
fn a_source_without_a_value_keeps_the_missense_allele_and_clinvar() {
    use crate::elsewhere::{ask, recorded};
    let vcf = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr7\t140753336\tknown\tA\tT\t.\t.\t.\n";
    let (out, _) = ask(
        |call| {
            let (status, body, headers) = recorded(call);
            let mut reply: Value = serde_json::from_str(&body).unwrap();
            if call.path == "/info" {
                reply["fields"]["gnomad_mt"] = "Mitochondrial counts".into();
            } else {
                reply["releases"]["gnomad_mt"] = "3.1".into();
            }
            (status, reply.to_string(), headers)
        },
        &[
            "--json",
            "vcf",
            "-",
            "--fields",
            "clinvar,gnomad_mt",
            "--filter",
            "consequence = missense",
        ],
        vcf,
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success()
            && text.contains("known")
            && text.contains("13961")
            && text.contains("The service sent nothing from this source."),
        "{out:?} {text}"
    );
}
