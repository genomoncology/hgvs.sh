//! How long a row from a slow pipe waits for its answer, by a clock that only the pipe moves.
//! The rule is in `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.
use super::*;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const ROWS: usize = 3_000;
/// Milliseconds between rows, and the longest wait before requests could hold more than 25.
const PACES: [(u64, u64); 3] = [(10, 1_000), (20, 2_000), (100, 2_400)];
/// How long the real pipe reader waits before it says that there is nothing right now.
const POLL: u64 = 25;
/// The FILTER value of a row that the filter drops, so nobody waits for it.
const LEFT_OUT: &str = "LowQual";

#[derive(Clone)]
pub(super) struct Time {
    start: Instant,
    millis: Arc<AtomicU64>,
    longest: Arc<AtomicU64>,
    arrived: Arc<Mutex<VecDeque<u64>>>,
}

impl Time {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            millis: Arc::default(),
            longest: Arc::default(),
            arrived: Arc::default(),
        }
    }

    fn client(&self, url: &str) -> Client {
        let time = self.clone();
        Client::new(url).unwrap().with_batch_clock(move || {
            time.start + Duration::from_millis(time.millis.load(Ordering::SeqCst))
        })
    }

    /// The oldest row without an answer has just been written out.
    fn answered(&self) {
        let arrived = self.arrived.lock().unwrap().pop_front().unwrap();
        let waited = self.millis.load(Ordering::SeqCst) - arrived;
        self.longest.fetch_max(waited, Ordering::SeqCst);
    }

    fn check(&self, gap: u64, before: u64) {
        assert!(self.arrived.lock().unwrap().is_empty());
        let longest = self.longest.load(Ordering::SeqCst);
        assert!(
            longest <= before + 250,
            "a row every {gap} ms: {longest} ms"
        );
    }
}

/// A pipe whose writer adds one line every `gap` milliseconds.
struct Pipe {
    time: Time,
    lines: VecDeque<String>,
    gap: u64,
    left: u64,
}

impl Pipe {
    fn new(time: &Time, gap: u64, lines: impl Iterator<Item = String>) -> Self {
        Self {
            time: time.clone(),
            lines: lines.collect(),
            gap,
            left: gap,
        }
    }
}

impl Read for Pipe {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let step = self.left.min(POLL);
        self.time.millis.fetch_add(step, Ordering::SeqCst);
        self.left -= step;
        if self.left > 0 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let Some(line) = self.lines.pop_front() else {
            return Ok(0);
        };
        self.left = self.gap;
        if !line.contains(LEFT_OUT) {
            let now = self.time.millis.load(Ordering::SeqCst);
            self.time.arrived.lock().unwrap().push_back(now);
        }
        out[..line.len()].copy_from_slice(line.as_bytes());
        Ok(line.len())
    }
}

fn info(limit: usize) -> String {
    json!({"version": "test", "limits": {"max_batch_size": limit}}).to_string()
}

/// A row that notes when it is written out.
struct Noted(Time);

impl Serialize for Noted {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_unit()
    }
}

impl Row for Noted {
    fn text(&self, _: &str, _: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn negative(&self) -> bool {
        self.0.answered();
        false
    }
}

impl TsvRow for Noted {
    fn tsv_column_count(_: &[String]) -> usize {
        0
    }

    fn write_tsv_header(_: &[String], _: bool, _: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn write_tsv_rows(&self, _: &[String], _: Option<&str>, _: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }
}

fn no_single((): &()) -> &Noted {
    panic!("the input is a batch")
}

#[test]
fn a_command_answers_a_slow_pipe_within_a_quarter_second_of_before() {
    for (gap, before) in PACES {
        for limit in [25, 1_000] {
            let time = Time::new();
            serve(
                |_| (200, info(limit), Vec::new()),
                |url| {
                    let lines = (0..ROWS).map(|n| format!("v{n}\n"));
                    let pipe = Box::new(Pipe::new(&time, gap, lines));
                    let noted = time.clone();
                    run_inputs(
                        &time.client(url),
                        InputPlan::Batch(input::VariantStream::from_reader(pipe)),
                        Output::new(OutputFormat::Json, true, true, false),
                        "parse",
                        |_, _| Ok(()),
                        no_single,
                        move |_, chunk| {
                            let items = chunk.iter().map(|_| BatchItem::Ok {
                                result: Noted(noted.clone()),
                            });
                            Ok(items.collect())
                        },
                    )
                },
            )
            .unwrap();
            time.check(gap, before);
        }
    }
}

/// Keeps each row as it is flushed, and notes the time.
struct Lines(Time, Arc<Mutex<Vec<u8>>>);

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for _ in bytes.iter().filter(|byte| **byte == b'\n') {
            self.0.answered();
        }
        self.1.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Runs `hgvs vcf` over rows at the positions 1, 2 and so on, whose answers name their position.
/// Returns the positions written, and the positions in each request.
fn vcf_rows(
    time: &Time,
    gap: u64,
    limit: usize,
    filter: Option<&str>,
    on_disk: bool,
    keeps: impl Fn(usize) -> bool + Sync,
) -> (Vec<u64>, Vec<Vec<u64>>) {
    let asked = |call: &Call| -> Vec<String> {
        let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
        serde_json::from_value(body["variants"].clone()).unwrap_or_default()
    };
    let position = |input: &String| input.split('|').nth(1).unwrap().parse::<u64>().unwrap();
    let written = Arc::new(Mutex::new(Vec::new()));
    let (code, calls) = serve(
        |call| {
            if call.path == "/info" {
                return (200, info(limit), Vec::new());
            }
            let rows = asked(call).into_iter().map(|input| {
                let records = json!([{"variant_id": position(&input), "classifications": []}]);
                json!({"status": "ok", "input": input, "hgvs_g": "NC_000001.11:g.1G>T",
                    "clinvar": {"records": records}})
            });
            let reply = json!({"assembly": "GRCh38", "releases": {"clinvar": "2026-01"},
                "results": rows.collect::<Vec<_>>()});
            (200, reply.to_string(), Vec::new())
        },
        |url| {
            let lines = (1..=ROWS).map(|pos| {
                let verdict = if keeps(pos) { "PASS" } else { LEFT_OUT };
                format!("chr1\t{pos}\t.\tG\tT\t.\t{verdict}\t.\n")
            });
            let pipe = Box::new(Pipe::new(time, gap, lines));
            let out = Box::new(Lines(time.clone(), written.clone()));
            vcf::run_from_pipe(time.client(url), filter, !on_disk, pipe, out)
        },
    )
    .unwrap();
    assert_eq!(code, ExitCode::SUCCESS);
    let rows = String::from_utf8(written.lock().unwrap().clone()).unwrap();
    let rows = rows.lines().map(|line| {
        let row: Value = serde_json::from_str(line).unwrap();
        let answer = &row["alts"][0]["result"]["clinvar"]["records"][0]["variant_id"];
        assert_eq!((&row["pos"], answer), (&row["row"], &row["row"]), "{line}");
        row["row"].as_u64().unwrap()
    });
    let mut requests: Vec<Vec<u64>> = calls
        .iter()
        .map(|call| asked(call).iter().map(position).collect())
        .filter(|request: &Vec<u64>| !request.is_empty())
        .collect();
    requests.sort_unstable();
    (rows.collect(), requests)
}

#[test]
fn a_vcf_from_a_slow_pipe_is_answered_within_a_quarter_second_of_before() {
    for (gap, before) in PACES {
        for limit in [25, 1_000] {
            let time = Time::new();
            let (rows, _) = vcf_rows(&time, gap, limit, None, false, |_| true);
            assert!(rows.into_iter().eq(1..=ROWS as u64));
            time.check(gap, before);
        }
    }
}

#[test]
fn answers_stay_on_their_own_rows_when_a_filter_drops_others() {
    // The clock stands still, so only full requests go out.
    let keeps = |pos: usize| pos % 7 < 5;
    let (rows, requests) = vcf_rows(&Time::new(), 0, 500, Some("pass"), false, keeps);
    let kept: Vec<_> = (1..=ROWS)
        .filter(|pos| keeps(*pos))
        .map(|pos| pos as u64)
        .collect();
    assert_eq!(rows, kept);
    assert_eq!(requests.concat(), kept);
    let sizes: Vec<_> = requests.iter().map(Vec::len).collect();
    assert_eq!(sizes[..7], [25, 25, 25, 500, 500, 500, 500]);
}

#[test]
fn a_filtered_row_waits_a_quarter_second_from_its_own_arrival() {
    // A row arrives every 10 ms. The filter keeps one in five, or one in forty.
    for (every, together) in [(5, 6), (40, 1)] {
        // Dropping rows takes time for a file on disk too.
        for on_disk in [false, true] {
            let time = Time::new();
            let keeps = |pos: usize| pos.is_multiple_of(every);
            let (rows, mut requests) = vcf_rows(&time, 10, 1_000, Some("pass"), on_disk, keeps);
            let kept = (1..=ROWS / every).map(|n| (n * every) as u64);
            assert!(rows.into_iter().eq(kept));
            requests.pop();
            assert!(
                requests.iter().all(|request| request.len() == together),
                "one in {every}, on disk {on_disk}: {requests:?}"
            );
            time.check(10, 4 * 10 * every.max(30) as u64);
        }
    }
}
