//! What a variant is at a glance. The replies and the lines of the page are a real service's.

use super::command;
use hgvs_loopback::{Call, serve};
use serde_json::{Value, json};
use std::sync::LazyLock;

pub(super) static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/summary/replies.json")).unwrap()
});
const BRAF: &str = "NM_004333.6:c.1799T>A";
const PARTS: [&str; 3] = ["summary", "nothing_found", "not_held"];

/// Each heading of the page that a line stands for.
const HEADINGS: [(&str, &str); 6] = [
    ("## How common", "frequency"),
    ("## Inherited disease", "inherited"),
    ("## Tumor", "tumor"),
    ("## Drugs", "drugs"),
    ("## The gene", "gene"),
    ("## Names, transcripts, genome", "names"),
];

fn answers() -> impl Iterator<Item = (&'static String, &'static Value)> {
    RECORDED["answers"].as_object().unwrap().iter()
}

struct Said {
    code: Option<i32>,
    out: String,
    err: String,
    calls: Vec<Call>,
}

impl Said {
    fn sent(&self) -> Value {
        assert_eq!(self.calls.len(), 1, "{}", self.err);
        serde_json::from_str(&self.calls[0].body).unwrap_or_default()
    }

    /// The cells of each line.
    fn lines(&self) -> Vec<Vec<&str>> {
        assert_eq!(self.code, Some(0), "{}", self.err);
        self.out.lines().map(|l| l.split('\t').collect()).collect()
    }
}

fn run(args: &[&str], reply: &Value) -> Said {
    let mut cmd = command();
    cmd.args(args);
    let body = reply.to_string();
    let (out, calls) = serve(
        |_: &Call| (200, body.clone(), Vec::new()),
        |url| cmd.env("HGVS_URL", url).output(),
    )
    .unwrap();
    Said {
        code: out.status.code(),
        out: String::from_utf8(out.stdout).unwrap(),
        err: String::from_utf8(out.stderr).unwrap(),
        calls,
    }
}

/// The text without the marks of Markdown and without full stops, which only join the page's sentences.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, link)) = rest.split_once("](") {
        out.push_str(&before.replace('[', ""));
        rest = link.split_once(')').unwrap().1;
    }
    out.push_str(rest);
    out.replace(['*', '`', '\\', '.'], "").trim().to_owned()
}

/// The lines of the page as (what it's about, the finding, the warnings, the rest with its source).
fn page_lines(page: &[&str]) -> Vec<[String; 4]> {
    let is_bold = |line: &&&str| line.starts_with("**") && line.ends_with("**");
    let top = page.iter().take_while(|line| !line.starts_with("## "));
    let common = top.clone().find(is_bold).map(|line| plain(line));
    let mut found = Vec::new();
    if common.is_none() {
        // The other build has the counts.
        let there = top.clone().find(|line| line.contains("counts on")).unwrap();
        found.push([
            "frequency".into(),
            plain(there),
            String::new(),
            String::new(),
        ]);
    }
    for (at, heading) in page.iter().enumerate() {
        let Some((_, about)) = HEADINGS.iter().find(|(text, _)| text == heading) else {
            let known = ["## Nothing found", "## Not on this site yet"];
            assert!(
                !heading.starts_with("## ") || known.contains(heading),
                "{heading}"
            );
            continue;
        };
        let mut part = page[at + 1..]
            .iter()
            .take_while(|line| !line.starts_with("## "))
            .peekable();
        let mut finding = plain(part.next().unwrap());
        let mut warnings = Vec::new();
        while let Some(line) = part.next_if(|line| line.starts_with("**Warning:**")) {
            warnings.push(plain(&line["**Warning:**".len()..]));
        }
        let is_text = |line: &&&str| {
            !line.starts_with(['-', '['])
                && !line.contains("counts are for")
                && !line.contains("counts people")
        };
        let mut rest = part
            .next_if(is_text)
            .map(|line| plain(line))
            .unwrap_or_default();
        if *about == "frequency" {
            rest = format!("{finding} {rest}");
            finding = common.clone().unwrap();
        }
        found.push([(*about).into(), finding, warnings.join(" "), rest]);
    }
    found
}

/// The bullets of a part of the page.
fn bullets<'a>(page: &[&'a str], heading: &str) -> Vec<&'a str> {
    let part = page.iter().skip_while(|line| **line != heading);
    part.skip(1)
        .map_while(|line| line.strip_prefix("- "))
        .collect()
}

#[test]
fn the_first_lines_say_what_the_page_says() {
    for (name, recorded) in answers() {
        let said = run(&["annotate", name], &recorded["reply"]);
        assert_eq!(
            said.sent(),
            json!({"variant": name, "transcripts": "canonical"})
                .as_object()
                .unwrap()
                .iter()
                .chain(
                    name.contains(".13:")
                        .then_some((&"assembly".to_owned(), &json!("GRCh37")))
                )
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<Value>(),
            "{name}"
        );
        let page: Vec<_> = recorded["page"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap())
            .collect();
        let lines = said.lines();
        let expected = page_lines(&page);
        assert!(!expected.is_empty());
        for (line, expected) in lines.iter().zip(&expected) {
            let cell = |at: usize| line.get(at).copied().unwrap_or_default();
            assert_eq!(cell(0), name);
            let rest = plain(&format!("{} {}", cell(4), cell(5)));
            let warnings = plain(cell(3)).replace(" | ", " ");
            let read = [cell(1).to_owned(), plain(cell(2)), warnings, rest];
            assert_eq!(read, *expected, "{name}");
        }
        // Behind them, one line each: what was looked for, and what the service doesn't have.
        let mut rest = lines[expected.len()..].iter();
        let nothing = bullets(&page, "## Nothing found");
        if !nothing.is_empty() {
            let line = rest.next().unwrap();
            assert_eq!(line[..2], [name, "nothing_found"]);
            assert_eq!(
                line[2..].iter().map(|l| plain(l)).collect::<Vec<_>>(),
                nothing.iter().map(|l| plain(l)).collect::<Vec<_>>()
            );
        }
        let line = rest.next().unwrap();
        assert_eq!(line[..2], [name, "not_held"]);
        let missing = bullets(&page, "## Not on this site yet").join(" ");
        let (missing, _) = missing.split_once(". We haven't").unwrap();
        let mut left = missing.to_lowercase();
        for thing in line[2..]
            .iter()
            .filter(|thing| !thing.starts_with("Transcripts on mito"))
        {
            assert!(left.contains(&thing.to_lowercase()), "{name}: {thing}");
            left = left.replace(&thing.to_lowercase(), "");
        }
        assert_eq!(
            left.replace(" and ", "").replace([',', ' '], ""),
            "",
            "{name}"
        );
        // Then come today's lines, as if nobody had asked for a summary.
        let after: Vec<_> = rest.map(|line| line.join("\t")).collect();
        assert_eq!(
            after.join("\n") + "\n",
            older_text(name, &recorded["reply"])
        );
    }
}

fn without_summary(reply: &Value) -> Value {
    let mut older = reply.clone();
    for part in PARTS {
        older.as_object_mut().unwrap().remove(part).unwrap();
    }
    older
}

/// What the command writes about the same answer with the fields that it always asked for.
fn older_text(name: &str, reply: &Value) -> String {
    run(
        &["annotate", name, "--fields", "names,clinvar"],
        &without_summary(reply),
    )
    .out
}

#[test]
fn a_service_without_a_summary_gives_what_it_gave() {
    for (name, recorded) in answers() {
        let older = without_summary(&recorded["reply"]);
        let said = run(&["annotate", name], &older);
        assert_eq!(said.out, older_text(name, &recorded["reply"]));
        let json = run(&["--json", "annotate", name], &older);
        assert_eq!(serde_json::from_str::<Value>(&json.out).unwrap(), older);
    }
}

/// The words of a printed command, as a terminal takes them apart.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    for (at, part) in command.split('\'').enumerate() {
        if at % 2 == 1 {
            words.push(part.to_owned());
        } else {
            words.extend(part.split(' ').filter(|w| !w.is_empty()).map(str::to_owned));
        }
    }
    words
}

#[test]
fn each_line_prints_the_command_that_opens_it() {
    let mut kinds = [0; 3];
    for (name, recorded) in answers() {
        let reply = &recorded["reply"];
        let build = reply["assembly"].as_str().unwrap();
        // The second time the build stands on the command line, so the next command needs it too.
        for args in [
            &["annotate", name][..],
            &["annotate", name, "--assembly", build],
        ] {
            let said = run(args, reply);
            for (line, cells) in reply["summary"]
                .as_array()
                .unwrap()
                .iter()
                .zip(said.lines())
            {
                let open = &line["open"];
                assert_eq!(cells.len() == 7, open.is_object(), "{name}: {line}");
                let Some(command) = cells.get(6) else {
                    continue;
                };
                let asked = words(command);
                assert_eq!(asked[0], "hgvs");
                let asked: Vec<_> = asked[1..].iter().map(String::as_str).collect();
                let opened = run(&asked, &json!({}));
                let [call] = &opened.calls[..] else {
                    panic!("{command}: {}", opened.err);
                };
                let sent: Value = serde_json::from_str(&call.body).unwrap_or_default();
                if let Some(gene) = open["address"].as_str().filter(|a| a.starts_with("/gene/")) {
                    let path = gene.split('?').next().unwrap();
                    assert_eq!(call.path, format!("{path}?assembly={build}"), "{command}");
                    kinds[0] += 1;
                } else if let Some(variant) = open["address"].as_str() {
                    let there = variant.strip_prefix("/variant/").unwrap();
                    assert_eq!(sent["variant"], there);
                    assert!(there.starts_with(sent["assembly"].as_str().unwrap_or("GRCh38")));
                    assert_eq!(sent["fields"], json!(["summary", "names", "clinvar"]));
                    kinds[1] += 1;
                } else {
                    let all = open["transcripts"].as_str().unwrap_or("canonical");
                    assert_eq!(sent["variant"], *name);
                    assert_eq!(sent["assembly"].as_str().unwrap_or("GRCh38"), build);
                    assert_eq!(sent["fields"], open["fields"], "{command}");
                    assert_eq!(sent["transcripts"], all, "{command}");
                    kinds[2] += 1;
                }
            }
        }
    }
    assert!(kinds.iter().all(|&count| count > 0), "{kinds:?}");
}

#[test]
fn a_build_from_the_settings_stands_in_the_command() {
    let reply = &RECORDED["answers"][BRAF]["reply"];
    let mut cmd = command();
    cmd.args(["annotate", BRAF]).env("HGVS_ASSEMBLY", "GRCh38");
    let (out, _) = hgvs_loopback::replay(&mut cmd, 200, &reply.to_string()).unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.lines()
            .next()
            .unwrap()
            .ends_with("--fields gnomad --assembly GRCh38"),
        "{text}"
    );
}

#[test]
fn a_list_brings_a_summary_only_when_asked() {
    let list = &RECORDED["list"];
    let mut names: Vec<_> = list["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["input"].as_str().unwrap())
        .collect();
    let args = [&["annotate"], &names[..], &["--fields", "summary"]].concat();
    let said = run(&args, list);
    assert_eq!(said.sent()["fields"], json!(["summary"]));
    assert!(
        said.err.contains("'no name': unsupported_syntax"),
        "{}",
        said.err
    );
    names.pop();
    for name in names {
        let alone = run(&["annotate", name], &RECORDED["answers"][name]["reply"]);
        let summary: Vec<_> = alone
            .out
            .lines()
            .take_while(|line| !line.starts_with("ClinVar "))
            .collect();
        let mine: Vec<_> = said
            .out
            .lines()
            .filter(|line| line.split('\t').next() == Some(name))
            .collect();
        assert_eq!(mine, summary, "{name}");
        assert!(mine.len() > 1);
    }

    // Without `fields` a list sends and gives the same bytes as before the service had a summary.
    let row = |name: &str| {
        let mut row = without_summary(&RECORDED["answers"][name]["reply"]);
        let envelope = ["assembly", "releases", "canonical_set"].map(|key| {
            (
                key.to_owned(),
                row.as_object_mut().unwrap().remove(key).unwrap(),
            )
        });
        (row, envelope)
    };
    let ((one, envelope), (two, _)) = (row(BRAF), row("NM_000492.4:c.1652G>A"));
    let mut reply: Value = envelope.into_iter().collect();
    reply["results"] = json!([one, two]);
    let said = run(&["annotate", BRAF, "NM_000492.4:c.1652G>A"], &reply);
    assert_eq!(
        said.calls[0].body,
        r#"{"variants":["NM_004333.6:c.1799T>A","NM_000492.4:c.1652G>A"],"transcripts":"canonical","fields":["names","clinvar"]}"#
    );
    let one = older_text(BRAF, &RECORDED["answers"][BRAF]["reply"]);
    let two = older_text(
        "NM_000492.4:c.1652G>A",
        &RECORDED["answers"]["NM_000492.4:c.1652G>A"]["reply"],
    );
    assert_eq!(said.out, one + two.split_once('\n').unwrap().1);
}

#[test]
fn json_keeps_the_summary_and_what_is_new_in_it() {
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    reply["summary"][0]["about"] = json!("moonlight");
    reply["summary"][0]["status"] = json!("half_seen");
    reply["summary"][0]["color"] = json!("blue");
    reply["summary"][0]["open"] = json!({"fields": ["moonlight"], "color": "blue"});
    reply["summary"][1]["open"] = json!({"address": "/moon/1"});
    reply["nothing_found"] = json!([{"about": "sunlight", "finding": "none", "color": "red"}]);
    reply["not_held"][0]["about"] = json!("starlight");
    reply["not_held"][0]["color"] = json!("white");
    let json = run(&["--json", "annotate", BRAF], &reply);
    assert_eq!(serde_json::from_str::<Value>(&json.out).unwrap(), reply);
    let said = run(&["annotate", BRAF], &reply);
    let lines = said.lines();
    assert_eq!(lines[0][1], "moonlight");
    assert!(lines[0].last().unwrap().ends_with("--fields moonlight"));
    assert_eq!([lines[1].len(), lines[2].len()], [6, 7]);
    reply["summary"][0]["open"] = json!({"fields":["moonlight$(id)"]});
    assert_eq!(run(&["annotate", BRAF], &reply).lines()[0].len(), 6);
}

#[test]
fn nothing_in_a_summary_steers_the_terminal() {
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    let bad = "a\u{1b}[31m\u{202e}\tb\nc";
    for key in ["about", "finding", "more", "source"] {
        reply["summary"][0][key] = json!(bad);
    }
    reply["summary"][0]["warnings"] = json!([bad]);
    reply["summary"][3]["open"] = json!({"address": "/gene/A'%1B%5B31m%E2%80%AE;ls"});
    reply["nothing_found"] = json!([{"about": bad, "finding": bad}]);
    reply["not_held"][0]["finding"] = json!(bad);
    let clean = run(&["annotate", BRAF], &RECORDED["answers"][BRAF]["reply"]);
    let said = run(&["annotate", BRAF], &reply);
    assert!(!said.out.contains(['\u{1b}', '\u{202e}']), "{:?}", said.out);
    assert_eq!(said.lines().len(), clean.lines().len() + 1);
    assert_eq!(said.lines()[0].len(), 7);
    assert!(
        said.lines()[3][6].starts_with(r"hgvs gene 'A'\'' [31m ;ls'"),
        "{}",
        said.out
    );
}

#[test]
fn the_name_and_the_address_can_be_asked_for_alone() {
    let mut reply = without_summary(&RECORDED["answers"][BRAF]["reply"]);
    for part in ["names", "names_available", "canonical_set", "clinvar"] {
        reply.as_object_mut().unwrap().remove(part).unwrap();
    }
    reply["releases"] = json!({});
    let place = "NC_000007.14:g.140753336A>T";
    let address = "/variant/GRCh38-7-140753336-A-T";
    for (fields, lines) in [
        ("hgvs_g", vec![place]),
        ("address", vec![address]),
        ("address,hgvs_g", vec![place, address]),
    ] {
        let said = run(&["annotate", BRAF, "--fields", fields], &reply);
        assert_eq!(
            said.sent()["fields"],
            json!(fields.split(',').collect::<Vec<_>>())
        );
        assert_eq!(
            said.lines(),
            lines
                .iter()
                .map(|line| vec![BRAF, line])
                .collect::<Vec<_>>()
        );
    }
    let table = run(&["--tsv", "annotate", BRAF, "--fields", "address"], &reply);
    let rows = table.lines();
    assert_eq!(rows[0][4..6], ["hgvs_g", "address"]);
    assert_eq!(rows[1][4..6], [place, address]);
}

#[test]
fn a_table_has_no_place_for_a_summary() {
    let reply = &RECORDED["answers"][BRAF]["reply"];
    let refused = run(&["--tsv", "annotate", BRAF, "--fields", "summary"], reply);
    assert_eq!((refused.code, refused.calls.len()), (Some(2), 0));
    assert!(refused.err.contains("summary holds"), "{}", refused.err);
    let table = run(&["--tsv", "annotate", BRAF], reply);
    let older = run(&["--tsv", "annotate", BRAF], &without_summary(reply));
    assert_eq!(table.out, older.out);
}

#[test]
fn info_says_what_each_field_means() {
    let mut info: Value =
        serde_json::from_str(include_str!("../../../../conformance/info/one-build.json")).unwrap();
    let older = run(&["info"], &info);
    info["fields"] = RECORDED["meanings"].clone();
    info["fields"]["names.gene"] = json!("a\u{1b}[31mb");
    let said = run(&["info"], &info);
    assert!(said.out.starts_with(&older.out));
    let added = &said.out[older.out.len()..];
    assert!(added.starts_with("What the fields mean\n"), "{added}");
    for (path, meaning) in RECORDED["meanings"].as_object().unwrap() {
        let line = added
            .lines()
            .find(|line| line.split_whitespace().next() == Some(path))
            .unwrap();
        assert!(
            path == "names.gene" || line.ends_with(meaning.as_str().unwrap()),
            "{line}"
        );
    }
    assert!(!said.out.contains('\u{1b}'));
    let json = run(&["--json", "info"], &info);
    assert_eq!(serde_json::from_str::<Value>(&json.out).unwrap(), info);
}

fn recorded(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let sent: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let reply = if call.path.starts_with("/gene/") {
        &RECORDED["opened"]["gene"]
    } else if sent["fields"] == json!(["gnomad"]) {
        &RECORDED["opened"]["frequency"]
    } else {
        &RECORDED["answers"][BRAF]["reply"]
    };
    (200, reply.to_string(), Vec::new())
}

#[test]
fn a_program_opens_a_line_with_one_call() {
    let ((), calls) = serve(recorded, |url| {
        let client = hgvs_sh::Client::new(url).unwrap();
        let answer = client.annotate(BRAF).unwrap().result;
        let lines = answer.summary.as_ref().unwrap();
        assert_eq!(lines[0].about, "frequency");
        assert_eq!(lines[0].status.as_deref(), Some("seen"));
        assert_eq!(answer.nothing_found, Some(Vec::new()));
        assert!(answer.not_held.as_ref().is_some_and(|all| all.len() > 3));
        let Ok(hgvs_sh::Opened::Variant(counts)) = client.open_line(&answer, &lines[0]) else {
            panic!("the first line leads to the counts");
        };
        assert!(counts.gnomad.is_some() && counts.names.is_none());
        let gene = lines.iter().find(|line| line.about == "gene").unwrap();
        let Ok(hgvs_sh::Opened::Gene(gene)) = client.open_line(&answer, gene) else {
            panic!("the line about the gene leads to it");
        };
        assert_eq!(gene.gene, "BRAF");

        // A newer service can name a field that this version doesn't know. It goes out as it came.
        let mut newer = lines[0].clone();
        newer.open.as_mut().unwrap().fields = Some(vec!["moonlight".into()]);
        let _ = client.open_line(&answer, &newer);
        for open in [Some(json!({"address": "/moon/1"})), Some(json!({})), None] {
            newer.open = open.map(|open| serde_json::from_value(open).unwrap());
            let refused = client.open_line(&answer, &newer).unwrap_err();
            assert_eq!(refused.body.error.code, "invalid_input");
        }
        Ok(())
    })
    .unwrap();
    let sent: Vec<_> = calls
        .iter()
        .map(|call| (call.path.as_str(), call.body.as_str()))
        .collect();
    assert_eq!(
        sent,
        [
            (
                "/annotate",
                r#"{"variant":"NM_004333.6:c.1799T>A","transcripts":"canonical"}"#
            ),
            (
                "/annotate",
                r#"{"variant":"NM_004333.6:c.1799T>A","assembly":"GRCh38","transcripts":"canonical","fields":["gnomad"]}"#
            ),
            ("/gene/BRAF?assembly=GRCh38", ""),
            (
                "/annotate",
                r#"{"variant":"NM_004333.6:c.1799T>A","assembly":"GRCh38","transcripts":"canonical","fields":["moonlight"]}"#
            ),
        ]
    );
}

#[test]
fn the_readme_shows_the_answer_as_it_is_printed() {
    let readme = include_str!("../../../../README.md");
    let printed = run(&["annotate", BRAF], &RECORDED["answers"][BRAF]["reply"]).out;
    let shown = format!("hgvs annotate '{BRAF}'\n```\n\n```text\n{printed}```\n");
    assert!(
        readme.contains(&shown),
        "the README has to show:\n{printed}"
    );
}

#[test]
fn unknown_builds_neither_print_nor_open() {
    for path in ["/gene/BRAF", "/variant/GRCh38-7-140753336-A-T"] {
        for build in ["GRCh37 extra", "GRCh39", "GRCh38;echo"] {
            let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
            reply["summary"][0]["open"] = json!({"address": format!("{path}?assembly={build}")});
            let said = run(&["annotate", BRAF], &reply);
            assert!(!said.lines()[0].iter().any(|cell| cell.starts_with("hgvs ")));
            let ((), calls) = serve(
                |_: &Call| (200, reply.to_string(), Vec::new()),
                |url| {
                    let client = hgvs_sh::Client::new(url).unwrap();
                    let answer = client.annotate(BRAF).unwrap().result;
                    let line = &answer.summary.as_ref().unwrap()[0];
                    let error = client.open_line(&answer, line).unwrap_err();
                    assert_eq!(error.body.error.code, "invalid_input");
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(calls.len(), 1);
        }
    }
}

#[test]
fn service_arguments_stay_one_shell_word() {
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    for (open, expected) in [
        (
            json!({"address":"/gene/A%27B%20%24X"}),
            r"hgvs gene 'A'\''B $X'",
        ),
        (
            json!({"address":"/variant/A%27B%20%24X"}),
            r"hgvs annotate 'A'\''B $X' --fields summary,names,clinvar",
        ),
    ] {
        reply["summary"][0]["open"] = open;
        let said = run(&["annotate", BRAF], &reply);
        assert_eq!(said.lines()[0][6], expected);
    }
}

#[test]
fn missing_findings_keep_their_own_warnings_and_sources() {
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    reply["nothing_found"] = json!([
        {"about":"assay","finding":"No result","warnings":["Incomplete coverage","Low quality"],
         "more":"Try again","source":"Lab"},
        {"about":"other","finding":"Absent","source":"Registry"}
    ]);
    let said = run(&["annotate", BRAF], &reply);
    assert_eq!(
        said.lines()[5],
        [
            BRAF,
            "nothing_found",
            "No result | Incomplete coverage | Low quality | Try again | Lab",
            "Absent | Registry"
        ]
    );
}

#[test]
fn the_typed_version_can_precede_the_canonical_one() {
    let typed = "NM_004333.5:c.1799T>A";
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    reply["input"] = json!(typed);
    let mut older = reply["names"][0].clone();
    older["canonical"] = json!(false);
    older["transcript"] = json!("NM_004333.5");
    older["hgvs_c"] = json!(typed);
    reply["names"].as_array_mut().unwrap().insert(0, older);
    for which in ["all", "canonical", "NM_004333.5,NM_004333.6"] {
        let said = run(&["annotate", typed, "--transcripts", which], &reply);
        let lines = said.lines();
        let rows: Vec<_> = lines
            .iter()
            .filter(|row| row.get(1) == Some(&"BRAF"))
            .collect();
        assert_eq!(rows[0][2], typed);
        assert!(!rows[0].join(" ").contains("canonical"));
        assert_eq!(rows[1][2], BRAF);
        assert!(rows[1].join(" ").contains("[canonical,"));
    }
    let wrong = run(
        &[
            "annotate",
            typed,
            "--transcripts",
            "NM_004333.6,NM_004333.5",
        ],
        &reply,
    );
    assert!(wrong.err.contains("invalid_response"));
}

#[test]
fn a_variant_address_overrides_saved_fields() {
    let name = "NC_000007.13:g.140453136A>T";
    let said = run(&["annotate", name], &RECORDED["answers"][name]["reply"]);
    let args = words(said.lines()[0][6]);
    let mut cmd = command();
    cmd.args(&args[1..]).env("HGVS_FIELDS", "clinvar");
    let (_, calls) = hgvs_loopback::replay(&mut cmd, 200, "{}").unwrap();
    let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(sent["variant"], "GRCh38-7-140753336-A-T");
    assert_eq!(sent["fields"], json!(["summary", "names", "clinvar"]));
}

#[test]
fn extra_default_counts_are_kept_and_checked() {
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    let counts = &RECORDED["opened"]["frequency"];
    reply["gnomad"] = counts["gnomad"].clone();
    reply["releases"]["gnomad"] = counts["releases"]["gnomad"].clone();
    let said = run(&["annotate", BRAF, "--json"], &reply);
    assert_eq!(said.code, Some(0), "{}", said.err);
    assert_eq!(serde_json::from_str::<Value>(&said.out).unwrap(), reply);
    let strict = run(
        &["annotate", BRAF, "--fields", "names,clinvar,summary"],
        &reply,
    );
    assert!(strict.err.contains("invalid_response"));
    for (path, value) in [
        ("/gnomad/allele_count", json!(9_007_199_254_740_992_u64)),
        ("/releases/gnomad", json!("")),
    ] {
        let mut bad = reply.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(
            run(&["annotate", BRAF], &bad)
                .err
                .contains("invalid_response")
        );
    }
}

#[test]
fn extra_record_lists_are_checked_when_fields_are_omitted() {
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    for key in ["conditions", "submissions"] {
        reply["clinvar"]["records"][0][key] = json!([]);
    }
    let said = run(&["annotate", BRAF, "--json"], &reply);
    assert_eq!(said.code, Some(0), "{}", said.err);
    assert_eq!(serde_json::from_str::<Value>(&said.out).unwrap(), reply);
    let strict = run(
        &["annotate", BRAF, "--fields", "names,clinvar,summary"],
        &reply,
    );
    assert!(strict.err.contains("invalid_response"));
}

#[test]
fn summary_commands_quote_names_and_omit_option_shaped_arguments() {
    let mut reply = RECORDED["answers"][BRAF]["reply"].clone();
    reply["summary"][0]["open"] = json!({"address":"/gene/BRAF"});
    reply["summary"][1]["open"] = json!({"fields":["names"],"transcripts":"NM_004333.5"});
    reply["summary"][2]["open"] = json!({"address":"/variant/--help"});
    reply["summary"][3]["open"] = json!({"address":"/gene/--help"});
    let said = run(&["annotate", BRAF], &reply);
    let lines = said.lines();
    assert_eq!(lines[0][6], "hgvs gene 'BRAF'");
    assert_eq!(
        lines[1][6],
        "hgvs annotate 'NM_004333.6:c.1799T>A' --transcripts 'NM_004333.5' --fields names"
    );
    for line in &lines[2..4] {
        assert!(!line.iter().any(|cell| cell.starts_with("hgvs ")));
    }
}
