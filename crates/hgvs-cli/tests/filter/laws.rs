//! Which line of a table says that it matches, with made-up filters and replies.
//!
//! The rules here are read a second time, in a few lines of their own, and not by the command.

use super::{HEADER, generated::Dice, in_a_page, lookups, pipe, rows};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const GENES: [&str; 3] = ["AA", "BB", "CC"];
const TRANSCRIPTS: [&str; 5] = ["NM_1.1", "NM_2.1", "NM_3.1", "NM_4.1", "NM_5.1"];
const WORDS: [&str; 2] = ["missense", "intronic"];
const TEXTS: [&str; 2] = ["Pathogenic", "Benign"];
const ROWS: usize = 40;

enum Rule {
    Is(&'static str, String),
    Missing(&'static str),
    Quality(usize),
    Not(Box<Rule>),
    Both(Box<Rule>, Box<Rule>),
    Either(Box<Rule>, Box<Rule>),
}

impl Rule {
    fn new(dice: &mut Dice, depth: usize) -> Self {
        let next = |dice: &mut Dice| Box::new(Self::new(dice, depth - 1));
        match dice.below(if depth == 0 { 6 } else { 12 }) {
            0 => Self::Is("gene", dice.pick(&GENES).to_owned()),
            1 => Self::Is("transcript", dice.pick(&TRANSCRIPTS).to_owned()),
            2 => Self::Is("consequence", dice.pick(&WORDS).to_owned()),
            3 => Self::Is("clinvar", dice.pick(&TEXTS).to_owned()),
            4 => Self::Missing(dice.pick(&["gene", "transcript", "clinvar"])),
            5 => Self::Quality(dice.below(ROWS)),
            6 | 7 => Self::Not(next(dice)),
            8 | 9 => Self::Both(next(dice), next(dice)),
            _ => Self::Either(next(dice), next(dice)),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Is(field, word) => format!("{field} = {word}"),
            Self::Missing(field) => format!("{field} = missing"),
            Self::Quality(least) => format!("quality >= {least}"),
            Self::Not(rule) => format!("not ({})", rule.text()),
            Self::Both(one, other) => format!("({}) and ({})", one.text(), other.text()),
            Self::Either(one, other) => format!("({}) or ({})", one.text(), other.text()),
        }
    }

    fn names(&self, wanted: &[&str]) -> bool {
        match self {
            Self::Is(field, _) | Self::Missing(field) => wanted.contains(field),
            Self::Quality(_) => false,
            Self::Not(rule) => rule.names(wanted),
            Self::Both(one, other) | Self::Either(one, other) => {
                one.names(wanted) || other.names(wanted)
            }
        }
    }

    /// None is unknown. `value` gives none for an unknown value, and some none for one that isn't
    /// there.
    fn holds(
        &self,
        quality: usize,
        value: &impl Fn(&str) -> Option<Option<String>>,
    ) -> Option<bool> {
        match self {
            Self::Is(field, word) => value(field).map(|found| found.as_ref() == Some(word)),
            Self::Missing(field) => value(field).map(|found| found.is_none()),
            Self::Quality(least) => Some(quality >= *least),
            Self::Not(rule) => rule.holds(quality, value).map(|holds| !holds),
            Self::Both(one, other) => {
                match (one.holds(quality, value), other.holds(quality, value)) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                }
            }
            Self::Either(one, other) => {
                match (one.holds(quality, value), other.holds(quality, value)) {
                    (Some(true), _) | (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                }
            }
        }
    }

    /// The answer for a line with this transcript, or without one.
    fn line(&self, quality: usize, name: Option<&Value>, known: &Value) -> Option<bool> {
        let records = known["clinvar"]["records"].as_array();
        let texts: Vec<_> = match records {
            Some(records) => {
                let text = |record: &Value| {
                    record["classifications"][0]["text"]
                        .as_str()
                        .map(str::to_owned)
                };
                records.iter().map(text).collect()
            }
            None => vec![None],
        };
        let of_name = |key: &str| name.map(|name| name[key].as_str().unwrap().to_owned());
        any(texts.iter().map(|text| {
            self.holds(quality, &|field| match field {
                "clinvar" => Some(text.clone()),
                "consequence" if name.is_some_and(|name| name["error"].is_object()) => None,
                field => Some(of_name(field)),
            })
        }))
    }
}

fn any(answers: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let answers: Vec<_> = answers.collect();
    if answers.contains(&Some(true)) {
        return Some(true);
    }
    (!answers.contains(&None)).then_some(false)
}

/// What the stand-in service knows about the variant at each position. A gene may have no
/// transcript that a table shows, and a transcript may have no name for the change.
fn made_up(dice: &mut Dice) -> Value {
    let mut names = Vec::new();
    for transcript in TRANSCRIPTS {
        if dice.below(3) > 0 {
            continue;
        }
        let gene = dice.pick(&GENES);
        let has_one = |name: &Value| name["gene"] == gene && name["canonical"] == true;
        let canonical = dice.below(2) == 0 && !names.iter().any(has_one);
        let mut name = json!({"transcript": transcript, "gene": gene, "canonical": canonical});
        if dice.below(4) == 0 {
            name["error"] = json!({"code": "unplaced", "message": "No placement."});
        } else {
            name["hgvs_c"] = json!(format!("{transcript}:c.1A>T"));
            name["consequence"] = json!(dice.pick(&WORDS));
        }
        names.push(name);
    }
    // The service sends the canonical ones first, and one for each gene at most.
    names.sort_by_key(|name| name["canonical"] == false);
    let records: Vec<_> = (0..dice.below(3))
        .map(|id| {
            json!({"variant_id": id + 1, "classifications": [{"kind": "germline",
                "text": dice.pick(&TEXTS), "review_status": "practice guideline"}]})
        })
        .collect();
    let clinvar = if records.is_empty() {
        json!({"status": "no_match"})
    } else {
        json!({ "records": records })
    };
    json!({"names": names, "clinvar": clinvar})
}

/// The transcript and the answer on each line of a table, under the place of its row.
fn by_row(table: &str) -> BTreeMap<usize, Vec<(&str, &str)>> {
    let mut lines: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for cells in table.lines().skip(1) {
        let cells: Vec<_> = cells.split('\t').collect();
        let row = cells[0].parse::<usize>().unwrap() - 1;
        lines.entry(row).or_default().push((cells[1], cells[2]));
    }
    lines
}

#[test]
fn a_line_matches_when_its_own_values_do_and_never_otherwise() {
    let mut dice = Dice(0x1a2b_3c4d_5e6f_7081);
    let mut seen = BTreeMap::new();
    for round in 0..150 {
        let known: Vec<_> = (0..ROWS).map(|_| made_up(&mut dice)).collect();
        let quality: Vec<_> = (0..ROWS).map(|_| dice.below(ROWS)).collect();
        let mut vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n");
        for (row, quality) in quality.iter().enumerate() {
            vcf.push_str(&format!("chr3\t{}\t.\tG\tT\t{quality}\t.\t.\n", row + 1));
        }
        let service = |call: &Call| {
            let row = |variant: &str| variant.split('|').nth(1).unwrap().parse::<usize>().unwrap();
            lookups::reply_to(call, &|variant| known[row(variant) - 1].clone())
        };
        let rule = Rule::new(&mut dice, 3);
        let line = rule.text();
        let shown = ["canonical", "all", "NM_1.1,NM_4.1"][round % 3];
        let chosen = ["--transcripts", shown, "--filter", &line];
        let args = [&["vcf", "-", "--keep-unknown"], &chosen[..]].concat();
        let run = |form: &[&str]| {
            let (out, _) = pipe(service, &vcf, &[&args[..], form].concat());
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(0), "{line}: {stderr}");
            out
        };
        let table = run(&["--tsv", "--columns", "pos,transcript,matched"]);
        if round % 5 == 0 {
            // A page has the same lines.
            let columns = ["--columns", "pos,transcript,matched"];
            in_a_page::agrees(&service, &vcf, &[&args[2..], &columns].concat());
        }
        let table = String::from_utf8(table.stdout).unwrap();
        let lines = by_row(&table);
        let json = rows(&run(&["--json", "--fields", "clinvar.records.variant_id"]));
        let kept: BTreeMap<_, _> = json
            .iter()
            .map(|row| {
                let matched = !row["matched"].as_array().unwrap().is_empty();
                (row["row"].as_u64().unwrap() as usize - 1, matched)
            })
            .collect();
        assert!(kept.keys().eq(lines.keys()), "{line}");

        let reads_transcripts = rule.names(&["gene", "transcript", "consequence"]);
        for row in 0..ROWS {
            let all = known[row]["names"].as_array().unwrap();
            let is_shown = |name: &&Value| match shown {
                "all" => true,
                "canonical" => name["canonical"] == true,
                list => list.contains(name["transcript"].as_str().unwrap()),
            };
            // A filter that names a transcript looks at all of them.
            let here = all
                .iter()
                .filter(|name| rule.names(&["transcript"]) || is_shown(name));
            let mut here: Vec<_> = here.map(Some).collect();
            if here.is_empty() {
                here.push(None);
            }
            let own = |name| rule.line(quality[row], name, &known[row]);
            let allele = any(here.into_iter().map(own));
            let place = format!("{line}, {shown}, row {}", row + 1);
            assert_eq!(
                kept.get(&row).copied(),
                (allele != Some(false)).then_some(allele == Some(true)),
                "{place}"
            );
            let Some(lines) = lines.get(&row) else {
                continue;
            };
            let answers: Vec<_> = lines
                .iter()
                .map(|(transcript, _)| {
                    own(all.iter().find(|name| name["transcript"] == *transcript))
                })
                .collect();
            // The laws: a match that the table can show is shown, and nothing else is.
            let says_yes = lines.iter().any(|(_, matched)| *matched == "yes");
            if allele == Some(true) {
                assert!(
                    says_yes || !answers.contains(&Some(true)),
                    "{place}: {lines:?}"
                );
                assert!(says_yes || reads_transcripts, "{place}: {lines:?}");
            }
            for ((transcript, matched), own) in lines.iter().zip(answers) {
                let expected = match own {
                    Some(false) => "no",
                    // No line says more than the variant's own answer.
                    Some(true) if allele == Some(true) => "yes",
                    _ => "unknown",
                };
                assert_eq!(*matched, expected, "{place}: {transcript}");
                let is_here = all.iter().any(|name| name["transcript"] == *transcript);
                *seen.entry((expected, is_here)).or_insert(0) += 1;
            }
        }
    }
    // Each answer came up often, with a transcript and without one.
    assert_eq!(seen.len(), 6, "{seen:?}");
    assert!(seen.values().all(|count| *count >= 10), "{seen:?}");
}
