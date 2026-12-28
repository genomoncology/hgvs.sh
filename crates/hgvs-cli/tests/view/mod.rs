//! `hgvs view` in a real terminal, and beside `hgvs vcf`.

#[cfg(unix)]
mod families;
#[cfg(unix)]
mod looking_up;
#[cfg(unix)]
mod notes;
#[cfg(unix)]
#[path = "../../src/view/tests/stand_in.rs"]
mod stand_in;
#[cfg(unix)]
mod tables;

use super::command;
use hgvs_sh::VcfView;
use std::{path::PathBuf, time::Duration};

fn case(name: &str) -> PathBuf {
    let files = concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/files");
    PathBuf::from(files).join(name)
}

#[cfg(unix)]
mod terminal {
    use super::{PathBuf, case, command};
    use serde_json::{Value, json};
    use std::{path::Path, process::Command};

    /// What takes the terminal, and what gives it back.
    const TAKE: &str = "\u{1b}[?1049h";
    const GIVE: &str = "\u{1b}[?1049l";
    const CURSOR: &str = "\u{1b}[?25h";

    fn run_with(path: &Path, steps: Value, env: Value) -> Value {
        let binary = command().get_program().to_string_lossy().into_owned();
        drive(json!({"cmd":[binary,"view",path],"steps":steps,"env":env}))
    }

    pub(super) fn drive(spec: Value) -> Value {
        let out = Command::new("python3")
            .args(["-c", include_str!("pty.py"), &spec.to_string()])
            .output()
            .unwrap();
        let failed = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{failed}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn run(steps: Value) -> Value {
        run_with(&case("single-sample/variants.vcf"), steps, json!({}))
    }

    /// Whoever had the terminal gave it back, with its cursor.
    pub(super) fn is_given_back(said: &str) -> bool {
        let end = said.rfind(GIVE);
        end > said.rfind(TAKE) && said.rfind(CURSOR) >= end
    }

    fn assert_whole(end: &Value, code: i64) {
        assert_eq!(end["code"], code, "{end}");
        assert_eq!(end["same"], true, "{end}");
        assert!(is_given_back(end["said"].as_str().unwrap()), "{end}");
    }

    #[test]
    fn it_opens_reads_and_quits() {
        let end = run(json!([
            {"wait":"8 variants"}, {"send":"\r"}, {"wait":"Its line in the file"},
            {"send":"\u{1b}"}, {"wait":"f adds one"}, {"size":[100,30]}, {"wait":"c columns"}, {"send":"q"}
        ]));
        assert_whole(&end, 0);
    }

    /// Nothing flickers, and a slow line stays free.
    #[test]
    fn it_sends_nothing_while_nothing_changes() {
        let end = run(json!([{"wait":"8 variants"}, {"quiet":1}, {"send":"q"}]));
        assert_whole(&end, 0);
    }

    #[test]
    fn every_end_gives_the_terminal_back() {
        for (step, code) in [
            (json!({"send":"\u{3}"}), 130),
            (json!({"signal":"SIGINT"}), 130),
            (json!({"signal":"SIGTERM"}), 143),
            (json!({"signal":"SIGHUP"}), 129),
        ] {
            assert_whole(&run(json!([{"wait":"8 variants"}, step])), code);
        }
    }

    /// A file that goes with the test, also when that fails.
    struct Gone(PathBuf);

    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// The terminal goes and no signal says so, whatever the viewer is doing.
    #[test]
    fn a_closed_connection_ends_it_within_two_seconds() {
        let name = format!("hgvs-view-large-{}.vcf", std::process::id());
        let large = Gone(std::env::temp_dir().join(name));
        let row = "chr1\t1\t.\tG\tA\t50\tPASS\t.\n";
        let head = "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
        std::fs::write(&large.0, head.to_owned() + &row.repeat(1_000_000)).unwrap();
        for (path, keys, sign) in [
            (large.0.clone(), "", "% read"),
            (large.0.clone(), "o", "Sorting"),
            (large.0.clone(), "fid = ", "Filter"),
            (case("single-sample/variants.vcf"), "", "8 variants"),
            (case(""), "", "VCF file"),
        ] {
            let steps = |last: Value| match keys {
                "" => json!([{"wait":sign}, last]),
                _ => json!([{"wait":"% read"}, {"send":keys}, {"wait":sign}, last]),
            };
            let end = run_with(&path, steps(json!({"hang_up":2})), json!({}));
            // Linux fails the next read or drawing. macOS only says that the end is there.
            assert!([5, 129].contains(&end["code"].as_i64().unwrap()), "{end}");
            // A closed window takes its shell along, and macOS then takes the terminal away.
            let left = run_with(&path, steps(json!({"leave":true})), json!({}));
            let ends = "for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do \
                kill -0 $0 2>/dev/null || exit 0; sleep 0.1; done; kill -9 $0; exit 1";
            let mut watch = Command::new("sh");
            watch.args(["-c", ends, &left["pid"].to_string()]);
            assert!(
                watch.status().unwrap().success(),
                "{} goes on",
                path.display()
            );
        }
    }

    #[test]
    fn one_end_in_a_pipe_is_refused_too() {
        for shell in ["\"$0\" view . | cat", "\"$0\" view . </dev/null"] {
            let binary = command().get_program().to_string_lossy().into_owned();
            let end = drive(json!({"cmd":["/bin/sh","-c",shell,binary],"steps":[]}));
            let said = end["said"].as_str().unwrap();
            assert!(
                said.contains("needs a terminal") && !said.contains(TAKE),
                "{end}"
            );
        }
    }

    /// The clipboard of the terminal gets the command, in the letters that terminals take. The
    /// console of Linux would write them on the screen.
    #[test]
    fn the_command_reaches_the_clipboard() {
        let steps = json!([
            {"wait":"8 variants"}, {"send":"fpass\r"}, {"wait":"x clears it"},
            {"send":"y"}, {"wait":"It sends nothing."}, {"send":"\u{1b}"}, {"wait":"x clears it"},
            {"send":"q"}
        ]);
        let end = run(steps.clone());
        assert_whole(&end, 0);
        let said = end["said"].as_str().unwrap();
        let (_, copied) = said.split_once("\u{1b}]52;c;").unwrap();
        let (copied, _) = copied.split_once('\u{7}').unwrap();
        let decode =
            "import base64, sys; print(end=base64.b64decode(sys.argv[1], validate=True).decode())";
        let out = Command::new("python3")
            .args(["-c", decode, copied])
            .output();
        let copied = String::from_utf8(out.unwrap().stdout).unwrap();
        assert!(copied.starts_with("hgvs vcf --filter pass "), "{copied}");
        assert!(copied.ends_with("variants.vcf --no-lookup"), "{copied}");
        let file = case("single-sample/variants.vcf");
        let console = run_with(&file, steps, json!({"TERM":"linux"}));
        assert!(!console["said"].as_str().unwrap().contains("]52;"));
    }

    #[test]
    fn it_can_be_stopped_and_brought_back() {
        let end = run(json!([
            {"wait":"8 variants"}, {"stop":"key"}, {"wait":"8 variants"},
            {"stop":"outside"}, {"wait":"8 variants"}, {"send":"q"}
        ]));
        for stop in end["stops"].as_array().unwrap() {
            assert_eq!(stop["same"], true, "{stop}");
            assert!(is_given_back(stop["said"].as_str().unwrap()), "{stop}");
        }
        assert_eq!(end["stops"].as_array().unwrap().len(), 2);
        assert_whole(&end, 0);
    }

    #[test]
    fn no_color_means_none() {
        let steps = json!([
            {"wait":"8 variants"}, {"send":"fnone = 1"}, {"wait":"Unknown field"},
            {"send":"\u{1b}"}, {"wait":"No filter"}, {"send":"\u{1b}"}, {"wait":"VCF file"},
            {"send":"q"}
        ]);
        let is_colored = |end: &Value| {
            let said = end["said"].as_str().unwrap();
            let mut codes = said.split("\u{1b}[").skip(1).filter_map(|rest| {
                let end = rest.find(|sign: char| sign.is_ascii_alphabetic())?;
                rest[end..].starts_with('m').then(|| rest[..end].to_owned())
            });
            codes.any(|codes| {
                codes
                    .split(';')
                    .any(|code| matches!(code, "31" | "33" | "34" | "38"))
            })
        };
        assert!(is_colored(&run(steps.clone())));
        let file = case("single-sample/variants.vcf");
        let plain = run_with(&file, steps, json!({"NO_COLOR":"1"}));
        assert!(!is_colored(&plain));
        // What is wrong is underlined, and the sentence about it bold.
        let said = plain["said"].as_str().unwrap();
        assert!(said.contains("\u{1b}[4mnone"), "{said:?}");
        assert!(said.contains("\u{1b}[1mUnknown field"), "{said:?}");
    }
}

/// Without a terminal, one sentence says what to use instead. What isn't there or isn't a VCF is
/// said without touching the screen.
#[test]
fn a_pipe_is_told_what_to_use_instead() {
    let out = command()
        .arg("view")
        .arg(case("states.vcf"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "usage: hgvs view needs a terminal for its input and output. In a pipe, use `hgvs vcf FILE --no-lookup --tsv` instead.\n"
    );
}

/// The same alleles with the same values as `hgvs vcf` writes them, in the website's words.
#[test]
fn its_cells_are_those_of_hgvs_vcf() {
    let words = |column: &str, text: &str, chromosome: &str| -> String {
        let thousands = |text: &str| match text.len() {
            0..=3 => text.to_owned(),
            4..=6 => format!("{},{}", &text[..text.len() - 3], &text[text.len() - 3..]),
            _ => {
                let (front, end) = text.split_at(text.len() - 6);
                format!("{front},{},{}", &end[..3], &end[3..])
            }
        };
        match (column, text) {
            ("position", place) => format!("{chromosome}:{}", thousands(place)),
            (_, "") | ("id", ".") => "–".to_owned(),
            ("genotype", "het") => "Het".to_owned(),
            ("genotype", "hom") => "Hom".to_owned(),
            ("genotype", "ref") => "Ref".to_owned(),
            ("child" | "father" | "mother", "het") => "One copy".to_owned(),
            ("child" | "father" | "mother", "ref") => "None".to_owned(),
            ("pass", "true") => "True".to_owned(),
            ("pass", "false") => "False".to_owned(),
            // The website rounds the binary number, so 0.245 is 0.24. None of these is a true half.
            ("allele_fraction", share) => format!("{:.2}", share.parse::<f64>().unwrap()),
            (_, text) => text.to_owned(),
        }
    };
    let mut compared = 0;
    for name in [
        "family-and-tumor/variants.vcf",
        "family-boy/variants.vcf",
        "family-girl/variants.vcf",
        "single-sample/variants.vcf",
        "tumor-normal/variants.vcf",
        "states.vcf",
    ] {
        let mut view = VcfView::open(case(name)).unwrap();
        while view.read_on(Duration::from_millis(1)).unwrap() {}
        let shown = view.rows(0, 100);
        // The tumors' shares and the counts of reads are compared below.
        let is_plain = |name: &str| !matches!(name, "tumor" | "normal" | "reads");
        let columns: Vec<_> = view.columns().iter().map(|column| column.name).collect();
        let wanted: Vec<_> = columns.iter().filter(|name| is_plain(name)).collect();
        let field = |name: &str| match name {
            "child" | "father" | "mother" => format!("{name}.genotype"),
            _ => name.to_owned(),
        };
        let mut asked: Vec<_> = wanted.iter().map(|name| field(name)).collect();
        asked.insert(0, "chromosome".to_owned());
        let mut command = command();
        command.arg("vcf").arg(case(name));
        command.args(["--no-lookup", "--tsv", "--columns", &asked.join(",")]);
        if let Some(sample) = view.sample() {
            command.args(["--sample", sample]);
        }
        let out = command.output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{name}: {said}");
        let table = String::from_utf8(out.stdout).unwrap();
        let lines: Vec<Vec<_>> = table
            .lines()
            .skip(1)
            .map(|line| line.split('\t').collect())
            .collect();
        assert_eq!(lines.len(), shown.len(), "{name}");
        for (line, row) in lines.iter().zip(&shown) {
            for (at, column) in wanted.iter().enumerate() {
                let place = columns.iter().position(|name| name == *column).unwrap();
                let says = words(column, line[at + 1], line[0]);
                assert_eq!(row.cells[place], says, "{name}, row {}, {column}", row.row);
                compared += 1;
            }
        }
    }
    // 4 lines of 10 columns with a family, 24 + 9 + 8 of 11, and 11 + 3 of 7.
    assert_eq!(compared, 40 + 451 + 98);
}

/// The same rows in the same order as `hgvs vcf --filter --sort`, and the command that the viewer
/// gives finds them, as a shell reads it. What the one refuses, the other does too.
#[cfg(unix)]
#[test]
fn it_finds_what_hgvs_vcf_finds() {
    let filters = [
        "",
        "pass",
        "not pass and quality >= 10",
        "depth >= 30 or gq < 20",
        "genotype in (het, hom) and allele_fraction < 0.5",
        "genotype = ref or depth = missing",
        "chromosome in (7, 17, X) and alt != T",
        "not filter = PASS",
        "id = missing",
        "new_in_child and well_read",
        "both_copies or x_from_mother",
        "father.genotype = ref and child.depth > 10",
        "tumor.allele_fraction >= 0.1 and normal.alt_reads = 0",
    ];
    let binary = command().get_program().to_string_lossy().into_owned();
    let run = |line: &str| {
        let mut shell = std::process::Command::new("sh");
        let line =
            line.replacen("hgvs", "\"$0\"", 1) + " --tsv --columns row,chromosome,position,alt";
        shell.args(["-c", &line, &binary]).output().unwrap()
    };
    let (mut found, mut kept, mut refused, mut sorted) = (0, 0, 0, 0);
    for name in [
        "family-and-tumor/variants.vcf",
        "family-boy/variants.vcf",
        "family-girl/variants.vcf",
        "single-sample/variants.vcf",
        "tumor-normal/variants.vcf",
        "states.vcf",
    ] {
        for filter in filters {
            let mut view = VcfView::open(case(name)).unwrap();
            while view.read_on(Duration::from_millis(1)).unwrap() {}
            if view.set_filter(filter).is_err() {
                let path = case(name).display().to_string();
                let out = run(&format!(
                    "hgvs vcf --filter '{filter}' '{path}' --no-lookup"
                ));
                assert!(!out.status.success(), "{name}: {filter}");
                refused += 1;
                continue;
            }
            for column in 0..view.columns().len() {
                for _ in 0..3 {
                    let line = view.command().unwrap();
                    while view.read_on(Duration::from_millis(1)).unwrap() {}
                    let out = run(&line);
                    let said = String::from_utf8_lossy(&out.stderr);
                    assert!(out.status.success(), "{line}: {said}");
                    let table = String::from_utf8(out.stdout).unwrap();
                    let theirs: Vec<_> = table.lines().skip(1).collect();
                    let ours = view.rows(0, 100);
                    let ours: Vec<_> = ours
                        .iter()
                        .map(|row| {
                            let (chromosome, position) = row.cells[0].split_once(':').unwrap();
                            let position = position.replace(',', "");
                            format!("{}\t{chromosome}\t{position}\t{}", row.row, row.cells[2])
                        })
                        .collect();
                    assert_eq!(ours, theirs, "{line}");
                    found += 1;
                    kept += ours.len();
                    if !view.sort_by(column).unwrap() {
                        break;
                    }
                    sorted += 1;
                }
            }
        }
    }
    assert!(
        found > 500 && kept > 1_000 && sorted > 400 && refused > 15,
        "{found} {kept} {sorted} {refused}"
    );
}

#[test]
fn a_positional_pedigree_gets_the_command_with_both_names() {
    for sub in ["view", "vcf"] {
        for (first, second, ped) in [
            ("run/a.vcf.gz", "data/b.ped", "data/b.ped"),
            ("data/B.PED", "run/a.vcf.gz", "data/B.PED"),
            ("run/a.vcf.gz", "data/B.PED", "data/B.PED"),
            ("data/b.ped", "run/a.vcf.gz", "data/b.ped"),
        ] {
            let out = command().args([sub, first, second]).output().unwrap();
            assert_eq!(out.status.code(), Some(2));
            assert_eq!(
                String::from_utf8(out.stderr).unwrap().trim(),
                format!("Give the pedigree with --ped: hgvs {sub} run/a.vcf.gz --ped {ped}")
            );
        }
        for extra in ["other.vcf", "family.ped.txt", "--wrong.ped"] {
            let out = command().args([sub, "a.vcf", extra]).output().unwrap();
            let error = String::from_utf8(out.stderr).unwrap();
            assert!(
                error.starts_with(&format!("error: unexpected argument '{extra}'")),
                "{error}"
            );
        }
    }
}

#[test]
fn options_between_files_are_not_part_of_the_pedigree_hint() {
    for args in [
        &["vcf", "a.vcf", "--filter", "pass", "b.ped"][..],
        &["view", "b.ped", "--lookup", "a.vcf"],
    ] {
        let out = command().args(args).output().unwrap();
        assert_eq!(
            String::from_utf8(out.stderr).unwrap().trim(),
            format!(
                "Give the pedigree with --ped: hgvs {} a.vcf --ped b.ped",
                args[0]
            )
        );
    }
}
