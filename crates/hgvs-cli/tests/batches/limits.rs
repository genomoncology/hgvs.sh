//! How full each request is. The rules are in
//! `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.
use crate::{command, parse_ok_row, refusal_row};
use hgvs_loopback::{Call, serve};
use hgvs_sh::{BatchItem, Client, ClientOptions};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    num::NonZeroUsize,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub(super) type Reply = (u16, String, Vec<(String, String)>);

pub(super) fn inputs(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("v{n}")).collect()
}

pub(super) fn sent(call: &Call) -> Vec<String> {
    let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
    serde_json::from_value(body["variants"].clone()).unwrap_or_default()
}

pub(super) fn plain(status: u16, body: &Value) -> Reply {
    (status, body.to_string(), Vec::new())
}

fn answer(call: &Call) -> Reply {
    let rows: Vec<_> = sent(call).iter().map(|input| parse_ok_row(input)).collect();
    plain(200, &json!({"results": rows}))
}

pub(super) fn info(limits: &Value) -> Reply {
    plain(200, &json!({"version": "test", "limits": limits}))
}

/// Request sizes in the order of the input, whichever arrived first.
pub(super) fn sizes(calls: &[Call]) -> Vec<usize> {
    let mut requests: Vec<_> = calls
        .iter()
        .map(sent)
        .filter_map(|variants| {
            let first = variants.first()?.strip_prefix('v')?.parse::<usize>().ok()?;
            Some((first, variants.len()))
        })
        .collect();
    requests.sort_unstable();
    requests.into_iter().map(|(_, size)| size).collect()
}

fn questions(calls: &[Call]) -> usize {
    calls.iter().filter(|call| call.path == "/info").count()
}

/// Time that passes only when a test says so, in milliseconds.
#[derive(Clone)]
struct Time(Instant, Arc<AtomicU64>);

impl Time {
    fn new() -> Self {
        Self(Instant::now(), Arc::default())
    }

    fn now(&self) -> u64 {
        self.1.load(Ordering::SeqCst)
    }

    fn pass(&self, millis: u64) {
        self.1.fetch_add(millis, Ordering::SeqCst);
    }

    fn client(&self, url: &str) -> io::Result<Client> {
        let time = self.clone();
        let client = Client::new(url).map_err(io::Error::other)?;
        Ok(client.with_batch_clock(move || time.0 + Duration::from_millis(time.now())))
    }
}

/// Looks up `count` variants and checks that each came back once, in order.
pub(super) fn look_up(
    count: usize,
    configure: impl FnOnce(Client) -> Client + Send,
    service: impl Fn(&Call) -> Reply + Send + Sync,
) -> Vec<Call> {
    let expected = inputs(count);
    let (rows, calls) = serve(service, |url| {
        // The clock stands still, so only the sizes decide when a request goes out.
        let client = configure(Time::new().client(url)?);
        client
            .parse_batch(&expected)
            .map(|row| match row {
                Ok(BatchItem::Ok { result }) => Ok(result.input),
                Ok(BatchItem::Error { input, .. }) => Err(io::Error::other(input)),
                Err(failure) => Err(io::Error::other(failure)),
            })
            .collect::<io::Result<Vec<_>>>()
    })
    .unwrap();
    assert_eq!(rows, expected, "each variant comes back once and in order");
    calls
}

#[test]
fn requests_fill_up_to_the_limit_after_one_question() {
    for (reported, expected) in [
        (
            json!({"max_batch_size": 100}),
            vec![25, 25, 25, 100, 100, 100],
        ),
        (json!({"max_batch_size": 500}), vec![25, 25, 25, 300]),
        (json!({}), vec![25; 15]),
        (Value::Null, vec![25; 15]),
    ] {
        let calls = look_up(
            expected.iter().sum(),
            |client| client,
            |call| match call.path.as_str() {
                "/info" => info(&reported),
                _ => answer(call),
            },
        );
        assert_eq!(sizes(&calls), expected, "service reports {reported}");
        assert_eq!(questions(&calls), 1, "service reports {reported}");
    }
}

#[test]
fn a_limit_below_the_first_size_is_kept_once_known() {
    for limit in [1, 10] {
        let calls = look_up(
            135,
            |client| client,
            |call| match call.path.as_str() {
                "/info" => info(&json!({"max_batch_size": limit})),
                _ => answer(call),
            },
        );
        // The first requests may have gone out before the service answered.
        let after = calls.iter().map(sent).filter(|variants| {
            let first = variants.first().and_then(|input| input.strip_prefix('v'));
            first.is_some_and(|n| n.parse::<usize>().unwrap() >= 75)
        });
        assert!(
            after
                .map(|variants| variants.len())
                .eq(vec![limit; 60 / limit])
        );
        assert_eq!(questions(&calls), 1);
    }
}

#[test]
fn a_job_that_the_first_requests_can_carry_asks_nothing() {
    for count in [1, 25, 26, 99] {
        let calls = look_up(count, |client| client, answer);
        assert_eq!(questions(&calls), 0, "{count} variants");
        assert_eq!(calls.len(), count.div_ceil(25), "{count} variants");
    }
}

#[test]
fn a_second_job_uses_the_limit_already_learned() {
    let ((), calls) = serve(
        |call| match call.path.as_str() {
            "/info" => info(&json!({"max_batch_size": 200})),
            _ => answer(call),
        },
        |url| {
            let client = Client::new(url).map_err(io::Error::other)?;
            assert_eq!(client.batch_window(), 100);
            for _ in 0..2 {
                assert_eq!(client.parse_batch(inputs(200)).count(), 200);
            }
            assert_eq!(client.batch_window(), 600);
            Ok(())
        },
    )
    .unwrap();
    // Both jobs start at v0, so sort by size alone.
    let mut sizes = sizes(&calls);
    sizes.sort_unstable();
    assert_eq!(sizes, [25, 25, 25, 125, 200]);
    assert_eq!(questions(&calls), 1);
}

#[test]
fn one_request_at_a_time_never_overlaps_the_question() {
    let one = NonZeroUsize::MIN;
    let calls = look_up(
        200,
        move |client| client.with_parallel(one).unwrap(),
        |call| match call.path.as_str() {
            "/info" => info(&json!({"max_batch_size": 100})),
            _ => answer(call),
        },
    );
    let order: Vec<_> = calls.iter().map(|call| sent(call).len()).collect();
    assert_eq!(
        order,
        [25, 0, 100, 75],
        "one lookup, the question, the rest"
    );
}

#[test]
fn a_callers_own_batch_size_is_used_as_given() {
    let size = NonZeroUsize::new(40).unwrap();
    let calls = look_up(200, move |client| client.with_batch_size(size), answer);
    assert_eq!(sizes(&calls), [40; 5]);
    assert_eq!(questions(&calls), 0);

    // The same number as the default is still the caller's own once they set it.
    let ((), calls) = serve(answer, |url| {
        let options = ClientOptions {
            url: Some(url.to_owned()),
            batch_size: NonZeroUsize::new(25),
            ..ClientOptions::default()
        };
        let client = options
            .resolve()
            .and_then(|settings| settings.build_client());
        let rows = client
            .map_err(io::Error::other)?
            .parse_batch(inputs(200))
            .count();
        assert_eq!(rows, 200);
        Ok(())
    })
    .unwrap();
    assert_eq!(sizes(&calls), [25; 8]);
    assert_eq!(questions(&calls), 0);
}

#[test]
fn a_callers_own_batch_size_is_never_cut_down() {
    // More than the client would choose for itself.
    let size = NonZeroUsize::new(1_500).unwrap();
    let calls = look_up(3_000, move |client| client.with_batch_size(size), answer);
    assert_eq!(sizes(&calls), [1_500; 2]);

    // A service that takes fewer refuses it, and its reason reaches the person.
    let input = inputs(1_500).join("\n");
    let refusal = json!({"error": {"code": "limit_exceeded",
        "message": "A request may hold at most 500 variants.",
        "details": {"dimension": "max_batch_size", "limit": 500}}});
    let (output, calls) = serve(
        |_| plain(413, &refusal),
        |url| {
            let mut child = command()
                .args(["--url", url, "parse", "--batch-size", "1500", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            child.stdin.take().unwrap().write_all(input.as_bytes())?;
            child.wait_with_output()
        },
    )
    .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        stderr.contains("A request may hold at most 500 variants."),
        "{stderr}"
    );
    assert_eq!(
        calls
            .iter()
            .map(|call| sent(call).len())
            .collect::<Vec<_>>(),
        [1_500]
    );
}

#[test]
fn a_batch_that_is_too_large_is_sent_again_in_parts() {
    let refused = |details: Value| {
        plain(
            413,
            &json!({"error": {"code": "limit_exceeded", "message": "Too large", "details": details}}),
        )
    };
    // The most this service takes, what it says to more, and how the sizes then go.
    let by_count = refused(json!({"dimension": "max_batch_size", "limit": 60}));
    let by_bytes = refused(json!({"dimension": "max_body_bytes", "limit": 9}));
    let by_proxy = (413, "<html>Too large</html>".to_owned(), Vec::new());
    let gateway = plain(
        504,
        &json!({"error": {"code": "timeout", "message": "Slow"}}),
    );
    let long_reply = |call: &Call| {
        let (status, body, headers) = answer(call);
        (status, body + &" ".repeat(8 * 1024 * 1024), headers)
    };
    for (name, refusal, expected) in [
        (
            "limit",
            Some(by_count),
            vec![25, 25, 25, 60, 60, 60, 20, 60, 40],
        ),
        (
            "body",
            Some(by_bytes),
            vec![25, 25, 25, 50, 50, 50, 50, 50, 50],
        ),
        (
            "proxy",
            Some(by_proxy),
            vec![25, 25, 25, 50, 50, 50, 50, 50, 50],
        ),
        ("deadline", Some(gateway), vec![25; 15]),
        ("reply", None, vec![25, 25, 25, 50, 50, 50, 50, 50, 50]),
    ] {
        let calls = look_up(
            375,
            |client| {
                client.with_retry_policy(hgvs_sh::RetryPolicy {
                    max_retries: 0,
                    ..hgvs_sh::RetryPolicy::default()
                })
            },
            |call| match (call.path.as_str(), &refusal) {
                ("/info", _) => info(&json!({"max_batch_size": 200})),
                (_, Some(refusal)) if sent(call).len() > 60 => refusal.clone(),
                (_, None) if sent(call).len() > 60 => long_reply(call),
                _ => answer(call),
            },
        );
        let answered: Vec<_> = calls
            .into_iter()
            .filter(|call| sent(call).len() <= 60)
            .collect();
        assert_eq!(sizes(&answered), expected, "{name}");
    }
}

#[test]
fn a_request_stays_under_the_services_own_size_limit() {
    let calls = look_up(
        2_000,
        |client| client,
        |call| match call.path.as_str() {
            "/info" => info(&json!({"max_batch_size": 1000, "max_body_bytes": 4096})),
            _ => answer(call),
        },
    );
    let longest = calls.iter().map(|call| call.body.len()).max();
    assert!(longest <= Some(4096), "longest request: {longest:?}");
    let fullest = sizes(&calls).into_iter().max();
    assert!(fullest >= Some(250), "fullest request: {fullest:?}");
}

#[test]
fn a_refusal_that_smaller_batches_cannot_cure_is_reported_once() {
    let refusal = json!({"error": {"code": "limit_exceeded", "message": "Too many transcripts",
        "details": {"dimension": "max_transcripts", "limit": 100}}});
    let (failure, calls) = serve(
        |_| plain(413, &refusal),
        |url| {
            let client = Client::new(url).map_err(io::Error::other)?;
            Ok(client.parse_batch(inputs(25)).find_map(Result::err))
        },
    )
    .unwrap();
    assert_eq!(failure.unwrap().status(), Some(413));
    assert_eq!(calls.len(), 1);
}

#[test]
fn one_refused_variant_in_a_full_request_leaves_the_others() {
    let dir = std::env::temp_dir().join(format!("hgvs-limits-{}", std::process::id()));
    let list = dir.with_extension("txt");
    std::fs::write(&list, inputs(400).join("\n")).unwrap();
    let (out, calls) = serve(
        |call| {
            if call.path == "/info" {
                return info(&json!({"max_batch_size": 500}));
            }
            let rows: Vec<_> = sent(call)
                .iter()
                .map(|input| match input.as_str() {
                    "v200" => refusal_row(input, "invalid_input", "Bad"),
                    _ => parse_ok_row(input),
                })
                .collect();
            plain(200, &json!({"results": rows}))
        },
        |url| {
            command()
                .args(["--url", url, "--json", "parse", "-f"])
                .arg(&list)
                .output()
        },
    )
    .unwrap();
    std::fs::remove_file(&list).unwrap();
    assert_eq!(sizes(&calls), [25, 25, 25, 325]);
    let rows: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let seen: Vec<_> = rows.iter().map(|row| row["input"].clone()).collect();
    assert_eq!(seen, inputs(400));
    for (n, row) in rows.iter().enumerate() {
        assert_eq!(row["status"], if n == 200 { "error" } else { "ok" });
    }
}

#[test]
fn a_stream_keeps_every_row_when_another_job_learns_the_limit() {
    for at in [30, 80, 99] {
        let expected = inputs(400);
        let (rows, _) = serve(
            |call| match call.path.as_str() {
                "/info" => info(&json!({"max_batch_size": 1000})),
                _ => answer(call),
            },
            |url| {
                let client = Time::new().client(url)?;
                let variants = expected.iter().enumerate().map(|(n, variant)| {
                    if n == at {
                        // The test server can leave a fifth connection waiting, so use one for this.
                        let other = client.clone().with_parallel(NonZeroUsize::MIN).unwrap();
                        let job = other.parse_batch(inputs(200));
                        assert_eq!(job.collect::<Result<Vec<_>, _>>().unwrap().len(), 200);
                    }
                    variant
                });
                let rows = client.parse_batch(variants).map(|row| match row {
                    Ok(BatchItem::Ok { result }) => Ok(result.input),
                    other => Err(io::Error::other(format!("{other:?}"))),
                });
                rows.collect::<io::Result<Vec<_>>>()
            },
        )
        .unwrap();
        assert_eq!(rows, expected, "limit learned at row {at}");
    }
}

#[test]
fn a_batch_that_lost_an_outcome_ends_with_a_failure() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    // One request's answer is short, as if the client itself had lost a row.
    let mut queue = client.batch_queue(|_, chunk| {
        let items = chunk.iter().skip(1).map(|input| BatchItem::Ok {
            result: input.clone(),
        });
        Ok(items.collect())
    });
    queue.add("a".to_owned());
    queue.add("b".to_owned());
    queue.finish();
    assert_eq!(queue.pop(|| {}).unwrap().unwrap().len(), 1);
    let failure = queue.pop(|| {}).unwrap().unwrap_err();
    assert_eq!(failure.code(), "invalid_response");
    assert_eq!(
        failure
            .to_string()
            .lines()
            .next()
            .map(|line| line.contains("1 outcomes for 2 inputs")),
        Some(true),
        "{failure}"
    );
    assert!(queue.pop(|| {}).is_none());
}

#[test]
fn a_request_goes_out_when_its_first_row_has_waited() {
    let time = Time::new();
    let client = time.client("http://127.0.0.1:1").unwrap();
    let (sent, requests) = mpsc::channel();
    let mut queue = client.batch_queue(move |_, chunk| {
        sent.send(chunk.len()).unwrap();
        Ok(chunk
            .iter()
            .map(|input| BatchItem::Ok {
                result: input.clone(),
            })
            .collect())
    });
    for (wait, expected) in [(249, None), (1, Some(2))] {
        queue.add("v".to_owned());
        time.pass(wait);
        queue.check_time();
        match expected {
            None => assert!(requests.try_recv().is_err()),
            Some(size) => {
                let sent = requests.recv_timeout(Duration::from_secs(15));
                assert_eq!(sent.unwrap(), size);
            }
        }
    }
    // The clock starts again with the next row.
    queue.add("v".to_owned());
    queue.check_time();
    assert!(requests.try_recv().is_err());
}

#[test]
fn a_slow_stream_gives_its_answers_within_a_quarter_second_of_before() {
    for (gap, before) in [(10, 1_000), (20, 2_000), (100, 10_000)] {
        for limit in [25, 1_000] {
            let time = Time::new();
            let (longest, calls) = serve(
                |call| match call.path.as_str() {
                    "/info" => info(&json!({"max_batch_size": limit})),
                    _ => answer(call),
                },
                |url| {
                    let client = time.client(url)?;
                    let mut arrived = Vec::new();
                    let (row, arrivals) = mpsc::channel();
                    let variants = inputs(3_000).into_iter().inspect(|_| {
                        time.pass(gap);
                        row.send(time.now()).unwrap();
                    });
                    let mut longest = 0;
                    for (n, answer) in client.parse_batch(variants).enumerate() {
                        answer.map_err(io::Error::other)?;
                        arrived.extend(arrivals.try_iter());
                        longest = longest.max(time.now() - arrived[n]);
                    }
                    assert_eq!(arrived.len(), 3_000);
                    Ok(longest)
                },
            )
            .unwrap();
            assert!(
                longest <= before + 250,
                "a row every {gap} ms, limit {limit}: {longest} ms"
            );
            let largest = sizes(&calls).into_iter().max().unwrap();
            assert!(
                largest as u64 <= 250_u64.div_ceil(gap) + 1,
                "a row every {gap} ms, limit {limit}: {largest} in one request"
            );
        }
    }
}

#[test]
fn rows_from_a_pipe_that_stops_are_not_held_back() {
    let ((), calls) = serve(
        |call| match call.path.as_str() {
            "/info" => info(&json!({"max_batch_size": 500})),
            _ => answer(call),
        },
        |url| {
            let mut child = command()
                .args(["--url", url, "parse", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let mut stdin = child.stdin.take().unwrap();
            let stdout = BufReader::new(child.stdout.take().unwrap());
            let (row, rows) = mpsc::channel();
            std::thread::spawn(move || stdout.lines().try_for_each(|line| row.send(line)));
            let all = inputs(160);
            // The producer writes no more until it has seen every answer so far.
            for part in [&all[..100], &all[100..150], &all[150..]] {
                stdin.write_all((part.join("\n") + "\n").as_bytes())?;
                for input in part {
                    match rows.recv_timeout(Duration::from_secs(15)) {
                        Ok(line) => assert_eq!(&line?, input),
                        Err(err) => {
                            child.kill()?;
                            panic!("{input} was held back: {err}");
                        }
                    }
                }
            }
            drop(stdin);
            assert!(child.wait()?.success());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(sizes(&calls).iter().sum::<usize>(), 160);
}

#[test]
fn malformed_fields_do_not_erase_a_service_limit() {
    for fields in [json!(["x"]), json!({"source":null}), json!({"source":{}})] {
        let calls = look_up(
            375,
            |client| client,
            |call| match call.path.as_str() {
                "/info" => plain(
                    200,
                    &json!({"fields":fields,"limits":{"max_batch_size":100}}),
                ),
                _ => answer(call),
            },
        );
        assert_eq!(sizes(&calls), [25, 25, 25, 100, 100, 100]);
        assert_eq!(questions(&calls), 1);
    }
}
