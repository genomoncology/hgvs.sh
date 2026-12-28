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
    let lines = text.lines().skip(2);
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
            phase: None,
            caller: None,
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
    let expected = serde_json::json!({"count": 3, "first": [
        {"line": 4, "reason": "Malformed VCF at row 2: unexpected blank line before end of file."},
        {"line": 5, "reason": "Malformed VCF at row 3: unexpected blank line before end of file."},
        {"line": 7, "reason": "Malformed VCF at row 5: invalid position '0'."},
    ]});
    assert_eq!(found, expected);
    assert_eq!(contents.columns.rows(), 3);
    let numbers: Vec<_> = (0..3).map(|row| contents.unreadable.number(row)).collect();
    assert_eq!(numbers, [1, 4, 6]);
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

/// The results are put in order in parts, and that must give the order of all at once.
#[test]
fn sorts_many_rows_in_parts_as_all_at_once() {
    use super::super::SortOrder;
    use super::ask::{Ask, Named};
    use super::{Session, Step, View};

    let mut dice = Dice(140);
    let text = format!("{HEADER}{}", rows(&mut dice, 30_000));
    let bytes = text.as_bytes();
    for sort in ["depth desc", "chromosome desc, quality", "position"] {
        let ask = serde_json::json!({"sort": sort, "sample": "one", "columns": ["position"]});
        let ask: Ask = serde_json::from_value(ask).unwrap();
        let mut session = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
        let mut steps = 0;
        loop {
            match session.step() {
                Step::Idle => break,
                Step::Busy => steps += 1,
                Step::Read { from, to, .. } => {
                    session.feed(&bytes[from as usize..to as usize]).unwrap();
                }
            }
        }
        assert!(steps > 6, "all at once: {steps} steps");
        let order = SortOrder::parse(sort).unwrap();
        let rows = readable(&text);
        let mut expected: Vec<_> = rows
            .iter()
            .flat_map(|row| {
                row.alleles()
                    .enumerate()
                    .map(move |(at, alt)| (row, at, alt))
            })
            .map(|(row, at, alt)| (order.key(row, at, Some(0), None, None), row.number, alt))
            .collect();
        expected.sort_by(|one, other| order.compare(&one.0, &other.0));
        assert!(expected.len() > 30_000, "{}", expected.len());
        for from in [0, 20_000, expected.len() - 50] {
            let view = View {
                from,
                count: 50,
                noted: false,
            };
            while session.page(view).is_none() {
                if let Step::Read { from, to, .. } = session.step() {
                    session.feed(&bytes[from as usize..to as usize]).unwrap();
                }
            }
            let page = session.page(view).unwrap();
            let shown = page.entries.iter().map(|one| (one.row, one.alt.as_str()));
            let wanted = expected[from..from + 50].iter();
            assert!(
                shown.eq(wanted.map(|(_, row, alt)| (*row, *alt))),
                "{sort} from {from}"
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
        assert!(session.is_read(), "session stays read after toggle");
    }
}

mod question_tests {
    #[test]
    fn why_a_pending_sibling_does_not_hide_a_settled_allele() {
        let text = WHY
            .replace("G\tA\t30", "G\tA,T\t30")
            .replace("0/1:12", "1/2:12");
        let (_, answer) = explained(&text, "alt = A or gene = GXA", "1", None);
        let v = &answer.variants;
        assert_eq!(json!(v[0].answer), "listed");
        assert!(v[0].conditions.is_empty());
        assert_eq!(json!(v[1].answer), "waiting");
        assert_eq!(
            json!(v[1].conditions),
            json!([
                {"text":"alt = A","value":"T","why":"fails"},
                {"text":"gene = GXA","value":"","why":"waits"}
            ])
        );
        let (_, answer) = explained(WHY, "gq != missing", "1", None);
        assert_eq!(json!(answer.variants[0].conditions[0].why), "missing");
    }

    #[test]
    fn why_uses_one_transcript_and_counts_gene_matches_once_per_allele() {
        let mut text = WHY.lines().take(4).collect::<Vec<_>>().join("\n");
        let mut replies = json!({});
        for pos in 100..112 {
            text.push('\n');
            text.push_str(&WHY.lines().last().unwrap().replace("100", &pos.to_string()));
            replies[format!("chr1|{pos}|G|A")] = json!({
                "status":"ok","hgvs_g":format!("NC_000001.11:g.{pos}G>A"),"names_available":2,
                "names":[name_entry("GXA","NM_000001.1","missense"),name_entry("GXB","NM_000002.1","intronic")],
                "clinvar":{"status":"no_match"}
            });
        }
        let (_, answer) = explained(
            &text,
            "gene = GXA and consequence = intronic",
            "gxa",
            Some(replies),
        );
        assert_eq!(answer.more, 2);
        assert_eq!(answer.variants.len(), 10);
        for (i, v) in answer.variants.iter().enumerate() {
            assert_eq!(v.location.row, i + 1);
            assert_eq!(v.remaining, "gene = GXA");
            assert_eq!(
                json!(v.conditions),
                json!([{"text":"consequence = intronic","value":"missense","why":"fails"}])
            );
        }
    }

    fn explained(
        text: &str,
        filter: &str,
        asked: &str,
        replies: Option<Value>,
    ) -> (Session, super::super::Explanation) {
        let ask = serde_json::from_value(json!({"filter":filter,"columns":["position"]})).unwrap();
        let mut session = Session::new(text.len() as u64, Named::default(), ask).unwrap();
        drive_read(&mut session, text.as_bytes());
        if let Some(replies) = replies {
            drive_lookups(&mut session, text.as_bytes(), &replies);
        }
        let mut search = super::super::Search::new(asked).unwrap();
        loop {
            if let Some(answer) = session.why(&mut search) {
                return (session, answer);
            }
        }
    }

    const WHY: &str = concat!(
        "##fileformat=VCFv4.2\n##reference=GRCh38\n##PEDIGREE=<ID=K,Father=F,Mother=M>\n",
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\n",
        "chr1\t100\tv1\tG\tA\t30\tPASS\t.\tGT:DP\t0/1:12\t0/0:5\t0/1:20\n",
    );

    #[test]
    fn why_distinguishes_absence_from_missing_data() {
        let text = format!("{WHY}unreadable\n");
        let (_, absent) = explained(&text, "pass", "3", None);
        assert_eq!(absent.file_rows, Some(2));
        assert_eq!(json!(absent), json!({"asked":"3","variants":[],"near":[]}));
        let (_, unreadable) = explained(&text, "pass", "2", None);
        assert_eq!(unreadable.file_rows, None);
        for (gt, absent) in [("0/0", true), ("./.", false)] {
            let text = format!(
                "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\nchr1\t100\t.\tG\tA\t30\tPASS\t.\tGT\t{gt}\n"
            );
            let (_, found) = explained(&text, "gene = GXA", "1", None);
            assert_eq!(found.variants[0].not_carried, absent, "{found:?}");
        }
    }

    #[test]
    fn why_each_condition() {
        let (_, answer) = explained(
            WHY,
            "pass and (quality  > 40 or chromosome in (2, X)) and not genotype = het and gq >= 10",
            "1:100 G>A",
            None,
        );
        let v = &answer.variants[0];
        assert_eq!(
            json!(v.conditions),
            json!([
                {"text":"quality  > 40","value":"30","why":"fails"},
                {"text":"chromosome in (2, X)","value":"1","why":"fails"},
                {"text":"not genotype = het","value":"het","why":"fails"},
                {"text":"gq >= 10","value":"","why":"missing"}
            ])
        );
        assert_eq!(v.remaining, "pass");
        for (filter, expected) in [
            ("new_in_child", "no"),
            (
                "genotype = any and (father.genotype = het and mother.genotype = het)",
                "ref",
            ),
            ("two_hits", "no"),
        ] {
            let replies = json!({"chr1|100|G|A":{"status":"ok","hgvs_g":"NC_000001.11:g.100G>A","names_available":1,"names":[name_entry("GXA","NM_000001.1","missense")],"clinvar":{"status":"no_match"}}});
            let (_, answer) = explained(WHY, filter, "1", Some(replies));
            let v = &answer.variants[0];
            assert_eq!(v.conditions[0].value, expected, "{filter}");
            assert_eq!(json!(v.answer), "hidden");
        }
        let (_, answer) = explained(WHY, "gene = GXA", "1", None);
        assert_eq!(json!(answer.variants[0].answer), "waiting");
        assert_eq!(json!(answer.variants[0].conditions[0].why), "waits");
    }

    #[test]
    fn why_agrees_with_the_list_before_and_after_removal() {
        let mut dice = Dice(153);
        for _ in 0..2000 {
            let text = WHY
                .replace(
                    "30\tPASS",
                    &format!("{}\t{}", dice.roll(80), dice.pick(&["PASS", "Low", "."])),
                )
                .replace("0/1:12", &format!("0/1:{}", dice.roll(50)));
            let mut part = || {
                dice.pick(&[
                    "pass",
                    "not pass",
                    "depth >= 20",
                    "quality < 40",
                    "gq = missing",
                    "gq > 10",
                    "chromosome != X",
                    "not (depth < 10 or pass)",
                ])
            };
            let filter = format!(
                "{} and (({} and {}) or {}) and {}",
                part(),
                part(),
                part(),
                part(),
                part()
            );
            let (session, answer) = explained(&text, &filter, "1", None);
            let v = &answer.variants[0];
            assert_eq!(
                session.progress().unwrap().listed == 1,
                v.conditions.is_empty(),
                "{filter}"
            );
            let (after, _) = explained(&text, &v.remaining, "1", None);
            assert_eq!(
                after.progress().unwrap().listed,
                1,
                "{filter} -> {}",
                v.remaining
            );
        }
    }

    use super::super::ask::{Ask, Named};
    use super::super::counts::{Count, Wish as CountsWish};
    use super::super::diagram::{DiagramKind, DiagramWho};
    use super::super::replies::Answered;
    use super::super::{Choices, ChoicesWish, Fault, Session, Step, View};
    use super::Dice;
    use serde_json::{Map, Value, json};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn drive_read(session: &mut Session, bytes: &[u8]) {
        loop {
            match session.step() {
                Step::Idle => break,
                Step::Busy => {}
                Step::Read { from, to, .. } => {
                    session.feed(&bytes[from as usize..to as usize]).unwrap();
                }
            }
        }
    }

    fn choices(session: &mut Session, bytes: &[u8], field: &str) -> Result<Choices, Fault> {
        let wish: ChoicesWish = serde_json::from_value(json!({"field": field})).unwrap();
        assert!(session.choices(wish.clone())?.is_none());
        drive_read(session, bytes);
        Ok(session.choices(wish)?.unwrap())
    }

    #[test]
    fn choices_need_the_same_sample_as_a_filter() {
        let text = format!(
            "{}1\t10\t.\tG\tA\t.\tPASS\t.\tGT\t./.\t0/1\n",
            super::HEADER
        );
        let bytes = text.as_bytes();
        let ask = serde_json::from_value(json!({"columns": ["position"]})).unwrap();
        let mut session = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
        drive_read(&mut session, bytes);
        for name in [
            "genotype",
            "depth",
            "gq",
            "alt_reads",
            "allele_fraction",
            "caller_fraction",
        ] {
            let fault = choices(&mut session, bytes, name).unwrap_err();
            let filter = format!("{name} = missing");
            let counted = run_counts(&mut session, bytes, vec![filter], &Value::Null);
            assert_eq!(fault.code, "sample_needed");
            assert_eq!(json!(fault), counted[0]["fault"]);
            assert_eq!(json!(fault)["samples"], json!(["one", "two"]));
        }
        for (sample, missing) in [("one", 1), ("two", 0)] {
            let ask =
                serde_json::from_value(json!({"sample": sample, "columns": ["position"]})).unwrap();
            session.ask(ask).unwrap();
            drive_read(&mut session, bytes);
            let found = choices(&mut session, bytes, "Genotype").unwrap();
            assert_eq!(found.missing, Some(missing));
            if sample == "two" {
                assert_eq!(found.values[0].value, "het");
                assert_eq!(found.values[0].count, Some(1));
            }
        }
    }

    #[test]
    fn choices_list_what_each_file_filter_finds() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/files");
        let questions: Value =
            serde_json::from_slice(&fs::read(dir.join("questions.json")).unwrap()).unwrap();
        let mut fields = questions["fields"]
            .as_object()
            .unwrap()
            .values()
            .flat_map(|group| group.as_array().unwrap())
            .map(|name| name.as_str().unwrap())
            .collect::<Vec<_>>();
        let mut known = super::COLUMNS
            .iter()
            .filter(|f| !f.id.two_hits())
            .map(|f| f.name)
            .collect::<Vec<_>>();
        fields.sort_unstable();
        known.sort_unstable();
        assert_eq!(fields, known);
        for case in questions["menus"].as_array().unwrap() {
            let file = case["folder"].as_str().unwrap();
            let sample = case["sample"].as_str();
            let with_ped = case["ped"] == true;
            let folder = dir.join(file);
            let bytes = fs::read(folder.join("variants.vcf")).unwrap();
            let ped = with_ped.then(|| fs::read_to_string(folder.join("family.ped")).unwrap());
            let ask: Ask = serde_json::from_value(json!({
                "ped": ped, "sample": sample, "columns": ["id", "alt"]
            }))
            .unwrap();
            let mut session =
                Session::new(bytes.len() as u64, Named::default(), ask.clone()).unwrap();
            for field in super::COLUMNS
                .iter()
                .filter(|f| f.id.reply_field().is_none())
            {
                session.ask(ask.clone()).unwrap();
                drive_read(&mut session, &bytes);
                let name = field.name;
                let label = format!("{file} ped={with_ped} {sample:?} {name}");
                let found = choices(&mut session, &bytes, name);
                let family = matches!(field.id, super::Column::Family(_));
                if let Some(code) = case["familyError"].as_str().filter(|_| family).or_else(|| {
                    case["sampleError"]
                        .as_str()
                        .filter(|_| field.id.is_sample())
                }) {
                    assert_eq!(found.unwrap_err().code, code, "{label}");
                    continue;
                }
                let found = found.unwrap();
                if family {
                    assert!(!found.values.is_empty(), "{label}: {found:?}");
                }
                assert_eq!(found.more, 0);
                let picks = found.values.iter().map(|choice| {
                    let filter = match choice.value.as_str() {
                        "yes" => name.to_owned(),
                        "no" => format!("not {name}"),
                        value => format!("{name} = {value:?}"),
                    };
                    (filter, choice.count)
                });
                for (filter, count) in picks.chain([(format!("{name} = missing"), found.missing)]) {
                    let mut question = ask.clone();
                    question.filter = Some(filter.clone());
                    session.ask(question).unwrap();
                    drive_read(&mut session, &bytes);
                    let page = session
                        .page(View {
                            count: 100,
                            ..View::default()
                        })
                        .unwrap();
                    assert_eq!(count, Some(page.entries.len()), "{label}: {filter}");
                }
            }
        }
    }

    #[test]
    fn blank_rows_cannot_take_the_next_records_note() {
        let after = "1\t20\tsecond\tG\tA,C\t.\tPASS\t.";
        let text = format!(
            "{}1\t10\tfirst\tG\tA\t.\tPASS\t.\r\n \r\n{after}\r\n\n",
            super::HEADER
        );
        let ask: Ask = serde_json::from_value(json!({"columns": ["row", "id", "alt"]})).unwrap();
        for bytes in [text.as_bytes().to_vec(), super::zip(&text, 17)] {
            let mut session =
                Session::new(bytes.len() as u64, Named::default(), ask.clone()).unwrap();
            drive_read(&mut session, &bytes);
            assert!(session.line(2).is_err());
            assert!(session.set_note(2, "A", "wrong").is_err());
            assert_eq!(session.line(3).unwrap(), Some(after));
            session.set_note(3, "C", "confirm").unwrap();
            let page = session
                .page(View {
                    count: 10,
                    ..View::default()
                })
                .unwrap();
            assert_eq!(json!(page.entries[2].lines), json!([["3", "second", "C"]]));
            let rows: Vec<_> = page
                .entries
                .iter()
                .map(|e| (e.row, e.alt.as_str(), e.note.as_str()))
                .collect();
            assert_eq!(rows, [(1, "A", ""), (3, "A", ""), (3, "C", "confirm")]);
        }
    }

    fn drive_lookups(session: &mut Session, bytes: &[u8], replies: &Value) {
        loop {
            drive_read(session, bytes);
            let Some(batch) = session.next_lookup(Some(200), 0) else {
                break;
            };
            let req: Value = serde_json::from_str(&batch.body).unwrap();
            let assembly = req["assembly"].as_str().unwrap_or("GRCh38");
            let wants_gnomad = req["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|f| f.as_str().is_some_and(|s| s.starts_with("gnomad")));
            let results: Vec<Value> = req["variants"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| {
                    let input = v.as_str().unwrap();
                    let key = input.strip_suffix(&format!("|{assembly}")).unwrap_or(input);
                    let mut row = replies
                        .get(key)
                        .cloned()
                        .unwrap_or_else(|| panic!("missing invented reply for {key}"));
                    row["input"] = json!(input);
                    if row["status"] == "ok" && !wants_gnomad {
                        row.as_object_mut().unwrap().remove("gnomad");
                    }
                    row
                })
                .collect();
            let mut releases = Map::new();
            releases.insert("names".into(), json!("test"));
            releases.insert("clinvar".into(), json!("test"));
            if wants_gnomad {
                releases.insert("gnomad".into(), json!("test"));
            }
            let body =
                json!({"assembly": assembly, "releases": releases, "results": results}).to_string();
            session
                .receive(
                    batch.id,
                    &Answered {
                        status: 200,
                        body: &body,
                        wait: None,
                    },
                    0,
                )
                .unwrap();
            assert!(
                session.progress().unwrap().held.is_none(),
                "reply rejected/held: {:?}",
                session.progress().unwrap().held
            );
        }
    }

    fn run_diagram(
        session: &mut Session,
        bytes: &[u8],
        kind: DiagramKind,
        within: Option<String>,
        replies: &Value,
    ) -> Value {
        run_diagram_who(session, bytes, kind, within, None, replies)
    }

    fn run_diagram_who(
        session: &mut Session,
        bytes: &[u8],
        kind: DiagramKind,
        within: Option<String>,
        who: Option<DiagramWho>,
        replies: &Value,
    ) -> Value {
        for _ in 0..32 {
            if let Some(found) = session.diagram(kind, within.clone(), who).unwrap() {
                let value = serde_json::to_value(&found).unwrap();
                if value.get("soFar").is_none() {
                    return value;
                }
                assert!(
                    value["toLookUp"].as_u64().unwrap() > 0,
                    "waiting diagram must report toLookUp > 0"
                );
                assert!(
                    session.progress().unwrap().counts_to_look_up > 0,
                    "progress must report counts_to_look_up while waiting"
                );
                drive_lookups(session, bytes, replies);
                continue;
            }
            drive_read(session, bytes);
        }
        panic!("diagram {kind:?} did not settle within 32 rounds");
    }

    fn run_counts(
        session: &mut Session,
        bytes: &[u8],
        filters: Vec<String>,
        replies: &Value,
    ) -> Vec<Value> {
        let wish: CountsWish = serde_json::from_value(json!({ "filters": filters })).unwrap();
        for _ in 0..32 {
            if let Some(found) = session.counts(wish.clone()).unwrap() {
                let waiting = found.iter().any(|c| matches!(c, Count::Waiting { .. }));
                if !waiting {
                    return serde_json::to_value(&found)
                        .unwrap()
                        .as_array()
                        .unwrap()
                        .clone();
                }
                drive_lookups(session, bytes, replies);
                continue;
            }
            drive_read(session, bytes);
        }
        panic!("counts did not settle within 32 rounds");
    }

    fn collect_filter_checks(answer: &Value) -> Vec<(String, u64)> {
        let mut checks = Vec::new();
        for list in ["parts", "bars"] {
            for item in answer[list].as_array().into_iter().flatten() {
                checks.push((
                    item["filter"].as_str().unwrap().to_owned(),
                    item["count"].as_u64().unwrap(),
                ));
            }
        }
        for extra in [
            "whole",
            "unsettled",
            "none",
            "passedTumorOnly",
            "total",
            "notCounted",
            "unknown",
        ] {
            if let Some(item) = answer.get(extra).filter(|v| v.is_object()) {
                checks.push((
                    item["filter"].as_str().unwrap().to_owned(),
                    item["count"].as_u64().unwrap(),
                ));
            }
        }
        for q in answer["questions"].as_array().into_iter().flatten() {
            for (fk, ck) in [
                ("filter", "count"),
                ("wellReadFilter", "wellRead"),
                ("notWellReadFilter", "notWellRead"),
                ("withoutAReadingFilter", "withoutAReading"),
                ("unknownFilter", "unknown"),
            ] {
                checks.push((q[fk].as_str().unwrap().to_owned(), q[ck].as_u64().unwrap()));
            }
        }
        checks
    }

    fn run_one_conformance_case(
        vcf: &str,
        ped: Option<&str>,
        replies: &Value,
        suite: &Value,
        case: &Value,
        label: &str,
    ) {
        let mut ask = Map::new();
        if let Some(p) = ped {
            ask.insert("ped".into(), json!(p));
        }
        for key in ["roles", "sample", "transcripts"] {
            if !case[key].is_null() {
                ask.insert(key.into(), case[key].clone());
            } else if !suite[key].is_null() {
                ask.insert(key.into(), suite[key].clone());
            }
        }
        ask.insert("columns".into(), json!(["chromosome", "position", "alt"]));
        let named = Named {
            assembly: case["assembly"]
                .as_str()
                .or_else(|| suite["assembly"].as_str())
                .map(str::to_owned),
            over_header: false,
        };
        let parsed_ask: Ask = serde_json::from_value(Value::Object(ask)).unwrap();
        let bytes = vcf.as_bytes();
        let mut session = Session::new(bytes.len() as u64, named, parsed_ask).unwrap();
        drive_read(&mut session, bytes);
        let before_results = session.progress().unwrap().results;
        let before_page = serde_json::to_value(
            session
                .page(View {
                    from: 0,
                    count: 50,
                    noted: false,
                })
                .unwrap(),
        )
        .unwrap();

        let kind: DiagramKind = serde_json::from_value(case["kind"].clone()).unwrap();
        let within = case["within"].as_str().map(str::to_owned);
        let who: Option<DiagramWho> = case
            .get("who")
            .filter(|v| !v.is_null())
            .map(|v| serde_json::from_value(v.clone()).unwrap());
        let check_undisturbed = |s: &mut Session| {
            assert_eq!(
                s.progress().unwrap().results,
                before_results,
                "{label}: progress disturbed"
            );
            let page = serde_json::to_value(
                s.page(View {
                    from: 0,
                    count: 50,
                    noted: false,
                })
                .unwrap(),
            )
            .unwrap();
            assert_eq!(page, before_page, "{label}: page disturbed");
        };
        if let Some(want_err) = case.get("expectedError") {
            let err = session
                .diagram(kind, within, who)
                .expect_err("expected refusal");
            let actual_err = serde_json::to_value(&err).unwrap();
            assert_eq!(
                actual_err["code"], want_err["code"],
                "{label}: {actual_err}"
            );
            assert_eq!(
                actual_err["why"]["code"], want_err["why"],
                "{label}: {actual_err}"
            );
            check_undisturbed(&mut session);
            return;
        }
        let actual = run_diagram_who(&mut session, bytes, kind, within, who, replies);
        assert_eq!(actual, case["expected"], "{label}: engine answer differs");
        check_undisturbed(&mut session);

        let checks = collect_filter_checks(&actual);
        let filters: Vec<String> = checks.iter().map(|(f, _)| f.clone()).collect();
        let counted = run_counts(&mut session, bytes, filters, replies);
        for ((line, expected), found) in checks.iter().zip(&counted) {
            assert_eq!(
                found["results"].as_u64().unwrap(),
                *expected,
                "{label}: filter `{line}`"
            );
        }
    }

    #[test]
    fn conformance_files_match_in_engine() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/files");
        let mut folders: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        folders.sort();
        assert!(!folders.is_empty(), "conformance/files/ must not be empty");
        for folder in folders {
            let suite: Value =
                serde_json::from_str(&fs::read_to_string(folder.join("cases.json")).unwrap())
                    .unwrap();
            let vcf = fs::read_to_string(folder.join(suite["file"].as_str().unwrap())).unwrap();
            let replies = suite["replies"]
                .as_str()
                .map(|n| {
                    serde_json::from_str::<Value>(&fs::read_to_string(folder.join(n)).unwrap())
                        .unwrap()
                })
                .unwrap_or_else(|| json!({}));
            let name = folder.file_name().unwrap().to_string_lossy();
            for case in suite["cases"].as_array().unwrap() {
                let ped_name = case
                    .as_object()
                    .and_then(|obj| obj.get("ped"))
                    .unwrap_or(&suite["ped"])
                    .as_str();
                let ped = ped_name.map(|n| fs::read_to_string(folder.join(n)).unwrap());
                let label = format!("{name} :: {}", case["name"].as_str().unwrap());
                run_one_conformance_case(&vcf, ped.as_deref(), &replies, &suite, case, &label);
            }
        }
    }

    fn random_sample(dice: &mut Dice, multi: bool) -> String {
        let gt = if multi {
            dice.pick(&[
                "0/0", "0/1", "0/2", "1/2", "1/1", "2/2", "./.", "./1", "0|1", "1",
            ])
        } else {
            dice.pick(&["0/0", "0/1", "1/1", "0|1", "1", "0", "./.", "./1", "0/0"])
        };
        match dice.roll(12) {
            0 => format!("{gt}:0:0:{}", if multi { "0,0,0" } else { "0,0" }),
            1 => format!("{gt}:.:.:{}", if multi { "20,20,0" } else { "20,20" }),
            2 if !multi => format!(
                "{gt}:30:99:.:{}",
                dice.pick(&["0.0", "0.004", "0.005", "0.245", "0.445", "0.645", "0.9"])
            ),
            _ => {
                let dp = dice.pick(&["5", "10", "20", "40", "200", "250"]);
                let gq = dice.pick(&["9", "19", "20", "99", "."]);
                let ad = if multi {
                    dice.pick(&["40,0,0", "20,20,0", "0,10,30", "10,15,15", "0,0,0"])
                } else {
                    dice.pick(&[
                        "40,0", "249,1", "199,1", "152,49", "151,49", "111,89", "71,129", "20,20",
                        "0,40", "0,0",
                    ])
                };
                format!("{gt}:{dp}:{gq}:{ad}:.")
            }
        }
    }

    fn make_family_vcf(dice: &mut Dice) -> (String, String, Option<String>) {
        let sex = dice.pick(&["1", "2", "0"]);
        let build = dice.pick(&["##reference=GRCh38\n", "##reference=GRCh37\n", ""]);
        let has_other = dice.roll(3) == 0;
        let samples = if has_other {
            "KID\tDAD\tMUM\tOTHER"
        } else {
            "KID\tDAD\tMUM"
        };
        let ped = format!("F\tKID\tDAD\tMUM\t{sex}\t2\nF\tDAD\t0\t0\t1\t1\nF\tMUM\t0\t0\t2\t1\n");
        let mut vcf = format!(
            "##fileformat=VCFv4.2\n{build}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\t{samples}\n"
        );
        let rows = 6 + dice.roll(5);
        for n in 0..rows {
            let (chrom, pos) = match dice.roll(7) {
                0 => ("chrX", 100_000 + n * 10),
                1 => ("chrX", 50_000_000 + n * 10),
                2 => ("chrX", 155_800_000 + n * 10),
                3 => ("chrY", 5_000_000 + n * 10),
                4 => ("chrM", 3243 + n * 10),
                _ => ("chr1", 100 + n * 200),
            };
            let alt = match dice.roll(10) {
                0 => "C,G",
                1 => "*",
                2 => ".",
                _ => "A",
            };
            let multi = alt == "C,G";
            let flt = dice.pick(&["PASS", "PASS", "LowQual", "."]);
            let (kid, dad, mum) = if has_other && dice.roll(4) == 0 && !multi {
                (
                    "0/0:40:99:40,0:.".into(),
                    "0/0:40:99:40,0:.".into(),
                    "0/0:40:99:40,0:.".into(),
                )
            } else {
                (
                    random_sample(dice, multi),
                    random_sample(dice, multi),
                    random_sample(dice, multi),
                )
            };
            let extra = if has_other {
                format!("\t{}", random_sample(dice, multi))
            } else {
                String::new()
            };
            vcf.push_str(&format!(
                "{chrom}\t{pos}\t.\tG\t{alt}\t50\t{flt}\t.\tGT:DP:GQ:AD:AF\t{kid}\t{dad}\t{mum}{extra}\n"
            ));
        }
        let within = match dice.roll(5) {
            0 => Some("pass".into()),
            1 => Some("depth >= 10".into()),
            2 => Some("position >= 500".into()),
            3 => Some("child.genotype in (het, hom)".into()),
            _ => None,
        };
        (vcf, ped, within)
    }

    fn check_family_against_filters(
        session: &mut Session,
        bytes: &[u8],
        ped: &str,
        within: Option<String>,
        deep: bool,
        index: usize,
    ) {
        let empty = json!({});
        let fam = run_diagram(session, bytes, DiagramKind::Family, within.clone(), &empty);
        let shares = run_diagram(session, bytes, DiagramKind::Shares, within.clone(), &empty);

        let carried_within = match &within {
            Some(w) => format!("({w}) and (child.genotype in (het, hom))"),
            None => "child.genotype in (het, hom)".to_owned(),
        };
        let mut checks = vec![
            (within.clone().unwrap_or_default(), 0u64),
            (carried_within, 0u64),
        ];
        checks.extend(collect_filter_checks(&fam));
        checks.extend(collect_filter_checks(&shares));
        let filters: Vec<String> = checks.iter().map(|(f, _)| f.clone()).collect();
        let counted = run_counts(session, bytes, filters, &empty);
        let total = counted[0]["results"].as_u64().unwrap();
        let carried_total = counted[1]["results"].as_u64().unwrap();

        let part_sum: u64 = fam["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["count"].as_u64().unwrap())
            .sum();
        let unsettled = fam["unsettled"]["count"].as_u64().unwrap();
        let none = fam["none"]["count"].as_u64().unwrap();
        assert_eq!(
            part_sum + unsettled + none,
            total,
            "family {index}: circles sum to total"
        );

        let bar_sum: u64 = shares["bars"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["count"].as_u64().unwrap())
            .sum();
        let not_counted = shares["notCounted"]["count"].as_u64().unwrap();
        assert_eq!(shares["sample"], "KID", "family {index}: share sample");
        assert_eq!(
            shares["total"]["count"].as_u64().unwrap(),
            carried_total,
            "family {index}: share total matches focal carried count"
        );
        assert_eq!(
            bar_sum + not_counted,
            carried_total,
            "family {index}: share bars sum to focal carried total"
        );

        for ((line, expected), found) in checks[2..].iter().zip(&counted[2..]) {
            assert_eq!(
                found["results"].as_u64().unwrap(),
                *expected,
                "family {index}: filter `{line}`"
            );
        }
        let qs = fam["questions"].as_array().unwrap();
        for (qi, q) in qs.iter().enumerate() {
            let count = q["count"].as_u64().unwrap();
            let wr = q["wellRead"].as_u64().unwrap();
            let nwr = q["notWellRead"].as_u64().unwrap();
            let wor = q["withoutAReading"].as_u64().unwrap();
            let unk = q["unknown"].as_u64().unwrap();
            assert_eq!(wr + nwr + wor, count, "family {index} q{qi}: reading split");
            for (field, want) in [
                ("byPart", count),
                ("wellReadByPart", wr),
                ("unknownByPart", unk),
            ] {
                let s: u64 = q[field]
                    .as_object()
                    .unwrap()
                    .values()
                    .map(|v| v.as_u64().unwrap())
                    .sum();
                assert_eq!(s, want, "family {index} q{qi}: {field} sum");
            }
            if within.is_none() {
                let q_count = &counted[2 + 10 + qi * 5];
                assert_eq!(
                    q_count["unknown"].as_u64().unwrap(),
                    unk,
                    "family {index} q{qi}: unknown"
                );
            }
        }
        if deep {
            check_by_part_and_ask(session, bytes, ped, &fam, &shares, index);
        }
    }

    fn check_by_part_and_ask(
        session: &mut Session,
        bytes: &[u8],
        ped: &str,
        fam: &Value,
        shares: &Value,
        index: usize,
    ) {
        let mut part_filters: Vec<(&str, &str)> = fam["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["id"].as_str().unwrap(), p["filter"].as_str().unwrap()))
            .collect();
        part_filters.push(("unsettled", fam["unsettled"]["filter"].as_str().unwrap()));
        part_filters.push(("none", fam["none"]["filter"].as_str().unwrap()));
        let mut pair_checks = Vec::new();
        for q in fam["questions"].as_array().unwrap() {
            let qf = q["filter"].as_str().unwrap();
            let wrf = q["wellReadFilter"].as_str().unwrap();
            for &(pid, pf) in &part_filters {
                let by = q["byPart"].get(pid).and_then(Value::as_u64).unwrap_or(0);
                let wr = q["wellReadByPart"]
                    .get(pid)
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if by > 0 || wr > 0 {
                    pair_checks.push((format!("({pf}) and ({qf})"), by));
                    pair_checks.push((format!("({pf}) and ({wrf})"), wr));
                }
            }
        }
        if !pair_checks.is_empty() {
            let filters: Vec<String> = pair_checks.iter().map(|(f, _)| f.clone()).collect();
            let got = run_counts(session, bytes, filters, &json!({}));
            for ((line, want), found) in pair_checks.iter().zip(&got) {
                assert_eq!(
                    found["results"].as_u64().unwrap(),
                    *want,
                    "family {index}: `{line}`"
                );
            }
        }
        // Also verify directly through `Session::ask` for one circle part and one share bar.
        let part0 = &fam["parts"][0];
        let bar1 = &shares["bars"][1];
        for slice in [part0, bar1] {
            let ask: Ask = serde_json::from_value(json!({
                "ped": ped,
                "filter": slice["filter"],
                "columns": ["position"]
            }))
            .unwrap();
            session.ask(ask).unwrap();
            drive_read(session, bytes);
            assert_eq!(
                session.progress().unwrap().results as u64,
                slice["count"].as_u64().unwrap(),
                "family {index}: ask matches `{}`",
                slice["filter"]
            );
        }
    }

    #[test]
    fn ten_thousand_made_up_families_match_every_filter_line() {
        let mut dice = Dice(114);
        for index in 0..10_000 {
            let (vcf, ped, within) = make_family_vcf(&mut dice);
            let bytes = vcf.as_bytes();
            let ask: Ask =
                serde_json::from_value(json!({ "ped": ped, "columns": ["position"] })).unwrap();
            let mut session = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
            drive_read(&mut session, bytes);
            check_family_against_filters(&mut session, bytes, &ped, within, index % 50 == 0, index);
        }
    }

    fn gnomad_seen(ac: u64, an: u64, freq: f64) -> Value {
        let grp = json!({
            "group": "nfe", "allele_count": ac, "allele_number": an,
            "frequency": freq, "homozygotes": 0
        });
        json!({
            "status": if ac > 0 { "seen" } else { "zero" },
            "allele_count": ac, "allele_number": an, "frequency": freq, "homozygotes": 0,
            "highest": if ac > 0 { grp.clone() } else { Value::Null },
            "groups": [grp], "warnings": []
        })
    }

    fn name_entry(gene: &str, tx: &str, csq: &str) -> Value {
        let kind = if tx.starts_with("NR_") { "n" } else { "c" };
        json!({
            "gene": gene, "transcript": tx, "canonical": true,
            "hgvs_c": format!("{tx}:{kind}.10G>A"), "consequence": csq,
            "catalog": "refseq", "strand": "+",
            "location": {"region": "exon", "number": 1, "total": 9}
        })
    }

    fn make_effects_reply(dice: &mut Dice, pos: usize) -> Value {
        let gnomad = match dice.roll(5) {
            0 => gnomad_seen(5, 10_000, 0.0005),
            1 => gnomad_seen(500, 10_000, 0.05),
            2 => gnomad_seen(25, 500, 0.05),
            3 => gnomad_seen(0, 10_000, 0.0),
            _ => json!({"status": "not_covered", "reason": "low coverage"}),
        };
        let hgvs_g = format!("NC_000001.11:g.{pos}G>A");
        match dice.roll(10) {
            0 => {
                json!({"status": "error", "error": {"code": "reference_mismatch", "message": "bad ref"}})
            }
            1 => json!({
                "status": "ok", "hgvs_g": hgvs_g, "names_available": 0, "names": [],
                "clinvar": {"status": "no_match"}, "gnomad": gnomad
            }),
            2 => json!({
                "status": "ok", "hgvs_g": hgvs_g, "names_available": 2,
                "names": [
                    name_entry("BRCA1", "NM_007294.4", "missense"),
                    name_entry("NBR2", "NR_002970.2", "intronic")
                ],
                "clinvar": {"status": "no_match"}, "gnomad": gnomad
            }),
            _ => {
                let csq = dice.pick(&[
                    "missense",
                    "Missense",
                    "frameshift",
                    "nonsense",
                    "splice_donor",
                    "SPLICE_DONOR",
                    "splice_acceptor",
                    "splice_region",
                    "synonymous",
                    "intronic",
                    "Intronic",
                    "start_codon",
                ]);
                let names = if dice.roll(5) == 0 {
                    vec![
                        name_entry(&format!("G{pos}"), "NM_000001.1", csq),
                        name_entry(&format!("G{pos}B"), "NM_000001.2", csq),
                    ]
                } else {
                    vec![name_entry(&format!("G{pos}"), "NM_000001.1", csq)]
                };
                json!({
                    "status": "ok", "hgvs_g": hgvs_g, "names_available": names.len(),
                    "names": names,
                    "clinvar": {"status": "no_match"}, "gnomad": gnomad
                })
            }
        }
    }

    #[test]
    fn made_up_tumor_normal_match_every_filter_line() {
        let mut dice = Dice(214);
        let empty = json!({});
        for i in 0..300 {
            let cols = if i % 2 == 0 { "N1\tT1" } else { "T1\tN1" };
            let mut vcf = format!(
                "##fileformat=VCFv4.2\n##reference=GRCh38\n##tumor_sample=T1\n##normal_sample=N1\n\
                 #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\t{cols}\n"
            );
            for n in 0..8 {
                let alt = if dice.roll(6) == 0 { "C,G" } else { "A" };
                let multi = alt == "C,G";
                let flt = dice.pick(&["PASS", "PASS", "weak"]);
                let (a, b) = (
                    random_sample(&mut dice, multi),
                    random_sample(&mut dice, multi),
                );
                vcf.push_str(&format!(
                    "chr7\t{}\t.\tG\t{alt}\t.\t{flt}\t.\tGT:DP:GQ:AD:AF\t{a}\t{b}\n",
                    100 + n * 50
                ));
            }
            let within = match i % 3 {
                0 => None,
                1 => Some("pass".into()),
                _ => Some("tumor.genotype in (het, hom)".into()),
            };
            let bytes = vcf.as_bytes();
            let ask: Ask = serde_json::from_value(json!({"columns": ["position"]})).unwrap();
            let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
            drive_read(&mut s, bytes);
            let tn = run_diagram(
                &mut s,
                bytes,
                DiagramKind::TumorNormal,
                within.clone(),
                &empty,
            );
            let sh = run_diagram(&mut s, bytes, DiagramKind::Shares, within.clone(), &empty);
            let carried_within = match &within {
                Some(w) => format!("({w}) and (tumor.genotype in (het, hom))"),
                None => "tumor.genotype in (het, hom)".to_owned(),
            };
            let mut checks = vec![(within.unwrap_or_default(), 0), (carried_within, 0)];
            checks.extend(collect_filter_checks(&tn));
            checks.extend(collect_filter_checks(&sh));
            let got = run_counts(
                &mut s,
                bytes,
                checks.iter().map(|(f, _)| f.clone()).collect(),
                &empty,
            );
            let total = got[0]["results"].as_u64().unwrap();
            let carried_total = got[1]["results"].as_u64().unwrap();
            let psum: u64 = tn["parts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["count"].as_u64().unwrap())
                .sum();
            assert_eq!(
                psum + tn["unsettled"]["count"].as_u64().unwrap()
                    + tn["none"]["count"].as_u64().unwrap(),
                total,
                "tn {i}: sum"
            );
            let bsum: u64 = sh["bars"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b["count"].as_u64().unwrap())
                .sum();
            assert_eq!(sh["sample"], "T1", "tn {i}: sample");
            assert_eq!(
                sh["total"]["count"].as_u64().unwrap(),
                carried_total,
                "tn {i}: share total"
            );
            assert_eq!(
                bsum + sh["notCounted"]["count"].as_u64().unwrap(),
                carried_total,
                "tn {i}: share bars sum to carried total"
            );
            for ((line, want), found) in checks[2..].iter().zip(&got[2..]) {
                assert_eq!(
                    found["results"].as_u64().unwrap(),
                    *want,
                    "tn {i}: `{line}`"
                );
            }
        }
    }

    #[test]
    fn made_up_effects_and_rare_match_every_filter_line() {
        let mut dice = Dice(314);
        for i in 0..100 {
            let ped = "F\tKID\tDAD\tMUM\t1\t2\nF\tDAD\t0\t0\t1\t1\nF\tMUM\t0\t0\t2\t1\n";
            let mut vcf = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tKID\tDAD\tMUM\n".to_owned();
            let mut map = Map::new();
            for n in 1..=8 {
                let pos = n * 100;
                let alt = if n == 8 && i % 4 == 0 { "<DEL>" } else { "A" };
                let flt = dice.pick(&["PASS", "PASS", "LowQual"]);
                let (k, d, m) = (
                    random_sample(&mut dice, false),
                    random_sample(&mut dice, false),
                    random_sample(&mut dice, false),
                );
                vcf.push_str(&format!(
                    "chr1\t{pos}\t.\tG\t{alt}\t50\t{flt}\t.\tGT:DP:GQ:AD:AF\t{k}\t{d}\t{m}\n"
                ));
                if alt != "<DEL>" {
                    map.insert(
                        format!("chr1|{pos}|G|{alt}"),
                        make_effects_reply(&mut dice, pos),
                    );
                }
            }
            let replies = Value::Object(map);
            let bytes = vcf.as_bytes();
            let ask: Ask =
                serde_json::from_value(json!({"ped": ped, "columns": ["position"]})).unwrap();
            let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
            drive_read(&mut s, bytes);
            let within = match i % 5 {
                0 => None,
                1 => Some("pass".into()),
                2 => Some("gene = BRCA1".into()),
                3 => Some("child.genotype = ref and father.genotype in (het, hom) and mother.genotype = ref".into()),
                _ => Some("rare".into()),
            };
            let sh = run_diagram(&mut s, bytes, DiagramKind::Shares, within.clone(), &replies);
            let fx = run_diagram(
                &mut s,
                bytes,
                DiagramKind::Effects,
                within.clone(),
                &replies,
            );
            let fam = run_diagram(&mut s, bytes, DiagramKind::Family, within.clone(), &replies);
            assert_eq!(
                sh["sample"], fx["sample"],
                "fx {i}: charts share focal sample"
            );
            assert_eq!(
                sh["total"], fx["total"],
                "fx {i}: charts share focal carried total"
            );
            for (kind, ans) in [
                (DiagramKind::Shares, sh),
                (DiagramKind::Effects, fx),
                (DiagramKind::Family, fam),
            ] {
                let checks = collect_filter_checks(&ans);
                let got = run_counts(
                    &mut s,
                    bytes,
                    checks.iter().map(|(f, _)| f.clone()).collect(),
                    &replies,
                );
                for ((line, want), found) in checks.iter().zip(&got) {
                    assert_eq!(
                        found["results"].as_u64().unwrap(),
                        *want,
                        "fx {i} {kind:?}: `{line}`"
                    );
                }
            }
        }
    }

    #[test]
    fn family_counts_match_every_filter_line_regardless_of_selected_sample() {
        let ped = "F\tK\tF\tM\t1\t2\nF\tF\t0\t0\t1\t1\nF\tM\t0\t0\t2\t1\n";
        let rows = concat!(
            "chr1\t106\tv1\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0|1:40:20,20:80\t0/0:40:40,0:80\t0/0:40:40,0:80\n",
            "chr1\t200\tv2\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t1/1:40:0,40:80\t0/1:40:20,20:80\t0/1:40:20,20:80\n",
            "chr1\t300\tv3\tG\tA\t99\tLowQual\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/1:40:20,20:80\t0/0:40:40,0:80\n",
            "chr1\t400\tv4\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/0:40:40,0:80\t0/0:40:40,0:80\t0/0:40:40,0:80\n",
        );
        let replies = json!({
            "chr1|106|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.106G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}, "gnomad": gnomad_seen(1, 10_000, 0.0001)},
            "chr1|200|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.200G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}, "gnomad": gnomad_seen(1, 10_000, 0.0001)},
            "chr1|300|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.300G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}, "gnomad": gnomad_seen(500, 10_000, 0.05)},
            "chr1|400|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.400G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}, "gnomad": gnomad_seen(1, 10_000, 0.0001)},
        });
        for use_header in [false, true] {
            let extra = if use_header {
                "##PEDIGREE=<ID=K,Father=F,Mother=M>\n"
            } else {
                ""
            };
            let vcf = format!(
                "##fileformat=VCFv4.2\n##reference=GRCh38\n{extra}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\n{rows}"
            );
            let bytes = vcf.as_bytes();
            for within in ["gene = GXA", "rare", "pass"] {
                let mut baseline: Option<Value> = None;
                for chosen in [None, Some("K"), Some("F"), Some("M")] {
                    let mut ask = Map::new();
                    if !use_header {
                        ask.insert("ped".into(), json!(ped));
                    } else {
                        ask.insert("roles".into(), json!({"sex": "male"}));
                    }
                    if let Some(s) = chosen {
                        ask.insert("sample".into(), json!(s));
                    }
                    ask.insert("columns".into(), json!(["position"]));
                    let parsed: Ask = serde_json::from_value(Value::Object(ask)).unwrap();
                    let mut s = Session::new(bytes.len() as u64, Named::default(), parsed).unwrap();
                    drive_read(&mut s, bytes);
                    let fam = run_diagram(
                        &mut s,
                        bytes,
                        DiagramKind::Family,
                        Some(within.into()),
                        &replies,
                    );
                    if let Some(want) = &baseline {
                        assert_eq!(
                            &fam, want,
                            "header={use_header} within={within} sample={chosen:?}: circles must not depend on sample"
                        );
                    } else {
                        baseline = Some(fam.clone());
                    }
                    let checks = collect_filter_checks(&fam);
                    let got = run_counts(
                        &mut s,
                        bytes,
                        checks.iter().map(|(f, _)| f.clone()).collect(),
                        &replies,
                    );
                    for ((line, want), found) in checks.iter().zip(&got) {
                        assert_eq!(
                            found["results"].as_u64().unwrap(),
                            *want,
                            "header={use_header} within={within} sample={chosen:?}: `{line}`"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn effect_bars_match_mixed_case_consequences_and_dedup_repeated_transcripts() {
        let vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\n",
            "chr1\t100\ta\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\n",
            "chr1\t200\tb\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\n",
            "chr1\t300\tc\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\n",
            "chr1\t400\td\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\n",
        );
        let replies = json!({
            "chr1|100|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.100G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "Missense")], "clinvar": {"status": "no_match"}},
            "chr1|200|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.200G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000002.1", "SPLICE_DONOR")], "clinvar": {"status": "no_match"}},
            "chr1|300|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.300G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000003.1", "Intronic")], "clinvar": {"status": "no_match"}},
            "chr1|400|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.400G>A", "names_available": 2, "names": [name_entry("GXA", "NM_000004.1", "missense"), name_entry("GXB", "NM_000005.1", "Missense")], "clinvar": {"status": "no_match"}},
        });
        let bytes = vcf.as_bytes();
        let ask: Ask = serde_json::from_value(json!({"columns": ["position"]})).unwrap();
        let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
        drive_read(&mut s, bytes);
        for within in [None, Some("gene = GXA".to_owned())] {
            let fx = run_diagram(
                &mut s,
                bytes,
                DiagramKind::Effects,
                within.clone(),
                &replies,
            );
            assert_eq!(fx["total"]["count"], 4, "within={within:?}: total");
            assert_eq!(
                fx["bars"][0]["count"], 2,
                "within={within:?}: missense (mixed case + deduped two transcripts)"
            );
            assert_eq!(fx["bars"][3]["count"], 1, "within={within:?}: SPLICE_DONOR");
            assert_eq!(fx["bars"][5]["count"], 1, "within={within:?}: Intronic");
            assert_eq!(fx["unknown"]["count"], 0, "within={within:?}: unknown");
            let checks = collect_filter_checks(&fx);
            let got = run_counts(
                &mut s,
                bytes,
                checks.iter().map(|(f, _)| f.clone()).collect(),
                &replies,
            );
            for ((line, want), found) in checks.iter().zip(&got) {
                assert_eq!(
                    found["results"].as_u64().unwrap(),
                    *want,
                    "within={within:?}: `{line}`"
                );
            }
        }
    }

    #[test]
    fn both_charts_share_focal_carried_population_across_roles_and_selected_samples() {
        let mut vcf = "##fileformat=VCFv4.2\n##reference=GRCh38\n##tumor_sample=T1\n##normal_sample=N1\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tN1\tT1\n".to_owned();
        let mut map = Map::new();
        for i in 1..=12 {
            let (n_gt, t_gt) = match i {
                1..=9 => ("0/0:40:40,0", "0/1:40:20,20"),
                10..=11 => ("0/1:40:20,20", "0/0:40:40,0"),
                _ => ("0/0:40:40,0", "0/0:40:40,0"),
            };
            vcf.push_str(&format!(
                "chr7\t{}\tt{i}\tG\tA\t.\tPASS\t.\tGT:DP:AD\t{n_gt}\t{t_gt}\n",
                i * 100
            ));
            map.insert(
                format!("chr7|{}|G|A", i * 100),
                json!({
                    "status": "ok", "hgvs_g": format!("NC_000007.14:g.{}G>A", i * 100),
                    "names_available": 1, "names": [name_entry("TGENE", "NM_000001.1", "missense")],
                    "clinvar": {"status": "no_match"}, "gnomad": gnomad_seen(1, 10_000, 0.0001)
                }),
            );
        }
        let replies = Value::Object(map);
        let bytes = vcf.as_bytes();
        let configs = [
            json!({"columns": ["position"]}),
            json!({"roles": {"tumor": "T1", "normal": "N1"}, "columns": ["position"]}),
            json!({"sample": "N1", "columns": ["position"]}),
            json!({"roles": {"tumor": "T1", "normal": "N1"}, "sample": "N1", "columns": ["position"]}),
        ];
        for within in [None, Some("rare".to_owned())] {
            let mut want_sh: Option<Value> = None;
            let mut want_fx: Option<Value> = None;
            for cfg in &configs {
                let ask: Ask = serde_json::from_value(cfg.clone()).unwrap();
                let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
                drive_read(&mut s, bytes);
                let sh = run_diagram(&mut s, bytes, DiagramKind::Shares, within.clone(), &replies);
                let fx = run_diagram(
                    &mut s,
                    bytes,
                    DiagramKind::Effects,
                    within.clone(),
                    &replies,
                );
                assert_eq!(sh["sample"], "T1", "{cfg} {within:?}: share sample");
                assert_eq!(fx["sample"], "T1", "{cfg} {within:?}: effect sample");
                assert_eq!(sh["total"]["count"], 9, "{cfg} {within:?}: share total");
                assert_eq!(fx["total"]["count"], 9, "{cfg} {within:?}: effect total");
                if let Some(w) = &want_sh {
                    assert_eq!(&sh, w, "{cfg} {within:?}: share parity");
                } else {
                    want_sh = Some(sh.clone());
                }
                if let Some(w) = &want_fx {
                    assert_eq!(&fx, w, "{cfg} {within:?}: effect parity");
                } else {
                    want_fx = Some(fx.clone());
                }
                for ans in [&sh, &fx] {
                    let checks = collect_filter_checks(ans);
                    let got = run_counts(
                        &mut s,
                        bytes,
                        checks.iter().map(|(f, _)| f.clone()).collect(),
                        &replies,
                    );
                    for ((line, want), found) in checks.iter().zip(&got) {
                        assert_eq!(
                            found["results"].as_u64().unwrap(),
                            *want,
                            "{cfg} {within:?}: `{line}`"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn family_and_share_filters_use_the_selected_depth() {
        let fam_vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n##PEDIGREE=<ID=K,Father=F,Mother=M>\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\n",
            "chr1\t100\tv1\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/0:4:4,0:80\t0/0:40:40,0:80\n",
            "chr1\t200\tv2\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/0:40:40,0:80\t0/0:40:40,0:80\n",
            "chr1\t300\tv3\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:4:2,2:80\t0/0:40:40,0:80\t0/0:40:40,0:80\n",
        );
        let empty = json!({});
        let bytes = fam_vcf.as_bytes();
        for (chosen, role, expected) in [
            (None, "child", 2),
            (Some("K"), "child", 2),
            (Some("F"), "father", 2),
            (Some("M"), "mother", 3),
        ] {
            let mut ask = Map::new();
            if let Some(s) = chosen {
                ask.insert("sample".into(), json!(s));
            }
            ask.insert("columns".into(), json!(["position"]));
            let parsed: Ask = serde_json::from_value(Value::Object(ask)).unwrap();
            let mut s = Session::new(bytes.len() as u64, Named::default(), parsed).unwrap();
            drive_read(&mut s, bytes);
            let fam = run_diagram(
                &mut s,
                bytes,
                DiagramKind::Family,
                Some("depth >= 10".into()),
                &empty,
            );
            let sh = run_diagram(
                &mut s,
                bytes,
                DiagramKind::Shares,
                Some("depth >= 10".into()),
                &empty,
            );
            let base = format!("genotype = any and ({role}.depth >= 10)");
            assert_eq!(fam["whole"]["filter"], base);
            assert_eq!(fam["parts"][0]["count"], expected, "{role}");
            assert_eq!(sh["total"]["count"], expected, "{role}");
            assert_eq!(
                sh["total"]["filter"],
                format!("{base} and child.genotype in (het, hom)")
            );
        }

        // Single-sample file without roles keeps unqualified depth >= 10 unchanged.
        let one_vcf = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\nchr1\t100\ts1\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\n";
        let obytes = one_vcf.as_bytes();
        let oask: Ask = serde_json::from_value(json!({"columns": ["position"]})).unwrap();
        let mut os = Session::new(obytes.len() as u64, Named::default(), oask).unwrap();
        drive_read(&mut os, obytes);
        let osh = run_diagram(
            &mut os,
            obytes,
            DiagramKind::Shares,
            Some("depth >= 10".into()),
            &empty,
        );
        assert_eq!(osh["total"]["count"], 1);
        assert!(
            osh["bars"][0]["filter"]
                .as_str()
                .unwrap()
                .starts_with("(depth >= 10)")
        );
    }

    #[test]
    fn tumor_parts_use_the_selected_depth() {
        let empty = json!({});
        let tum_vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n##tumor_sample=T1\n##normal_sample=N1\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tN1\tT1\n",
            "chr7\t100\tt1\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/0:4:4,0\t0/1:40:20,20\n",
            "chr7\t200\tt2\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/0:40:40,0\t0/1:40:20,20\n",
            "chr7\t300\tt3\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/0:40:40,0\t0/1:4:2,2\n",
        );
        let tbytes = tum_vcf.as_bytes();
        for (chosen, role) in [
            (None, "tumor"),
            (Some("T1"), "tumor"),
            (Some("N1"), "normal"),
        ] {
            let mut ask = Map::new();
            if let Some(s) = chosen {
                ask.insert("sample".into(), json!(s));
            }
            ask.insert("columns".into(), json!(["position"]));
            let parsed: Ask = serde_json::from_value(Value::Object(ask)).unwrap();
            let mut s = Session::new(tbytes.len() as u64, Named::default(), parsed).unwrap();
            drive_read(&mut s, tbytes);
            let tn = run_diagram(
                &mut s,
                tbytes,
                DiagramKind::TumorNormal,
                Some("depth >= 10".into()),
                &empty,
            );
            assert_eq!(tn["parts"][0]["count"], 2, "{role}");
            assert_eq!(
                tn["parts"][0]["filter"],
                format!(
                    "genotype = any and ({role}.depth >= 10) and tumor.genotype in (het, hom) and normal.genotype = ref"
                )
            );
        }
    }

    #[test]
    fn question_unknowns_read_breakdowns_and_tumor_somatic_have_exact_filter_lines() {
        let ped = "F\tK\tF\tM\t1\t2\nF\tF\t0\t0\t1\t1\nF\tM\t0\t0\t2\t1\n";
        let vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\n",
            // well-read new_in_child
            "chr1\t100\tgood\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/0:40:40,0:80\t0/0:40:40,0:80\n",
            // not well-read new_in_child (low DP=3, GQ=10 in father)
            "chr1\t200\tbad\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t0/1:40:20,20:80\t0/0:3:3,0:10\t0/0:40:40,0:80\n",
            // without a reading new_in_child (no DP/AD/GQ fields)
            "chr1\t300\tno_read\tG\tA\t99\tPASS\t.\tGT\t0/1\t0/0\t0/0\n",
            // unknown new_in_child (missing child GT, two ref parents)
            "chr1\t400\tunk\tG\tA\t99\tPASS\t.\tGT:DP:AD:GQ\t./.:.:.:.\t0/0:40:40,0:80\t0/0:40:40,0:80\n",
        );
        let replies = json!({
            "chr1|100|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.100G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}},
            "chr1|200|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.200G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}},
            "chr1|300|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.300G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}},
            "chr1|400|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.400G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}},
        });
        let bytes = vcf.as_bytes();
        let ask: Ask =
            serde_json::from_value(json!({"ped": ped, "sample": "F", "columns": ["position"]}))
                .unwrap();
        let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
        drive_read(&mut s, bytes);
        let fam = run_diagram(
            &mut s,
            bytes,
            DiagramKind::Family,
            Some("gene = GXA".into()),
            &replies,
        );
        let q = &fam["questions"][0];
        assert_eq!(q["id"], "new_in_child");
        assert_eq!(q["wellRead"], 1);
        assert_eq!(q["notWellRead"], 1);
        assert_eq!(q["withoutAReading"], 1);
        assert_eq!(q["unknown"], 1);
        for (filter_key, count_key) in [
            ("filter", "count"),
            ("wellReadFilter", "wellRead"),
            ("notWellReadFilter", "notWellRead"),
            ("withoutAReadingFilter", "withoutAReading"),
            ("unknownFilter", "unknown"),
        ] {
            let line = q[filter_key]
                .as_str()
                .unwrap_or_else(|| panic!("missing {filter_key} on QuestionCounts: {q}"));
            let want = q[count_key].as_u64().unwrap();
            let got = run_counts(&mut s, bytes, vec![line.to_owned()], &replies);
            assert_eq!(
                got[0]["results"].as_u64().unwrap(),
                want,
                "{filter_key}: `{line}`"
            );
        }

        // Tumor/normal: passedTumorOnly counts passed tumor_only rows and provides its exact filter line.
        let tum_vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n##tumor_sample=T1\n##normal_sample=N1\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tN1\tT1\n",
            "chr7\t100\ts1\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/0:40:40,0\t0/1:40:20,20\n",
            "chr7\t200\ts2\tG\tA\t99\tweak_evidence\t.\tGT:DP:AD\t0/0:40:40,0\t0/1:40:20,20\n",
            "chr7\t300\ts3\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\t0/1:40:20,20\n",
            "chr7\t400\ts4\tG\tA\t99\t.\t.\tGT:DP:AD\t0/0:40:40,0\t0/1:40:20,20\n",
        );
        let tbytes = tum_vcf.as_bytes();
        let task: Ask =
            serde_json::from_value(json!({"sample": "N1", "columns": ["position"]})).unwrap();
        let mut ts = Session::new(tbytes.len() as u64, Named::default(), task).unwrap();
        drive_read(&mut ts, tbytes);
        let tn = run_diagram(&mut ts, tbytes, DiagramKind::TumorNormal, None, &json!({}));
        assert!(tn.get("somatic").is_none(), "must not expose somatic: {tn}");
        assert_eq!(tn["whole"]["count"], 4, "whole must count all 4 rows: {tn}");
        assert_eq!(tn["parts"][0]["count"], 3, "3 tumor_only rows (s1, s2, s4)");
        assert_eq!(
            tn["passedTumorOnly"]["count"], 1,
            "only PASS tumor_only row s1 is passedTumorOnly"
        );
        let pto_line = tn["passedTumorOnly"]["filter"]
            .as_str()
            .unwrap_or_else(|| panic!("missing passedTumorOnly.filter: {tn}"));
        let got = run_counts(&mut ts, tbytes, vec![pto_line.to_owned()], &json!({}));
        assert_eq!(got[0]["results"], 1, "passedTumorOnly.filter `{pto_line}`");
    }

    #[test]
    fn whole_total_and_effect_unknown_buckets_open_exact_rows() {
        let ped = "F\tK\tF\tM\t1\t2\nF\tF\t0\t0\t1\t1\nF\tM\t0\t0\t2\t1\n";
        let vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\n",
            "chr1\t106\tr1\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\t0/0:4:4,0\t0/0:40:40,0\n",
            "chr1\t107\tr2\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:.:20,20\t0/0:40:40,0\t0/0:40:40,0\n",
            "chr1\t108\tr3\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\t0/0:40:40,0\t0/0:40:40,0\n",
            "chr1\t109\tr4\tG\t<DEL>\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\t0/0:40:40,0\t0/0:40:40,0\n",
        );
        let replies = json!({
            "chr1|106|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.106G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}, "gnomad": {"status": "not_seen"}},
            "chr1|107|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.107G>A", "names_available": 0, "names": [], "clinvar": {"status": "no_match"}, "gnomad": {"status": "not_seen"}},
            "chr1|108|G|A": {"status": "error", "error": {"code": "reference_mismatch", "message": "ref mismatch"}},
        });
        let bytes = vcf.as_bytes();
        let ask: Ask =
            serde_json::from_value(json!({"ped": ped, "sample": "F", "columns": ["position"]}))
                .unwrap();
        let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
        drive_read(&mut s, bytes);

        let fam = run_diagram(
            &mut s,
            bytes,
            DiagramKind::Family,
            Some("depth >= 10".into()),
            &replies,
        );
        assert_eq!(
            fam["whole"]["count"], 3,
            "whole within father.depth >= 10: {fam}"
        );
        let whole_line = fam["whole"]["filter"]
            .as_str()
            .unwrap_or_else(|| panic!("missing whole.filter: {fam}"));
        assert!(whole_line.contains("father.depth >= 10"), "{whole_line}");
        let open_ask: Ask = serde_json::from_value(
            json!({"ped": ped, "sample": "F", "filter": whole_line, "columns": ["position"]}),
        )
        .unwrap();
        let mut open_s = Session::new(bytes.len() as u64, Named::default(), open_ask).unwrap();
        drive_read(&mut open_s, bytes);
        let page = serde_json::to_value(
            open_s
                .page(View {
                    from: 0,
                    count: 10,
                    noted: false,
                })
                .unwrap(),
        )
        .unwrap();
        let positions: Vec<&str> = page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["lines"][0][0].as_str().unwrap())
            .collect();
        assert_eq!(positions, ["107", "108", "109"]);

        let sh = run_diagram(&mut s, bytes, DiagramKind::Shares, None, &replies);
        assert_eq!(sh["total"]["count"], 4, "shareBars total bucket: {sh}");
        let sh_line = sh["total"]["filter"].as_str().unwrap();
        assert_eq!(
            run_counts(&mut s, bytes, vec![sh_line.to_owned()], &replies)[0]["results"],
            4
        );

        let fx = run_diagram(&mut s, bytes, DiagramKind::Effects, None, &replies);
        assert_eq!(fx["total"]["count"], 4, "effectBars total bucket: {fx}");
        assert_eq!(
            fx["notCounted"]["count"], 1,
            "r2 intergenic is notCounted: {fx}"
        );
        assert_eq!(
            fx["unknown"]["count"], 2,
            "r3 refused + r4 <DEL> are unknown: {fx}"
        );
        let unk_line = fx["unknown"]["filter"]
            .as_str()
            .unwrap_or_else(|| panic!("missing unknown.filter: {fx}"));
        let got_unk = run_counts(&mut s, bytes, vec![unk_line.to_owned()], &replies);
        assert_eq!(got_unk[0]["results"], 2, "unknown.filter `{unk_line}`");
    }

    #[test]
    fn dual_family_and_tumor_file_supports_circles_and_chart_who() {
        let vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n",
            "##PEDIGREE=<Child=KID,Father=DAD,Mother=MUM>\n",
            "##tumor_sample=T1\n##normal_sample=N1\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tKID\tDAD\tMUM\tT1\tN1\n",
            "chr1\t100\tv1\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\t0/0:40:40,0\t0/0:40:40,0\t0/1:40:20,20\t0/0:40:40,0\n",
            "chr1\t200\tv2\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:40:20,20\t0/0:40:40,0\t0/0:40:40,0\t0/0:40:40,0\t0/1:40:20,20\n",
        );
        let bytes = vcf.as_bytes();
        let empty = json!({});
        for chosen in [None, Some("DAD"), Some("N1")] {
            let mut ask = Map::new();
            if let Some(s) = chosen {
                ask.insert("sample".into(), json!(s));
            }
            ask.insert("columns".into(), json!(["position"]));
            let parsed: Ask = serde_json::from_value(Value::Object(ask)).unwrap();
            let mut s = Session::new(bytes.len() as u64, Named::default(), parsed).unwrap();
            drive_read(&mut s, bytes);
            // Both circles succeed even with no sample selected!
            let fam = run_diagram(&mut s, bytes, DiagramKind::Family, None, &empty);
            assert_eq!(fam["whole"]["count"], 2, "sample={chosen:?}");
            let tn = run_diagram(&mut s, bytes, DiagramKind::TumorNormal, None, &empty);
            assert_eq!(tn["whole"]["count"], 2, "sample={chosen:?}");
            // Charts without `who` MUST refuse with ChildOrTumor, never falling back to DAD/N1!
            for kind in [DiagramKind::Shares, DiagramKind::Effects] {
                let err = s
                    .diagram(kind, None, None)
                    .expect_err("chart without who on dual file must refuse");
                let err_json = serde_json::to_value(&err).unwrap();
                assert_eq!(err_json["code"], "sample_needed", "{kind:?} {err_json}");
                assert_eq!(
                    err_json["why"]["code"], "child_or_tumor",
                    "{kind:?} {err_json}"
                );
            }
            // Charts with explicit `who` count child or tumor regardless of selected sample.
            let c_sh = run_diagram_who(
                &mut s,
                bytes,
                DiagramKind::Shares,
                None,
                Some(DiagramWho::Child),
                &empty,
            );
            assert_eq!(c_sh["sample"], "KID", "sample={chosen:?}");
            assert_eq!(c_sh["total"]["count"], 2, "sample={chosen:?}");
            let t_sh = run_diagram_who(
                &mut s,
                bytes,
                DiagramKind::Shares,
                None,
                Some(DiagramWho::Tumor),
                &empty,
            );
            assert_eq!(t_sh["sample"], "T1", "sample={chosen:?}");
            assert_eq!(t_sh["total"]["count"], 1, "sample={chosen:?}");
            // Circles refuse `who` as usage.
            let u_err = s
                .diagram(DiagramKind::Family, None, Some(DiagramWho::Child))
                .expect_err("circles must refuse who");
            assert_eq!(serde_json::to_value(&u_err).unwrap()["code"], "usage");
        }
        // Asking `who: Tumor` on a family-only file refuses with `role_needed`.
        let fam_only = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n##PEDIGREE=<Child=KID,Father=DAD,Mother=MUM>\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tKID\tDAD\tMUM\n",
            "chr1\t100\tv1\tG\tA\t99\tPASS\t.\tGT\t0/1\t0/0\t0/0\n",
        );
        let fbytes = fam_only.as_bytes();
        let fask: Ask = serde_json::from_value(json!({"columns": ["position"]})).unwrap();
        let mut fs = Session::new(fbytes.len() as u64, Named::default(), fask).unwrap();
        drive_read(&mut fs, fbytes);
        let r_err = fs
            .diagram(DiagramKind::Shares, None, Some(DiagramWho::Tumor))
            .expect_err("who: Tumor on family-only file must refuse");
        let r_json = serde_json::to_value(&r_err).unwrap();
        assert_eq!(r_json["code"], "role_needed", "{r_json}");
        assert_eq!(r_json["role"], "tumor", "{r_json}");
    }

    #[test]
    fn sites_only_charts_exclude_non_variant_rows_and_match_total_filter() {
        let vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n",
            "chr1\t100\tv1\tG\tA\t99\tPASS\t.\n",
            "chr1\t200\tv2\tG\t.\t99\tPASS\t.\n",
            "chr1\t300\tv3\tG\t<DEL>\t99\tPASS\t.\n",
        );
        let replies = json!({
            "chr1|100|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.100G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "missense")], "clinvar": {"status": "no_match"}}
        });
        let bytes = vcf.as_bytes();
        let cfg = json!({"columns": ["position"]});
        for within in [None, Some("pass".to_owned())] {
            let ask: Ask = serde_json::from_value(cfg.clone()).unwrap();
            let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
            drive_read(&mut s, bytes);
            let sh = run_diagram(&mut s, bytes, DiagramKind::Shares, within.clone(), &replies);
            let fx = run_diagram(
                &mut s,
                bytes,
                DiagramKind::Effects,
                within.clone(),
                &replies,
            );
            assert_eq!(
                sh["total"], fx["total"],
                "within={within:?}: sh={sh} fx={fx}"
            );
            assert_eq!(sh["total"]["count"], 2, "within={within:?}: {sh}");
            assert_eq!(fx["unknown"]["count"], 1, "within={within:?}: {fx}");
            for ans in [sh, fx] {
                let checks = collect_filter_checks(&ans);
                let got = run_counts(
                    &mut s,
                    bytes,
                    checks.iter().map(|(f, _)| f.clone()).collect(),
                    &replies,
                );
                for ((line, want), found) in checks.iter().zip(&got) {
                    assert_eq!(
                        found["results"].as_u64().unwrap(),
                        *want,
                        "sites-only within={within:?}: `{line}`"
                    );
                }
            }
        }
    }

    #[test]
    fn mixed_source_family_and_tumor_require_who_without_changing_filter_precedence() {
        let ped = "F\tK\tF\tM\t1\t2\nF\tF\t0\t0\t1\t1\nF\tM\t0\t0\t2\t1\n";
        let vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n",
            "##PEDIGREE=<ID=K,Father=F,Mother=M>\n##tumor_sample=T\n##normal_sample=N\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tF\tM\tT\tN\n",
            "chr1\t100\tv1\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:30:15,15\t0/0:30:30,0\t0/0:30:30,0\t0/0:5:5,0\t0/0:30:30,0\n",
            "chr1\t200\tv2\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/1:30:15,15\t0/0:30:30,0\t0/0:30:30,0\t0/1:5:2,3\t0/0:30:30,0\n",
            "chr1\t300\tv3\tG\tA\t99\tPASS\t.\tGT:DP:AD\t0/0:5:5,0\t0/0:30:30,0\t0/0:30:30,0\t0/1:30:15,15\t0/0:30:30,0\n",
        );
        let bytes = vcf.as_bytes();
        let empty = json!({});
        // Each mixed-source configuration has both child and tumor resolved across header + PED/options.
        let cases = [
            ("ped+header_tumor", json!({"ped": ped}), 2_u64),
            (
                "opts_family+header_tumor",
                json!({"roles": {"child": "K", "father": "F", "mother": "M"}}),
                2_u64,
            ),
            (
                "opts_tumor+header_family",
                json!({"roles": {"tumor": "T", "normal": "N"}}),
                1_u64,
            ),
        ];
        for (name, mut base, ordinary_depth_count) in cases {
            base["columns"] = json!(["position"]);
            let ask: Ask = serde_json::from_value(base.clone()).unwrap();
            let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
            drive_read(&mut s, bytes);
            // Charts without `who` must refuse with sample_needed / child_or_tumor.
            for kind in [DiagramKind::Shares, DiagramKind::Effects] {
                let err = s
                    .diagram(kind, None, None)
                    .expect_err("mixed-source chart without who must refuse");
                let ej = serde_json::to_value(&err).unwrap();
                assert_eq!(ej["code"], "sample_needed", "{name} {kind:?}: {ej}");
                assert_eq!(ej["why"]["code"], "child_or_tumor", "{name} {kind:?}: {ej}");
            }
            // Circles and explicit `who` still work.
            assert_eq!(
                run_diagram(&mut s, bytes, DiagramKind::Family, None, &empty)["whole"]["count"],
                3,
                "{name}: family circles"
            );
            assert_eq!(
                run_diagram(&mut s, bytes, DiagramKind::TumorNormal, None, &empty)["whole"]["count"],
                3,
                "{name}: tumor circles"
            );
            assert_eq!(
                run_diagram_who(
                    &mut s,
                    bytes,
                    DiagramKind::Shares,
                    None,
                    Some(DiagramWho::Child),
                    &empty
                )["sample"],
                "K",
                "{name}: who=child"
            );
            assert_eq!(
                run_diagram_who(
                    &mut s,
                    bytes,
                    DiagramKind::Shares,
                    None,
                    Some(DiagramWho::Tumor),
                    &empty
                )["sample"],
                "T",
                "{name}: who=tumor"
            );
            // Ordinary filter precedence stays unchanged: non-header roles still beat header roles.
            let mut ord = base;
            ord["filter"] = json!("depth >= 10");
            let oask: Ask = serde_json::from_value(ord).unwrap();
            let mut os = Session::new(bytes.len() as u64, Named::default(), oask).unwrap();
            drive_read(&mut os, bytes);
            assert_eq!(
                os.progress().unwrap().results as u64,
                ordinary_depth_count,
                "{name}: ordinary filter precedence"
            );
        }
    }

    #[test]
    fn effect_bars_other_captures_new_and_literal_unknown_consequences() {
        let vcf = concat!(
            "##fileformat=VCFv4.2\n##reference=GRCh38\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\n",
            "chr1\t110\tlit_unk\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
            "chr1\t111\tfuture\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
            "chr1\t112\tnew_txt\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
            "chr1\t113\tmis_err\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
            "chr1\t114\tnone_err\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
            "chr1\t115\tinterg\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
            "chr1\t116\trefused\tG\tA\t99\tPASS\t.\tGT\t0/1\n",
            "chr1\t117\tskip_del\tG\t<DEL>\t99\tPASS\t.\tGT\t0/1\n",
        );
        let failed_tx = json!({
            "transcript": "NM_999999.1", "gene": "GXB", "canonical": false,
            "catalog": "refseq", "strand": "+",
            "error": {"code": "internal_error", "message": "failed"}
        });
        let null_csq_tx = json!({
            "transcript": "NM_000005.1", "gene": "GXA", "canonical": true,
            "hgvs_c": "NM_000005.1:c.10G>A", "catalog": "refseq", "strand": "+",
            "location": {"region": "exon", "number": 1, "total": 2}
        });
        let replies = json!({
            "chr1|110|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.110G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000001.1", "unknown")], "clinvar": {"status": "no_match"}},
            "chr1|111|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.111G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000002.1", "future_effect")], "clinvar": {"status": "no_match"}},
            "chr1|112|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.112G>A", "names_available": 1, "names": [name_entry("GXA", "NM_000003.1", "regulatory_region_variant")], "clinvar": {"status": "no_match"}},
            "chr1|113|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.113G>A", "names_available": 2, "names": [name_entry("GXA", "NM_000004.1", "missense"), failed_tx], "clinvar": {"status": "no_match"}},
            "chr1|114|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.114G>A", "names_available": 2, "names": [null_csq_tx, failed_tx], "clinvar": {"status": "no_match"}},
            "chr1|115|G|A": {"status": "ok", "hgvs_g": "NC_000001.11:g.115G>A", "names_available": 0, "names": [], "clinvar": {"status": "no_match"}},
            "chr1|116|G|A": {"status": "error", "error": {"code": "reference_mismatch", "message": "mismatch"}},
        });
        let bytes = vcf.as_bytes();
        let ask: Ask =
            serde_json::from_value(json!({"transcripts": "all", "columns": ["position"]})).unwrap();
        let mut s = Session::new(bytes.len() as u64, Named::default(), ask).unwrap();
        drive_read(&mut s, bytes);
        let fx = run_diagram(&mut s, bytes, DiagramKind::Effects, None, &replies);
        assert_eq!(fx["total"]["count"], 8, "all 8 carried variants: {fx}");
        assert_eq!(fx["bars"][0]["count"], 1, "missense (pos 113): {fx}");
        assert_eq!(
            fx["bars"][5]["count"], 3,
            "other must include literal unknown + future_effect + regulatory_region_variant: {fx}"
        );
        assert_eq!(
            fx["bars"][5]["filter"],
            "genotype in (het, hom) and consequence != missing and not consequence in (missense, frameshift, nonsense, splice_donor, splice_acceptor, synonymous, unknown)"
        );
        assert_eq!(
            fx["notCounted"]["count"], 2,
            "notCounted (null csq 114 + intergenic 115): {fx}"
        );
        assert_eq!(
            fx["unknown"]["count"], 4,
            "unknown (failed tx on 113 & 114 + refused 116 + skipped <DEL> 117): {fx}"
        );
        // Every bar/bucket filter opens its exact count, and union of all bars + notCounted + unknown covers all 8 rows.
        let checks = collect_filter_checks(&fx);
        let got = run_counts(
            &mut s,
            bytes,
            checks.iter().map(|(f, _)| f.clone()).collect(),
            &replies,
        );
        for ((line, want), found) in checks.iter().zip(&got) {
            assert_eq!(found["results"].as_u64().unwrap(), *want, "filter `{line}`");
        }
        let all_or = checks
            .iter()
            .skip(1)
            .map(|(f, _)| format!("({f})"))
            .collect::<Vec<_>>()
            .join(" or ");
        let covered = run_counts(&mut s, bytes, vec![all_or], &replies);
        assert_eq!(
            covered[0]["results"], 8,
            "no carried variant may be lost across effect bars"
        );
    }
}
