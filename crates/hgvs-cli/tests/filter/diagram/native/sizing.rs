//! Compare the traffic of an indexed question with a streaming command on the same input.
use super::super::command;
use super::{Call, Client, ScratchDir, Value, Vcf, assert_effects, data, fs, json, reply};
use hgvs_loopback::{Action, serve_calls};
use std::time::Duration;

fn variants(call: &Call) -> Vec<String> {
    let body: Value = serde_json::from_str(&call.body).unwrap();
    serde_json::from_value(body["variants"].clone()).unwrap()
}

fn answer(c: &Call, limit: usize) -> Action {
    let body = if c.path == "/info" {
        json!({"limits":{"max_batch_size":limit}}).to_string()
    } else {
        reply(c, 0).1
    };
    Action::Reply { status: 200, body }
}

fn check_command(url: &str, path: &std::path::Path) -> std::io::Result<()> {
    let out = command()
        .args(["--url", url, "--json", "vcf"])
        .arg(path)
        .args(["--filter", "gene = BRAF"])
        .output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows = super::super::super::rows(&out);
    assert_eq!(rows.len(), 6000);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["row"], i + 1);
        assert_eq!(row["alts"][0]["status"], "ok");
    }
    Ok(())
}

#[test]
fn six_thousand_variants() {
    let dir = ScratchDir::new("sizes");
    let path = dir.0.join("case.vcf");
    let output = dir.0.join("saved.vcf");
    fs::write(&path, data(6000)).unwrap();
    let mut traffic = vec![];
    for job in [
        "command", "count", "choices", "rows", "bars", "shares", "save",
    ] {
        let (_, calls) = serve_calls(
            |_, c| answer(c, 500),
            |url| {
                if job == "command" {
                    return check_command(url, &path);
                }
                let client = Client::new(url).unwrap();
                let mut v = Vcf::open(&path).unwrap().with_client(&client);
                match job {
                    "count" => assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 6000),
                    "choices" => {
                        let values = v.choices("gene").unwrap().values;
                        assert_eq!(values.len(), 1);
                        assert_eq!((&*values[0].value, values[0].count), ("BRAF", Some(6000)));
                    }
                    "rows" => {
                        let rows = v.rows().columns(["gene"]).collect().unwrap();
                        assert_eq!(rows.len(), 6000);
                        for (i, row) in rows.iter().enumerate() {
                            assert_eq!(row.row, i + 1);
                            assert_eq!(row.lines, vec![vec![super::Cell::Text("BRAF".into())]]);
                        }
                    }
                    "bars" => assert_effects(v.effect_bars(None).unwrap(), 6000, "missense"),
                    "shares" => {
                        let super::DiagramData::Bars {
                            total,
                            bars,
                            not_counted,
                            unknown,
                            ..
                        } = v.share_bars(Some("gene = BRAF")).unwrap()
                        else {
                            panic!()
                        };
                        // No sample in this file has an allele fraction.
                        assert_eq!((total.count, not_counted.count), (6000, 6000));
                        assert!(unknown.is_none() && bars.iter().all(|b| b.count == 0));
                    }
                    "save" => {
                        v.save(&output).unwrap();
                        let text = fs::read_to_string(&output)?;
                        let mut records = text.lines().filter(|l| !l.starts_with('#'));
                        for n in 1..=6000 {
                            let row = records.next().unwrap();
                            assert!(
                                row.starts_with(&format!("chr1\t{n}\t.\tA\tT\t99\tPASS\t"))
                                    && row.contains("BRAF")
                            );
                        }
                        assert!(records.next().is_none());
                    }
                    _ => unreachable!(),
                }
                assert_eq!(client.batch_window(), 1000);
                Ok(())
            },
        )
        .unwrap();
        let batches: Vec<_> = calls
            .iter()
            .filter(|c| c.path != "/info")
            .map(variants)
            .collect();
        let mut sent: Vec<_> = batches
            .iter()
            .flatten()
            .map(|s| s.split('|').nth(1).unwrap().parse::<usize>().unwrap())
            .collect();
        sent.sort_unstable();
        assert_eq!(sent, (1..=6000).collect::<Vec<_>>());
        traffic.push((
            job,
            calls.len() - batches.len(),
            batches.len(),
            batches.iter().map(Vec::len).max().unwrap(),
        ));
    }
    for &(_, questions, requests, largest) in &traffic {
        assert!(
            questions == 1 && largest == 500 && requests <= traffic[0].2 + 3,
            "{traffic:?}"
        );
    }
}

fn refuse(status: u16) -> Action {
    let error = if status == 413 {
        json!({"code":"limit_exceeded","message":"Only fifty","details":{"dimension":"max_batch_size","limit":50}})
    } else {
        json!({"code":"timeout","message":"Too slow"})
    };
    Action::Reply {
        status,
        body: json!({"error":error}).to_string(),
    }
}

fn check_genes(v: &Vcf, total: usize) {
    let rows = v.rows().columns(["gene"]).collect().unwrap();
    assert_eq!(rows.len(), total);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.row, i + 1);
        assert_eq!(
            row.lines,
            vec![vec![super::Cell::Text(format!("G{}", i + 1))]]
        );
    }
}

#[test]
fn learn_and_split_in_order() {
    for (limit, refusal, expected) in [(50, 0, 50), (500, 413, 50), (500, 504, 25), (200, 0, 200)] {
        let dir = ScratchDir::new("limits");
        let path = dir.0.join("case.vcf");
        fs::write(&path, data(1637)).unwrap();
        let mut answered = Vec::new();
        let (_, calls) = serve_calls(
            |_, c| {
                if c.path == "/info" {
                    return answer(c, limit);
                }
                if refusal != 0 && variants(c).len() > 50 {
                    return refuse(refusal);
                }
                let mut body: Value = serde_json::from_str(&reply(c, 0).1).unwrap();
                for result in body["results"].as_array_mut().unwrap() {
                    let pos = result["input"].as_str().unwrap().split('|').nth(1).unwrap();
                    answered.push((
                        c.body.contains("NM_000201.1"),
                        pos.parse::<usize>().unwrap(),
                    ));
                    result["names"][0]["gene"] = json!(format!("G{pos}"));
                }
                Action::Reply {
                    status: 200,
                    body: body.to_string(),
                }
            },
            |url| {
                let client = Client::new(url)
                    .unwrap()
                    .with_retry_policy(hgvs_sh::RetryPolicy {
                        max_retries: 0,
                        ..Default::default()
                    });
                let v = Vcf::open(&path).unwrap().with_client(&client);
                check_genes(&v, 1637);
                assert_eq!(
                    client.batch_window(),
                    expected * if expected == 200 { 3 } else { 4 }
                );
                let v = v.transcripts(hgvs_sh::Transcripts::list(["NM_000201.1"]));
                assert_eq!(v.count(Some("gene = G1234")).unwrap(), 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(calls.iter().filter(|c| c.path == "/info").count(), 1);
        answered.sort_unstable();
        let wanted: Vec<_> = [false, true]
            .into_iter()
            .flat_map(|t| (1..=1637).map(move |n| (t, n)))
            .collect();
        assert_eq!(answered, wanted);
        let (later, first): (Vec<_>, Vec<_>) = calls
            .iter()
            .filter(|c| c.path != "/info")
            .partition(|c| c.body.contains("NM_000201.1"));
        assert_eq!(first.iter().map(|c| variants(c).len()).max(), Some(limit));
        let mut sizes: Vec<_> = later.iter().map(|c| variants(c).len()).collect();
        sizes.sort_unstable();
        let mut wanted = vec![1637 % expected];
        wanted.extend(std::iter::repeat_n(expected, 1637 / expected));
        assert_eq!(sizes, wanted);
    }
}

#[test]
fn a_configured_size_is_sent_as_given() {
    let dir = ScratchDir::new("given");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(640)).unwrap();
    for refuses in [false, true] {
        let (_, calls) = serve_calls(
            |_, c| {
                if refuses && c.path != "/info" && variants(c).len() > 50 {
                    refuse(413)
                } else {
                    answer(c, 50)
                }
            },
            |url| {
                let client = Client::new(url)
                    .unwrap()
                    .with_batch_size(super::NonZeroUsize::new(80).unwrap());
                let v = Vcf::open(&path).unwrap().with_client(&client);
                let result = v.count(Some("gene = BRAF"));
                if refuses {
                    let e = result.unwrap_err();
                    assert!(e.to_string().contains("Only fifty"), "{e}");
                } else {
                    assert_eq!(result.unwrap(), 640);
                }
                assert_eq!(client.batch_window(), 320);
                Ok(())
            },
        )
        .unwrap();
        assert!(!calls.is_empty());
        assert!(
            calls
                .iter()
                .all(|c| c.path != "/info" && variants(c).len() == 80)
        );
        if !refuses {
            assert_eq!(calls.len(), 8);
        }
    }
}

#[test]
fn a_timeout_or_oversized_reply_reduces_later_requests() {
    let dir = ScratchDir::new("smaller");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(175)).unwrap();
    for timeout in [true, false] {
        let (_, calls) = serve_calls(
            |_, c| {
                if c.path == "/info" || variants(c).len() <= 50 {
                    return answer(c, 100);
                }
                if timeout {
                    return Action::Stall;
                }
                // Send the bytes directly, without rewriting every input in an 8 MiB reply.
                let body = reply(c, 0).1 + &" ".repeat(8 * 1024 * 1024);
                Action::Raw(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .into_bytes(),
                )
            },
            |url| {
                let client = Client::new(url)
                    .unwrap()
                    .with_parallel(super::NonZeroUsize::MIN)
                    .unwrap()
                    .with_retry_policy(hgvs_sh::RetryPolicy {
                        max_retries: 0,
                        timeout: Duration::from_secs(2),
                    });
                let v = Vcf::open(&path).unwrap().with_client(&client);
                assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 175);
                Ok(())
            },
        )
        .unwrap();
        let sizes: Vec<_> = calls
            .iter()
            .filter(|c| c.path != "/info")
            .map(|c| variants(c).len())
            .collect();
        if timeout {
            assert_eq!(sizes, [25, 100, 25, 25, 25, 25, 25, 25]);
        } else {
            assert_eq!(sizes, [25, 100, 50, 50, 50]);
        }
    }
}

#[test]
fn only_the_refused_variants_are_retried() {
    let dir = ScratchDir::new("parts");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(175)).unwrap();
    for dimension in ["max_request_ms", "max_reply_bytes"] {
        let (_, calls) = serve_calls(
            |_, c| {
                if c.path == "/info" {
                    return answer(c, 100);
                }
                let mut body: Value = serde_json::from_str(&reply(c, 0).1).unwrap();
                let results = body["results"].as_array_mut().unwrap();
                let large = results.len() > 50;
                for (i, row) in results.iter_mut().enumerate() {
                    let pos = row["input"].as_str().unwrap().split('|').nth(1).unwrap();
                    if large && i % 2 == 1 {
                        let error = json!({
                            "code": "limit_exceeded", "message": "No room",
                            "details": {"dimension": dimension, "limit": 100}
                        });
                        *row = json!({"input":row["input"],"status":"error","error":error});
                    } else {
                        row["names"][0]["gene"] = json!(format!("G{pos}"));
                    }
                }
                Action::Reply {
                    status: 200,
                    body: body.to_string(),
                }
            },
            |url| {
                let client = Client::new(url)
                    .unwrap()
                    .with_parallel(super::NonZeroUsize::MIN)
                    .unwrap();
                let v = Vcf::open(&path).unwrap().with_client(&client);
                check_genes(&v, 175);
                assert_eq!(client.batch_window(), 50);
                Ok(())
            },
        )
        .unwrap();
        let requests: Vec<_> = calls
            .iter()
            .filter(|c| c.path != "/info")
            .map(|c| {
                variants(c)
                    .into_iter()
                    .map(|s| s.split('|').nth(1).unwrap().parse::<usize>().unwrap())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            requests,
            vec![
                (1..=25).collect::<Vec<_>>(),
                (26..=125).collect(),
                (27..=125).step_by(2).collect(),
                (126..=175).collect()
            ]
        );
    }
}

#[test]
fn the_next_question_opens_only_the_learned_number_of_requests() {
    let dir = ScratchDir::new("parallel");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(1600)).unwrap();
    for (limit, open) in [(500, 2), (200, 3), (50, 4)] {
        let (_, calls) = serve_calls(
            |_, c| {
                if c.body.contains("NM_000201.1") {
                    // No slot can open before this reply, and the failure ends the queue.
                    return Action::Delayed {
                        delay: Duration::from_secs(1),
                        status: 400,
                        body: json!({"error":{"code":"bad_request","message":"Unavailable"}})
                            .to_string(),
                    };
                }
                answer(c, limit)
            },
            |url| {
                let v = Vcf::open(&path)
                    .unwrap()
                    .with_client(&Client::new(url).unwrap());
                assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 1600);
                let v = v.transcripts(hgvs_sh::Transcripts::list(["NM_000201.1"]));
                let error = v.count(Some("gene = BRAF")).unwrap_err();
                assert_eq!(
                    (error.code(), error.first_unfinished()),
                    ("connection_error", Some(1))
                );
                Ok(())
            },
        )
        .unwrap();
        let starts: Vec<_> = calls
            .iter()
            .filter(|c| c.body.contains("NM_000201.1"))
            .map(|c| variants(c).len())
            .collect();
        assert_eq!(starts, vec![limit; open]);
    }
}

#[test]
fn a_failed_split_keeps_the_completed_prefix() {
    let dir = ScratchDir::new("unfinished");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(175)).unwrap();
    let mut fail = true;
    let (_, calls) = serve_calls(
        |_, c| {
            if c.path != "/info" {
                let names = variants(c);
                if names.len() > 50 {
                    return refuse(413);
                }
                if fail && names[0].starts_with("chr1|76|") {
                    fail = false;
                    return Action::Reply {
                        status: 400,
                        body: json!({"error":{"code":"bad_request","message":"Unavailable"}})
                            .to_string(),
                    };
                }
            }
            answer(c, 100)
        },
        |url| {
            let client = Client::new(url)
                .unwrap()
                .with_parallel(super::NonZeroUsize::MIN)
                .unwrap();
            let v = Vcf::open(&path).unwrap().with_client(&client);
            let error = v.count(Some("gene = BRAF")).unwrap_err();
            assert_eq!(
                (error.code(), error.first_unfinished()),
                ("connection_error", Some(76))
            );
            assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 175);
            Ok(())
        },
    )
    .unwrap();
    let starts: Vec<_> = calls
        .iter()
        .filter(|c| c.path != "/info")
        .map(|c| {
            variants(c)[0]
                .split('|')
                .nth(1)
                .unwrap()
                .parse::<usize>()
                .unwrap()
        })
        .collect();
    assert_eq!(starts, [1, 26, 26, 76, 76, 126]);
}
