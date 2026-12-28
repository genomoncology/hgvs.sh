//! The reader for web pages must say what the command says. Every question that these tests ask the
//! command goes to it too, with the command as the judge.

use super::{HEADER, generated::Dice, lookups, pipe};
use hgvs_loopback::Call;
use hgvs_vcf_web::Calls;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::Output;

pub(super) type Service<'s> =
    &'s (dyn Fn(&Call) -> (u16, String, Vec<(String, String)>) + Send + Sync);

/// A page and a table ask for all of an allele's names and records. The stand-in services leave
/// out what no filter needs.
pub(super) fn complete(service: Service<'_>, call: &Call) -> (u16, String, Vec<(String, String)>) {
    let (status, body, headers) = service(call);
    // The command also asks what the service allows.
    let Ok(asked) = serde_json::from_str::<Value>(&call.body) else {
        return (status, body, headers);
    };
    let wants = |field: &str| asked["fields"].as_array().unwrap().contains(&json!(field));
    let Ok(mut reply) = serde_json::from_str::<Value>(&body) else {
        return (status, body, headers);
    };
    if status != 200 || !wants("names") {
        return (status, body, headers);
    }
    reply["releases"]["names"] = json!("test");
    for row in reply["results"].as_array_mut().unwrap() {
        if row["status"] == "error" {
            continue;
        }
        if row["names"].is_null() {
            row["names"] = json!([]);
            row["names_available"] = json!(0);
        }
        for name in row["names"].as_array_mut().unwrap() {
            name["catalog"] = json!("refseq");
            name["strand"] = json!("+");
            if name["error"].is_null() {
                name["location"] = json!({"region": "exon", "number": 2, "total": 9});
            }
        }
    }
    (status, reply.to_string(), headers)
}

/// What a page asks for about each allele: the names and the ClinVar records, and by name every
/// value in them that a filter can read, so that a service that lacks one refuses.
pub(super) const ASKED: [&str; 10] = [
    "names",
    "names.gene",
    "names.consequence",
    "names.transcript",
    "names.protein.hgvs_p",
    "clinvar",
    "clinvar.records.classifications.text",
    "clinvar.records.classifications",
    "clinvar.records.classifications.review_status",
    "clinvar.records.variant_id",
];

/// A page with one open file, as the script for browsers drives it.
pub(super) struct Page<'a> {
    calls: Calls,
    file: &'a [u8],
    pub(super) service: Service<'a>,
    /// The columns of the last question.
    columns: Value,
    /// How many alleles to send at once.
    batch: usize,
    files: u32,
}

impl<'a> Page<'a> {
    /// Open a file and look everything up. `ask` holds the question.
    pub(super) fn open(service: Service<'a>, vcf: &'a str, ask: &Value) -> Result<Self, Value> {
        let mut page = Self::start(service, vcf, ask, None)?;
        page.work()?;
        Ok(page)
    }

    pub(super) fn start(
        service: Service<'a>,
        vcf: &'a str,
        ask: &Value,
        build: Option<&str>,
    ) -> Result<Self, Value> {
        let mut page = Self {
            calls: Calls::default(),
            file: vcf.as_bytes(),
            service,
            columns: Value::Null,
            batch: 40,
            files: 0,
        };
        let open = json!({"do": "open", "size": vcf.len(), "assembly": build, "ask": ask});
        page.ask(&open)?;
        Ok(page)
    }

    /// Keep almost no replies from now on, and look up a few alleles at a time, so that most
    /// replies are gone when something needs them again. It counts for the next file that opens.
    pub(super) fn forget_replies(&mut self) {
        self.calls = Calls::with_room(1);
        self.batch = 3;
    }

    /// Read what the reader asks for, until nothing is left to do.
    pub(super) fn read(&mut self) -> Result<(), Value> {
        while self.read_a_part()? {}
        Ok(())
    }

    /// Read the next part that the reader asks for. False if nothing is left to do.
    pub(super) fn read_a_part(&mut self) -> Result<bool, Value> {
        loop {
            let step = self.ask(&json!({"do": "step"}))?;
            if step == "idle" {
                return Ok(false);
            }
            if step == "busy" {
                continue;
            }
            let place = |name: &str| usize::try_from(step["read"][name].as_u64().unwrap()).unwrap();
            let bytes = &self.file[place("from")..place("to")];
            return read(&self.calls.feed(bytes)).map(|_| true);
        }
    }

    /// Ask until there is an answer.
    pub(super) fn wait(&mut self, call: &Value) -> Result<Value, Value> {
        loop {
            let answer = self.ask(call)?;
            if !answer.is_null() {
                return Ok(answer);
            }
            self.read()?;
        }
    }

    /// Count these filters beside the results, with every lookup that they need.
    pub(super) fn counts(&mut self, filters: &[&str], within: &str) -> Result<Value, Value> {
        let call = json!({"do": "counts", "filters": filters, "within": within});
        self.wait(&call)?;
        self.work()?;
        self.wait(&call)
    }

    pub(super) fn progress(&mut self) -> Value {
        self.ask(&json!({"do": "progress"})).unwrap()
    }

    /// Send one batch. False if there is none.
    pub(super) fn look_up(&mut self, most: usize) -> bool {
        let batch = self
            .ask(&json!({"do": "next_lookup", "most": most}))
            .unwrap();
        if batch.is_null() {
            return false;
        }
        let reply = self.answer(&batch);
        self.ask(&reply).unwrap();
        true
    }

    /// The service's reply to a batch, to hand over now or later.
    pub(super) fn answer(&self, batch: &Value) -> Value {
        let call = Call {
            head: String::new(),
            method: "POST".into(),
            path: "/annotate".into(),
            authorized: false,
            body: batch["body"].as_str().unwrap().to_owned(),
            peer_port: None,
        };
        let (status, body, _) = complete(self.service, &call);
        json!({"do": "reply", "id": batch["id"], "status": status, "body": body})
    }

    pub(super) fn ask(&mut self, call: &Value) -> Result<Value, Value> {
        if let Some(ask) = call.get("ask") {
            self.columns = ask["columns"].clone();
        }
        read(&self.calls.call(call.to_string().as_bytes()))
    }

    /// The cells of each line that the page shows of its first results.
    pub(super) fn cells(&mut self) -> Vec<Value> {
        let look = json!({"do": "page", "from": 0, "count": 25});
        // The first look asks for the replies that the page needs for its cells.
        self.wait(&look).unwrap();
        self.work().unwrap();
        let rows = self.wait(&look).unwrap();
        let entries = rows["entries"].as_array().unwrap().iter();
        let lines = entries.flat_map(|entry| entry["lines"].as_array().unwrap().clone());
        lines.collect()
    }

    /// Work until nothing is left to do or to look up.
    pub(super) fn work(&mut self) -> Result<(), Value> {
        self.read()?;
        // The service of these tests fails for good, and nobody wants to wait for that.
        for _ in 0..8 {
            while self.look_up(self.batch) {
                self.read()?;
            }
            if self.progress()["held"]["again"].is_null() {
                break;
            }
            self.ask(&json!({"do": "try_again"}))?;
        }
        // The last call may have decided the last rows, and they are still to be sorted.
        self.read()
    }

    /// Save the results with the columns that the page shows.
    pub(super) fn save(&mut self, format: &str) -> Result<String, Value> {
        let columns = self.columns.clone();
        let is_table = format == "tsv";
        self.save_as(format, if is_table { &columns } else { &Value::Null })
    }

    pub(super) fn save_as(&mut self, format: &str, columns: &Value) -> Result<String, Value> {
        self.ask(&json!({"do": "save", "format": format, "columns": columns}))?;
        self.finish_saving()
    }

    /// The command's whole table or VCF, and with it the rows that the filter hides and that have
    /// a note.
    pub(super) fn save_with_hidden_notes(&mut self, format: &str) -> Result<String, Value> {
        self.ask(&json!({"do": "save", "format": format, "withHiddenNotes": true}))?;
        self.finish_saving()
    }

    pub(super) fn finish_saving(&mut self) -> Result<String, Value> {
        let mut text = String::new();
        loop {
            let part = self.ask(&json!({"do": "next_saved"}))?;
            if part.is_null() {
                self.work()?;
                continue;
            }
            text += part["text"].as_str().unwrap();
            if part["done"] == true {
                // This caller keeps each finished file in a separate string.
                self.files += 1;
                self.ask(&json!({"do": "confirm_saved", "save": 0, "target": self.files}))?;
                return Ok(text);
            }
        }
    }
}

fn read(answer: &str) -> Result<Value, Value> {
    let mut answer: Value = serde_json::from_str(answer).unwrap();
    match answer.get_mut("fault") {
        Some(fault) => Err(fault.take()),
        None => Ok(answer["ok"].take()),
    }
}

/// The question as a page asks it. None if a page can't.
fn question(args: &[&str]) -> Option<(Option<String>, Value)> {
    let (mut build, mut ask) = (None, json!({}));
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let name = match *arg {
            "--keep-unknown" => {
                ask["keepUnknown"] = json!(true);
                continue;
            }
            "--left-out-by-share" => {
                ask["leftOutByShare"] = json!(true);
                continue;
            }
            "--filter" | "--sort" | "--sample" | "--transcripts" | "--columns" => &arg[2..],
            "--ped" => {
                ask["ped"] = json!(std::fs::read_to_string(args.next()?).ok()?);
                continue;
            }
            "--child" | "--father" | "--mother" | "--sex" | "--tumor" | "--normal" => {
                ask["roles"][&arg[2..]] = json!(args.next()?);
                continue;
            }
            // They change what is asked for at once, or what the JSON shows.
            "--fields" | "--batch-size" | "--parallel" => {
                args.next();
                continue;
            }
            "--assembly" => {
                build = args.next().map(|&build| build.to_owned());
                continue;
            }
            _ => return None,
        };
        let value = args.next()?;
        ask[name] = match name {
            "columns" => json!(value.split(',').collect::<Vec<_>>()),
            "transcripts" if !matches!(*value, "all" | "canonical") => {
                json!(value.split(',').collect::<Vec<_>>())
            }
            _ => json!(value),
        };
    }
    Some((build, ask))
}

/// Why a page can't ask this. None if a page has no such question.
pub(super) fn fault(service: Service<'_>, vcf: &str, args: &[&str]) -> Option<Value> {
    let (build, ask) = question(args)?;
    let page = Page::start(service, vcf, &ask, build.as_deref());
    page.and_then(|mut page| page.read()).err()
}

/// Compare what a page and the command say about this question: once with room for every reply, and
/// once with almost none. `args` follow `hgvs vcf -`. False if there is nothing to compare: a page
/// can't ask this, or the command stopped.
pub(super) fn agrees(service: Service<'_>, vcf: &str, args: &[&str]) -> bool {
    let known = RefCell::default();
    let ask = |keeps_replies| compare(service, service, vcf, args, keeps_replies, &known);
    [true, false].map(ask) == [true, true]
}

/// The same for a service that has trouble when the page asks it, and none for the command.
pub(super) fn agrees_after_trouble(
    service: Service<'_>,
    troubled: Service<'_>,
    vcf: &str,
    args: &[&str],
) -> bool {
    compare(service, troubled, vcf, args, true, &RefCell::default())
}

/// What the command said, by its arguments.
type Known = RefCell<BTreeMap<Vec<String>, Output>>;

/// A page passes on that the service has ClinVar's list of names. The command finds out by itself.
fn pass_on(service: Service<'_>, build: Option<&str>, ask: &mut Value) {
    if has_names(service) {
        let build = build.unwrap_or("GRCh38");
        ask["capabilities"] =
            json!({"assembly": build, "gnomad": true, "hemizygotes": true, "combinations": true});
    }
}

/// Whether the service says that it has ClinVar's list of names.
fn has_names(service: Service<'_>) -> bool {
    let (_, info, _) = service(&Call {
        head: String::new(),
        method: "GET".into(),
        path: "/info".into(),
        authorized: false,
        body: String::new(),
        peer_port: None,
    });
    let info: Value = serde_json::from_str(&info).unwrap_or_default();
    info["clinvar_combinations"] == true
}

/// A question that the command refuses for its words is refused with the same words.
fn refuses_too(said: &str, opened: Result<(), Value>) {
    let refused = ["invalid_filter", "invalid_sort", "invalid_columns"];
    if refused.iter().any(|code| said.starts_with(code)) {
        let fault = opened.unwrap_err();
        let [code, message] = ["code", "message"].map(|part| fault[part].as_str().unwrap());
        let start = format!("{code}: {message}");
        assert!(said.starts_with(&start), "{said} and {start}");
    }
}

/// The question whose lookups the command counts as a page does. It counts those for its output
/// too. A page looks up what it shows, so only the filter's and the sort's count.
fn counted<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let looks_up = [
        "gene",
        "consequence",
        "transcript",
        "protein",
        "clinvar",
        "gnomad",
        "rare",
    ];
    let is_read = |name: &str| {
        let mut values = args.iter().skip_while(|arg| **arg != name).skip(1);
        let line = values.next().unwrap_or(&"").to_ascii_lowercase();
        looks_up.iter().any(|field| line.contains(field))
    };
    let mut counted = args.to_vec();
    if !is_read("--filter") && !is_read("--sort") {
        let at = args.iter().position(|arg| *arg == "--columns");
        counted.drain(at.map_or(0..0, |at| at..at + 2));
        counted.push("--no-lookup");
    }
    counted
}

/// The command says the same in its notes and in its summary.
fn has_same_counts(
    progress: &Value,
    args: &[&str],
    ask_command: &impl Fn(&[&str], &[&str]) -> Output,
    what: &str,
) {
    let has_columns = args.contains(&"--columns");
    if !has_columns {
        let said = ask_command(&["vcf", "-"], args).stderr;
        let notes = progress["notes"].as_array().unwrap().iter();
        let notes: Vec<_> = notes.map(|note| note.as_str().unwrap()).collect();
        let said = String::from_utf8(said).unwrap();
        assert_eq!(notes.join("\n"), said.trim_end(), "{what}");
    }
    // Chosen columns are only for a table, and with one the command writes its counts as JSON.
    let form = if has_columns { "--tsv" } else { "--json" };
    let said = ask_command(&[form, "vcf", "-"], args).stderr;
    let mut lines = said.split(|byte| *byte == b'\n');
    let counts = lines.find(|line| line.starts_with(b"{")).unwrap();
    let summary: Value = serde_json::from_slice(counts).unwrap();
    assert_eq!(progress["summary"], summary, "{what}");
}

fn compare(
    service: Service<'_>,
    of_page: Service<'_>,
    vcf: &str,
    args: &[&str],
    keeps_replies: bool,
    known: &Known,
) -> bool {
    let Some((build, mut ask)) = question(args) else {
        return false;
    };
    pass_on(service, build.as_deref(), &mut ask);
    let mut kept: Vec<&str> = args.to_vec();
    if let Some(at) = kept.iter().position(|arg| *arg == "--fields") {
        kept.drain(at..at + 2);
    }
    let full = |call: &Call| complete(service, call);
    let ask_command = |form: &[&str], args: &[&str]| {
        let args = [form, args].concat();
        let name = args.iter().map(|&arg| arg.to_owned()).collect();
        let mut known = known.borrow_mut();
        let said = known
            .entry(name)
            .or_insert_with(|| pipe(full, vcf, &args).0);
        said.clone()
    };
    let form: &[_] = if kept.contains(&"--columns") {
        &["--tsv", "vcf", "-"]
    } else {
        &["vcf", "-"]
    };
    let judge = ask_command(form, &kept);
    let mut page = Page::start(of_page, vcf, &json!({}), None).unwrap();
    if !keeps_replies {
        page.forget_replies();
    }
    let open = json!({"do": "open", "size": vcf.len(), "assembly": build, "ask": ask});
    let opened = page.ask(&open).and_then(|_| page.work());
    let said = String::from_utf8(judge.stderr).unwrap();
    if judge.status.code() == Some(2) {
        refuses_too(&said, opened);
        return false;
    }
    if !matches!(judge.status.code(), Some(0 | 1)) {
        return false;
    }
    opened.unwrap_or_else(|fault| panic!("{args:?} {keeps_replies}: {fault}"));
    let progress = page.ask(&json!({"do": "progress"})).unwrap();
    assert_eq!(
        progress["done"], true,
        "{args:?} {keeps_replies}: {progress}"
    );
    let counted = counted(&kept);
    let what = format!("{args:?} {keeps_replies}");
    has_same_counts(&progress, &counted, &ask_command, &what);
    let same = |saved: Result<String, Value>, judge: &[u8]| {
        let saved = saved.unwrap_or_else(|fault| panic!("{args:?} {keeps_replies}: {fault}"));
        let judge = String::from_utf8_lossy(judge);
        for (number, (line, wanted)) in saved.lines().zip(judge.lines()).enumerate() {
            assert_eq!(
                line,
                wanted,
                "{args:?} {keeps_replies}: line {}",
                number + 1
            );
        }
        assert_eq!(saved, judge, "{args:?} {keeps_replies}");
    };
    let judge = ask_command(&["--tsv", "vcf", "-"], &kept);
    same(page.save("tsv"), &judge.stdout);
    // Without chosen columns a saved file is the command's, whatever the page shows.
    let mut whole = kept.clone();
    if let Some(at) = whole.iter().position(|arg| *arg == "--columns") {
        whole.drain(at..at + 2);
    }
    for shown in [json!(["position"]), json!(["gene", "position"])] {
        ask["columns"] = shown;
        page.ask(&json!({"do": "ask", "ask": ask})).unwrap();
        page.work().unwrap();
        let judge = ask_command(&["--tsv", "vcf", "-"], &whole);
        same(page.save_as("tsv", &Value::Null), &judge.stdout);
    }
    // The rows of the JSON say which alleles match, and the page counts and lists those.
    let judge = ask_command(&["--json", "vcf", "-"], &whole);
    let matched: usize = super::rows(&judge)
        .iter()
        .map(|row| row.get("matched").unwrap_or(&row["alts"]))
        .map(|alleles| alleles.as_array().unwrap().len())
        .sum();
    assert_eq!(progress["results"], matched, "{what}");
    let summary = &progress["summary"];
    if args.contains(&"--filter") {
        assert_eq!(summary["alleles_matched"], matched, "{what}");
        assert_eq!(summary["alleles_unknown"], progress["unknown"], "{what}");
    }
    let is_kept = args.contains(&"--keep-unknown");
    let unknown = progress["unknown"].as_u64().filter(|_| is_kept);
    let listed = matched as u64 + unknown.unwrap_or_default();
    assert_eq!(progress["listed"], listed, "{what}");
    // A VCF keeps the file's order.
    if !whole.contains(&"--sort") {
        let judge = ask_command(&["vcf", "-", "--out-format", "vcf"], &whole);
        same(page.save("vcf"), &judge.stdout);
    }
    if ask["filter"].is_string() && ask["leftOutByShare"] != true {
        counts_the_same(&mut page, ask, summary, &what);
    }
    true
}

/// A page that shows everything counts the filter as the command does, whose `summary` this is.
fn counts_the_same(page: &mut Page<'_>, mut ask: Value, summary: &Value, what: &str) {
    let parts = ask.as_object_mut().unwrap();
    let filter = parts.remove("filter").unwrap();
    let is_kept = parts.remove("keepUnknown").is_some();
    // They may name what only a filter has.
    parts.remove("columns");
    page.ask(&json!({"do": "ask", "ask": ask})).unwrap();
    page.work().unwrap();
    let counts = page.counts(&[filter.as_str().unwrap()], "").unwrap();
    // The command's rows are those that it shows, and it can show the unknown ones too.
    let number = |name: &str| summary[name].as_u64().unwrap();
    let unknown = if is_kept { number("rows_unknown") } else { 0 };
    let mut wanted = json!({
        "rows": number("rows_kept") - unknown,
        "rowsUnknown": summary["rows_unknown"],
        "results": summary["alleles_matched"],
        "unknown": summary["alleles_unknown"],
    });
    let mut found = counts[0].clone();
    if is_kept {
        // To show the unknown ones the command looks more of them up, and can rule some out.
        for name in ["rowsUnknown", "unknown"] {
            wanted[name] = found[name].clone();
        }
    }
    for (name, whole) in [
        ("rowsNotWellRead", "rows_not_well_read"),
        ("rowsWithoutAReading", "rows_without_a_reading"),
    ] {
        let of_command = &summary["family"][whole];
        assert_eq!(
            found[name].is_null(),
            of_command.is_null(),
            "{what}: {name}"
        );
        if is_kept {
            found.as_object_mut().unwrap().remove(name);
        } else if !of_command.is_null() {
            wanted[name] = of_command.clone();
        }
    }
    assert_eq!(found, wanted, "{what}");
}

/// 300 rows. Two of three have alleles that the made-up service knows.
pub(super) fn made_up_file(dice: &mut Dice) -> String {
    let mut vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n");
    let known = [
        "chr7\t140753336\tA\tT",
        "chr17\t7673776\tG\tA,C",
        "chr1\t942934\tG\tT",
        "chr2\t1\tG\tT",
        "chr2\t2\tG\tT",
        "chr2\t4\tG\tT",
        "chr2\t5\tG\tT",
        "chr3\t4\tG\tN",
    ];
    for (number, known) in (1..=300).zip(known.iter().cycle()) {
        let row = dice.row(number);
        let mut cells: Vec<_> = row.split('\t').collect();
        if number % 3 > 0 {
            let known: Vec<_> = known.split('\t').collect();
            (cells[0], cells[1], cells[3], cells[4]) = (known[0], known[1], known[2], known[3]);
        }
        vcf += &format!("{}\n", cells.join("\t"));
    }
    vcf
}

#[test]
fn made_up_files_and_questions_have_the_commands_answers() {
    let mut dice = Dice(0x51ed_2701_89ab_cdef);
    let vcf = made_up_file(&mut dice);
    let lookups = [
        "clinvar = \"Pathogenic\"",
        "clinvar in (\"Benign\", missing)",
        "gene = TP53",
        "consequence != missense",
        "clinvar_stars >= 2",
        "transcript = NM_000546",
        "clinvar_tumor = missing",
    ];
    let sorts = [
        "depth desc",
        "gene,position desc",
        "clinvar_stars desc,quality",
        "position",
    ];
    for round in 0..60 {
        let mut line = dice.line(2);
        if round % 4 > 0 {
            let word = dice.pick(&["and", "or", "and not"]);
            line = format!("{line} {word} {}", dice.pick(&lookups));
        }
        let mut args = vec!["--filter", line.as_str()];
        if round % 3 == 0 {
            args.push("--keep-unknown");
        }
        if round % 5 == 0 {
            args.extend(["--sort", dice.pick(&sorts)]);
        }
        if round % 7 == 0 {
            args.extend(["--transcripts", "all"]);
        }
        agrees(&lookups::service, &vcf, &args);
    }
    agrees(&lookups::service, &vcf, &[]);
}
