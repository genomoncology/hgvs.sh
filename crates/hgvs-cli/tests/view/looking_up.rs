//! Look-ups of `hgvs view` beside those of `hgvs vcf`, with the same stand-in service.

use super::stand_in::{case, from_case, made, reply, with};
use super::{case as path_of, command};
use hgvs_sh::{Client, VcfView, ViewRow, vcf::present::Variant};
use std::{collections::BTreeMap, path::Path, time::Duration};

/// What a table says where a value is missing. The viewer says it once for each row.
const GAPS: [&str; 5] = [
    "refused",
    "couldn't be looked up",
    "not covered",
    "not looked up",
    "no default transcript",
];

/// Go on until nothing is on its way any more.
pub(super) fn rest(view: &mut VcfView) {
    while view.read_on(Duration::from_millis(1)).unwrap() || view.is_waiting() {}
}

/// The words of the website for what a table has.
fn words(column: &str, text: &str) -> String {
    let percent = |text: &str| match text.parse() {
        Ok(share) => hgvs_sh::vcf::present::format_share_percent(share),
        Err(_) => text.to_owned(),
    };
    match (column, text) {
        ("hgvs_c" | "protein", name) => name.rsplit(':').next().unwrap().to_owned(),
        ("consequence", text) => {
            let text = text.replace('_', " ");
            text[..1].to_uppercase() + &text[1..]
        }
        ("clinvar_stars", stars) => format!("{stars} of 4"),
        ("gnomad_af", share) => percent(share),
        (_, text) => text.to_owned(),
    }
}

const COLUMNS: [&str; 10] = [
    "gene",
    "hgvs_c",
    "protein",
    "consequence",
    "clinvar",
    "clinvar_stars",
    "clinvar_id",
    "transcript",
    "hgvs_g",
    "gnomad_af",
];

/// The row and the alternate allele.
type Key = (String, String);

/// The lines of each allele in a table. An allele has more than one if it has more transcripts, and
/// its place is that of the first.
#[derive(Default)]
struct Table {
    order: Vec<Key>,
    lines: BTreeMap<Key, Vec<Vec<String>>>,
}

impl Table {
    fn read(text: &str) -> Self {
        let mut table = Self::default();
        for line in text.lines().skip(1) {
            let line: Vec<_> = line.split('\t').map(str::to_owned).collect();
            let key = (line[0].clone(), line[2].clone());
            let known = table.lines.entry(key.clone()).or_default();
            if known.is_empty() {
                table.order.push(key);
            }
            known.push(line);
        }
        table
    }
}

fn place(view: &VcfView, name: &str) -> usize {
    let mut columns = view.columns().iter();
    columns.position(|column| column.name == name).unwrap()
}

/// The file with this filter and sort, once everything is looked up. The filter may be refused.
fn look_up(file: &Path, client: &Client, filter: &str, sort: &str) -> Option<VcfView> {
    let mut view = VcfView::open(file).unwrap();
    rest(&mut view);
    view.look_up(client).unwrap();
    rest(&mut view);
    view.set_filter(filter).ok()?;
    if !sort.is_empty() {
        view.sort_by(place(&view, sort)).unwrap();
    }
    view.look_all_up();
    rest(&mut view);
    view.rows(0, 100);
    rest(&mut view);
    Some(view)
}

/// Compare the looked-up cells of one row, and say how many have a value.
fn compare(view: &VcfView, row: &ViewRow, lines: &[Vec<String>], about: &str) -> usize {
    let mut compared = 0;
    for (at, column) in COLUMNS.iter().enumerate() {
        let cell = &row.cells[place(view, column)];
        let shown = cell.split(" +").next().unwrap();
        let texts: Vec<_> = lines.iter().map(|line| line[at + 3].as_str()).collect();
        let is_empty = texts
            .iter()
            .all(|text| text.is_empty() || GAPS.contains(text));
        if !is_empty {
            let says = texts.iter().any(|text| words(column, text) == shown);
            assert!(says, "{about}: {column} is {shown}, not {texts:?}");
            compared += 1;
            continue;
        }
        match *column {
            // The bases stand there instead.
            "hgvs_c" => assert!(shown.contains('>'), "{about}: {shown}"),
            "clinvar" => {
                let known = ["No record", "Refused", "Can’t be looked up"];
                assert!(known.contains(&shown), "{about}: {shown}");
            }
            _ => assert_eq!(shown, "–", "{about}: {column}"),
        }
    }
    // The one number is made of three columns. Each line of an allele has the same.
    let [answer, share, group] = [0, 1, 2].map(|at| lines[0][COLUMNS.len() + 3 + at].as_str());
    let common = Variant {
        gnomad: serde_json::from_value(answer.into()).ok(),
        any_group_af: share.parse().ok(),
        any_group: Some(group.to_owned()),
        ..Variant::default()
    }
    .common();
    let shown = &row.cells[place(view, "gnomad_any_group_af")];
    match answer {
        "" | "refused" | "couldn't be looked up" | "not looked up" => {
            assert_eq!(shown, "–", "{about}: {answer}");
        }
        _ => {
            assert_eq!(shown, &common, "{about}: {answer}, {share}, {group}");
            compared += 1;
        }
    }
    compared
}

/// The same rows in the same order with the same values, for filters and sorts that need lookups.
/// The command is the one that the viewer gives, as a shell reads it.
#[test]
fn it_finds_what_hgvs_vcf_finds() {
    let filters = [
        "",
        "clinvar in (Pathogenic, \"Likely pathogenic\")",
        "clinvar = missing",
        "rare",
        "not rare or gene = GENE2",
        "gnomad_max_af < 0.01 and consequence = missense",
        "two_hits",
        "clinvar_stars >= 1 and position > 100",
    ];
    let binary = command().get_program().to_string_lossy().into_owned();
    let run = |line: &str| {
        let line = line.replacen("hgvs", "\"$0\"", 1);
        let mut shell = std::process::Command::new("sh");
        shell.args(["-c", &line, &binary]).output().unwrap()
    };
    let (mut rows, mut cells, mut questions, mut refused) = (0, 0, 0, 0);
    let mut ask = |file: &Path, url: &str, filter: &str, sort: &str| {
        let client = Client::new(url).unwrap();
        let Some(mut view) = look_up(file, &client, filter, sort) else {
            let path = file.display();
            let out = run(&format!(
                "hgvs vcf --filter '{filter}' '{path}' --url {url}"
            ));
            assert!(!out.status.success(), "{path}: {filter}");
            refused += 1;
            return;
        };
        let line = view.command().unwrap();
        assert!(!line.contains("--no-lookup"), "{line}");
        let asked = COLUMNS.join(",");
        let out = run(&format!(
            "{line} --url {url} --tsv --columns row,position,alt,{asked},gnomad,gnomad_any_group_af,gnomad_any_group"
        ));
        // The exit code isn't 0 if some rows got no answer.
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.stdout.starts_with(b"row"), "{line}: {said}");
        let table = Table::read(&String::from_utf8(out.stdout).unwrap());
        let shown = view.rows(0, 100);
        let alt = place(&view, "alt");
        let keys = shown
            .iter()
            .map(|row| (row.row.to_string(), row.cells[alt].clone()));
        let keys: Vec<_> = keys.collect();
        assert_eq!(keys, table.order, "{line}");
        questions += 1;
        rows += shown.len();
        for (key, row) in keys.iter().zip(&shown) {
            cells += compare(&view, row, &table.lines[key], &format!("{line}, {key:?}"));
        }
    };
    for name in [
        "single-sample",
        "family-boy",
        "tumor-normal",
        "family-and-tumor",
        "states",
        "two_hits",
    ] {
        let (_, replies) = case(name);
        let file = match name {
            "states" | "two_hits" => path_of(&format!("{name}.vcf")),
            _ => path_of(&format!("{name}/variants.vcf")),
        };
        let look = |url: &str| {
            for filter in filters {
                for sort in ["", "gnomad_any_group_af", "gene", "clinvar_stars"] {
                    ask(&file, url, filter, sort);
                }
            }
        };
        with(|_, call| reply(call, from_case(&replies)), look);
    }
    assert!(
        questions > 170 && rows > 500 && cells > 3_000,
        "{questions} {rows} {cells} {refused}"
    );
}

/// In a real terminal: the question and its yes, a start with the yes on the command line, and an end
/// while answers are on their way.
#[test]
fn it_looks_up_in_a_terminal() {
    use super::terminal::{drive, is_given_back};
    use serde_json::{Value, json};
    let binary = command().get_program().to_string_lossy().into_owned();
    let file = path_of("states.vcf");
    let run = |args: Value, steps: Value| {
        let mut all = vec![json!(binary), json!("view"), json!(file)];
        all.extend(args.as_array().unwrap().iter().cloned());
        let end = drive(json!({"cmd": all, "steps": steps}));
        assert_eq!(
            (&end["code"], &end["same"]),
            (&json!(0), &json!(true)),
            "{end}"
        );
        assert!(is_given_back(end["said"].as_str().unwrap()), "{end}");
    };
    let calls = with(
        |_, call| reply(call, made),
        |url| {
            run(
                json!(["--url", url]),
                json!([
                {"wait": "l looks variants up"}, {"send": "l"}, {"wait": "never names"}, {"send": "q"},
                {"send": "\u{1b}"}, {"wait": "3 variants"}, {"quiet": 1}, {"send": "q"}]),
            );
        },
    );
    assert!(calls.is_empty());
    let calls = with(
        |_, call| reply(call, made),
        |url| {
            run(
                json!(["--url", url]),
                json!([
                {"wait": "l looks variants up"}, {"send": "ly"}, {"wait": "Not seen"}, {"quiet": 1}, {"send": "q"}]),
            );
            run(
                json!(["--lookup", "--url", url]),
                json!([{"wait": "Not seen"}, {"send": "q"}]),
            );
        },
    );
    assert!(calls.len() >= 4);
    with(
        |_, _| hgvs_loopback::Action::Stall,
        |url| {
            run(
                json!(["--lookup", "--url", url]),
                json!([{"wait": "Asking 127.0.0.1"}, {"send": "q"}]),
            )
        },
    );
    // A bad address is said before the screen changes.
    let end = drive(
        json!({"cmd": [binary, "view", "--lookup", "--url", "ftp://nowhere", file], "steps": []}),
    );
    let said = end["said"].as_str().unwrap();
    assert!(
        said.contains("invalid_url") && !said.contains("\u{1b}[?1049h"),
        "{end}"
    );
}
