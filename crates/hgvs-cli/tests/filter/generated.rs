//! Made-up files and filter lines by the thousand, from a fixed seed so a failure repeats.

use super::{HEADER, filter, ids, summary};
use hgvs_sh::{
    filter::{Answer, Filter},
    vcf::{COLUMNS, Row, RowFilter},
};
use std::collections::BTreeSet;

/// A small random number generator (xorshift), so the test needs no other package.
pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap() % limit
    }

    pub(super) fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }

    fn condition(&mut self) -> String {
        let number = ["0", "0.5", "19", "20", "2e1", "-3", "7000"];
        match self.below(6) {
            0 => "pass".to_owned(),
            1 => {
                let field = self.pick(&["depth", "gq", "quality", "allele_fraction", "position"]);
                let sign = self.pick(&["=", "!=", "<", "<=", ">", ">="]);
                format!("{field} {sign} {}", self.pick(&number))
            }
            2 => format!("depth in ({}, 19..40)", self.pick(&number)),
            3 => {
                let words = ["het", "hom", "ref", "missing"];
                format!("genotype in ({}, {})", self.pick(&words), self.pick(&words))
            }
            4 => format!(
                "alt {} {}",
                self.pick(&["=", "!="]),
                self.pick(&["A", "C", "*"])
            ),
            _ => format!("filter = {}", self.pick(&["q10", "PASS"])),
        }
    }

    pub(super) fn line(&mut self, depth: usize) -> String {
        match self.below(if depth == 0 { 1 } else { 4 }) {
            0 => self.condition(),
            1 => format!("not ({})", self.line(depth - 1)),
            n => {
                let word = if n == 2 { "and" } else { "or" };
                format!(
                    "({}) {word} ({})",
                    self.line(depth - 1),
                    self.line(depth - 1)
                )
            }
        }
    }

    pub(super) fn row(&mut self, number: usize) -> String {
        let value = [
            "0",
            "19",
            "20",
            "21",
            ".",
            "",
            "x",
            "1e999",
            "-1",
            "99999999999999999999",
        ];
        let genotype = [
            "0/1", "1|1", "./.", "1", "0", "./1", "2/1", "9/1", "", "/", "|0|1", "0/1/1",
        ];
        let format = self.pick(&[
            "GT:DP:GQ:AD",
            "DP:GT:AD:GQ",
            "GT",
            "",
            ":",
            "GT:DP:DP",
            "AF:GT",
        ]);
        let sample = [
            self.pick(&genotype).to_owned(),
            self.pick(&value).to_owned(),
            format!("{},{}", self.pick(&value), self.pick(&value)),
            self.pick(&value).to_owned(),
        ];
        let shown = self.below(5);
        format!(
            "chr{}\t{number}\tr{number}\tG\t{}\t{}\t{}\t.\t{format}\t{}",
            self.pick(&["1", "X", "MT", "Un_1"]),
            self.pick(&["A", "C", "T", "*", "<DEL>", "."]),
            self.pick(&value),
            self.pick(&["PASS", ".", "q10", "q10;s50", ""]),
            sample[..shown.min(4)].join(":")
        )
    }
}

#[test]
fn a_filter_its_opposite_and_the_unknown_rows_make_up_the_whole_file() {
    let mut dice = Dice(0x4d59_5df4_d0f3_3173);
    let mut vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n");
    let mut all = BTreeSet::new();
    for number in 1..=2_000 {
        vcf.push_str(&dice.row(number));
        vcf.push('\n');
        all.insert(format!("r{number}"));
    }
    for _ in 0..25 {
        let line = dice.line(3);
        let kept = |line: &str| {
            let (out, _) = filter(&vcf, &["--no-lookup", "--filter", line]);
            assert_eq!(out.status.code(), Some(0), "{line}");
            (ids(&out), summary(&out)["rows_unknown"].as_u64().unwrap())
        };
        let (yes, unknown) = kept(&line);
        let (no, also_unknown) = kept(&format!("not ({line})"));
        assert_eq!(unknown, also_unknown, "{line}");
        let together: BTreeSet<_> = yes.iter().chain(&no).cloned().collect();
        assert_eq!(
            together.len(),
            yes.len() + no.len(),
            "{line} kept a row twice"
        );
        assert_eq!(together.len() as u64 + unknown, all.len() as u64, "{line}");
    }
}

/// Runs the reader and the filter directly, because starting the command this often takes too long.
#[test]
fn made_up_lines_and_rows_never_crash_and_every_allele_has_one_answer() {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let scraps = [
        "pass",
        "depth >= 20",
        "alt = A",
        "depth",
        "genotype",
        "alt",
        "and",
        "or",
        "not",
        "in",
        "(",
        ")",
        ",",
        "..",
        "=",
        "!=",
        "<",
        ">=",
        "20",
        "1e400",
        "'",
        "\"",
        "\\",
        "é",
        "\u{0}",
        "\n",
        " ",
        "het",
        "==",
        "&&",
        ".",
        "-",
    ];
    let mut readable = 0;
    for _ in 0..20_000 {
        let line: String = (0..dice.below(9))
            .map(|_| format!("{} ", dice.pick(&scraps)))
            .collect();
        match Filter::parse(&line, COLUMNS) {
            Ok(_) => readable += 1,
            Err(error) => {
                let end = error.position + error.length;
                assert!(
                    error.position >= 1 && end <= line.chars().count() + 2,
                    "{line:?}"
                );
                assert!(
                    error.message.ends_with('.') || error.message.ends_with('?'),
                    "{line:?}"
                );
            }
        }
    }
    assert!(readable > 100, "only {readable} lines could be read");

    for number in 1..=20_000 {
        let line = dice.line(4);
        let yes = Filter::parse(&line, COLUMNS).unwrap();
        let no = Filter::parse(&format!("not ({line})"), COLUMNS).unwrap();
        let alts = ["A", "A,C", "C,*,<DEL>"][number % 3];
        let text = dice.row(number).replace("\tA\t", &format!("\t{alts}\t"));
        let row = Row::parse(&text, number).unwrap();
        let answers = |filter| {
            let screened = RowFilter::new(filter, vec![0]).screen(&row).into_iter();
            screened.map(|allele| allele.outlook.settled().unwrap())
        };
        for (yes, no) in answers(yes).zip(answers(no)) {
            let expected = match yes {
                Answer::Yes => Answer::No,
                Answer::No => Answer::Yes,
                Answer::Unknown => Answer::Unknown,
            };
            assert_eq!(no, expected, "{line}\n{text}");
        }
        // A row cut off anywhere is read or refused.
        let cut = dice.below(text.len());
        drop(Row::parse(text.get(..cut).unwrap_or_default(), number));
    }
}

#[cfg(target_os = "linux")]
mod memory {
    use super::super::{HEADER, command};
    use std::{
        io::{BufRead, BufReader, Write},
        process::Stdio,
    };

    /// Peak memory in KiB, read when every row is out and the command still waits for more.
    fn peak(rows: usize) -> u64 {
        let mut child = command()
            .args([
                "--json",
                "vcf",
                "-",
                "--no-lookup",
                "--filter",
                "depth >= 20",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let feeder = std::thread::spawn(move || {
            let columns = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS";
            writeln!(stdin, "{HEADER}{columns}").unwrap();
            for row in 1..=rows {
                let depth = 19 + row % 2;
                writeln!(
                    stdin,
                    "chr1\t{row}\t.\tG\tA\t50\tPASS\t.\tGT:DP\t0/1:{depth}"
                )
                .unwrap();
            }
            stdin
        });
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert_eq!(lines.take(rows / 2).map(Result::unwrap).count(), rows / 2);
        let stdin = feeder.join().unwrap();
        let status = std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success(), "the run must finish");
        let line = status
            .lines()
            .find(|line| line.starts_with("VmHWM"))
            .unwrap();
        line.split_whitespace().nth(1).unwrap().parse().unwrap()
    }

    #[test]
    fn stays_flat_as_the_file_grows() {
        let (small, large) = (peak(10_000), peak(200_000));
        assert!(
            large < small + 2_048,
            "{small} KiB for 10,000 rows but {large} KiB for 200,000"
        );
    }
}
