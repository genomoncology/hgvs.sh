//! Every part of the circles, every question and every bar beside `hgvs vcf`: the same counts, and
//! the same rows behind each of them.

use super::looking_up::rest;
use super::stand_in::{case, from_case, reply, with};
use super::{case as path_of, command};
use hgvs_sh::{
    Client, PedFile, VcfView,
    vcf::{Pick, Role, Roles},
};
use serde_json::{Value, json};
use std::path::PathBuf;

/// A shared file with the PED file beside it, and the options that `hgvs vcf` needs for the same.
struct Asked<'a> {
    file: PathBuf,
    ped: Option<PathBuf>,
    sample: Option<String>,
    /// The service, if somebody said yes to it.
    url: Option<&'a str>,
}

impl Asked<'_> {
    fn new(name: &str) -> Self {
        let ped = path_of(name).with_file_name("family.ped");
        Self {
            file: path_of(name),
            ped: ped.exists().then_some(ped),
            sample: None,
            url: None,
        }
    }

    fn open(&self, within: &str) -> VcfView {
        let mut view = VcfView::open(&self.file).unwrap();
        let ped = self.ped.as_ref().map(|path| PedFile::read(path).unwrap());
        assert!(view.say_who(Roles::default(), ped).unwrap());
        rest(&mut view);
        if let Some(url) = self.url {
            view.look_up(&Client::new(url).unwrap()).unwrap();
            view.look_all_up();
            rest(&mut view);
        }
        view.set_filter(within).unwrap();
        rest(&mut view);
        view
    }

    /// `hgvs vcf` with these options.
    fn run(&self, options: &[&str]) -> String {
        let mut command = command();
        command.arg("vcf").arg(&self.file).args(options);
        if let Some(ped) = &self.ped {
            command.arg("--ped").arg(ped);
        }
        if let Some(sample) = &self.sample {
            command.arg("--sample").arg(sample);
        }
        match self.url {
            Some(url) => command.args(["--url", url]),
            None => command.arg("--no-lookup"),
        };
        written(command.output().unwrap(), &format!("{options:?}"))
    }

    fn printed(&self, filter: &str) -> Vec<String> {
        alleles(&self.run(&["--filter", filter, "--tsv", "--columns", "row,alt"]))
    }

    fn copied(&self, line: &str) -> Vec<String> {
        let columns = ["--tsv", "--columns", "row,alt"];
        let mut shell = std::process::Command::new("sh");
        let url = self
            .url
            .map_or(String::new(), |url| format!(" --url {url}"));
        let script = line.replacen("hgvs", "\"$0\"", 1) + &url + " " + &columns.join(" ");
        shell.args(["-c", &script]).arg(command().get_program());
        alleles(&written(shell.output().unwrap(), line))
    }

    /// The counts of `hgvs vcf --counts` in one of its groups, in its order.
    fn counts(&self, within: &str) -> Vec<(String, String, u64, String)> {
        let mut options = vec!["--counts", "--json"];
        if !within.is_empty() {
            options.extend(["--filter", within]);
        }
        let all: Vec<Value> = serde_json::from_str(&self.run(&options)).unwrap();
        let text = |one: &Value, key: &str| one[key].as_str().unwrap_or("").to_owned();
        let counted = all.iter().filter_map(|one| {
            let count = one["count"].as_u64()?;
            Some((
                text(one, "group"),
                text(one, "part"),
                count,
                text(one, "filter"),
            ))
        });
        counted.collect()
    }
}

/// The exit code isn't 0 if some rows got no answer.
fn written(out: std::process::Output, about: &str) -> String {
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.stdout.is_empty(), "{about}: {said}");
    String::from_utf8(out.stdout).unwrap()
}

/// The rows of a table, each allele once however many transcripts it has.
fn alleles(table: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in table.lines().skip(1).map(str::to_owned) {
        if !found.contains(&line) {
            found.push(line);
        }
    }
    found
}

fn shown(view: &mut VcfView) -> Vec<String> {
    let alt = view.columns().iter().position(|one| one.name == "alt");
    let rows = view.rows(0, 100);
    let rows = rows.iter();
    rows.map(|row| format!("{}\t{}", row.row, row.cells[alt.unwrap()]))
        .collect()
}

/// Where `hgvs vcf --counts` has the number of a question or its doubt.
fn part_of(id: &str) -> String {
    let (question, doubt) = id.split_once('-').unwrap_or((id, ""));
    let count = match doubt {
        "" if question == "two_hits" => "count",
        "" => "wellRead",
        "badly" => "notWellRead",
        "unread" => "withoutAReading",
        "unknown" => "unknown",
        other => panic!("{other}"),
    };
    format!("{question}.{count}")
}

/// Which list a pick stands in, to choose it.
#[derive(Clone, Copy)]
enum List {
    Circles,
    Bars { is_effect: bool },
}

#[derive(Debug, Default)]
struct Seen {
    differences: Vec<String>,
    counts: usize,
    chosen: usize,
    rows: usize,
    refused: usize,
}

impl Seen {
    /// Compare the count, choose it, and compare its rows with those of both commands.
    fn see(
        &mut self,
        asked: &Asked<'_>,
        within: &str,
        rings: &[Role],
        list: List,
        pick: &Pick,
        theirs: (u64, &str),
    ) {
        let about = format!("{}, '{within}': {}", asked.file.display(), pick.id);
        assert_eq!(pick.count, usize::try_from(theirs.0).ok(), "{about}");
        self.counts += 1;
        if !pick.can_be_chosen {
            assert!(pick.count == Some(0) || theirs.1.is_empty(), "{about}");
            self.refused += 1;
            // Empty parts still have a filter. Only two hits prevents replay.
            if theirs.1.is_empty() {
                return;
            }
        }
        let mut view = asked.open(within);
        view.show_rings(rings).unwrap();
        rest(&mut view);
        let choose = |view: &mut VcfView| match list {
            List::Circles => view.pick(&pick.id).unwrap(),
            List::Bars { is_effect } => view.pick_bar(is_effect, &pick.id).unwrap(),
        };
        let before = (view.filter().to_owned(), shown(&mut view));
        // Chosen before already, choosing it would take it back.
        if !pick.is_chosen {
            choose(&mut view);
        }
        rest(&mut view);
        let ours = shown(&mut view);
        assert_eq!(view.progress().results, ours.len(), "{about}");
        // Within two hits no part has a filter, and the question is the filter itself.
        let filter = if theirs.1.is_empty() {
            within
        } else {
            theirs.1
        };
        let printed = asked.printed(filter);
        let line = view.command().unwrap();
        let copied = asked.copied(&line);
        if Some(ours.len()) != pick.count || ours != printed || ours != copied {
            self.differences.push(format!(
                "{about} {rings:?}: count {}, table {ours:?}, copied {copied:?}, printed {printed:?}", theirs.0
            ));
        }
        // The way back.
        if pick.is_chosen {
            return;
        }
        choose(&mut view);
        rest(&mut view);
        let after = (view.filter().to_owned(), shown(&mut view));
        assert_eq!(after, before, "{about}");
        self.chosen += 1;
        self.rows += ours.len();
    }

    fn compare(&mut self, asked: &Asked<'_>, within: &str) {
        let theirs = asked.counts(within);
        let of_group = |group: &str| {
            let lines = theirs.iter().filter(|line| line.0 == group);
            lines.collect::<Vec<_>>()
        };
        let mut view = asked.open(within);
        for rings in view.rings() {
            view.show_rings(rings).unwrap();
            view.circles();
            view.bars();
            rest(&mut view);
            let circles = view.circles().unwrap();
            let bars = view.bars();
            assert!(!circles.is_so_far);
            let is_family = rings.len() == 3;
            let group = of_group(if is_family { "family" } else { "tumor_normal" });
            for pick in &circles.parts {
                let line = group.iter().find(|line| line.1 == pick.id).unwrap();
                self.see(asked, within, rings, List::Circles, pick, (line.2, &line.3));
            }
            let asks = of_group("questions");
            for pick in &circles.questions {
                let part = part_of(&pick.id);
                let Some(line) = asks.iter().find(|line| line.1 == part) else {
                    // Genes come from the service.
                    assert_eq!((&*pick.id, pick.count), ("two_hits", None));
                    continue;
                };
                self.see(asked, within, rings, List::Circles, pick, (line.2, &line.3));
            }
            // What the list leaves out is nothing, or belongs to a boy.
            for line in asks
                .iter()
                .filter(|line| is_family && !line.1.ends_with(".count"))
            {
                let has = circles
                    .questions
                    .iter()
                    .any(|pick| part_of(&pick.id) == line.1);
                assert!(
                    has || line.2 == 0 || line.1.starts_with("two_hits"),
                    "{line:?}"
                );
            }
            let who = if is_family { "child." } else { "tumor." };
            for (is_effect, (bars, kind)) in [false, true]
                .into_iter()
                .zip(bars.iter().zip(["shares", "effects"]))
            {
                let mut group = of_group(kind);
                group.extend(of_group(&format!("{who}{kind}")));
                group.retain(|line| line.1 != "total");
                if bars.needs_look_ups {
                    assert!(is_effect && asked.url.is_none() && group.is_empty());
                    continue;
                }
                assert_eq!(bars.bars.len(), group.len(), "{within}: {kind}");
                for (pick, line) in bars.bars.iter().zip(group) {
                    self.see(
                        asked,
                        within,
                        rings,
                        List::Bars { is_effect },
                        pick,
                        (line.2, &line.3),
                    );
                }
            }
        }
    }
}

const READINGS: [&str; 4] = [
    "depth >= 60 or position = 400",
    "gq >= 90",
    "allele_fraction >= 0.4",
    "genotype = het",
];

#[test]
fn its_parts_are_those_of_hgvs_vcf() {
    let mut seen = Seen::default();
    for name in [
        "family-and-tumor/variants.vcf",
        "family-girl/variants.vcf",
        "family-boy/variants.vcf",
        "tumor-normal/variants.vcf",
        "family-hits.vcf",
        "two_hits.vcf",
        "caller-haplotype.vcf",
        "caller-merged.vcf",
        "caller-mutect2.vcf",
        "caller-unknown.vcf",
    ] {
        for within in READINGS
            .into_iter()
            .chain(["", "pass", "depth >= 10 or gq = missing"])
        {
            seen.compare(&Asked::new(name), within);
        }
    }
    assert!(
        seen.differences.is_empty(),
        "{}",
        seen.differences.join("\n")
    );
    assert!(
        seen.counts > 200 && seen.chosen > 90 && seen.rows > 200,
        "{seen:?}"
    );
}

/// The same with the service: effects, two hits in one gene, and what can't be chosen beside them.
#[test]
fn its_parts_with_look_ups_are_those_of_hgvs_vcf() {
    let mut seen = Seen::default();
    for name in ["family-and-tumor", "family-boy", "tumor-normal"] {
        let (_, replies) = case(name);
        let look = |url: &str| {
            for within in READINGS.into_iter().chain(["", "rare", "two_hits"]) {
                if name == "tumor-normal" && within == "two_hits" {
                    continue;
                }
                let mut asked = Asked::new(&format!("{name}/variants.vcf"));
                asked.url = Some(url);
                seen.compare(&asked, within);
            }
        };
        with(|_, call| reply(call, from_case(&replies)), look);
    }
    assert!(
        seen.differences.is_empty(),
        "{}",
        seen.differences.join("\n")
    );
    assert!(
        seen.counts > 100 && seen.chosen > 40 && seen.refused > 40,
        "{seen:?}"
    );
}

#[test]
fn every_family_sample_has_the_same_rows_in_counts_and_copied_commands() {
    for (name, child, extra) in [
        ("family-boy", "KID", &[][..]),
        ("family-girl", "GIRL", &["OTHER"]),
        ("family-and-tumor", "KID", &["T1", "N1"]),
    ] {
        let mut people = json!({"child":child,"mother":"MUM","father":"DAD"});
        if name == "family-and-tumor" {
            people["tumor"] = json!("T1");
            people["normal"] = json!("N1");
        }
        with(
            |_, call| reply(call, super::stand_in::made),
            |url| {
                let mut asked = Asked::new(&format!("{name}/variants.vcf"));
                asked.url = Some(url);
                for sample in ["MUM", "DAD", child]
                    .into_iter()
                    .chain(extra.iter().copied())
                {
                    asked.sample = Some(sample.into());
                    for own in [
                        "depth >= 100",
                        "GQ >= 90",
                        "allele_fraction >= 0.4",
                        "genotype = het",
                        "caller_fraction = missing",
                        "alt_reads > 0",
                    ] {
                        compare_picks(&asked, &people, own);
                    }
                }
            },
        );
    }
}

/// Without circles the web reader can still choose bars for the sample in the table.
fn compare_bars(mut asked: Asked<'_>) {
    asked.sample = asked.open("").sample().map(str::to_owned);
    for own in READINGS.into_iter().chain([""]) {
        compare_picks(&asked, &json!({}), own);
    }
}

fn compare_picks(asked: &Asked<'_>, people: &Value, own: &str) {
    for (group, part, count, filter) in asked.counts(own) {
        if matches!(part.as_str(), "total" | "whole" | "passedTumorOnly") || group == "questions" {
            continue;
        }
        let kind = match group.rsplit('.').next().unwrap() {
            "shares" => "share",
            "effects" => "effect",
            "family" | "tumor_normal" => "part",
            _ => panic!("{group}"),
        };
        let id = if part == "notCounted" {
            "missing"
        } else {
            &part
        };
        let request = json!({
            "do":"step_view",
            "view":{"file":asked.file,"sample":asked.sample,"own":own,"people":people,
                "pair":group.starts_with("tumor"),"ped":asked.ped},
            "action":{"type":kind,"id":id}
        });
        let answer = hgvs_vcf_web::Calls::default().call(request.to_string().as_bytes());
        let change: Value = serde_json::from_str(&answer).unwrap();
        let change = &change["ok"];
        let applied = change["filter"]
            .as_str()
            .unwrap_or_else(|| panic!("{answer}"));
        assert_eq!(change["view"]["own"], own);
        if asked.sample.as_deref() == Some("OTHER") {
            assert!(applied.ends_with(&format!(" and {own}")), "{applied}");
        }
        let rows = if asked.ped.is_some() {
            asked.printed(applied)
        } else {
            shown(&mut asked.open(applied))
        };
        let mut line = change["command"].as_str().unwrap().to_owned();
        if asked.url.is_none() {
            line.push_str(" --no-lookup");
        }
        assert_eq!(rows.len() as u64, count, "{request}");
        assert_eq!(rows, asked.copied(&line), "{request}");
        assert_eq!(rows, asked.printed(&filter), "{request}");
    }
}

#[test]
fn its_bars_for_one_sample_are_those_of_hgvs_vcf() {
    let (_, replies) = case("single-sample");
    with(
        |_, call| reply(call, from_case(&replies)),
        |url| {
            let mut asked = Asked::new("single-sample/variants.vcf");
            asked.url = Some(url);
            compare_bars(asked);
        },
    );
    for name in [
        "alone",
        "dragen",
        "dragen-sv",
        "gatk3",
        "strelka2",
        "unclear",
        "vardict",
        "varscan2",
    ] {
        compare_bars(Asked::new(&format!("caller-{name}.vcf")));
    }
}

/// Whoever says who is who when they start gets the circles at once. What is wrong with it is said
/// before the screen changes, in the words of `hgvs vcf`.
#[test]
fn the_start_takes_who_is_who() {
    use super::terminal::drive;
    use serde_json::json;
    let binary = command().get_program().to_string_lossy().into_owned();
    let file = path_of("family-boy/variants.vcf");
    let ped = path_of("family-boy/family.ped");
    let steps = json!([
        {"wait": "Child only"}, {"send": "1"}, {"wait": "shows the whole family"}, {"send": "\u{1b}"},
        {"wait": "No filter"}, {"send": "q"}
    ]);
    for args in [
        json!(["--ped", ped]),
        json!(["--child", "KID", "--father", "DAD", "--mother", "MUM"]),
    ] {
        let mut all = vec![json!(binary), json!("view"), json!(file)];
        all.extend(args.as_array().unwrap().iter().cloned());
        let end = drive(json!({"cmd": all, "steps": steps}));
        assert_eq!(
            (&end["code"], &end["same"]),
            (&json!(0), &json!(true)),
            "{end}"
        );
    }
    let refused = |path: PathBuf, args: &[&str], why: &str| {
        let mut all = vec![json!(binary), json!("view"), json!(path)];
        all.extend(args.iter().map(|arg| json!(arg)));
        let end = drive(json!({"cmd": all, "steps": []}));
        let said = end["said"].as_str().unwrap();
        assert_eq!(end["code"], 2, "{end}");
        assert!(
            said.contains(why) && !said.contains("\u{1b}[?1049h"),
            "{end}"
        );
    };
    refused(file.clone(), &["--child", "NOBODY"], "NOBODY");
    refused(file, &["--ped", "/no/such.ped"], "such.ped");
    refused(path_of("family-boy"), &["--child", "KID"], "file");
}
