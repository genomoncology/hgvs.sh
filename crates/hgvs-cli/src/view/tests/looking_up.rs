//! Look-ups, with a stand-in service on this computer. What it says is made up here or stands in the
//! shared cases.

use super::draw::width;
use super::stand_in::{case, from_case, made, reply, with};
use super::{App, Desk, HEAD, KeyCode, KeyEvent, KeyModifiers, Seen, Service, VcfView, many, vcf};
use hgvs_loopback::{Action, Call};
use hgvs_sh::{Client, LookingUp, RetryPolicy};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

fn client(url: &str) -> Client {
    let policy = RetryPolicy {
        max_retries: 0,
        timeout: Duration::from_secs(20),
    };
    Client::new(url).unwrap().with_retry_policy(policy)
}

impl Desk {
    /// Open the file with a service that nobody said yes to yet.
    pub(super) fn beside(&self, url: &str, path: &Path, width: u16, height: u16) -> Seen {
        Seen::new(self.app_beside(url, path), width, height)
    }

    pub(super) fn app_beside(&self, url: &str, path: &Path) -> App {
        let view = VcfView::open(path).unwrap();
        let service = Service::new(Ok(client(url)), format!(" --url '{url}'"), false);
        let file = Some((path.to_owned(), view));
        App::new(self.folder.clone(), file, service)
    }
}

impl Seen {
    /// Say yes, and wait for the rows on the screen.
    pub(super) fn yes(&mut self) -> &mut Self {
        self.press(KeyCode::Char('l')).press(KeyCode::Char('y'))
    }

    /// A key, without waiting for anything that it leads to.
    pub(super) fn touch(&mut self, code: KeyCode) -> Duration {
        let start = Instant::now();
        self.app.press(KeyEvent::new(code, KeyModifiers::NONE));
        self.app.settle();
        self.draw();
        start.elapsed()
    }

    /// Go on until this stands on the screen.
    pub(super) fn until(&mut self, text: &str) -> &mut Self {
        let start = Instant::now();
        loop {
            self.app.work();
            self.draw();
            if self.text().contains(text) {
                return self;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "'{text}' never came:\n{}",
                self.text()
            );
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }
}

/// Everything that a file about people can give away, beside what a look-up needs.
const PRIVATE: &str = "chr1\t10\tmy-id\tG\tA\t50\tPASS\tHGVS_my_note=secret\tGT:DP:GQ\t0/1:57:98\t1/1:44:97\n\
                       chr1\t25\t.\tG\tA\t50\tPASS\t.\tGT:DP:GQ\t0/1:57:98\t0/0:44:97\n";

/// Until somebody says yes, nobody even connects to the service, whatever else one does. The
/// question names what is sent and where.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "Only a socket of its own shows that nothing at all came"
)]
fn nothing_is_sent_before_the_yes() {
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let nobody_came = || {
        let came = listener.accept().map(|_| ());
        assert_eq!(came.unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    };
    let desk = Desk::new();
    let path = desk.put("private.vcf", vcf(&["Ann Smith", "BOB"], PRIVATE));
    let mut seen = desk.beside(&format!("http://{address}"), &path, 80, 24);
    seen.assert_has(&["l looks variants up", "2 variants"]);
    seen.press(KeyCode::Enter).press(KeyCode::Esc);
    seen.press(KeyCode::Char('o')).press(KeyCode::Char('c'));
    seen.press(KeyCode::Esc);
    seen.filter("clinvar = Pathogenic").press(KeyCode::Enter);
    let question = [
        "Look variants up?",
        "This sends the chromosome, position, bases and genome build of variants to",
        "and never names, genotypes or notes.",
        "some above and below, and for all rows if you filter or sort by them.",
        &address,
    ];
    seen.assert_has(&question);
    nobody_came();
    for no in ['n', 'x', 'q'] {
        seen.press(KeyCode::Char(no));
        seen.press(KeyCode::Enter);
    }
    seen.press(KeyCode::Esc).press(KeyCode::Esc);
    seen.app.quits = None;
    seen.press(KeyCode::Char('l'));
    seen.assert_has(&question);
    seen.press(KeyCode::Enter);
    seen.assert_has(&question);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["2 variants", "l looks variants up"]);
    std::thread::park_timeout(Duration::from_millis(50));
    nobody_came();

    seen.press(KeyCode::Char('l'));
    seen.touch(KeyCode::Char('y'));
    seen.assert_has(&[&format!("Asking {address} what it has…")]);
    std::thread::park_timeout(Duration::from_millis(50));
    listener.accept().expect("after the yes it asks");
}

/// After the yes only this goes over the line: chromosome, position, bases and build, and which
/// parts of an answer are wanted.
#[test]
fn only_what_was_named_is_sent() {
    let desk = Desk::new();
    let path = desk.put("private.vcf", vcf(&["Ann Smith", "BOB"], PRIVATE));
    let calls = with(
        |_, call| reply(call, made),
        |url| {
            let mut seen = desk.beside(url, &path, 120, 40);
            seen.yes();
            seen.assert_has(&[
                "GENE3",
                "c.10G>A",
                "Pathogenic",
                "ClinVar May 2026 from 127.0.0.1",
            ]);
            seen.press(KeyCode::Enter);
            seen.assert_has(&["Inherited disease", "NM_000002.1:c.10G>A"]);
            seen.press(KeyCode::Esc);
            seen.filter("rare and depth > 3 and id = \"my-id\"")
                .press(KeyCode::Enter);
        },
    );
    assert!(calls.len() >= 3);
    let mut sent = Vec::new();
    for call in &calls {
        // The port of the stand-in can have any digits.
        let head = call.head.lines();
        let head: String = head.filter(|line| !line.starts_with("host:")).collect();
        let all = head + &call.body;
        for secret in [
            "Ann", "Smith", "BOB", "my-id", "secret", "0/1", "1/1", "57", "98", "private",
        ] {
            assert!(!all.contains(secret), "{secret} is in {all}");
        }
        let names = call
            .head
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'));
        for (name, _) in names {
            let known = [
                "host",
                "accept",
                "accept-encoding",
                "content-type",
                "content-length",
                "user-agent",
                "connection",
            ];
            assert!(known.contains(&name.to_lowercase().as_str()), "{name}");
        }
        if call.path == "/info" {
            assert_eq!((call.method.as_str(), call.body.as_str()), ("GET", ""));
            continue;
        }
        assert_eq!(
            (call.method.as_str(), call.path.as_str()),
            ("POST", "/annotate")
        );
        let body: Value = serde_json::from_str(&call.body).unwrap();
        let mut names: Vec<_> = body.as_object().unwrap().keys().cloned().collect();
        names.sort();
        assert_eq!(names, ["assembly", "fields", "transcripts", "variants"]);
        assert_eq!(body["assembly"], "GRCh38");
        for field in body["fields"].as_array().unwrap() {
            let part = field.as_str().unwrap().split('.').next().unwrap();
            assert!(["names", "clinvar", "gnomad"].contains(&part), "{field}");
        }
        for name in body["variants"].as_array().unwrap() {
            sent.push(
                name.as_str()
                    .unwrap()
                    .trim_end_matches("|GRCh38")
                    .to_owned(),
            );
        }
    }
    sent.sort();
    sent.dedup();
    assert_eq!(sent, ["chr1|10|G|A", "chr1|25|G|A"]);
}

/// The website's columns at both sizes. Each way of having no answer has a word of its own.
#[test]
fn the_columns_of_the_website_fill_in() {
    let desk = Desk::new();
    let (text, replies) = case("single-sample");
    let path = desk.put("one.vcf", text);
    with(
        |_, call| reply(call, from_case(&replies)),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            let heading = seen.lines()[4]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(heading, "Position Gene Change ClinVar frequency");
            seen.assert_has(&[
                "SGENE1 +1",
                "c.10A>T",
                "No record",
                "Can’t be looked up",
                "A><DEL>",
            ]);
            seen.resize(120, 40);
            seen.assert_has(&["Consequence", "Missense", "Genotype", "Depth"]);
        },
    );
    let (text, replies) = case("states");
    let path = desk.put("states.vcf", text);
    with(
        |_, call| reply(call, from_case(&replies)),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            seen.assert_has(&["TP53", "Not seen", "Can’t say", "Refused", "No record"]);
            seen.press(KeyCode::Enter);
            seen.assert_has(&["gnomAD checked this spot well in many people and saw it in none."]);
        },
    );
}

/// One number says how common a variant is. A star is explained while it is on the screen, and no
/// row jumps for that.
#[test]
fn one_number_says_how_common() {
    const STAR: &str =
        "* Highest among Finnish, Ashkenazi Jewish or ungrouped people, whom Rare leaves out.";
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(40));
    let one = |name: &str, at: usize| {
        let group = |id: &str, count: u64, number: u64| {
            let share = count as f64 / number as f64;
            json!({"group": id, "allele_count": count, "allele_number": number, "frequency": share, "homozygotes": 0})
        };
        // A group that is left out has the most, a zero, few people, and the longest text beside a long class.
        let groups = match at {
            1 => vec![group("nfe", 3, 100_000), group("asj", 53, 10_000)],
            2 => vec![group("nfe", 0, 100_000)],
            3 => vec![group("eas", 5, 500)],
            4 => vec![group("nfe", 1, 100_000), group("fin", 997, 100_000)],
            _ => vec![group("nfe", 1, 100_000), group("sas", 2, 100)],
        };
        let sum = |key: &str| {
            groups
                .iter()
                .map(|one| one[key].as_u64().unwrap())
                .sum::<u64>()
        };
        let (count, number) = (sum("allele_count"), sum("allele_number"));
        let status = if count == 0 { "zero" } else { "seen" };
        let mut row = made(name, at);
        row["gnomad"] = json!({"status": status, "allele_count": count, "allele_number": number,
            "frequency": count as f64 / number as f64, "homozygotes": 0, "highest": null, "groups": groups, "warnings": []});
        if at == 4 {
            let class = json!({"kind": "germline", "text": "Uncertain significance", "review_status": "criteria provided"});
            row["clinvar"] = json!({"records": [{"variant_id": 9, "classifications": [class]}]});
        }
        row
    };
    with(
        |_, call| reply(call, one),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            let ends = |seen: &Seen, at: usize, text: &str| {
                let line = seen.lines()[5 + at].clone();
                assert!(line.trim_end().ends_with(text), "{at}: {line}");
            };
            assert_eq!(seen.lines()[3].trim(), "Highest");
            assert!(seen.lines()[4].trim_end().ends_with("frequency"));
            ends(&seen, 0, " 0.53%*");
            ends(&seen, 1, " Zero copies");
            ends(&seen, 2, " Can’t say");
            ends(&seen, 3, " Uncertain signifi… just under 1%*");
            ends(&seen, 4, " 0.001%");
            let lines = seen.lines();
            // Whatever it says, it ends in the same column, and so does its name.
            for line in &lines[3..10] {
                assert_eq!(width(line.trim_end()), 79, "{line}");
            }
            assert_eq!(format!("{} {}", lines[21].trim(), lines[22].trim()), STAR);
            seen.press(KeyCode::Char('/'));
            // The line of the keys has nothing else, whatever stands above it.
            seen.assert_has(&["Go to", "\n Enter go there  Esc stay here"]);
            seen.press(KeyCode::Esc).press(KeyCode::Char('x'));
            seen.assert_has(&["There is no filter.", "\n Enter open"]);
            seen.press(KeyCode::Up);
            seen.assert_has(&["leaves out.\n Enter open", "? help  q quit"]);
            seen.press(KeyCode::Down).press(KeyCode::Enter);
            seen.assert_has(&["gnomAD lists the change, but no reading of it passed the checks."]);
            seen.press(KeyCode::Esc).press(KeyCode::Home);
            seen.press(KeyCode::PageDown).press(KeyCode::PageDown);
            seen.assert_lacks(&["Highest among", "leaves out."]);
            assert_eq!(seen.lines()[21].trim(), "");
            seen.press(KeyCode::Home);
            for _ in 0..4 {
                seen.press(KeyCode::Right);
            }
            seen.press(KeyCode::Char('o')).press(KeyCode::Char('o'));
            seen.assert_has(&["frequency▼"]);
            ends(&seen, 0, " just under 1%*");
            ends(&seen, 1, " 0.53%*");
            ends(&seen, 2, " 0.001%");
            seen.press(KeyCode::Char('y'));
            seen.assert_has(&["--sort 'gnomad_any_group_af desc'"]);
            seen.press(KeyCode::Esc).press(KeyCode::Char('c'));
            seen.assert_lacks(&["across all groups"]);
        },
    );
}

/// Where nobody listens, what to do about it is whole in a small window too.
#[test]
fn why_there_is_no_connection_is_said_to_its_end() {
    let desk = Desk::new();
    let whole = |seen: &Seen| {
        let text = seen.text().replace('\n', " ");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            text.contains("Check the url setting or HGVS_URL."),
            "{text}"
        );
        seen.assert_has(&["? help  q quit"]);
    };
    let gone = "http://127.0.0.1:9";
    let path = desk.put("a.vcf", many(30));
    let mut seen = desk.beside(gone, &path, 80, 24);
    whole(seen.yes());
    seen.press(KeyCode::Enter).rest();
    whole(&seen);
    let path = desk.put("a.csv", "gene,cdna\nKRAS,c.34G>A\n");
    whole(desk.table(gone, &path, 80, 24).look());
}

/// A star beside the circles takes no key away, and the words of ClinVar have what room there is.
#[test]
fn a_small_window_keeps_its_keys_and_a_large_one_its_words() {
    let desk = Desk::new();
    let row = |at| format!("chr1\t{at}\t.\tG\tA\t50\tPASS\t.\tGT\t0/1\t0/1\t0/0\n");
    let head = format!("{HEAD}##PEDIGREE=<Child=KID,Father=DAD,Mother=MUM>\n");
    let rows = (1..=20).map(row).collect::<String>();
    let trio = vcf(&["KID", "DAD", "MUM"], &rows).replace(HEAD, &head);
    let path = desk.put("trio.vcf", trio);
    const LONG: &str = "Conflicting classifications of pathogenicity";
    let one = |name: &str, at: usize| {
        let mut row = made(name, at);
        let group = json!({"group": "asj", "allele_count": 53, "allele_number": 10_000, "frequency": 0.0053, "homozygotes": 0});
        row["gnomad"] = json!({"status": "seen", "allele_count": 53, "allele_number": 10_000, "frequency": 0.0053,
            "homozygotes": 0, "highest": null, "groups": [group], "warnings": []});
        let class = json!({"kind": "germline", "text": LONG, "review_status": "criteria provided"});
        row["clinvar"] = json!({"records": [{"variant_id": 9, "classifications": [class]}]});
        row
    };
    with(
        |_, call| reply(call, one),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            seen.assert_has(&["0.53%*", "leaves out.\n Enter open", "? help  q quit"]);
            assert_eq!(seen.places().len(), 7);
            // The list of a filter starts as the website's, and its values are whole.
            seen.press(KeyCode::Char('f'));
            assert!(seen.lines()[4].trim().starts_with("rare "));
            seen.write("clinvar ").assert_has(&[LONG]);
            seen.press(KeyCode::Esc);
            seen.press(KeyCode::Char('c')).press(KeyCode::End);
            // With few columns there is room for the longest word.
            while !seen.marked().contains("Highest frequency") {
                seen.press(KeyCode::Char(' ')).press(KeyCode::Up);
            }
            seen.press(KeyCode::Esc);
            seen.resize(122, 24);
            seen.assert_has(&[LONG]);
        },
    );
}

/// The rows on the screen come first, and those that are still on their way say so.
#[test]
fn the_rows_on_the_screen_come_first() {
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(1_000));
    let held = AtomicUsize::new(0);
    let calls = with(
        |_, call| match reply(call, made) {
            Action::Reply { status, body } if call.path == "/annotate" => {
                held.fetch_add(1, Ordering::SeqCst);
                Action::Delayed {
                    delay: Duration::from_millis(60),
                    status,
                    body,
                }
            }
            action => action,
        },
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.press(KeyCode::Char('/'))
                .write("500")
                .press(KeyCode::Enter);
            seen.press(KeyCode::Char('l'));
            seen.touch(KeyCode::Char('y'));
            seen.until("Looking up…");
            seen.assert_has(&["chr1:500", "G>A"]);
            seen.until("c.500G>A");
            seen.assert_has(&["Pathogenic", "2%", "0.04%", "Not seen"]);
        },
    );
    // The rows around them go out at the same time, and either request can arrive before the other.
    let mut asked = calls.iter().skip(1).map(|call| {
        let body: Value = serde_json::from_str(&call.body).unwrap();
        body["variants"].as_array().unwrap().clone()
    });
    let screen = asked.find(|names| names.contains(&json!("chr1|500|G|A|GRCh38")));
    assert_eq!(screen.unwrap().len(), 17, "one screen");
}

/// One variant without an answer neither ends a long look-up nor hides that others are missing.
#[test]
fn one_failure_does_not_end_a_long_look_up() {
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(3_000));
    let is_back = std::sync::atomic::AtomicBool::new(false);
    let fails = |name: &str, at: usize| match at {
        20 if !is_back.load(Ordering::SeqCst) => {
            json!({"input": name, "status": "error", "error": {"code": "internal_error", "message": "Not now."}})
        }
        _ => made(name, at),
    };
    with(
        |_, call| reply(call, fails),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            seen.filter("rare").press(KeyCode::Enter);
            seen.assert_has(&["2,936 variants to look up"]);
            seen.press(KeyCode::Esc);
            seen.assert_has(&[
                "2,936 variants aren’t looked up, so rows can be missing. l goes on.",
            ]);
            seen.press(KeyCode::Char('l'));
            seen.assert_has(&["1 variant got no answer. l asks again.", "1,999 of 3,000"]);
            is_back.store(true, Ordering::SeqCst);
            seen.press(KeyCode::Char('l'));
            seen.assert_has(&["2,000 of 3,000 variants"]);
            seen.assert_lacks(&["no answer", "so far"]);
        },
    );
}

/// Each variant without an answer says why, and the others go on as if it weren't there.
#[test]
fn one_variant_without_an_answer_stands_alone() {
    let desk = Desk::new();
    let path = desk.put("three.vcf", many(3));
    let fails = |name: &str, at: usize| {
        let (code, message) = match at {
            2 => ("reference_mismatch", "The genome has T here, not G."),
            3 => ("internal_error", "This one went wrong."),
            _ => return made(name, at),
        };
        json!({"input": name, "status": "error", "error": {"code": code, "message": message}})
    };
    with(
        |_, call| reply(call, fails),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            let cell = |seen: &Seen, at: usize| seen.lines()[5 + at][47..].to_owned();
            assert!(cell(&seen, 1).contains("Refused"), "{}", seen.text());
            assert!(cell(&seen, 2).contains("No answer"), "{}", seen.text());
            seen.assert_has(&["1 variant got no answer. l asks again."]);
            seen.press(KeyCode::Enter).rest();
            seen.assert_has(&["GENE1", "1 more transcript", "NM_000002.1:c.1G>A"]);
            seen.press(KeyCode::Right).rest();
            seen.assert_has(&["The genome has T here, not G."]);
            seen.press(KeyCode::Right).rest();
            seen.assert_has(&["No answer. l asks again.", "In this file"]);
        },
    );
}

/// Without a network the file stays readable. One line says so, and only a key asks again.
#[test]
fn a_silent_service_is_asked_again_only_by_a_key() {
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(40));
    let stage = AtomicUsize::new(0);
    let cut = || Action::Raw(b"HTTP/1.1 200 OK\r\nContent-Length: 900\r\n\r\n{\"ass".to_vec());
    let failing = |_: usize, call: &Call| match (stage.load(Ordering::SeqCst), call.path.as_str()) {
        (0, _) => Action::Reply {
            status: 503,
            body: String::new(),
        },
        (1, "/annotate") => cut(),
        (2, "/annotate") => Action::Reply {
            status: 200,
            body: "{\"something\": \"else\"}".into(),
        },
        _ => reply(call, made),
    };
    let mut asked = Vec::new();
    let calls = with(failing, |url| {
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.yes();
        for at in 1..=3 {
            seen.assert_has(&["l asks again.", "chr1:1 ", "40 variants"]);
            seen.press(KeyCode::Down).press(KeyCode::Enter);
            seen.assert_has(&["In this file"]);
            seen.press(KeyCode::Esc);
            std::thread::park_timeout(Duration::from_millis(100));
            seen.rest();
            asked.push(seen.app.quits.is_none());
            stage.store(at, Ordering::SeqCst);
            seen.press(KeyCode::Char('l'));
        }
        seen.assert_has(&["c.2G>A", "Pathogenic"]);
        seen.assert_lacks(&["asks again"]);
    });
    // One about the service, twice, then a batch that is cut off, one that nobody can read, and
    // the rows with those around them.
    let paths: Vec<_> = calls.iter().map(|call| call.path.as_str()).collect();
    assert_eq!(paths[..2], ["/info", "/info"]);
    assert!(paths.len() <= 8, "{paths:?}");
}

/// Answers can overtake each other, and one variant can be refused.
#[test]
fn answers_come_in_any_order() {
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(1_000));
    let refused = |name: &str, at: usize| match at {
        7 => {
            json!({"input": name, "status": "error", "error": {"code": "reference_mismatch", "message": "Wrong base."}})
        }
        _ => made(name, at),
    };
    with(
        |at, call| match reply(call, refused) {
            Action::Reply { status, body } if at > 0 => Action::Delayed {
                delay: Duration::from_millis(120 / at as u64),
                status,
                body,
            },
            action => action,
        },
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            for page in 0..20 {
                for line in seen.lines()[5..22]
                    .iter()
                    .filter(|line| line.contains("chr1:"))
                {
                    let at = line
                        .split_whitespace()
                        .next()
                        .unwrap()
                        .replace("chr1:", "")
                        .replace(',', "");
                    let expected = if at == "7" {
                        "Refused".into()
                    } else {
                        format!("c.{at}G>A")
                    };
                    assert!(line.contains(&expected), "page {page}: {line}");
                }
                seen.press(KeyCode::PageDown);
            }
        },
    );
}

/// A long look-up waits for a word, says how far it is, and stops with Esc. What it found stays.
#[test]
fn a_long_look_up_can_be_stopped() {
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(3_000));
    let slow = |_: usize, call: &Call| match reply(call, made) {
        Action::Reply { status, body } if call.path == "/annotate" => Action::Delayed {
            delay: Duration::from_millis(40),
            status,
            body,
        },
        action => action,
    };
    let calls = with(slow, |url| {
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.yes();
        seen.filter("rare").press(KeyCode::Enter);
        seen.assert_has(&["2,936 variants to look up, a few seconds. Enter starts, Esc doesn’t."]);
        seen.assert_has(&[" so far"]);
        seen.press(KeyCode::Esc);
        seen.assert_has(&["2,936 variants aren’t looked up, so rows can be missing. l goes on."]);
        seen.touch(KeyCode::Char('l'));
        seen.until(" looked up, a few seconds left. Esc stops.");
        seen.touch(KeyCode::Esc);
        seen.rest();
        seen.assert_has(&[
            "aren’t looked up, so rows can be missing. l goes on.",
            "chr1:2 ",
        ]);
        assert!(seen.app.quits.is_none());
        let before = seen.lines()[0].clone();
        std::thread::park_timeout(Duration::from_millis(100));
        seen.rest();
        assert_eq!(seen.lines()[0], before, "nothing goes on by itself");
        seen.press(KeyCode::Char('l'));
        seen.assert_has(&["2,000 of 3,000 variants"]);
        seen.assert_lacks(&["so far", "looked up"]);

        seen.press(KeyCode::Right)
            .press(KeyCode::Right)
            .press(KeyCode::Right)
            .press(KeyCode::Right);
        seen.press(KeyCode::Char('o'));
        seen.assert_has(&["frequency▲"]);
        seen.press(KeyCode::Char('o'));
        seen.assert_has(&["frequency▼", "0.04%"]);
    });
    let mut sent: Vec<String> = Vec::new();
    for call in calls.iter().filter(|call| call.path == "/annotate") {
        let body: Value = serde_json::from_str(&call.body).unwrap();
        let names = body["variants"].as_array().unwrap().iter();
        sent.extend(names.map(|name| name.as_str().unwrap().to_owned()));
    }
    let count = sent.len();
    sent.sort();
    sent.dedup();
    assert_eq!(
        (count, sent.len()),
        (3_000, 3_000),
        "each is asked for once"
    );
}

/// While five hundred variants are on their way, every key is answered at once.
#[test]
fn no_key_waits_for_the_service() {
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(5_000));
    let slow = |_: usize, call: &Call| match reply(call, made) {
        Action::Reply { status, body } if call.path == "/annotate" => Action::Delayed {
            delay: Duration::from_millis(400),
            status,
            body,
        },
        action => action,
    };
    with(slow, |url| {
        let mut seen = desk.beside(url, &path, 120, 40);
        seen.yes();
        seen.filter("rare").press(KeyCode::Enter);
        seen.touch(KeyCode::Enter);
        let mut longest = Duration::ZERO;
        let keys = [
            KeyCode::Down,
            KeyCode::PageDown,
            KeyCode::Up,
            KeyCode::Enter,
            KeyCode::Char('c'),
            KeyCode::Char('c'),
            KeyCode::Right,
        ];
        for round in 0..20 {
            for key in keys {
                assert_ne!(seen.app.quits, Some(0));
                longest = longest.max(seen.touch(key));
                if key == KeyCode::Enter {
                    longest = longest.max(seen.touch(KeyCode::Esc));
                }
            }
            assert!(round > 3 || seen.app.is_waiting());
        }
        // By itself it takes about 10 ms. A crowded machine gets more, but less than one answer takes.
        assert!(longest < Duration::from_millis(200), "{longest:?}");
    });
}

#[test]
fn the_open_row_names_the_gene_shared_with_its_partner() {
    let desk = Desk::new();
    let (text, replies) = case("pc");
    let path = desk.put("pc.vcf", text);
    with(
        |_, call| reply(call, from_case(&replies)),
        |url| {
            let mut seen = desk.beside(url, &path, 110, 42);
            seen.yes().filter("two_hits").press(KeyCode::Enter);
            seen.press(KeyCode::Enter).rest();
            seen.assert_has(&["Its partner in PC", "66,851,944 C>T, row 2"]);
        },
    );
}

/// What needs a lookup leads to the question, and after the yes it is in force.
#[test]
fn a_filter_leads_to_the_question() {
    let desk = Desk::new();
    let (text, replies) = case("two_hits");
    let path = desk.put("two.vcf", text);
    with(
        |_, call| reply(call, from_case(&replies)),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.press(KeyCode::Char('c'));
            seen.assert_has(&["have to be looked up. l does that."]);
            seen.press(KeyCode::Esc);
            seen.filter("two_h");
            seen.assert_has(&["Looked up. "]);
            seen.press(KeyCode::Tab);
            seen.assert_has(&[
                "two_hits has to be looked up, and look-ups are off. Enter asks about",
                "that.",
            ]);
            seen.press(KeyCode::Enter);
            seen.assert_has(&["Look variants up?"]);
            seen.press(KeyCode::Char('y')).press(KeyCode::Enter);
            seen.assert_has(&["Filter  two_hits", " of "]);
            assert!(!seen.places().is_empty(), "{}", seen.text());
            seen.press(KeyCode::Char('y'));
            seen.assert_has(&[
                "--filter two_hits",
                "--url",
                "It looks variants up at 127.0.0.1",
            ]);
            seen.assert_lacks(&["--no-lookup"]);
        },
    );
}

/// Without a build in the header nobody can look anything up, so the viewer asks for it.
#[test]
fn it_asks_for_the_build() {
    let desk = Desk::new();
    let text = many(3).replace(HEAD, "##fileformat=VCFv4.2\n");
    let path = desk.put("bare.vcf", text);
    let calls = with(
        |_, call| reply(call, made),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            seen.assert_has(&["Which genome build is this file on?", "GRCh38", "GRCh37"]);
            seen.press(KeyCode::Down).press(KeyCode::Enter);
            seen.assert_has(&["GRCh37", "c.1G>A"]);
            // This service has no frequencies for it.
            seen.assert_lacks(&["Highest", "frequency"]);
            seen.filter("rare");
            seen.assert_has(&["This service has no population frequencies for GRCh37 files."]);
            seen.press(KeyCode::Esc).press(KeyCode::Char('y'));
            seen.assert_has(&["--assembly GRCh37"]);
        },
    );
    assert!(
        calls[1].body.contains("chr1|1|G|A|GRCh37"),
        "{}",
        calls[1].body
    );
}

/// The yes holds for the next file, and a file that is opened again has its question again.
#[test]
fn a_yes_holds_until_one_quits() {
    let desk = Desk::new();
    desk.put("a.vcf", many(5));
    let path = desk.put("b.vcf", many(9));
    with(
        |_, call| reply(call, made),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            seen.filter("clinvar = Pathogenic").press(KeyCode::Enter);
            seen.press(KeyCode::Right).press(KeyCode::Char('o'));
            seen.assert_has(&["1 of 9 variants", "Gene▲"]);
            seen.press(KeyCode::Esc)
                .press(KeyCode::Up)
                .press(KeyCode::Enter);
            seen.assert_has(&["a.vcf", "5 variants", "c.5G>A"]);
            seen.press(KeyCode::Esc)
                .press(KeyCode::Down)
                .press(KeyCode::Enter);
            seen.assert_has(&["b.vcf", "1 of 9 variants", "Gene▲", "c.5G>A"]);
            // It can be turned off, and then the rows keep what they have.
            seen.press(KeyCode::Char('x')).press(KeyCode::Char('l'));
            seen.assert_has(&["Nothing more is looked up. l goes on."]);
            assert_eq!(seen_now(&seen), LookingUp::Off);
            seen.press(KeyCode::Char('l'));
            seen.assert_has(&["c.9G>A"]);
        },
    );
}

fn seen_now(seen: &Seen) -> LookingUp {
    match seen.app.screen() {
        Some(super::super::app::Screen::File(file)) => file.view.look_ups().now,
        _ => panic!("no file is open"),
    }
}

/// The opened row in the website's words, from an answer with everything in it.
#[test]
fn an_opened_row_says_what_the_website_says() {
    let desk = Desk::new();
    let rows = "chr1\t100\t.\tG\tA\t50\tPASS\t.\tGT:DP:GQ\t0/1:57:98\n";
    let path = desk.put("one.vcf", vcf(&["S1"], rows));
    let full = |name: &str, at: usize| {
        let mut row = made(name, at);
        row["clinvar"]["records"][0]["classifications"] = json!([
            {"kind": "germline", "text": "Pathogenic", "review_status": "reviewed by expert panel"},
            {"kind": "somatic_clinical_impact", "text": "Tier I - Strong", "review_status": "criteria provided", "statements": [{"text": "Tier I - Strong", "assertion_type": "therapeutic", "clinical_significance": "resistance", "submissions": 1}]}]);
        row["names"][0]["label"] = json!("mane_select");
        row["names"][0]["from_splice_site"] = json!(2);
        row
    };
    with(
        |_, call| match reply(call, full) {
            Action::Reply { status, body } => {
                let body = body.replace(
                    "\"submissions\":[]",
                    "\"submissions\":[{\"submitter\":\"Lab\",\"origins\":[\"somatic\"],\"conditions\":[\"melanoma\"],\"classifications\":[{\"kind\":\"somatic\",\"text\":\"Tier I - Strong\",\"review_status\":\"criteria provided\",\"assertion_type\":\"therapeutic\",\"clinical_significance\":\"resistance\"}]}]",
                );
                Action::Reply { status, body }
            }
            action => action,
        },
        |url| {
            let mut seen = desk.beside(url, &path, 120, 45);
            seen.press(KeyCode::Enter);
            seen.assert_has(&["ClinVar, frequency and names have to be looked up. l does that."]);
            seen.press(KeyCode::Char('l')).press(KeyCode::Char('y'));
            seen.assert_has(&[
                "ClinVar May 2026",
                "Inherited disease       Pathogenic (reviewed by expert panel)",
                "Tumor                   Clinical impact: Tier I - Strong, for resistance to a drug (1) (criteria provided). Resistance",
                "to a drug (ClinVar: resistance) in Melanoma (1). ClinVar’s page names the drug.",
                "Record                  https://www.ncbi.nlm.nih.gov/clinvar/variation/101/",
                "How common is it? gnomAD 4.1 exomes",
                "Highest in a large group that gnomAD compares: 0.02, European (non-Finnish), 100,000 alleles",
                "Nobody has two copies",
                "European (non-Finnish)  2%, 2,000 of 100,000 alleles",
                "GENE2",
                "NM_000001.1:c.100G>A (MANE Select)",
                "NP_000001.1:p.(Gly100Asp)",
                "Missense, 2 bases from a splice site, exon 1 of 9",
                "NC_000001.11:g.100G>A",
                "1 more transcript",
                "NM_000002.1:c.100G>A, p.(Gly100Asp), Missense",
                "In this file",
            ]);
        },
    );
}

#[test]
fn why_finds_known_genes_and_explains_pending_values() {
    let desk = Desk::new();
    let path = desk.put("genes.vcf", many(500));
    with(
        |_, call| reply(call, made),
        |url| {
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes();
            seen.write("/GENE3").press(KeyCode::Enter);
            seen.assert_has(&["chr1:3 G>A, is listed.", "chr1:10 G>A, is listed."]);
            seen.press(KeyCode::Esc);
            seen.filter("gene = GENE3").press(KeyCode::Enter);
            seen.write("/499").press(KeyCode::Enter);
            seen.assert_has(&["Row 499, chr1:499 G>A, waits for a look-up", "gene = GENE3"]);
        },
    );
}

#[test]
fn reads_stay_above_the_answer_when_it_arrives() {
    let desk = Desk::new();
    let path = super::families::shared(&desk, "family-and-tumor");
    with(
        |_, call| reply(call, made),
        |url| {
            let mut seen = desk.beside(url, &path, 100, 32);
            seen.press(KeyCode::Enter).yes();
            assert_eq!(seen.lines()[2].trim(), "Who has it");
            let text = seen.text();
            let mut rest = text.as_str();
            for part in [
                "Child",
                "20 of 40",
                "Father",
                "Mother",
                "Tumor",
                "60 of 80",
                "Normal",
                "0 of 80",
                "ClinVar",
                "How common is it?",
                "GENE2",
            ] {
                rest = rest
                    .split_once(part)
                    .unwrap_or_else(|| panic!("no {part} in {text}"))
                    .1;
            }
        },
    );
}
