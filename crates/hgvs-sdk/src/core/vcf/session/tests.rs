//! Made-up files, read in every way there is, must give the same values as the core's own reader.

use super::super::{AlleleValues, COLUMNS, Column, Header, Reading, Role, Row};
use super::kept::{Columns, Keep};
use super::scan::{Contents, Reader, Scan};
use super::text::Passage;
use flate2::{Compression, write::GzEncoder};
use std::io::Write;

/// A made-up sequence that is the same in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.roll(from.len())]
    }
}

const HEADER: &str =
    "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tone\ttwo\n";

/// Rows with every kind of value, and a few lines that can't be read.
fn rows(dice: &mut Dice, count: usize) -> String {
    let mut text = String::new();
    for number in 0..count {
        let line = match dice.roll(200) {
            0 => "chr1\tnot a number\t.\tA\tC\t.\t.\t.".to_owned(),
            1 => String::new(),
            2 => "chr1\t5".to_owned(),
            _ => {
                let chrom = dice.pick(&["chr1", "chr1", "chr1", "2", "chrM", "chrUn_1"]);
                let pos =
                    1 + number * 7 + dice.roll(7) + if dice.roll(500) == 0 { 1 << 40 } else { 0 };
                let id = dice.pick(&[
                    ".",
                    ".",
                    "rs12",
                    "rs012",
                    "rs+1",
                    "rs4294967295",
                    "rs4294967294",
                    "rs1;x",
                    "rs",
                    "",
                ]);
                let reference = dice.pick(&["A", "C", "G", "T", "a", "N", "ACGT", "TT"]);
                let alt = dice.pick(&[
                    "A",
                    "C",
                    "G",
                    "T",
                    "g",
                    ".",
                    "*",
                    "<DEL>",
                    "AC,T",
                    "C,G,TTT",
                    "A]chr2:5]",
                ]);
                let quality =
                    dice.pick(&[".", "50", "563.77", "0.1", "1e-5", "-0", "inf", "1e400"]);
                let filter = dice.pick(&["PASS", "PASS", ".", "q10;s50", "LowQual", ""]);
                let tail = match dice.roll(8) {
                    0 => String::new(),
                    1 => "\tGT".to_owned(),
                    2 => "\tDP:GQ\t5:9\t6:8".to_owned(),
                    _ => {
                        let mut sample = || {
                            let gt = dice
                                .pick(&["0/1", "1|1", "0/0", "./.", ".", "1/2", "0/9", "1", "x"]);
                            let depth = dice.roll(400);
                            let quality = dice.pick(&["99", ".", "20", "33.5"]);
                            let reads = [(); 4].map(|()| dice.roll(90).to_string());
                            let reads = reads[..1 + dice.roll(4)].join(",");
                            format!("{gt}:{depth}:{quality}:{reads}")
                        };
                        format!("\tGT:DP:GQ:AD\t{}\t{}", sample(), sample())
                    }
                };
                format!(
                    "{chrom}\t{pos}\t{id}\t{reference}\t{alt}\t{quality}\t{filter}\tX={number}{tail}"
                )
            }
        };
        text.push_str(&line);
        text.push('\n');
    }
    text
}

fn zip(text: &str, member: usize) -> Vec<u8> {
    let members = text.as_bytes().chunks(member).map(|part| {
        let mut zip = GzEncoder::new(Vec::new(), Compression::fast());
        zip.write_all(part).unwrap();
        zip.finish().unwrap()
    });
    members.flatten().collect()
}

/// Keeps the values of these samples.
struct Chosen(Keep);

impl Reader for Chosen {
    fn header(&mut self, _: &mut Header) -> Result<Keep, String> {
        Ok(self.0.clone())
    }

    fn row(&mut self, _: &Contents, _: &str) {}
}

fn scan(file: &[u8], piece: usize, keep: Keep, block: usize) -> Contents {
    let (mut scan, mut contents) = (Scan::new(), Contents::default());
    contents.columns = Columns::in_blocks_of(block);
    let mut choose = Chosen(keep);
    for bytes in file.chunks(piece) {
        assert_eq!(
            scan.at() as usize,
            bytes.as_ptr() as usize - file.as_ptr() as usize,
            "asks for the next bytes"
        );
        scan.feed(Some(bytes), &mut contents, &mut choose).unwrap();
    }
    scan.feed(None, &mut contents, &mut choose).unwrap();
    contents
}

/// The rows that the core can read, by their number in the file.
fn readable(text: &str) -> Vec<Row<'_>> {
    let lines = text.lines().skip(2).filter(|line| !line.trim().is_empty());
    lines
        .enumerate()
        .filter_map(|(place, line)| Row::parse(line, place + 1).ok())
        .collect()
}

#[test]
fn keeps_every_value_that_a_filter_can_name() {
    let mut dice = Dice(1);
    let text = format!("{HEADER}{}", rows(&mut dice, 6_000));
    for sample in [None, Some(0), Some(1)] {
        // Small blocks, so that rows end at many of their edges. All but the last are packed.
        let keep = Keep {
            own: sample,
            others: vec![1, 0],
        };
        let contents = scan(text.as_bytes(), 1 << 16, keep, 1_000);
        assert!(contents.columns.blocks() > 5, "there are many blocks");
        let mut place = (0, 0);
        for (number, row) in readable(&text).iter().enumerate() {
            let kept = contents.columns.row_from(place.0, place.1, number).unwrap();
            assert_eq!(
                contents.unreadable.number(number),
                row.number,
                "row {number}"
            );
            assert_eq!(
                kept.alleles.len(),
                row.alleles().count(),
                "row {}",
                row.number
            );
            for ((index, alt), allele) in kept
                .alleles
                .clone()
                .zip(row.alleles())
                .zip(row.with_sample(sample))
            {
                let found = contents.columns.allele(kept.block, index).unwrap();
                let values = &found;
                let readings = [
                    Reading::Depth,
                    Reading::GenotypeQuality,
                    Reading::Genotype,
                    Reading::AlleleFraction,
                    Reading::CallerFraction,
                    Reading::AltReads,
                ];
                let in_file = COLUMNS.iter().map(|column| column.id);
                let in_file = in_file.filter(|column| column.reply_field().is_none());
                let of = |(role, place)| readings.map(|reading| Column::At(role, place, reading));
                let others = [(Role::Father, 0), (Role::Mother, 1)]
                    .into_iter()
                    .flat_map(of);
                for column in in_file.chain(others) {
                    assert_eq!(
                        values.value(column),
                        allele.value(column),
                        "{column:?} of row {}",
                        row.number
                    );
                }
                assert_eq!(
                    values.is_carried(),
                    allele.is_carried(),
                    "row {}",
                    row.number
                );
                assert_eq!(
                    values.is_alternate(),
                    allele.is_alternate(),
                    "row {}",
                    row.number
                );
                assert_eq!(
                    found.row().lookup(alt, None),
                    row.lookup(alt, None),
                    "row {}",
                    row.number
                );
                assert_eq!(
                    contents.columns.row_of(kept.block, index).as_ref(),
                    Some(&kept),
                    "row {}",
                    row.number
                );
            }
            assert_eq!(
                contents.columns.row_at(number).as_ref(),
                Some(&kept),
                "row {}",
                row.number
            );
            place = (kept.block, kept.alleles.end);
        }
        assert_eq!(
            contents.columns.row_from(place.0, place.1, 0),
            None,
            "no row is left over"
        );
    }
}

#[test]
fn describes_the_lines_that_it_cannot_read() {
    let good = "chr1\t5\t.\tA\tC\t.\t.\t.";
    let text = format!("{HEADER}{good}\n\n\n{good}\nchr1\t0\t.\tA\tC\t.\t.\t.\n{good}\n\n");
    let contents = scan(text.as_bytes(), 50, Keep::default(), 1 << 16);
    let found = serde_json::to_value(&contents.unreadable).unwrap();
    let expected = serde_json::json!({"count": 2, "first": [
        {"line": 4, "reason": "Malformed VCF at row 2: unexpected blank line before end of file."},
        {"line": 7, "reason": "Malformed VCF at row 3: invalid position '0'."},
    ]});
    assert_eq!(found, expected);
    assert_eq!(contents.columns.rows(), 3);
    let numbers: Vec<_> = (0..3).map(|row| contents.unreadable.number(row)).collect();
    assert_eq!(numbers, [1, 2, 4]);
}

#[test]
fn reads_the_text_of_any_row_again() {
    let mut dice = Dice(2);
    let text = format!("{HEADER}{}", rows(&mut dice, 5_000));
    let lines: Vec<_> = text
        .lines()
        .skip(2)
        .filter(|line| Row::parse(line, 0).is_ok())
        .collect();
    let files = [
        ("plain", text.clone().into_bytes(), true),
        ("one member", zip(&text, usize::MAX), false),
        ("many members", zip(&text, 40_000), true),
    ];
    for (name, file, is_direct) in files {
        let contents = scan(&file, 10_000, Keep::default(), 1 << 16);
        assert_eq!(contents.places.is_direct(), is_direct, "{name}");
        for round in 0..40 {
            let mut wanted: Vec<_> = (0..1 + dice.roll(30))
                .map(|_| dice.roll(lines.len()))
                .collect();
            if round == 0 {
                wanted = vec![lines.len() - 1];
            }
            wanted.sort_unstable();
            wanted.dedup();
            let mut found = Vec::new();
            let mut read = 0;
            let mut passage =
                Passage::new(&contents.places, wanted.iter().copied().collect()).unwrap();
            while let Some(at) = passage.at() {
                let bytes = file.get(at as usize..).filter(|rest| !rest.is_empty());
                let bytes = bytes.map(|rest| &rest[..rest.len().min(1_000)]);
                read += bytes.map_or(0, <[u8]>::len);
                passage
                    .feed(&contents.places, bytes, |row, line| {
                        found.push((row, line.to_owned()))
                    })
                    .unwrap();
            }
            let expected: Vec<_> = wanted
                .iter()
                .map(|row| (*row, lines[*row].to_owned()))
                .collect();
            assert_eq!(found, expected, "{name}");
            assert!(
                round > 0 || !is_direct || read < 40_000,
                "{name}: read {read} bytes for one row"
            );
        }
    }
}

#[test]
fn toggling_left_out_by_share_never_rereads_the_file() {
    use super::ask::{Ask, Named};
    use super::{Asker, Session, Step};

    let vcf = format!(
        "##reference=GRCh38\n{HEADER}chr7\t100\tlong\tT\tTA\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:10:10,0:0.16\n\
         chr7\t200\tfound\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:20:10,10:0.5\n"
    );
    let bytes = vcf.as_bytes();
    let base: Ask = serde_json::from_value(serde_json::json!({
        "filter": "pass and allele_fraction >= 0.1",
        "roles": {"tumor": "two", "normal": "one"}
    }))
    .unwrap();
    let switched: Ask = serde_json::from_value(serde_json::json!({
        "filter": "pass and allele_fraction >= 0.1",
        "leftOutByShare": true,
        "roles": {"tumor": "two", "normal": "one"}
    }))
    .unwrap();
    let mut session = Session::new(bytes.len() as u64, Named::default(), base.clone()).unwrap();
    let drive = |session: &mut Session, allow_scan: bool| loop {
        match session.step() {
            Step::Idle => break,
            Step::Busy => {}
            Step::Read { from, to, why } => {
                assert!(
                    allow_scan || why != Asker::Scan,
                    "re-read the file while toggling leftOutByShare"
                );
                let slice = &bytes[from as usize..to as usize];
                session.feed(slice).unwrap();
            }
        }
    };
    drive(&mut session, true);
    assert!(session.is_read());
    for ask in [switched.clone(), base.clone(), switched] {
        session.ask(ask).unwrap();
        drive(&mut session, false);
        assert!(session.is_read());
    }
}
