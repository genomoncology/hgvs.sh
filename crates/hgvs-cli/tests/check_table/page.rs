//! A web page must get what the command gives. Every table that these tests give to the command
//! goes to the package for pages too, with the command as the judge.

use super::private::agreeable;
use super::{
    Reply,
    book::{rows, simple, unzipped},
    recorded, text,
};
use hgvs_loopback::Call;
use hgvs_table_web::Calls;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, process::Output};

type Service<'s> = &'s dyn Fn(&Call) -> Reply;

/// A page with one file, which does what its script would do.
struct Page<'s> {
    calls: Calls,
    service: Service<'s>,
    /// The page's time, in milliseconds.
    now: u64,
    sent: Vec<Call>,
}

/// What the package says: the answer or the reason why there is none.
type Said = Result<Value, Value>;

fn today() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (year, month, day) = hgvs_sh::excel::civil((seconds / 86_400).try_into().unwrap());
    format!("{year}-{month:02}-{day:02}")
}

impl<'s> Page<'s> {
    fn open(service: Service<'s>, file: &[u8], more: &Value) -> Result<Self, Value> {
        let mut page = Self {
            calls: Calls::default(),
            service,
            now: 1_000,
            sent: Vec::new(),
        };
        page.calls.take(file.to_vec());
        let mut call = json!({"do": "open", "today": today()});
        call.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        page.once(&call)?;
        page.wait(&json!({"do": "opened"}))?;
        Ok(page)
    }

    fn once(&mut self, call: &Value) -> Said {
        let said = self.calls.call(call.to_string().as_bytes());
        let mut said: Value = serde_json::from_str(&said).unwrap();
        match said.get_mut("fault") {
            Some(fault) => Err(fault.take()),
            None => Ok(said["ok"].take()),
        }
    }

    /// Ask until there is an answer, with a step between two times.
    fn wait(&mut self, call: &Value) -> Said {
        for _ in 0..2_000 {
            let said = self.once(call)?;
            if !said.is_null() {
                return Ok(said);
            }
            self.once(&json!({"do": "step"}))?;
        }
        panic!("{call} never has an answer");
    }

    fn plan(&mut self, choices: &Value) -> Said {
        self.once(&json!({"do": "plan", "choices": choices}))?;
        self.wait(&json!({"do": "planned"}))
    }

    fn next(&mut self) -> Said {
        let call = json!({"do": "next_request", "now": self.now});
        self.wait(&call)
    }

    fn request(&mut self) -> Result<Option<Value>, Value> {
        loop {
            let next = self.next()?;
            if next == "done" {
                return Ok(None);
            }
            if let Some(wait) = next["wait"].as_u64() {
                self.now += wait;
                continue;
            }
            assert_ne!(next, "busy", "nothing is on its way");
            return Ok(Some(next["request"].clone()));
        }
    }

    fn send(&mut self, request: &Value) {
        let call = Call {
            method: request["method"].as_str().unwrap().to_owned(),
            path: request["path"].as_str().unwrap().to_owned(),
            body: request["body"].as_str().unwrap_or_default().to_owned(),
            authorized: false,
            head: String::new(),
            peer_port: None,
        };
        let (status, body, headers) = (self.service)(&call);
        self.sent.push(call);
        let wait = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"));
        let wait = wait.and_then(|(_, wait)| wait.parse::<u64>().ok());
        let reply = json!({
            "do": "reply", "id": request["id"], "status": status, "body": body,
            "wait": wait.map(|wait| wait * 1_000), "now": self.now,
        });
        self.once(&reply).unwrap();
    }

    /// Send everything.
    fn look_up(&mut self) -> Result<(), Value> {
        while let Some(request) = self.request()? {
            self.send(&request);
        }
        Ok(())
    }

    fn save(&mut self, form: Option<&str>) -> Result<(Vec<u8>, Value), Value> {
        self.wait(&json!({"do": "save", "as": form}).clone())?;
        let saved = self.wait(&json!({"do": "saved"}))?;
        let file = self.calls.file().to_vec();
        assert_eq!(json!(file.len()), saved["length"]);
        Ok((file, saved))
    }

    fn rows(&mut self, which: &Value) -> Vec<Value> {
        let mut call = json!({"do": "rows"});
        call.as_object_mut()
            .unwrap()
            .extend(which.as_object().unwrap().clone());
        let found = self.wait(&call).unwrap();
        found["rows"].as_array().unwrap().clone()
    }

    /// Every text that was sent, in order.
    fn texts(&self) -> Vec<String> {
        let read = |call: &Call| -> Vec<String> {
            let body: Value = serde_json::from_str(&call.body).unwrap_or_default();
            serde_json::from_value(body["variants"].clone()).unwrap_or_default()
        };
        self.sent.iter().flat_map(read).collect()
    }
}

/// The command's words for what a page calls otherwise.
fn in_the_commands_words(said: &str) -> String {
    let mut said = said.to_owned();
    for build in ["GRCh37", "GRCh38"] {
        for (own, theirs) in [("Choose", "Add"), ("choose", "add")] {
            let page = format!("{own} {build} as its genome build");
            said = said.replace(&page, &format!("{theirs} --assembly {build}"));
        }
    }
    said.replace(
        "Choose the genome build that the table is on.",
        "Add --assembly with the build that the table is on.",
    )
}

/// What the options of the command are for a page: for the file, and for each table.
fn choices(args: &[&str]) -> Option<(Value, Value, bool)> {
    let (mut open, mut of, mut columns) = (json!({}), json!({}), json!({}));
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().map(|value| json!(value));
        match *arg {
            "--on" => of["on"] = value()?,
            "--assembly" => {
                of["assembly"] = value()?;
                open["assembly"] = of["assembly"].clone();
            }
            "--sheet" => open["sheet"] = value()?,
            "--header-row" => of["headerRow"] = json!(value()?.as_str()?.parse::<usize>().ok()?),
            "-o" | "--output" => drop(value()?),
            "--fail-on-item-error" => {}
            option if option.starts_with("--") => {
                let name = option.strip_prefix("--")?.strip_suffix("-column")?;
                columns[name] = value()?;
            }
            _ => {}
        }
    }
    let has_columns = columns != json!({}) || !of["headerRow"].is_null();
    of["columns"] = columns;
    Some((open, of, has_columns))
}

/// The page has the command's answers, or refuses what the command refuses.
pub(super) fn agrees(service: Service<'_>, args: &[&str], typed: &[u8], out: &Output) {
    let Some((mut open, of, has_columns)) = choices(args) else {
        return;
    };
    let to = args
        .iter()
        .position(|arg| matches!(*arg, "-o" | "--output"))
        .map(|at| args[at + 1]);
    let is_input = |at: &usize| *at == 0 || !args[at - 1].starts_with('-') || args[at - 1] == "-";
    let mut from = (0..args.len()).filter(is_input).map(|at| args[at]);
    let Some(from) = from.find(|arg| *arg == "-" || !arg.starts_with('-')) else {
        return;
    };
    let file = match from {
        "-" => typed.to_vec(),
        path => match fs::read(path) {
            Ok(file) => file,
            Err(_) => return,
        },
    };
    open["isCsv"] = json!(from.to_lowercase().ends_with(".csv"));
    let sheet = open.as_object_mut().unwrap().remove("sheet");
    let code = out.status.code();
    let found = Page::open(service, &file, &open).and_then(|mut page| {
        let mut plan = page.plan(&json!({"sheet": sheet}))?;
        if of != json!({"columns": {}}) {
            // What the options say holds for each table.
            let tables = plan["tables"].as_array().unwrap().len();
            plan = page.plan(&json!({"sheet": sheet, "tables": vec![of; tables]}))?;
        }
        Ok((page, plan))
    });
    let said = text(&out.stderr);
    if code == Some(2) {
        // Only the command has files and options that can be wrong.
        let is_about_options = [
            "path is a directory",
            "overwrite the input",
            "Leave out",
            "name it .",
            "Name the output",
        ];
        if is_about_options.iter().any(|words| said.contains(words)) {
            return;
        }
        let refused = found.and_then(|(mut page, plan)| {
            for fault in ["fault", "noRoom"] {
                if !plan[fault].is_null() {
                    return Err(plan[fault].clone());
                }
            }
            // On a page, a table that can't be read stops no other one.
            let tables = plan["tables"].as_array().unwrap();
            if tables.len() > 1 && tables.iter().any(|table| table["message"].is_string()) {
                return Err(json!("one of several"));
            }
            page.look_up()
        });
        assert!(refused.is_err(), "{args:?}: {said}");
        return;
    }
    if !matches!(code, Some(0 | 1 | 4)) || said.contains("No table was written.") {
        return;
    }
    let (mut page, plan) = found.unwrap_or_else(|fault| panic!("{args:?}: {fault}"));
    if has_columns && plan["tables"].as_array().unwrap().len() > 1 {
        // The command then takes the whole sheet as one table.
        return;
    }
    page.look_up()
        .unwrap_or_else(|fault| panic!("{args:?}: {fault}"));
    let is_book = file.starts_with(b"PK");
    let form = match to {
        Some(to) if to.ends_with(".csv") => Some("csv"),
        Some(to) if !to.ends_with(".tsv") && !to.ends_with(".txt") => None,
        _ => Some("tsv"),
    };
    let (bytes, saved) = page.save(form.filter(|_| is_book)).unwrap();
    let theirs = to.map_or_else(|| out.stdout.clone(), |to| fs::read(to).unwrap());
    let lossy = |bytes: &[u8]| in_the_commands_words(&String::from_utf8_lossy(bytes));
    if is_book && form.is_none() {
        let parts = |bytes: &[u8]| -> Vec<_> {
            let parts = unzipped(bytes).into_iter();
            parts.map(|(name, bytes)| (name, lossy(&bytes))).collect()
        };
        assert_eq!(parts(&bytes), parts(&theirs), "{args:?}");
    } else {
        // The page saves a file. A pipe shows a space at each hidden sign in these examples.
        let expected = to.map_or_else(|| displayed_table(&bytes), |_| lossy(&bytes));
        assert_eq!(expected, lossy(&theirs), "{args:?}");
    }
    let line = saved["summary"].as_str().unwrap();
    assert!(
        args.contains(&"-q") || args.contains(&"--quiet") || said.contains(line),
        "{said}\n{line}"
    );
    if plan["tables"].as_array().unwrap().len() == 1
        && !args.contains(&"-q")
        && !args.contains(&"--quiet")
    {
        assert_eq!(about_columns(&mut page), said_of_columns(said), "{args:?}");
    }
}

fn displayed_table(bytes: &[u8]) -> String {
    let mut expected = displayed(&in_the_commands_words(&String::from_utf8_lossy(bytes)));
    // One input has a single byte in place of a minus.
    if bytes.contains(&0x96) && std::str::from_utf8(bytes).is_err() {
        expected = expected.replace('\u{fffd}', " ");
    }
    expected = expected
        .replace("\"\"\ntwice", "\"\" twice")
        .replace("first\rthen\nnext\tlast", "first then next last")
        .replace("Table, 1; a\tb", "Table, 1; a b");
    if expected.contains('\n') {
        expected.replace("\r\n", "\n").replace('\r', " ")
    } else {
        expected.replace('\r', "\n")
    }
}

/// These signs in the sample tables each leave a gap on the screen.
fn displayed(value: &str) -> String {
    let signs = "\x02\x1b\u{9b}\u{ad}\u{61c}\u{180e}\u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\u{202a}\u{202c}\u{202d}\u{202e}\u{2060}\u{2061}\u{2062}\u{2063}\u{2064}\u{2066}\u{2069}\u{fe0f}\u{feff}";
    let (mark, body) = value.split_at(if value.starts_with('\u{feff}') { 3 } else { 0 });
    format!("{mark}{}", body.replace(|c: char| signs.contains(c), " "))
}

/// The lines that say after the look-up what is so for whole columns.
fn said_of_columns(said: &str) -> Vec<String> {
    let is_one = |line: &&str| {
        line.ends_with("only compared with the answers.")
            || line.ends_with("wasn't compared with the answers.")
            || line.starts_with("Most places in '")
            || line.starts_with("Most changes in '")
    };
    said.lines().filter(is_one).map(str::to_owned).collect()
}

/// The same from the package, in the command's words.
fn about_columns(page: &mut Page<'_>) -> Vec<String> {
    let summary = page.wait(&json!({"do": "summary"})).unwrap();
    let remarks = summary["remarks"].as_array().unwrap().iter();
    let remarks = remarks.map(|remark| in_the_commands_words(remark["text"].as_str().unwrap()));
    said_of_columns(&displayed(&remarks.collect::<Vec<_>>().join("\n")))
}

const TWO_TABLES: &str =
    "Gene\tcDNA\nKRAS\tc.34G>A\n\nTable 2\t\ncDNA\tProtein change\nc.35G>A\tp.Gly12Asp\n";

#[test]
fn what_would_be_sent_is_known_before_anything_is() {
    let typed =
        b"Patient\tGene\tcDNA\tACMG\nAda\tKRAS\tc.34G>A\tPathogenic\nBob\tKRAS\tc.35G>A\tVUS\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    let plan = page.plan(&json!({})).unwrap();
    assert_eq!(page.sent.len(), 0);
    let table = &plan["tables"][0];
    let sent: Vec<_> = table["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|column| {
            (
                column["use"].as_str().unwrap(),
                column["heading"].as_str().unwrap(),
                column["isSent"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        sent,
        [
            ("gene", "Gene", true),
            ("dna", "cDNA", true),
            ("class", "ACMG", false)
        ]
    );
    assert_eq!(table["notSent"][0]["heading"], "Patient");
    assert_eq!(
        table["rows"][0],
        json!(["Ada", "KRAS", "c.34G>A", "Pathogenic"])
    );
    let to_send = &plan["toSend"];
    assert_eq!(
        (&to_send["texts"], &to_send["genes"], &to_send["changes"]),
        (&json!(2), &json!(1), &json!(2))
    );
    // Whether other questions follow, only the answers can tell, but not more than these.
    assert_eq!(to_send["later"]["atMost"], 2);
    page.look_up().unwrap();
    let plan = page.plan(&json!({})).unwrap();
    assert_eq!(plan["toSend"]["texts"], 0);
}

#[test]
fn one_table_of_a_sheet_gets_its_gene_and_keeps_the_others_answers() {
    let mut page = Page::open(&recorded, TWO_TABLES.as_bytes(), &json!({})).unwrap();
    let plan = page.plan(&json!({})).unwrap();
    assert_eq!(plan["tables"].as_array().unwrap().len(), 2);
    assert!(plan["tables"][0]["missing"].is_null());
    assert_eq!(plan["tables"][1]["missing"], "gene");
    page.look_up().unwrap();
    assert_eq!(
        page.texts()
            .iter()
            .filter(|text| *text == "KRAS c.34G>A")
            .count(),
        1
    );
    let reasons = page.wait(&json!({"do": "reasons"})).unwrap();
    let missing = &reasons.as_array().unwrap()[0];
    assert_eq!(
        (&missing["reason"], &missing["settledBy"]),
        (&json!("no_gene"), &json!("on"))
    );
    assert_eq!(missing["tables"], json!([{"table": 1, "count": 1}]));
    assert_eq!(missing["examples"][0]["row"], 6);
    assert_eq!(page.rows(&json!({"reason": "no_gene"})).len(), 1);

    let before = page.sent.len();
    let plan = page
        .plan(&json!({"tables": [null, {"on": "KRAS"}]}))
        .unwrap();
    assert_eq!(plan["toSend"]["texts"], 1);
    page.look_up().unwrap();
    let texts: Vec<_> = page.texts();
    let of = |name: &str| texts.iter().filter(|text| *text == name).count();
    assert_eq!((of("KRAS c.34G>A"), of("KRAS c.35G>A p.Gly12Asp")), (1, 1));
    assert!(page.sent.len() > before);
    assert_eq!(
        page.rows(&json!({"row": 6}))[0]["ours"]["hgvs_gene"],
        "KRAS"
    );
}

#[test]
fn a_corrected_row_is_asked_alone_and_the_persons_cell_stays() {
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.look_up().unwrap();
    assert_eq!(page.rows(&json!({"status": "not_read"}))[0]["row"], 3);
    let (before, _) = page.save(None).unwrap();
    let sent = page.texts();
    let row = page
        .once(&json!({"do": "correct", "row": 3, "text": "KRAS c.35G>A"}))
        .unwrap();
    assert_eq!(row["names"], json!(["KRAS c.35G>A"]));
    page.look_up().unwrap();
    let texts = page.texts();
    let new = &texts[sent.len()..];
    assert_eq!(new[0], "KRAS c.35G>A");
    assert!(new.iter().all(|text| !text.contains("c.34")), "{new:?}");
    let row = &page.rows(&json!({"row": 3}))[0];
    assert_eq!(
        (&row["corrected"], &row["own"]),
        (&json!("KRAS c.35G>A"), &json!(["KRAS", "c.35G>"]))
    );
    let (file, _) = page.save(None).unwrap();
    let file = String::from_utf8(file).unwrap();
    let line = file.lines().nth(2).unwrap();
    assert!(line.starts_with("KRAS\tc.35G>\t"), "{line}");
    assert!(
        line.contains("Corrected by a person to 'KRAS c.35G>A'."),
        "{line}"
    );
    // Another choice keeps the correction, and nothing is asked twice.
    let sent = page.sent.len();
    page.plan(&json!({"tables": [{"assembly": "GRCh38"}]}))
        .unwrap();
    page.look_up().unwrap();
    assert_eq!(page.sent.len(), sent);
    assert_eq!(
        page.rows(&json!({"row": 3}))[0]["corrected"],
        "KRAS c.35G>A"
    );
    // Without the correction it is as it was.
    page.once(&json!({"do": "correct", "row": 3})).unwrap();
    page.look_up().unwrap();
    assert_eq!(page.save(None).unwrap().0, before);
    let fault = page.once(&json!({"do": "correct", "row": 9, "text": "KRAS c.35G>A"}));
    assert_eq!(fault.unwrap_err()["code"], "no_row");
}

#[test]
fn a_service_that_fails_keeps_the_answers_and_says_what_is_left() {
    let typed = "Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\n";
    let broken = std::cell::Cell::new(false);
    let service = |call: &Call| {
        if broken.get() {
            return (503, String::new(), Vec::new());
        }
        recorded(call)
    };
    let mut page = Page::open(&service, typed.as_bytes(), &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    // The first two are answered, and the third isn't.
    for _ in 0..2 {
        let request = page.request().unwrap().unwrap();
        page.send(&request);
    }
    broken.set(true);
    let fault = page.look_up().unwrap_err();
    assert_eq!(fault["code"], "service_failed");
    assert_eq!(
        page.sent.len(),
        2 + 5,
        "five tries, and then a person decides"
    );
    let progress = page.once(&json!({"do": "progress"})).unwrap();
    assert_eq!(
        (&progress["answered"], &progress["all"]),
        (&json!(2), &json!(2))
    );
    assert_eq!(progress["isDone"], false);
    // A file with open rows says so in each of them, and once below the table.
    let (file, saved) = page.save(None).unwrap();
    let file = String::from_utf8(file).unwrap();
    assert_eq!(saved["open"], 2);
    assert_eq!(
        file.matches("Not everything about this row was asked yet")
            .count(),
        2,
        "{file}"
    );
    let last = file.lines().last().unwrap();
    assert!(
        last.starts_with("\t\tunfinished\tThis table isn't finished."),
        "{last}"
    );
    assert_eq!(page.wait(&json!({"do": "summary"})).unwrap()["open"], 2);
    // When the service is back, only the rest is asked.
    broken.set(false);
    let before = page.texts().len();
    page.look_up().unwrap();
    assert!(
        page.texts()[before..]
            .iter()
            .all(|text| text.starts_with("NC_"))
    );
    let (file, _) = page.save(None).unwrap();
    let (out, _) = super::ask(recorded, &["-"], typed.as_bytes());
    assert_eq!(file, out.stdout);
}

#[test]
fn a_person_can_stop_a_request_and_go_on() {
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    let info = page.request().unwrap().unwrap();
    page.send(&info);
    let request = page.request().unwrap().unwrap();
    page.once(&json!({"do": "stop", "id": request["id"]}))
        .unwrap();
    let rows = page.rows(&json!({}));
    assert_eq!(
        (&rows[0]["status"], &rows[0]["isOpen"]),
        (&json!("not_read"), &json!(true))
    );
    // A late reply to it changes nothing, and the same text goes out again.
    page.send(&request);
    assert_eq!(page.rows(&json!({}))[0]["isOpen"], true);
    let again = page.request().unwrap().unwrap();
    assert_eq!(again["body"], request["body"]);
    page.send(&again);
    page.look_up().unwrap();
    assert_eq!(page.rows(&json!({}))[0]["isOpen"], false);
}

#[test]
fn a_page_can_send_several_requests_at_once_and_none_twice() {
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\nKRAS\tc.34T>A\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    let info = page.request().unwrap().unwrap();
    page.send(&info);
    let one = json!({"do": "next_request", "most": 1, "now": 5});
    let first = page.wait(&one).unwrap()["request"].clone();
    let second = page.wait(&one).unwrap()["request"].clone();
    assert_ne!(first["body"], second["body"]);
    page.send(&second);
    page.send(&first);
    page.look_up().unwrap();
    let texts: Vec<_> = page.texts();
    let names: Vec<_> = texts
        .iter()
        .filter(|text| text.starts_with("KRAS"))
        .collect();
    let once: BTreeSet<_> = names.iter().collect();
    assert_eq!((names.len(), once.len()), (3, 3), "{names:?}");
}

/// A service whose data change after the first answer.
#[test]
fn no_table_mixes_answers_from_two_releases() {
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\n";
    let release = std::cell::Cell::new("2026-12-23");
    let service = |call: &Call| {
        let (status, body, headers) = recorded(call);
        (status, body.replace("2026-12-23", release.get()), headers)
    };
    let mut page = Page::open(&service, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    let info = page.request().unwrap().unwrap();
    page.send(&info);
    let one = json!({"do": "next_request", "most": 1, "now": page.now});
    let first = page.wait(&one).unwrap()["request"].clone();
    page.send(&first);
    release.set("2027-03-31");
    page.look_up().unwrap();
    for row in page.rows(&json!({})) {
        let data = row["ours"]["hgvs_data"].as_str().unwrap();
        assert!(
            data.contains("2027-03-31") && row["isOpen"] == false,
            "{row}"
        );
    }
    let names = page.texts();
    let first = names.iter().filter(|text| *text == "KRAS c.34G>A").count();
    assert_eq!(first, 2, "the first one was answered from the old data");
}

#[test]
fn a_file_that_is_no_table_says_why() {
    let why = |file: &[u8]| {
        let fault = Page::open(&recorded, file, &json!({})).and_then(|mut page| {
            let plan = page.plan(&json!({}))?;
            Err::<(), _>(plan["fault"].clone())
        });
        fault.unwrap_err()
    };
    assert_eq!(why(b"")["code"], "not_a_table");
    assert_eq!(
        why(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1rest")["code"],
        "not_a_table"
    );
    let fault = why(b"Dear Ada,\nthank you for the letter.\n");
    assert_eq!(
        (&fault["code"], &fault["missing"]),
        (&json!("nothing_to_ask"), &json!("changes"))
    );
}

#[test]
fn a_sheet_can_be_taken_after_another_one_was_answered() {
    let sheets = [
        (
            "One",
            rows(&[
                &["Gene", "cDNA"],
                &["KRAS", "c.34G>A"],
                &["KRAS", "c.35G>A"],
            ]),
        ),
        ("Two", rows(&[&["Gene", "cDNA"], &["KRAS", "c.34G>A"]])),
    ];
    let sheets: Vec<_> = sheets
        .iter()
        .map(|(name, cells)| (*name, cells.as_str()))
        .collect();
    let file = super::book::zipped(&super::book::parts(&sheets, "", ""));
    let mut page = Page::open(&recorded, &file, &json!({})).unwrap();
    let plan = page.plan(&json!({})).unwrap();
    let taken = |plan: &Value| -> Vec<_> {
        let sheets = plan["sheets"].as_array().unwrap().iter();
        sheets
            .map(|sheet| (sheet["changes"].as_u64(), sheet["isTaken"] == true))
            .collect()
    };
    assert_eq!(taken(&plan), [(Some(2), true), (Some(1), false)]);
    page.look_up().unwrap();
    let sent = page.texts().len();
    let plan = page.plan(&json!({"sheet": "Two"})).unwrap();
    assert_eq!(taken(&plan), [(Some(2), false), (Some(1), true)]);
    page.look_up().unwrap();
    assert_eq!(page.texts().len(), sent, "the same text was asked twice");
    let fault = page.plan(&json!({"sheet": "Three"})).unwrap_err();
    assert_eq!(fault["code"], "no_sheet");
    let (made, saved) = page.save(None).unwrap();
    assert_eq!(
        (&saved["ending"], unzipped(&made).len()),
        (&json!("xlsx"), unzipped(&file).len())
    );
}

#[test]
fn an_unfinished_workbook_says_so_below_its_table() {
    let file = simple(&rows(&[&["Gene", "cDNA"], &["KRAS", "c.34G>A"]]));
    let mut page = Page::open(&recorded, &file, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    let (made, saved) = page.save(None).unwrap();
    assert_eq!((&saved["open"], &saved["rowsOut"]), (&json!(1), &json!(1)));
    let sheet = unzipped(&made)
        .into_iter()
        .find(|(name, _)| name.ends_with("sheet1.xml"));
    let sheet = String::from_utf8(sheet.unwrap().1).unwrap();
    assert!(sheet.contains("This table isn't finished."), "{sheet}");
}

/// One transcript for a whole table helps only if the table asks for one gene.
#[test]
fn a_transcript_for_the_table_is_offered_only_for_one_gene() {
    for (second, helps) in [("KRAS", true), ("CFTR", false)] {
        let typed = format!("Gene\tcDNA\nKRAS\tc.34G>A\n{second}\tc.35G>C\n");
        let mut page = Page::open(&unconfirmed, typed.as_bytes(), &json!({})).unwrap();
        page.plan(&json!({})).unwrap();
        page.look_up().unwrap();
        let reasons = page.wait(&json!({"do": "reasons"})).unwrap();
        let reasons = reasons.as_array().unwrap();
        let found = reasons
            .iter()
            .find(|one| one["reason"] == "default_transcript");
        let found = found.unwrap_or_else(|| panic!("{reasons:?}"));
        assert_eq!(found["settledBy"] == "on", helps, "{second}: {found}");
    }
}

/// The usual service, but nothing confirms the transcript that it takes.
fn unconfirmed(call: &Call) -> Reply {
    let (status, reply, heads) = agreeable(call);
    let mut reply: Value = serde_json::from_str(&reply).unwrap();
    if call.path == "/search" {
        for row in reply["results"].as_array_mut().unwrap() {
            row["result"]["read_as"]["protein_agrees"] = Value::Null;
        }
    }
    (status, reply.to_string(), heads)
}

/// A corrected row takes its gene from elsewhere under the same doubts as before.
#[test]
fn a_corrected_row_below_another_gene_stays_doubtful() {
    let typed = "Gene\tTranscript\tcDNA\tProtein\nKRAS\tNM_004985.5\tc.35G>A\tp.Gly12Asp\n\t\tNRAS\t\n\t\tc.35G>\tp.Gly12Asp\n\t\tc.35G>\tp.Gly12Asp\n";
    let mut page = Page::open(&agreeable, typed.as_bytes(), &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    for (row, text) in [(4, "c.35G>A"), (5, "KRAS c.35G>A p.Gly12Asp")] {
        page.once(&json!({"do": "correct", "row": row, "text": text}))
            .unwrap();
    }
    page.look_up().unwrap();
    let row = &page.rows(&json!({"row": 4}))[0];
    assert_eq!(row["status"], "check", "{row}");
    assert!(
        row["note"].as_str().unwrap().contains("Row 3 names NRAS"),
        "{row}"
    );
    let row = &page.rows(&json!({"row": 5}))[0];
    assert_eq!(row["status"], "ok", "{row}");
}

/// A call that waits for nothing says so, and doesn't wait for ever.
#[test]
fn a_call_that_can_have_no_answer_is_refused() {
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    let fault = page.wait(&json!({"do": "progress"})).unwrap_err();
    assert_eq!(fault["code"], "not_planned");
    page.plan(&json!({})).unwrap();
    assert_eq!(page.wait(&json!({"do": "progress"})).unwrap()["all"], 1);
    for row in [0, 1, 3] {
        for text in [json!("KRAS c.35G>A"), Value::Null] {
            let call = json!({"do": "correct", "row": row, "text": text});
            assert_eq!(page.wait(&call).unwrap_err()["code"], "no_row", "{call}");
        }
    }
}

/// The package itself keeps what somebody said yes to, and what they wrote, for a page as for a
/// terminal. No file, clock or service is needed to ask.
#[test]
fn the_package_knows_what_was_agreed_to_and_what_a_file_leaves_out() {
    use hgvs_sh::table::{
        Need, Stage,
        session::{Choices, Session},
    };
    let table = "Gene,cDNA,Old\nKRAS,c.34G>A,c.34T>A\nKRAS,c.35G>A,c.35G>A\n";
    let mut session = Session::open(table.into(), true, None, today()).unwrap();
    let plan = |session: &mut Session, dna: &str, header_row: usize| {
        let choices =
            json!({"tables": [{"columns": {"gene": "1", "dna": dna}, "headerRow": header_row}]});
        session
            .plan(serde_json::from_value::<Choices>(choices).unwrap())
            .unwrap();
        while session.step() {}
    };
    let need = |stage, name: &str| Need {
        infer_build: false,
        stage,
        assembly: "GRCh38".to_owned(),
        texts: vec![name.to_owned()],
    };
    plan(&mut session, "2", 1);
    assert!(!session.is_agreed(None).unwrap() && !session.is_done(None).unwrap());
    assert!(!session.may_send(&need(Stage::Service, "")));
    // Without a yes to the service, a correction is none.
    session.correct(2, Some("KRAS c.38G>A")).unwrap();
    session.agree_to_row(2).unwrap();
    assert!(!session.is_agreed(Some(2)).unwrap());
    session.correct(2, None).unwrap();

    session.agree().unwrap();
    assert!(session.is_agreed(None).unwrap());
    assert!(session.may_send(&need(Stage::Service, "")));
    assert!(session.may_send(&need(Stage::Names, "KRAS c.34G>A")));
    assert!(!session.may_send(&need(Stage::Names, "KRAS c.34T>A")));
    let mut other = need(Stage::Names, "KRAS c.34G>A");
    other.assembly = "GRCh37".to_owned();
    assert!(!session.may_send(&other));

    session.correct(2, Some("KRAS c.38G>A")).unwrap();
    assert!(!session.is_agreed(Some(2)).unwrap());
    session.agree_to_row(2).unwrap();
    assert!(session.is_agreed(Some(2)).unwrap());
    // Under the correction stands something else now, and it comes back without a yes.
    plan(&mut session, "3", 1);
    session.correct(2, None).unwrap();
    assert!(!session.is_agreed(Some(2)).unwrap());

    session.correct(2, Some("KRAS c.38G>A")).unwrap();
    assert!(session.corrections()[0].is_saved);
    plan(&mut session, "2", 2);
    let left = &session.corrections()[0];
    assert_eq!((left.row, left.text.as_str()), (2, "KRAS c.38G>A"));
    assert!(!left.is_saved && left.sheet.is_none());
}
