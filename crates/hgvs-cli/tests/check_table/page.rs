//! A web page must get what the command gives. Every table that these tests give to the command
//! goes to the package for pages too, with the command as the judge.

use super::private::agreeable;
use super::{
    Reply,
    book::{parts, rows, simple, unzipped, zipped},
    recorded, text,
};
use hgvs_loopback::Call;
use hgvs_table_web::Calls;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, process::Output};

pub(super) type Service<'s> = &'s dyn Fn(&Call) -> Reply;

/// A page with one file, which does what its script would do.
pub(super) struct Page<'s> {
    calls: Calls,
    service: Service<'s>,
    /// The page's time, in milliseconds.
    now: u64,
    pub(super) sent: Vec<Call>,
}

/// What the package says: the answer or the reason why there is none.
pub(super) type Said = Result<Value, Value>;

fn today() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (year, month, day) = hgvs_sh::excel::civil((seconds / 86_400).try_into().unwrap());
    format!("{year}-{month:02}-{day:02}")
}

impl<'s> Page<'s> {
    pub(super) fn open(service: Service<'s>, file: &[u8], more: &Value) -> Result<Self, Value> {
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
    pub(super) fn wait(&mut self, call: &Value) -> Said {
        for _ in 0..2_000 {
            let said = self.once(call)?;
            if !said.is_null() {
                return Ok(said);
            }
            self.once(&json!({"do": "step"}))?;
        }
        panic!("{call} never has an answer");
    }

    pub(super) fn plan(&mut self, choices: &Value) -> Said {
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

    /// Say yes to the plan, or to what a person wrote for one row.
    fn agree(&mut self, row: Option<usize>) {
        self.once(&json!({"do": "agree", "row": row})).unwrap();
    }

    /// Say yes, and send everything.
    pub(super) fn look_up(&mut self) -> Result<(), Value> {
        self.agree(None);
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

/// A page doesn't contact the service for a table without a name. So it doesn't know its data.
fn unknown_data(page: &Page<'_>) -> &'static str {
    let data = super::data_prefix().trim_start_matches("GRCh38");
    let data = data.trim_end_matches(", asked ");
    if page.sent.is_empty() { data } else { "" }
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
            plan = page.plan(&json!({"sheet": sheet, "tables": vec![of.clone(); tables]}))?;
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
    assert_nothing_that_stays_is_sent(&mut page, &plan, &of);
    let is_book = file.starts_with(b"PK");
    let form = match to {
        Some(to) if to.ends_with(".csv") => Some("csv"),
        Some(to) if !to.ends_with(".tsv") && !to.ends_with(".txt") => None,
        _ => Some("tsv"),
    };
    let (bytes, saved) = page.save(form.filter(|_| is_book)).unwrap();
    let theirs = to.map_or_else(|| out.stdout.clone(), |to| fs::read(to).unwrap());
    let data = unknown_data(&page);
    let lossy =
        |bytes: &[u8]| in_the_commands_words(&String::from_utf8_lossy(bytes)).replace(data, "");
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

/// Whether a text has this one, and not as a part of a longer word or number.
fn has_whole(text: &str, part: &str) -> bool {
    let is_whole = |one: Option<char>, other: Option<char>| {
        let both = one.zip(other);
        both.is_none_or(|(one, other)| {
            !(one.is_alphabetic() && other.is_alphabetic()
                || one.is_numeric() && other.is_numeric())
        })
    };
    text.match_indices(part).any(|(at, _)| {
        is_whole(text[..at].chars().next_back(), part.chars().next())
            && is_whole(
                part.chars().next_back(),
                text[at + part.len()..].chars().next(),
            )
    })
}

/// The genome build in a cell or a heading, by the end of its name.
fn build_named(text: &str) -> Option<&'static str> {
    let text = text.strip_suffix(".0").unwrap_or(text);
    let names = [("GRCH38", "38"), ("GRCH37", "19"), ("GRCH37", "37")];
    let (build, _) = names.into_iter().find(|(_, end)| text.ends_with(end))?;
    Some(build)
}

/// No cell of a column that is said to stay is in what its table sends first, the genome build of the
/// request included, unless the columns that are sent have each word of it too, or a person gave it
/// for the whole table.
fn assert_nothing_that_stays_is_sent(page: &mut Page<'_>, plan: &Value, of: &Value) {
    let upper = |text: &Value| text.as_str().unwrap_or_default().trim().to_uppercase();
    let rows = page.rows(&json!({}));
    let first = page.sent.iter().find(|call| call.path == "/search");
    let first: Value = first.map_or(Value::Null, |call| {
        serde_json::from_str(&call.body).unwrap()
    });
    let assembly = upper(&first["assembly"]);
    for (at, table) in plan["tables"].as_array().unwrap().iter().enumerate() {
        let rows: Vec<_> = rows.iter().filter(|row| row["table"] == at).collect();
        let cell = |row: &Value, column: &Value| {
            let number = usize::try_from(column["number"].as_u64().unwrap()).unwrap();
            upper(&row["own"][number - 1])
        };
        let columns = table["columns"].as_array().unwrap().iter();
        let (sent, compared): (Vec<_>, Vec<_>) = columns.partition(|one| one["isSent"] == true);
        // An End identical to Start can disappear from the plan without changing a request.
        let places: Vec<_> = sent.iter().filter(|c| c["use"] == "place").collect();
        if let [_, start, reference, alternate] = places.as_slice() {
            for column in table["notSent"].as_array().unwrap() {
                let fits = |row: &&Value| {
                    let base = |at| matches!(cell(row, at).as_str(), "A" | "C" | "G" | "T");
                    let pos = cell(row, start).parse::<u32>().ok()?;
                    let end = cell(row, column).parse::<u32>().ok()?;
                    Some(base(reference) && base(alternate) && pos == end)
                };
                // A checked End can displace a copy of Start.
                let has_end = compared.iter().any(|c| {
                    rows.iter().any(|row| {
                        let pos = cell(row, start).parse::<u32>();
                        pos.is_ok_and(|n| {
                            cell(row, c)
                                .parse::<u32>()
                                .is_ok_and(|v| v == n || v == n + 1)
                        })
                    })
                });
                assert!(
                    has_end || rows.is_empty() || !rows.iter().all(|row| fits(row) == Some(true)),
                    "Missing End {column}"
                );
            }
        }
        // A gene can stand in a row above, and a heading can name the genome build.
        let read = sent.iter().flat_map(|column| {
            let cells = rows.iter().map(|row| cell(row, column));
            cells.chain([upper(&column["heading"])])
        });
        let read: Vec<_> = read.chain([upper(&of["on"])]).collect();
        let is_build_read = !of["assembly"].is_null()
            || read
                .iter()
                .any(|text| build_named(text) == Some(&*assembly));
        for row in &rows {
            for column in table["notSent"]
                .as_array()
                .unwrap()
                .iter()
                .chain(compared.iter().copied())
            {
                let stays = cell(row, column);
                let mut names = row["names"].as_array().unwrap().iter().map(upper);
                let is_sent = !stays.is_empty() && names.any(|name| has_whole(&name, &stays));
                let mut words = stays.split(|sign: char| !sign.is_alphanumeric());
                assert!(
                    !is_sent || words.all(|word| read.iter().any(|cell| cell.contains(word))),
                    "{column} is said to stay, and {stays} is in {row}"
                );
                assert!(
                    is_build_read || build_named(&stays) != Some(&*assembly),
                    "{column} is said to stay, and {assembly} goes with each question"
                );
            }
        }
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
    // How far it is, in words, once the names are read.
    let mut says = Vec::new();
    page.agree(None);
    while let Some(request) = page.request().unwrap() {
        says.push(page.wait(&json!({"do": "progress"})).unwrap()["says"].clone());
        page.send(&request);
    }
    assert_eq!(
        says,
        [
            Value::Null,
            Value::Null,
            json!("How common they are: 2 left"),
        ]
    );
    let plan = page.plan(&json!({})).unwrap();
    assert_eq!(plan["toSend"]["texts"], 0);
}

/// The use and the heading of each column of the first table that is read, those that are sent and
/// the others, what is said of the columns, and what is said of all that goes.
fn uses_and_stays(typed: &str, choices: &Value) -> ([Vec<String>; 2], Value, String) {
    let mut page = Page::open(&agreeable, typed.as_bytes(), &json!({})).unwrap();
    let plan = page.plan(choices).unwrap();
    let columns = plan["tables"][0]["columns"].as_array().unwrap().iter();
    let (sent, checked): (Vec<_>, Vec<_>) = columns.partition(|column| column["isSent"] == true);
    let called = |columns: Vec<&Value>| {
        let words = |one: &Value, of: &str| one[of].as_str().unwrap().to_owned();
        let columns = columns.into_iter();
        columns
            .map(|one| words(one, "use") + " " + &words(one, "heading"))
            .collect()
    };
    let question = json!({"do": "question", "to": "the-service"});
    let mut asks = page.wait(&question).unwrap();
    let says = asks["says"][0].as_str().unwrap().to_owned();
    let columns = [called(sent), called(checked)];
    (columns, asks["tables"][0]["stays"].take(), says)
}

const CHECKED: &str = "isn’t sent, only checked here.";
const STAYS: &str = "isn’t sent, and stays in your table.";
const GOES: &str = "names the genome build, which goes with your variants.";

#[test]
fn a_column_that_is_compared_is_never_said_to_stay() {
    let annovar = |row: &str| {
        let table = format!("Chr\tStart\tEnd\tRef\tAlt\tStrand\tNote\n{row}\t+\tmine\n");
        let (columns, stays, _) = uses_and_stays(&table, &json!({}));
        (columns, stays)
    };
    let four = ["place Chr", "place Start", "place Ref", "place Alt"];
    let ([sent, checked], stays) = annovar("13\t32340301\t32340303\tTTC\t-");
    assert_eq!(sent, [&four[..], &["place End"]].concat());
    assert_eq!(checked, ["checked Strand"]);
    assert_eq!(stays, json!([["Note", STAYS], ["Strand", CHECKED]]));

    // A dash in a row without a place does not make End part of the address.
    for row in [
        "7\t140753336\t140753336\tA\tT",
        "7\t140753336\t140753336\tA\tT\t+\t\n\t.\t.\t-\t-",
    ] {
        let ([sent, checked], stays) = annovar(row);
        assert_eq!(sent, four);
        assert_eq!(checked, ["checked End"]);
        let what = "aren’t sent, and stay in your table.";
        assert_eq!(stays, json!([["Strand and Note", what], ["End", CHECKED]]));
    }

    for (last, checked) in [("25245350", vec!["checked to"]), ("25245411", vec![])] {
        let table =
            format!("Chr\tStart\tRef\tAlt\tto\tEnd\n12\t25245350\tC\tT\t{last}\t25245395\n");
        let ([sent, compared], stays, _) = uses_and_stays(&table, &json!({}));
        assert_eq!(sent, four);
        assert_eq!(compared, checked);
        assert!(stays.to_string().contains("End"), "{stays}");
    }

    // The flank also qualifies, but End has the heading.
    let table = "Chr\tStart\tRef\tAlt\tEnd\tflank_end\n12\t25245350\tC\tT\t25245350\t25245351\n7\t140753336\tA\tT\t140753336\t140753336\n";
    let ([sent, checked], stays, _) = uses_and_stays(table, &json!({}));
    assert_eq!(sent, four);
    assert_eq!(checked, ["checked End"]);
    assert_eq!(stays, json!([["flank_end", STAYS], ["End", CHECKED]]));

    // The answer to an rs number is compared with the bases beside it.
    let table = "rsID\teffect_allele\tother_allele\tNote\nrs121913529\tT\tC\tmine\n";
    let ([sent, checked], stays, _) = uses_and_stays(table, &json!({}));
    assert_eq!(sent, ["rs rsID"]);
    assert_eq!(checked, ["checked effect_allele", "checked other_allele"]);
    let bases = [["effect_allele", CHECKED], ["other_allele", CHECKED]];
    assert_eq!(stays, json!([["Note", STAYS], bases[0], bases[1]]));
}

#[test]
fn a_column_that_names_the_genome_build_is_said_to_go() {
    let chosen = json!({"tables": [{"assembly": "GRCh38"}]});
    let with_it = "The genome build goes too. Nothing else of your table is sent.";
    for heading in [
        "NCBI_Build",
        "Genome_Build",
        "Build",
        "Assembly",
        "Genome_Assembly",
        "Reference_Genome",
    ] {
        let maf = |build: &str| {
            format!(
                "{heading}\tChromosome\tStart_Position\tEnd_Position\tStrand\tReference_Allele\tTumor_Seq_Allele1\tTumor_Seq_Allele2\n{build}\t7\t140753336\t140753336\t+\tA\tA\tT\n"
            )
        };
        for (build, choices) in [("GRCh38", &json!({})), ("38.0", &chosen)] {
            let ([sent, checked], stays, says) = uses_and_stays(&maf(build), choices);
            assert!(sent.contains(&format!("build {heading}")), "{sent:?}");
            assert_eq!(
                checked,
                [
                    "checked End_Position",
                    "checked Strand",
                    "checked Tumor_Seq_Allele1"
                ]
            );
            let others = [["Strand", CHECKED], ["Tumor_Seq_Allele1", CHECKED]];
            let all = json!([
                ["End_Position", CHECKED],
                [heading, GOES],
                others[0],
                others[1]
            ]);
            assert_eq!(stays, all);
            assert!(says.ends_with(with_it), "{says}");
        }
        // Empty cells name none, so none goes.
        let ([_, checked], _, says) = uses_and_stays(&maf(""), &json!({}));
        assert_eq!(checked[1], format!("checked {heading}"));
        assert!(!says.contains("genome build"), "{says}");
    }
    // A heading that names it belongs to a column that is sent.
    let table = "Chr\tPos_hg38\tRef\tAlt\n7\t140753336\tA\tT\n";
    let ([sent, _], _, says) = uses_and_stays(table, &json!({}));
    assert_eq!(sent[1], "place Pos_hg38");
    assert!(says.ends_with(with_it), "{says}");
}

#[test]
fn a_protein_choice_does_not_put_star_names_on_the_send_list() {
    let typed = b"Gene,Variant,Protein\nCYP2D6,c.100C>T,*4A\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    let plan = page
        .plan(&json!({"tables":[{"columns":{"protein":3}}]}))
        .unwrap();
    assert_eq!(
        plan["tables"][0]["notSent"][0]["heading"], "Protein",
        "{plan}"
    );
    let pending = page
        .wait(&json!({"do":"pending","start":0,"count":10}))
        .unwrap();
    assert_eq!(
        pending,
        json!([{"assembly":"GRCh38","text":"CYP2D6 c.100C>T"}])
    );
}

#[test]
fn an_unchosen_star_column_stays_on_the_page_even_after_a_correction() {
    let typed = b"Gene\tVariant\tAllele\nCYP2D6\tc.100C>T\t*4\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    let plan = page.plan(&json!({})).unwrap();
    assert_eq!(
        plan["tables"][0]["notSent"][0]["heading"], "Allele",
        "{plan}"
    );
    assert_eq!(plan["toSend"]["starNames"], 0);
    for text in ["*4", "CYP2D6*4"] {
        let corrected = page
            .wait(&json!({"do": "correct", "row":2, "text":text}))
            .unwrap();
        assert_eq!(corrected["names"], json!([]), "{corrected}");
        assert_eq!(corrected["status"], "not_read");
    }
}

#[test]
fn star_names_report_star_use_count_and_guard_pairs_in_the_session() {
    let typed = "Gene\tAllele\nCYP2C9\t*3\nCYP2C9\t*1/*3\n";
    let mut page = Page::open(&recorded, typed.as_bytes(), &json!({})).unwrap();
    let plan = page.plan(&json!({})).unwrap();
    assert_eq!(
        plan["tables"][0]["notSent"][1]["heading"], "Allele",
        "{plan}"
    );
    assert!(
        plan["fault"]["message"]
            .as_str()
            .unwrap()
            .contains("DNA change"),
        "{plan}"
    );
    let plan = page
        .plan(&json!({"tables":[{"columns":{"dna":2}}]}))
        .unwrap();
    let pending = page
        .wait(&json!({"do":"pending","start":0,"count":10}))
        .unwrap();
    assert_eq!(pending, json!([{"assembly":"GRCh38","text":"CYP2C9*3"}]));
    assert!(page.sent.is_empty());
    let columns: Vec<_> = plan["tables"][0]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|col| {
            (
                col["use"].as_str().unwrap(),
                col["heading"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(columns, [("gene", "Gene"), ("star", "Allele")]);
    assert_eq!(plan["toSend"]["starNames"], 1);
    assert_eq!(plan["toSend"]["texts"], 1);
    let question = page
        .wait(&json!({"do": "question", "to": "https://hgvs.sh"}))
        .unwrap();
    assert!(
        question["says"][0]
            .as_str()
            .unwrap()
            .contains("1 star name, such as CYP2C9*3"),
        "{question}"
    );
    // Correcting a row to a pair keeps it local and sends nothing for that row.
    let corrected = page
        .wait(&json!({"do": "correct", "row": 2, "text": "CYP2C9*1/*3"}))
        .unwrap();
    assert_eq!(corrected["status"], "not_read");
    assert_eq!(corrected["names"], json!([]));
    assert!(
        corrected["note"]
            .as_str()
            .unwrap()
            .contains("both copies of the gene"),
        "{corrected}"
    );
    // Correcting row 3 to a single star name uses the row's gene and produces CYP2C9*2.
    let fixed = page
        .wait(&json!({"do": "correct", "row": 3, "text": "*2"}))
        .unwrap();
    assert_eq!(fixed["names"], json!(["CYP2C9*2"]));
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
    page.agree(None);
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
    page.agree(None);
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
    page.agree(None);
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

/// The package says how many may be open, as the command does. A page only asks for the next one.
#[test]
fn a_page_gets_no_more_requests_at_once_than_the_command() {
    let rows = (1..=9).map(|at| format!("KRAS\tc.{at}A>G\n"));
    let typed = format!("Gene\tcDNA\n{}", rows.collect::<String>());
    let mut page = Page::open(&agreeable, typed.as_bytes(), &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.agree(None);
    let info = page.request().unwrap().unwrap();
    page.send(&info);
    let one = json!({"do": "next_request", "most": 1, "now": 5});
    let open: Vec<_> = (0..4)
        .map(|_| page.wait(&one).unwrap()["request"].clone())
        .collect();
    assert_eq!(page.wait(&one).unwrap(), "busy");
    page.send(&open[2]);
    assert!(page.wait(&one).unwrap()["request"].is_object());
}

/// A service whose data change after the first answer.
#[test]
fn no_table_mixes_answers_from_two_releases() {
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\n";
    let release = std::cell::Cell::new("2026-12-28");
    let service = |call: &Call| {
        let (status, body, headers) = recorded(call);
        (status, body.replace("2026-12-28", release.get()), headers)
    };
    let mut page = Page::open(&service, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.agree(None);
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

/// A correction of the DNA change leaves the cell with the protein change, and what stands in it.
#[test]
fn a_corrected_row_keeps_the_number_in_the_cell_that_stays() {
    let typed = b"DNA\tProtein\nNM_004333.6:c.1799T>A\tp.V600E rs334\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    let before = page.rows(&json!({"row": 2}))[0]["names"].clone();
    let name = "NM_004333.6:c.1799T>A p.V600E";
    let with = format!("{name} rs334");
    assert_eq!(before, json!([with]));
    for (text, asked) in [
        ("NM_004333.6:c.1799T>A", &*with),
        ("NM_004333.6:c.1799T>A rs334", &with),
        ("BRAF c.1799T>A", "BRAF c.1799T>A p.V600E rs334"),
        // Two numbers in the row now, so none is sent.
        ("NM_004333.6:c.1799T>A rs12", name),
        // This one replaces the other cell too.
        (name, name),
    ] {
        let call = json!({"do": "correct", "row": 2, "text": text});
        assert_eq!(page.once(&call).unwrap()["names"], json!([asked]), "{text}");
    }
    let call = json!({"do": "correct", "row": 2});
    assert_eq!(page.once(&call).unwrap()["names"], before);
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
    // Neither does a question that follows bring something else along.
    other.stage = Stage::OtherBuild;
    other.texts = vec!["KRAS c.34T>A".to_owned()];
    assert!(!session.may_send(&other));

    session.correct(2, Some("KRAS c.38G>A")).unwrap();
    assert!(!session.is_agreed(Some(2)).unwrap());
    session.agree_to_row(2).unwrap();
    assert!(session.is_agreed(Some(2)).unwrap());
    // Under the correction stands something else now, and it comes back without a yes.
    plan(&mut session, "3", 1);
    session.correct(2, None).unwrap();
    assert!(!session.is_agreed(Some(2)).unwrap());
    // A yes to one row is none to another.
    session.agree_to_row(3).unwrap();
    assert!(!session.is_agreed(Some(2)).unwrap());

    session.correct(2, Some("KRAS c.38G>A")).unwrap();
    assert!(session.corrections()[0].is_saved);
    plan(&mut session, "2", 2);
    let left = &session.corrections()[0];
    assert_eq!((left.row, left.text.as_str()), (2, "KRAS c.38G>A"));
    assert!(!left.is_saved && left.sheet.is_none());
}

/// Two columns with changes. A page asks for the first one, and not for the second.
const TWO_COLUMNS: &[u8] = b"Gene\tcDNA\tcDNA\nKRAS\tnone\tc.34T>A\nKRAS\tc.35G>A\tc.35G>A\n";

/// The columns by their places, as somebody chooses them in a page.
fn by_place(dna: usize, header_row: usize) -> Value {
    json!({"tables": [{"columns": {"gene": 1, "dna": dna}, "headerRow": header_row}]})
}

#[test]
fn a_page_gets_no_request_that_nobody_said_yes_to() {
    let mut page = Page::open(&recorded, TWO_COLUMNS, &json!({})).unwrap();
    page.plan(&by_place(2, 1)).unwrap();
    let question = json!({"do": "question", "to": "the-service"});
    let asks = page.wait(&question).unwrap();
    assert_eq!(
        (&asks["isDone"], &asks["texts"]),
        (&json!(false), &json!(1))
    );
    assert_eq!(
        asks["says"][0],
        "1 variant goes to the-service: 1 gene and 1 change, such as KRAS c.35G>A. Nothing else of your table is sent."
    );
    assert_eq!(asks["suchAs"], "KRAS c.35G>A");
    let of = &asks["tables"][0];
    assert_eq!(
        of["called"],
        json!({"1": "Gene", "2": "cDNA (column 2)", "3": "cDNA (column 3)"})
    );
    assert_eq!(
        of["stays"][0],
        json!(["cDNA (column 3)", "isn’t sent, and stays in your table."])
    );
    // Not even the question what the service has.
    assert_eq!(page.next().unwrap_err()["code"], "not_agreed");
    page.look_up().unwrap();
    assert!(page.texts().contains(&"KRAS c.35G>A".to_owned()));
    let asks = page.wait(&question).unwrap();
    assert_eq!((&asks["isDone"], &asks["says"]), (&json!(true), &json!([])));

    // Another column is no yes, and neither is what comes back with a row.
    page.wait(&json!({"do": "correct", "row": 2, "text": "KRAS c.34G>A"}))
        .unwrap();
    let of_row = json!({"do": "next_request", "row": 2});
    assert_eq!(page.wait(&of_row).unwrap_err()["code"], "not_agreed");
    page.agree(Some(2));
    let request = page.wait(&of_row).unwrap()["request"].clone();
    page.send(&request);
    assert!(page.texts().contains(&"KRAS c.34G>A".to_owned()));
    page.plan(&by_place(3, 1)).unwrap();
    page.wait(&json!({"do": "correct", "row": 2})).unwrap();
    assert_eq!(page.wait(&of_row).unwrap_err()["code"], "not_agreed");
    assert_eq!(page.wait(&question).unwrap()["suchAs"], "KRAS c.34T>A");
    assert!(!page.texts().contains(&"KRAS c.34T>A".to_owned()));
}

/// Only what one row needs comes out for it, whatever else is open.
#[test]
fn one_row_brings_no_question_of_another() {
    let table = b"Gene\tcDNA\nKRAS\tnone\nKRAS\tc.35G>A\n";
    let mut page = Page::open(&recorded, table, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.agree(None);
    page.wait(&json!({"do": "correct", "row": 2, "text": "KRAS c.34G>A"}))
        .unwrap();
    page.agree(Some(2));
    let of_row = json!({"do": "next_request", "row": 2});
    loop {
        let next = page.wait(&of_row).unwrap();
        if next == "done" {
            break;
        }
        page.send(&next["request"]);
    }
    let texts = page.texts();
    assert!(texts.contains(&"KRAS c.34G>A".to_owned()), "{texts:?}");
    assert!(!texts.contains(&"KRAS c.35G>A".to_owned()), "{texts:?}");
    page.look_up().unwrap();
    assert!(page.texts().contains(&"KRAS c.35G>A".to_owned()));
}

#[test]
fn a_table_without_a_name_asks_the_service_nothing() {
    let table = b"Gene\tcDNA\tOther\nKRAS\tc.34G>A\tfoo\n";
    let mut page = Page::open(&recorded, table, &json!({})).unwrap();
    page.plan(&by_place(3, 1)).unwrap();
    page.look_up().unwrap();
    assert_eq!(page.sent.len(), 0);
    let asks = page.wait(&json!({"do": "question", "to": ""})).unwrap();
    assert_eq!(asks["isDone"], true);
}

/// A heading that is a number is no place.
#[test]
fn a_number_is_the_place_of_a_column_and_never_its_heading() {
    let table = b"Gene\tcDNA\t2\nKRAS\tc.34G>A\tc.35G>A\n";
    let mut page = Page::open(&recorded, table, &json!({})).unwrap();
    for number in [2, 3] {
        let plan = page.plan(&by_place(number, 1)).unwrap();
        assert_eq!(plan["tables"][0]["columns"][1]["number"], number);
    }
}

#[test]
fn a_page_knows_which_corrections_no_file_has() {
    let mut page = Page::open(&recorded, TWO_COLUMNS, &json!({})).unwrap();
    page.plan(&by_place(2, 1)).unwrap();
    page.look_up().unwrap();
    let correct = |page: &mut Page<'_>, text: Value| {
        page.wait(&json!({"do": "correct", "row": 2, "text": text}))
            .unwrap();
    };
    let written = |page: &mut Page<'_>| {
        let written = page.wait(&json!({"do": "written"})).unwrap();
        let first = written["corrections"][0].clone();
        (written["isUnsaved"] == true, first)
    };
    let saves = |page: &mut Page<'_>| {
        page.save(None).unwrap();
        // A file that is only made is in nobody's hands.
        assert!(written(page).0);
        page.once(&json!({"do": "take_file"})).unwrap();
    };
    assert!(!written(&mut page).0);
    correct(&mut page, json!("KRAS c.34G>A"));
    let is = json!({"row": 2, "text": "KRAS c.34G>A", "isSaved": true});
    assert_eq!(written(&mut page), (true, is));
    saves(&mut page);
    assert!(!written(&mut page).0);
    // Another text, and none again, are both something that the file doesn't have.
    correct(&mut page, json!("KRAS c.38G>A"));
    saves(&mut page);
    correct(&mut page, Value::Null);
    assert_eq!(written(&mut page), (true, Value::Null));
    saves(&mut page);
    assert!(!written(&mut page).0);
    // A row that isn't in the table any more keeps its correction, and no file gets it.
    correct(&mut page, json!("KRAS c.34G>A c.35G>A"));
    page.plan(&by_place(2, 2)).unwrap();
    let (is_unsaved, left) = written(&mut page);
    assert!(is_unsaved && left["isSaved"] == false, "{left}");
    let says = page.wait(&json!({"do": "written"})).unwrap()["says"].clone();
    let because = "because the row isn’t part of the table now.";
    assert_eq!(
        says,
        json!([format!(
            "The correction of row 2 isn’t in the file, {because}"
        )])
    );
    page.save(None).unwrap();
    page.once(&json!({"do": "take_file"})).unwrap();
    assert!(written(&mut page).0);
}

/// A file has the corrections of the sheet that is read, and says whose it hasn't.
#[test]
fn a_file_says_which_sheets_corrections_it_has() {
    let sheet = |change: &str| rows(&[&["Gene", "cDNA"], &["KRAS", change]]);
    let (first, second) = (sheet("c.34G>A"), sheet("c.35G>A"));
    let book = zipped(&parts(&[("One", &first), ("Two", &second)], "", ""));
    let mut page = Page::open(&recorded, &book, &json!({})).unwrap();
    let mut says = |sheet: &str, text: Option<&str>| {
        page.plan(&json!({"sheet": sheet})).unwrap();
        if let Some(text) = text {
            page.wait(&json!({"do": "correct", "row": 2, "text": text}))
                .unwrap();
        }
        page.wait(&json!({"do": "written"})).unwrap()["says"].clone()
    };
    assert_eq!(says("One", Some("KRAS c.35G>A")), json!([]));
    assert_eq!(
        says("Two", None),
        json!(["The corrections of One aren’t in the file."])
    );
    assert_eq!(
        says("Two", Some("KRAS c.34G>A")),
        json!(["Holds the corrections of Two. Those of One aren’t in it."])
    );
}

/// What a person chooses goes before what the table seems to say, and a column has one use.
#[test]
fn a_column_is_for_what_a_person_chose_and_for_nothing_else() {
    let two = b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\n";
    let three = b"Gene\tcDNA\tOld\nKRAS\tc.34G>A\tc.34T>A\nKRAS\tc.35G>A\tc.35G>A\n";
    for of in ["class", "gene", "transcript", "protein"] {
        for column in [json!(2), json!("cDNA")] {
            let choices = json!({"tables": [{"columns": {of: column}}]});
            let mut page = Page::open(&recorded, two, &json!({})).unwrap();
            let plan = page.plan(&choices).unwrap();
            assert!(plan["fault"].is_object(), "{of}: {plan}");
            // The choice still shows, and shows once.
            let used = plan["tables"][0]["columns"].as_array().unwrap().iter();
            let used: Vec<_> = used.filter(|one| one["number"] == 2).collect();
            assert_eq!((used.len(), &used[0]["use"]), (1, &json!(of)), "{plan}");
            page.agree(None);
            assert_eq!(page.next().unwrap_err()["code"], "nothing_to_ask", "{of}");
            assert_eq!(page.sent.len(), 0);

            // Another column with changes takes its place.
            let mut page = Page::open(&recorded, three, &json!({})).unwrap();
            let plan = page.plan(&choices).unwrap();
            let used = plan["tables"][0]["columns"].as_array().unwrap();
            let numbers: BTreeSet<_> = used.iter().map(|one| one["number"].as_u64()).collect();
            assert_eq!(numbers.len(), used.len(), "{of}: {plan}");
            let dna = used.iter().find(|one| one["use"] == "dna").unwrap();
            assert_eq!(dna["number"], 3, "{of}: {plan}");
        }
    }
    let args = ["--gene-column", "cDNA", "--dna-column", "2", "-"];
    let said = super::refused(&args, two);
    assert!(
        said.contains(
            "Column 'cDNA' is chosen as Gene and as DNA change. Choose it for one of them."
        ),
        "{said}"
    );
    assert!(super::refused(&["--class-column", "cDNA", "-"], two).contains("no column with DNA"));
}

/// A correction is a yes to what somebody wrote and sees in the row, and not to a gene that comes from
/// another row or from a column that stayed here before.
#[test]
fn a_yes_to_a_row_brings_no_gene_that_nobody_saw_there() {
    let typed = b"Gene\tcDNA\tAlternate\nKRAS\tc.34G>A\tKRAS\nKRAS\tc.34G>A\t\nKRAS\tc.34G>A\t\nKRAS\ttypo\tBRAF\n\ttypo\t\n";
    let names = |page: &Page<'_>| -> Vec<String> {
        let texts = page.texts().into_iter();
        texts.filter(|text| text.ends_with("c.35G>A")).collect()
    };
    let correct = |page: &mut Page<'_>, row: usize| {
        page.wait(&json!({"do": "correct", "row": row, "text": "c.35G>A"}))
            .unwrap();
        page.agree(Some(row));
        page.wait(&json!({"do": "next_request", "row": row}))
    };
    let mut page = Page::open(&agreeable, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.look_up().unwrap();
    // The gene stands in the row, in a column that was agreed to.
    let request = correct(&mut page, 5).unwrap()["request"].clone();
    page.send(&request);
    assert_eq!(names(&page), ["KRAS c.35G>A"]);

    // So does another name of it.
    let older = b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS2\ttypo\n";
    let mut page = Page::open(&agreeable, older, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.look_up().unwrap();
    let request = correct(&mut page, 3).unwrap()["request"].clone();
    page.send(&request);
    assert_eq!(names(&page), ["KRAS c.35G>A"]);

    let other = json!({"tables": [{"columns": {"gene": 3}}]});
    for row in [5, 6] {
        let mut page = Page::open(&agreeable, typed, &json!({})).unwrap();
        page.plan(&json!({})).unwrap();
        page.look_up().unwrap();
        page.plan(&other).unwrap();
        assert_eq!(correct(&mut page, row).unwrap_err()["code"], "not_agreed");
        assert!(names(&page).is_empty(), "row {row}");
        // The whole name is what a person reads before they say yes to it.
        let asks = page
            .wait(&json!({"do": "question", "to": "the-service"}))
            .unwrap();
        assert_eq!(asks["suchAs"], "BRAF c.35G>A");
        page.look_up().unwrap();
        assert_eq!(names(&page), ["BRAF c.35G>A"]);
    }

    // Without a correction there is nothing to say yes to.
    let mut page = Page::open(&recorded, TWO_COLUMNS, &json!({})).unwrap();
    page.plan(&by_place(2, 1)).unwrap();
    page.look_up().unwrap();
    page.plan(&by_place(3, 1)).unwrap();
    page.agree(Some(2));
    let fault = page.wait(&json!({"do": "next_request", "row": 2}));
    assert_eq!(fault.unwrap_err()["code"], "not_agreed");
}

/// An answer can have another name for a place, and then both are asked for on the other build.
#[test]
fn no_more_questions_follow_than_a_person_was_told() {
    let typed = b"Variant\tPosition\nchr7:g.140753336A>T\tchr7:g.145554444A>C\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    let plan = page.plan(&json!({})).unwrap();
    page.look_up().unwrap();
    let after = page.texts().len() as u64 - plan["toSend"]["texts"].as_u64().unwrap();
    assert_eq!(
        (plan["toSend"]["later"]["atMost"].as_u64(), after),
        (Some(3), 3),
        "{:?}",
        page.texts()
    );

    let typed = b"Gene\tcDNA\tProtein\nBRCA1\tc.1573G>A\tp.(Val525Ile)\n";
    let mut page = Page::open(&recorded, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    let asks = page.wait(&json!({"do": "question", "to": "the-service"}));
    assert_eq!(
        asks.unwrap()["says"][1],
        "Depending on the answers, up to 1 more question about the same variants follows."
    );
    page.look_up().unwrap();
    // The name, and then its place for gnomAD.
    assert_eq!(page.texts().len(), 2, "{:?}", page.texts());
}

/// An answer to a request that was on its way already doesn't show that the service is back.
#[test]
fn the_longest_wait_that_the_service_asked_for_counts() {
    let rows = (1..=9).map(|at| format!("KRAS\tc.{at}A>G\n"));
    let typed = format!("Gene\tcDNA\n{}", rows.collect::<String>());
    let mut page = Page::open(&agreeable, typed.as_bytes(), &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.agree(None);
    let info = page.request().unwrap().unwrap();
    page.send(&info);
    let next = |page: &mut Page<'_>, now: u64| {
        page.wait(&json!({"do": "next_request", "most": 1, "now": now}))
            .unwrap()
    };
    let open: Vec<_> = (0..4)
        .map(|_| next(&mut page, 1_000)["request"].clone())
        .collect();
    let refuse = |page: &mut Page<'_>, request: &Value, wait: u64| {
        page.once(&json!({"do": "reply", "id": request["id"], "status": 429, "body": "", "wait": wait, "now": 1_000}))
            .unwrap();
    };
    refuse(&mut page, &open[0], 90_000);
    refuse(&mut page, &open[1], 5_000);
    page.send(&open[2]);
    page.send(&open[3]);
    assert_eq!(next(&mut page, 2_000)["wait"], 89_000);
    // Neither does a person who asks again.
    page.once(&json!({"do": "retry"})).unwrap();
    assert_eq!(next(&mut page, 2_000)["wait"], 89_000);
    let one = next(&mut page, 91_000)["request"].clone();
    assert_eq!(
        next(&mut page, 91_000),
        "busy",
        "one shows whether it is back"
    );
    page.send(&one);
    assert!(next(&mut page, 91_000)["request"].is_object());
}

/// What failed stays with its row until there is an answer, and rows with one name share it.
#[test]
fn a_row_asked_again_leaves_the_failures_of_the_others() {
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\nKRAS\tc.35G>A\n";
    let is_slow = std::cell::Cell::new(true);
    let service = |call: &Call| {
        let (status, reply, heads) = recorded(call);
        let mut reply: Value = serde_json::from_str(&reply).unwrap();
        if is_slow.get() && call.path == "/search" {
            for row in reply["results"].as_array_mut().unwrap() {
                *row = json!({"input": row["input"], "status": "error", "error": {"code": "timeout", "message": "Too slow."}});
            }
        }
        (status, reply.to_string(), heads)
    };
    let mut page = Page::open(&service, typed, &json!({})).unwrap();
    page.plan(&json!({})).unwrap();
    page.look_up().unwrap();
    let reasons = |page: &mut Page<'_>| -> Vec<bool> {
        let rows = page.rows(&json!({})).into_iter();
        rows.map(|row| row["notes"].to_string().contains("service_failed"))
            .collect()
    };
    assert_eq!(reasons(&mut page), [true; 3]);
    is_slow.set(false);
    let ask = |page: &mut Page<'_>, row: usize, text: &str| {
        page.wait(&json!({"do": "correct", "row": row, "text": text}))
            .unwrap();
        page.agree(Some(row));
        page.once(&json!({"do": "retry"})).unwrap();
        // Until the answer is there, a row says what failed.
        assert_eq!(reasons(page)[1..], [true; 2]);
        loop {
            let next = page
                .wait(&json!({"do": "next_request", "row": row}))
                .unwrap();
            if next == "done" {
                return;
            }
            page.send(&next["request"]);
        }
    };
    ask(&mut page, 2, "NM_004985.5:c.34G>A");
    assert_eq!(reasons(&mut page), [false, true, true]);
    ask(&mut page, 3, "c.35G>A");
    assert_eq!(reasons(&mut page), [false; 3]);
    let summary = page.wait(&json!({"do": "summary"})).unwrap();
    assert_eq!(
        (&summary["failed"], &summary["open"]),
        (&json!(0), &json!(0))
    );
}

#[test]
fn damaged_shared_table_error() {
    let service = |call: &Call| {
        let (status, body, heads) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        if call.path == "/search" {
            reply["error"] = json!({"code":"internal_error","message":"Wrong data."});
            reply["results"][1] = Value::Null;
        }
        (status, reply.to_string(), heads)
    };
    let mut page = Page::open(
        &service,
        b"Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\tc.35G>A\n",
        &json!({}),
    )
    .unwrap();
    page.plan(&json!({})).unwrap();
    let fault = page.look_up().unwrap_err();
    assert_eq!(fault["code"], "service_failed");
    assert!(fault["message"].as_str().unwrap().contains("can't read"));
    assert_eq!(page.once(&json!({"do":"progress"})).unwrap()["answered"], 0);
}

#[test]
fn star_permission_ends_at_another_heading() {
    for (head, first, lower, expected) in [
        ("cDNA", "c.430C>T", "Allele 1,Allele 2", "CYP2C9 c.430C>T"),
        ("Star", "*3", "Mother,Father", "CYP2C9*3"),
        ("Star", "*3", "CYP2D6,CYP2D6", "CYP2C9*3"),
        ("Star", "*3", "Mother,rs123", "CYP2C9*3"),
        ("Star", "*3", "rs123,Father", "CYP2C9*3"),
    ] {
        for gap in ["", "\n"] {
            let table = format!("Gene,{head}\nCYP2C9,{first}\n{gap}Gene,{lower}\nCYP2D6,*4,*1\n");
            for choice in [head, "2", "B"] {
                let (out, calls) =
                    super::ask(agreeable, &["-", "--dna-column", choice], table.as_bytes());
                let mut names = vec![expected];
                if lower.starts_with("rs123") {
                    names.push("rs123");
                }
                assert_eq!(super::sent(&calls), names, "{choice} {table}");
                assert!(
                    text(&out.stdout).contains("stayed on your computer"),
                    "{out:?}"
                );
            }
        }
    }
}

#[test]
fn star_permission_on_the_page_applies_only_to_the_chosen_table() {
    for dna in [json!("Star"), json!(2), json!("B")] {
        let file = b"Gene,Star\nCYP2C9,*3\nGene,Mother,Father\nCYP2D6,*4,*1\n";
        let mut page = Page::open(&agreeable, file, &json!({})).unwrap();
        page.plan(&json!({"tables":[{"columns":{"dna":dna}}]}))
            .unwrap();
        page.look_up().unwrap();
        assert_eq!(super::sent(&page.sent), ["CYP2C9*3"]);
        let fixed = page
            .wait(&json!({"do":"correct","row":4,"text":"CYP2D6*2"}))
            .unwrap();
        assert_eq!(fixed["names"], json!([]));
    }
}

#[test]
fn star_permission_notes_skip_footnotes() {
    let file = b"Gene,cDNA,Note,P value\nCYP2C9,c.430C>T,*1,*5\n";
    let (out, calls) = super::ask(agreeable, &["-"], file);
    assert_eq!(super::sent(&calls), ["CYP2C9 c.430C>T"]);
    assert!(!text(&out.stdout).contains("star name"), "{out:?}");
}

#[test]
fn star_permission_names_the_column_that_stayed() {
    let file = b"Gene,Allele 1,Allele 2\nCYP2C9,*3,*1\n";
    let (out, calls) = super::ask(agreeable, &["-", "--dna-column", "2"], file);
    assert_eq!(super::sent(&calls), ["CYP2C9*3"]);
    assert!(
        text(&out.stdout).contains("star name in column 'Allele 2' (3) stayed"),
        "{out:?}"
    );
}

#[test]
fn star_permission_does_not_change_advice_for_bare_stops() {
    let mixed = b"Variant\nNM_004333.6:c.1799T>A\n*2844K\n";
    let (out, _) = super::ask(agreeable, &["-"], mixed);
    assert!(text(&out.stdout).contains("p.*2844K"), "{out:?}");
    let changes = b"Gene,Variant\nKRAS,*867H\nKRAS,p.Ala120Gly\nKRAS,rs334\n";
    let (out, calls) = super::ask(agreeable, &["-"], changes);
    assert_eq!(super::sent(&calls), ["KRAS p.Ala120Gly", "rs334"]);
    assert!(text(&out.stdout).contains("p.*867H"), "{out:?}");
    let file = b"Variant\nR196*\nQ1756fs*74\n*2844K\n";
    let (out, calls) = super::ask(agreeable, &["-"], file);
    assert!(calls.is_empty());
    assert!(text(&out.stderr).contains("--protein-column"), "{out:?}");
    let mut page = Page::open(&agreeable, file, &json!({})).unwrap();
    let plan = page.plan(&json!({})).unwrap();
    assert!(
        plan["fault"]["message"]
            .as_str()
            .unwrap()
            .contains("protein change"),
        "{plan}"
    );
}

#[test]
fn star_permission_survives_data_and_blanks() {
    for (gene, cell) in [
        ("CYP2C9", ""),
        ("CYP2C9", "normal"),
        ("C9orf72", "wt"),
        ("CYP2C10", ""),
        ("CYP2C9", "not tested"),
        ("CYP2C9", "N/A"),
        ("CYP2C9", "Mother"),
    ] {
        let file = format!(
            "Gene,Allele,Function\n{gene},{cell},\nCYP2C9,*2,low\nTotal,,2\nCYP2C9,*3,none\n"
        );
        let (out, calls) = super::ask(agreeable, &["-", "--dna-column", "Allele"], file.as_bytes());
        assert_eq!(super::sent(&calls), ["CYP2C9*2", "CYP2C9*3"], "{file}");
        assert!(!text(&out.stdout).contains("stayed on your computer"));
    }
}

#[test]
fn star_permission_explains_where_it_ended() {
    let args = ["-", "--dna-column", "Allele", "--on", "CYP2C9"];
    let file = b"Allele,Function\n*2,low\n,2\n*3,none\nwt,normal\n*4,low\n";
    let (out, calls) = super::ask(agreeable, &args, file);
    let note = text(&out.stdout).lines().last().unwrap();
    assert!(note.contains("row 5") && note.contains("'wt'"), "{note}");
    assert!(note.contains("separate file") && !note.contains("didn't choose"));
    assert_eq!(super::sent(&calls), ["CYP2C9*2", "CYP2C9*3"]);
    let (_, calls) = super::ask(agreeable, &args, b"Allele,Function\n*4,low\n");
    assert_eq!(super::sent(&calls), ["CYP2C9*4"]);
}

#[test]
fn star_permission_needs_a_gene_for_bare_names() {
    let file = b"Allele,Function\nCYP2C9,\n*2,low\n*3,none\n";
    let (out, calls) = super::ask(agreeable, &["-", "--dna-column", "Allele"], file);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(calls.is_empty());
    assert!(text(&out.stderr).contains("--on"), "{out:?}");
}

#[test]
fn star_permission_ends_even_at_a_blank_below_a_gene_heading() {
    for head in ["Target", "Gene", "Symbol", "ID"] {
        let table = format!("Gene,Star\nCYP2C9,*3\n{head},,Other allele\nCYP2D6,*4,*1\n");
        let (out, calls) = super::ask(agreeable, &["-", "--dna-column", "B"], table.as_bytes());
        assert_eq!(super::sent(&calls), ["CYP2C9*3"]);
        let note = text(&out.stdout).lines().last().unwrap();
        assert!(note.contains("row 3") && note.contains("blank"), "{note}");
    }
}

#[test]
fn star_permission_keeps_the_column_number_above_a_count() {
    let file = b"Gene,Star,Function\nCYP2C9,unknown,2\nCYP2C19,*2,normal\n";
    let (_, calls) = super::ask(agreeable, &["-", "--dna-column", "2"], file);
    assert_eq!(super::sent(&calls), ["CYP2C19*2"]);
}

#[test]
fn star_permission_needs_the_exact_current_symbol_beside_other_text() {
    let mut sent = Vec::new();
    for word in [
        "ID", "Set", "Type", "Tag", "Chip", "Kit", "Sex", "Arm", "Cell", "target", "CYP2C10",
        "cyp2c9", "C9ORF72", "C9orf16",
    ] {
        for cell in ["Allele 1", "Mother", "wt"] {
            let file = format!("Gene,Star\nCYP2C9,*3\n{word},{cell},Father\nCYP2D6,*4,*1\n");
            let (out, calls) =
                super::ask(agreeable, &["-", "--dna-column", "Star"], file.as_bytes());
            let names = super::sent(&calls);
            if names != ["CYP2C9*3"] {
                sent.push(format!("{word},{cell} sent {names:?}"));
            } else {
                let note = text(&out.stdout).lines().last().unwrap();
                assert!(note.contains("row 3") && note.contains(cell), "{note}");
            }
        }
    }
    assert!(sent.is_empty(), "{sent:?}");
}
