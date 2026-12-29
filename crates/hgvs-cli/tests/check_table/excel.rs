//! An Excel file in, the same file out, with cells added behind the table and nothing else changed.

use super::{
    ask,
    book::{Part, cells, parts, rows, simple, text_of, unzipped, zipped},
    recorded, sent, text,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const EVERYTHING: &[u8] = include_bytes!("everything.xlsx");
const SHEET: &str = "xl/worksheets/sheet1.xml";

static FOLDERS: AtomicUsize = AtomicUsize::new(0);

/// What came of one file: the exit code, what stderr says, the finished file and the names sent.
pub(super) struct Done {
    code: Option<i32>,
    pub(super) said: String,
    file: Option<Vec<u8>>,
    sent: Vec<String>,
    calls: usize,
}

fn run_as(name: &str, given: &[u8], args: &[&str]) -> Done {
    let number = FOLDERS.fetch_add(1, Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("hgvs-excel-{}-{number}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let path = |name: &str| -> PathBuf { folder.join(name) };
    fs::write(path(name), given).unwrap();
    let (from, to) = (path(name), path(&format!("out-{name}")));
    let args = [&[from.to_str().unwrap(), "-o", to.to_str().unwrap()], args].concat();
    let (out, calls) = ask(recorded, &args, b"");
    assert_eq!(fs::read(&from).unwrap(), given, "the file itself changed");
    let done = Done {
        code: out.status.code(),
        said: text(&out.stderr).to_owned(),
        file: fs::read(&to).ok(),
        sent: sent(&calls),
        calls: calls.len(),
    };
    fs::remove_dir_all(folder).unwrap();
    done
}

fn run(given: &[u8], args: &[&str]) -> Done {
    run_as("book.xlsx", given, args)
}

/// The parts of the finished file. It must have an answer.
pub(super) fn finished(given: &[u8], args: &[&str]) -> (Vec<Part>, Done) {
    let done = run(given, args);
    assert_eq!(done.code, Some(0), "{}", done.said);
    (unzipped(done.file.as_deref().unwrap()), done)
}

/// The text of the cell at a place, if the cell is there.
fn at(xml: &str, place: &str) -> Option<String> {
    let found = cells(xml).into_iter().find(|(at, _, _)| at == place);
    found.map(|(_, _, text)| text)
}

/// Why a file is refused. Nothing may be sent or written.
fn refused(given: &[u8], args: &[&str]) -> String {
    let done = run(given, args);
    assert_eq!((done.code, done.calls), (Some(2), 0), "{}", done.said);
    assert!(done.file.is_none(), "a file was written");
    done.said
}

const TABLE: &[&[&str]] = &[
    &["Gene", "cDNA"],
    &["KRAS", "c.34G>A"],
    &["KRAS", "c.35G>A"],
];

/// The names mean other variants in many papers. A workbook says so as a text file does.
#[test]
fn a_name_that_clinvar_lists_for_another_variant_says_so_in_a_workbook_too() {
    let table: &[&[&str]] = &[
        &["Gene", "Variant"],
        &["BRCA2", "c.6174delT"],
        &["F2", "c.20210G>A"],
        &["F7", "p.R304Q"],
    ];
    let (made, _) = finished(&simple(&rows(table)), &[]);
    let sheet = text_of(&made, SHEET);
    assert_eq!(at(&sheet, "C1").as_deref(), Some("hgvs_status"));
    let row = |number: usize| {
        let cell = |letter: &str| at(&sheet, &format!("{letter}{number}")).unwrap();
        (cell("C"), cell("D"))
    };
    let (status, note) = row(2);
    assert_eq!(status, "check");
    assert!(
        note.contains("ClinVar also lists 6174delT as another name for NM_000059.4:c.5946del"),
        "{note}"
    );
    let (status, note) = row(3);
    assert_eq!(
        (&*status, &*note),
        (
            "ok",
            "ClinVar lists 20210G-A as another name for this variant."
        )
    );
    let (status, note) = row(4);
    assert_eq!(status, "check");
    assert!(
        note.contains("ClinVar also lists ARG304GLN as another name for NM_019616.4:c.1025G>A"),
        "{note}"
    );
}

/// Take our cells out of a sheet again, and the two places that count its columns.
fn without_ours(xml: &str, ours: &[&str]) -> String {
    let mut left = xml.to_owned();
    for (place, element, _) in cells(xml) {
        let column = place.trim_end_matches(|sign: char| sign.is_ascii_digit());
        if ours.contains(&column) {
            left = left.replacen(&element, "", 1);
        }
    }
    let start = left.find("<dimension").unwrap();
    let end = start + left[start..].find('>').unwrap();
    left.replace_range(start..=end, "");
    left
}

#[test]
fn the_same_file_comes_back_with_cells_added() {
    let (made, done) = finished(EVERYTHING, &[]);
    let given = unzipped(EVERYTHING);
    let names = |parts: &[Part]| {
        parts
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&made), names(&given));
    let sheet = "xl/worksheets/sheet2.xml";
    for ((name, made), (_, given)) in made.iter().zip(&given) {
        if name != sheet {
            assert!(made == given, "{name} changed");
        }
    }
    let (made, given) = (text_of(&made, sheet), text_of(&given, sheet));
    let ours = [
        "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W",
    ];
    assert_eq!(without_ours(&made, &ours), without_ours(&given, &ours));
    assert!(made.contains("<dimension ref=\"A1:Z8\""), "{made}");
    assert_eq!(at(&made, "K4").as_deref(), Some("hgvs_status"));
    assert_eq!(at(&made, "W4").as_deref(), Some("hgvs_data"));
    let column = |letter: &str| {
        (5..9)
            .map(|row| at(&made, &format!("{letter}{row}")).unwrap_or_default())
            .collect::<Vec<_>>()
    };
    assert_eq!(column("K"), ["ok", "ok", "check", "not_read"]);
    assert_eq!(column("N"), ["KRAS", "KRAS", "CFTR", ""]);
    assert!(
        at(&made, "L8")
            .unwrap()
            .starts_with("The gene is the date 2-Sep,")
    );
    // The headings look like those beside them, and a colored cell stays colored.
    let element = |place: &str| {
        cells(&made)
            .into_iter()
            .find(|(at, _, _)| at == place)
            .unwrap()
            .1
    };
    assert!(element("K4").contains(" s=\"2\""), "{}", element("K4"));
    assert!(element("K6").contains(" s=\"5\""), "{}", element("K6"));
    assert_eq!(
        done.sent,
        [
            "KRAS c.34G>A p.Gly12Ser",
            "KRAS c.35G>A p.Gly12Asp",
            "CFTR c.1521_1523del"
        ]
    );
    assert!(done.said.starts_with("Sheet: 'Table S2'. Headings: row 4. Gene: 'Gene' (D). DNA change: 'cDNA' (E). Protein change: 'Protein' (F). Classification: 'ACMG' (G).\n"), "{}", done.said);
    assert!(
        done.said
            .contains("4 rows in, 4 rows out: 2 ok, 1 to check, 1 not read"),
        "{}",
        done.said
    );
    assert!(
        done.said
            .contains("1 row with a variant is hidden, and it was looked up too."),
        "{}",
        done.said
    );
}

#[test]
fn names_are_text_and_only_counts_are_numbers() {
    let (made, _) = finished(&simple(&rows(TABLE)), &[]);
    let xml = text_of(&made, SHEET);
    assert!(!xml.contains("<f>") && !xml.contains("t=\"s\""), "{xml}");
    let element = |place: &str| {
        cells(&xml)
            .into_iter()
            .find(|(at, _, _)| at == place)
            .unwrap()
            .1
    };
    assert_eq!(
        element("F2"),
        "<c r=\"F2\" t=\"inlineStr\"><is><t>KRAS</t></is></c>"
    );
    // ClinVar's number and stars.
    assert_eq!(
        (element("J2"), element("L2")),
        (
            "<c r=\"J2\"><v>12584</v></c>".to_owned(),
            "<c r=\"L2\"><v>2</v></c>".to_owned()
        )
    );
}

#[test]
fn the_sheet_with_the_most_changes_is_taken_unless_one_is_named() {
    let (small, large) = (rows(&TABLE[..2]), rows(TABLE));
    let book = zipped(&parts(&[("Notes", &small), ("A &amp; B", &large)], "", ""));
    let (made, done) = finished(&book, &[]);
    assert_eq!(at(&text_of(&made, SHEET), "C1"), None);
    assert!(done.said.starts_with("Sheet: 'A & B'."), "{}", done.said);
    assert!(
        done.said.contains(
            "Sheet 'Notes' also holds DNA changes, in 1 cell. Take it with --sheet Notes."
        ),
        "{}",
        done.said
    );
    for name in ["Notes", "1", "notes"] {
        let (made, _) = finished(&book, &["--sheet", name]);
        assert_eq!(
            at(&text_of(&made, SHEET), "C1").as_deref(),
            Some("hgvs_status")
        );
    }
    let said = refused(&book, &["--sheet", "Other"]);
    assert!(
        said.contains("no sheet 'Other'. Its sheets are Notes, A & B."),
        "{said}"
    );
}

/// The name of a sheet is a title. Of two sheets on two builds, the one that is asked for is taken.
#[test]
fn a_sheet_on_the_other_build_is_not_read_as_this_one() {
    let places = |place: &str| rows(&[&["Gene", "Variant"], &["DMD", place]]);
    let (old, new) = (places("chrX:g.32466573del"), places("chrX:g.32448456del"));
    let about = rows(&[&["What this is"], &["Deletions"]]);
    let all = [
        ("About", about.as_str()),
        ("On hg19", &old),
        ("On hg38", &new),
    ];
    let book = zipped(&parts(&all, "", ""));
    for args in [&[][..], &["--assembly", "GRCh38"]] {
        let (made, done) = finished(&book, args);
        assert_eq!(done.sent, ["chrX:g.32448456del"], "{}", done.said);
        let cell = at(&text_of(&made, "xl/worksheets/sheet3.xml"), "C2");
        assert_eq!(cell.as_deref(), Some("ok"));
        assert!(
            done.said.contains("Sheet 'On hg19' also holds DNA changes"),
            "{}",
            done.said
        );
    }
    let said = refused(&zipped(&parts(&all[..2], "", "")), &[]);
    assert!(said.contains("'On hg19' names GRCh37"), "{said}");
    // This name holds the letters of a build, but not the word.
    let book = zipped(&parts(&[("Cohort2_tumor", &old)], "", ""));
    let (made, _) = finished(&book, &[]);
    let cell = at(&text_of(&made, SHEET), "C2");
    assert_eq!(cell.as_deref(), Some("check"));
    // A change on a transcript is the same on both builds.
    let table = rows(TABLE);
    finished(&zipped(&parts(&[("On hg19", &table)], "", "")), &[]);
}

/// A raised letter or number behind a name is mostly a footnote mark, and joined to it, it makes
/// another name.
#[test]
fn raised_or_lowered_text_is_never_ok() {
    let table = |change: &str, protein: &str, gene: &str| {
        let cell = |column: char, inside: &str| {
            format!("<c r=\"{column}2\" t=\"inlineStr\"><is>{inside}</is></c>")
        };
        let head = rows(&[&["Gene", "cDNA", "Protein"]]);
        let row = [cell('A', gene), change.to_owned(), cell('C', protein)].concat();
        head.replace(
            "</sheetData>",
            &format!("<row r=\"2\">{row}</row></sheetData>"),
        )
    };
    let run = |kind: &str| format!("<r><rPr><vertAlign val=\"{kind}\"/></rPr><t>4</t></r>");
    let split = |kind: &str| format!("<r><t>c.3</t></r>{}<r><t>G&gt;A</t></r>", run(kind));
    let inline = |inside: &str| format!("<c r=\"B2\" t=\"inlineStr\"><is>{inside}</is></c>");
    let (plain, gene) = ("<t>p.Gly12Ser</t>", "<t>KRAS</t>");
    let shared = "<c r=\"B2\" t=\"s\"><v>1</v></c>";
    let strings = |kind: &str| format!("<si><t>x</t></si><si>{}</si>", split(kind));
    let marked =
        "<r><t>p.Gly12Se</t></r><r><rPr><vertAlign val=\"superscript\"/></rPr><t>r</t></r>";
    let styled = "<c r=\"B2\" s=\"1\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c>";
    let status = |inside: &str, strings: &str, is_styled: bool| {
        let mut all = parts(&[("S", inside)], strings, "");
        if is_styled {
            let styles = text_of(&all, "xl/styles.xml");
            all[4].1 = styles
                .replace(
                    "<fonts count=\"1\"><font/>",
                    "<fonts count=\"2\"><font/><font><vertAlign val=\"subscript\"/></font>",
                )
                .replace(
                    "<xf numFmtId=\"164\"/>",
                    "<xf numFmtId=\"0\" fontId=\"1\"/>",
                )
                .into_bytes();
        }
        let (made, done) = finished(&zipped(&all), &[]);
        assert_eq!(done.sent, ["KRAS c.34G>A p.Gly12Ser"], "{}", done.said);
        let xml = text_of(&made, SHEET);
        (at(&xml, "D2").unwrap(), at(&xml, "E2").unwrap())
    };
    for (inside, strings, is_styled) in [
        (
            table(&inline(&split("superscript")), plain, gene),
            String::new(),
            false,
        ),
        (
            table(&inline(&split("subscript")), plain, gene),
            String::new(),
            false,
        ),
        (table(shared, plain, gene), strings("superscript"), false),
        (table(styled, plain, gene), String::new(), true),
        (
            table(&inline("<t>c.34G&gt;A</t>"), marked, gene),
            String::new(),
            false,
        ),
    ] {
        let (status, note) = status(&inside, &strings, is_styled);
        assert_eq!(status, "check", "{inside}");
        assert!(note.contains("raised or lowered"), "{note}");
    }
    // A font that isn't there raises nothing, not even the one with the largest number.
    let mut all = parts(&[("S", &table(styled, plain, gene))], "", "");
    let styles = text_of(&all, "xl/styles.xml");
    let font = format!("<xf numFmtId=\"0\" fontId=\"{}\"/>", usize::MAX);
    all[4].1 = styles.replace("<xf numFmtId=\"164\"/>", &font).into_bytes();
    let (made, _) = finished(&zipped(&all), &[]);
    assert_eq!(at(&text_of(&made, SHEET), "D2").as_deref(), Some("ok"));
    // Text on the line, and a mark in a column that isn't read, change nothing.
    let level = table(shared, plain, gene);
    assert_eq!(status(&level, &strings("baseline"), false).0, "ok");
    let beside = table(&inline("<t>c.34G&gt;A</t>"), plain, gene).replace(
        "</row></sheetData>",
        &format!(
            "<c r=\"D2\" t=\"inlineStr\"><is>{}</is></c></row></sheetData>",
            run("superscript")
        ),
    );
    let (made, _) = finished(&simple(&beside), &[]);
    assert_eq!(at(&text_of(&made, SHEET), "E2").as_deref(), Some("ok"));
}

/// Nobody waits for thousands of answers that then have no room in the file.
#[test]
fn a_table_without_room_is_refused_before_anything_is_sent() {
    let far = |column: &str| {
        let row = format!("<c r=\"{column}1\" t=\"inlineStr\"><is><t>x</t></is></c></row>");
        rows(TABLE).replacen("</row>", &row, 1)
    };
    // Just over the limit: 1,013 cells in each of 4,932 rows, and one more counted for each row.
    let many: String = (4..4_933)
        .map(|row| format!("<row r=\"{row}\"><c r=\"A{row}\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B{row}\" t=\"inlineStr\"><is><t>c.35G&gt;A</t></is></c></row>"))
        .collect();
    let long = far("ALL").replace("</sheetData>", &format!("{many}</sheetData>"));
    for (inside, reason) in [
        (far("XFA"), "no free columns"),
        (long, "more than 5,000,000 cells"),
    ] {
        let said = refused(&simple(&inside), &[]);
        assert!(said.contains(reason) && said.contains(".tsv"), "{said}");
    }
    // As a text it has room.
    let folder = std::env::temp_dir().join(format!("hgvs-room-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let from = folder.join("wide.xlsx");
    fs::write(&from, simple(&far("XFA"))).unwrap();
    let (out, _) = ask(recorded, &[from.to_str().unwrap()], b"");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_hidden_sheet_is_read_only_by_its_name_and_that_is_said() {
    let (small, large) = (rows(&TABLE[..2]), rows(TABLE));
    let mut all = parts(&[("Shown", &small), ("Old", &large)], "", "");
    all[2].1 = text_of(&all, "xl/workbook.xml")
        .replace("name=\"Old\"", "name=\"Old\" state=\"hidden\"")
        .into_bytes();
    let book = zipped(&all);
    let (_, done) = finished(&book, &[]);
    assert!(done.said.starts_with("Sheet: 'Shown'."), "{}", done.said);
    assert!(!done.said.contains("is hidden"), "{}", done.said);
    let (_, done) = finished(&book, &["--sheet", "Old"]);
    assert!(
        done.said.contains("Sheet 'Old' is hidden in the file."),
        "{}",
        done.said
    );
}

#[test]
fn a_merged_cell_counts_for_each_of_its_rows() {
    // The second gene is merged over two rows, and one of them says it again below.
    let table: &[&[&str]] = &[
        &["Gene", "cDNA"],
        &["KRAS", "c.34G>A"],
        &["", "c.35G>A"],
        &["KRAS", "c.35G>A"],
        &["KRAS", "c.34G>A"],
    ];
    let merged = format!(
        "{}<mergeCells count=\"1\"><mergeCell ref=\"A2:A3\"/></mergeCells>",
        rows(table)
    );
    let (made, _) = finished(&simple(&merged), &[]);
    assert_eq!(at(&text_of(&made, SHEET), "F3").as_deref(), Some("KRAS"));
}

#[test]
fn a_merged_cell_beside_the_table_is_never_written_into() {
    let wide = format!(
        "{}<mergeCells count=\"1\"><mergeCell ref=\"B2:D2\"/></mergeCells>",
        rows(TABLE)
    );
    let (made, _) = finished(&simple(&wide), &[]);
    let xml = text_of(&made, SHEET);
    assert_eq!(
        (at(&xml, "C1"), at(&xml, "E1").as_deref()),
        (None, Some("hgvs_status"))
    );
}

#[test]
fn dates_read_as_a_person_sees_them_in_both_calendars() {
    let table = |day: u32, year: u32, month: u32| {
        format!("<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>{}</sheetData>", [(2, 1, day), (3, 2, year), (4, 3, month)].map(|(row, style, value)| format!("<row r=\"{row}\"><c r=\"A{row}\" s=\"{style}\"><v>{value}</v></c><c r=\"B{row}\" t=\"inlineStr\"><is><t>c.35G&gt;A</t></is></c></row>")).concat())
    };
    let notes = |inside: &str, settings: &str| {
        let book = zipped(&parts(&[("S", inside)], "", settings));
        let (made, done) = finished(&book, &[]);
        assert!(done.sent.is_empty(), "{:?}", done.sent);
        let xml = text_of(&made, SHEET);
        [2, 3, 4].map(|row| {
            let note = at(&xml, &format!("D{row}")).unwrap();
            note.trim_start_matches("The gene is the date ")
                .split(',')
                .next()
                .unwrap()
                .to_owned()
        })
    };
    let expected = ["2-Sep", "2026-03-01", "Dec-26"];
    assert_eq!(notes(&table(46267, 46082, 46357), ""), expected);
    assert_eq!(
        notes(&table(44805, 44620, 44895), "<workbookPr date1904=\"1\"/>"),
        expected
    );
}

#[test]
fn texts_are_read_from_wherever_excel_keeps_them() {
    let strings = "<si><t>Gene</t></si><si><t>cDNA</t></si><si><r><t>KR</t></r><r><rPr><b/></rPr><t>AS</t></r><rPh sb=\"0\" eb=\"1\"><t>x</t></rPh></si><si><t>c.34G&gt;A_x000D_</t></si>";
    let inside = "<dimension ref=\"A1\"/><sheetData><row><c t=\"s\"><v>0</v></c><c t=\"s\"><v>1</v></c></row><row><c t=\"s\"><v>2</v></c><c t=\"s\"><v>3</v></c><c/></row><row r=\"3\" spans=\"1:2\"><c r=\"A3\" t=\"str\"><f>UPPER(\"kras\")</f><v>KRAS</v></c><c r=\"B3\" t=\"str\"><f>B2</f><v>c.35G&gt;A</v></c></row></sheetData>";
    let (made, done) = finished(&zipped(&parts(&[("S", inside)], strings, "")), &[]);
    assert_eq!(done.sent, ["KRAS c.34G>A", "KRAS c.35G>A"]);
    let xml = text_of(&made, SHEET);
    // The cells without a place count on from the one before, so ours stand behind all of them.
    assert_eq!(at(&xml, "D1").as_deref(), Some("hgvs_status"));
    assert!(
        xml.contains("<dimension ref=\"A1:P3\"/>") && !xml.contains("spans"),
        "{xml}"
    );
}

#[test]
fn a_file_of_another_program_keeps_its_prefix() {
    let inside = rows(TABLE)
        .replace("</", "</x:")
        .replace("<", "<x:")
        .replace("<x:/x:", "</x:");
    let mut all = parts(&[("S", "")], "", "");
    all.last_mut().unwrap().1 = format!("<x:worksheet xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">{inside}</x:worksheet>").into_bytes();
    let (made, _) = finished(&zipped(&all), &[]);
    let xml = text_of(&made, SHEET);
    assert!(
        xml.contains("<x:c r=\"F2\" t=\"inlineStr\"><x:is><x:t>KRAS</x:t></x:is></x:c>"),
        "{xml}"
    );
}

#[test]
fn our_columns_are_never_hidden() {
    let hidden = format!(
        "<cols><col min=\"1\" max=\"2\" width=\"30\" customWidth=\"1\"/><col min=\"3\" max=\"16384\" width=\"9\" hidden=\"1\"/></cols>{}",
        rows(TABLE)
    );
    let (made, _) = finished(&simple(&hidden), &[]);
    let xml = text_of(&made, SHEET);
    let expected = "<cols><col min=\"1\" max=\"2\" width=\"30\" customWidth=\"1\"/><col min=\"3\" max=\"15\" width=\"9\"/><col min=\"16\" max=\"16384\" width=\"9\" hidden=\"1\"/></cols>";
    assert!(xml.contains(expected), "{xml}");
}

#[test]
fn a_second_run_adds_a_second_set() {
    let first = run(&simple(&rows(TABLE)), &[]).file.unwrap();
    let (made, _) = finished(&first, &[]);
    let xml = text_of(&made, SHEET);
    assert_eq!(
        (at(&xml, "C1").as_deref(), at(&xml, "P1").as_deref()),
        (Some("hgvs_status"), Some("hgvs_status_2"))
    );
}

#[test]
fn a_formula_that_was_never_counted_isnt_an_empty_cell() {
    let inside = rows(TABLE).replacen(
        "<c r=\"B3\" t=\"inlineStr\"><is><t>c.35G>A</t></is></c>",
        "<c r=\"B3\"><f>D3&amp;\"G\"</f></c>",
        1,
    );
    let (made, _) = finished(&simple(&inside), &[]);
    assert_eq!(
        at(&text_of(&made, SHEET), "C3").as_deref(),
        Some("not_read")
    );
}

#[test]
fn the_table_goes_to_the_screen_or_into_a_text_file_too() {
    let (out, _) = ask(recorded, &["-"], &simple(&rows(TABLE)));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).starts_with("Gene\tcDNA\thgvs_status\t"),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(text(&out.stdout).lines().count(), 3);
    let folder = std::env::temp_dir().join(format!("hgvs-excel-text-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let to = folder.join("made.csv");
    let (out, _) = ask(
        recorded,
        &["-", "-o", to.to_str().unwrap()],
        &simple(&rows(TABLE)),
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        fs::read_to_string(&to)
            .unwrap()
            .starts_with("Gene,cDNA,hgvs_status,")
    );
    let to = folder.join("made.xlsx");
    let (out, calls) = ask(
        recorded,
        &["-", "-o", to.to_str().unwrap()],
        b"Gene\tcDNA\nKRAS\tc.34G>A\n",
    );
    assert_eq!((out.status.code(), calls.len()), (Some(2), 0));
    assert!(
        text(&out.stderr).contains("can't become an Excel file"),
        "{}",
        text(&out.stderr)
    );
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_file_with_macros_keeps_its_ending() {
    let mut all = parts(&[("S", &rows(TABLE))], "", "");
    let types = &mut all[0].1;
    *types = String::from_utf8(types.clone())
        .unwrap()
        .replace(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
            "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
        )
        .into_bytes();
    let book = zipped(&all);
    assert!(refused(&book, &[]).contains("name it .xlsm"));
    assert_eq!(run_as("book.xlsm", &book, &[]).code, Some(0));
}

#[test]
fn a_harmful_file_is_refused_with_the_reason() {
    let with = |change: &dyn Fn(&mut Vec<Part>)| {
        let mut all = parts(&[("S", &rows(TABLE))], "", "");
        change(&mut all);
        zipped(&all)
    };
    let sheet = |text: String| {
        with(&move |all: &mut Vec<Part>| all.last_mut().unwrap().1 = text.clone().into_bytes())
    };
    let bomb = with(&|all| all[5].1 = vec![b' '; 300 << 20]);
    assert!(bomb.len() < 4 << 20, "the bomb is {} bytes", bomb.len());
    let entity = "<!DOCTYPE x [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b SYSTEM \"file:///etc/passwd\">]><worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>&a;&b;</t></is></c></row></sheetData></worksheet>";
    let many = "<worksheet><sheetData><row r=\"1\"><c r=\"XFD1\"><v>1</v></c></row></sheetData></worksheet>";
    let rows_of =
        (1..500).map(|row| format!("<row r=\"{row}\"><c r=\"XFD{row}\"><v>1</v></c></row>"));
    let wide = many.replace(
        "<row r=\"1\"><c r=\"XFD1\"><v>1</v></c></row>",
        &rows_of.collect::<String>(),
    );
    let outside = |name: &'static str| {
        with(&move |all: &mut Vec<Part>| all.push((name.to_owned(), b"x".to_vec())))
    };
    let twice = with(&|all| all.push(("XL/worksheets/SHEET1.xml".to_owned(), b"x".to_vec())));
    let mut overlap = simple(&rows(TABLE));
    let list = overlap
        .windows(4)
        .position(|part| part == b"PK\x01\x02")
        .unwrap();
    let second = list
        + 4
        + overlap[list + 4..]
            .windows(4)
            .position(|part| part == b"PK\x01\x02")
            .unwrap();
    let start: Vec<u8> = overlap[list + 42..list + 46].to_vec();
    overlap[second + 42..second + 46].copy_from_slice(&start);
    let whole = simple(&rows(TABLE));
    for (what, book, says) in [
        ("bomb", bomb, "more than 256 MB"),
        ("entity", sheet(entity.to_owned()), "entities of its own"),
        ("cells", sheet(wide), "more than 5,000,000 cells"),
        ("up", outside("../../etc/passwd"), "outside of the file"),
        ("root", outside("/etc/passwd"), "outside of the file"),
        ("windows", outside("xl\\..\\..\\x"), "outside of the file"),
        ("twice", twice, "twice"),
        ("overlap", overlap, "damaged"),
        ("cut", whole[..whole.len() / 2].to_vec(), "damaged"),
        (
            "open",
            sheet("<worksheet><sheetData><row r=\"1\">".to_owned()),
            "damaged",
        ),
        (
            "order",
            sheet(
                "<worksheet><sheetData><row r=\"2\"/><row r=\"1\"/></sheetData></worksheet>"
                    .to_owned(),
            ),
            "damaged",
        ),
    ] {
        let said = refused(&book, &[]);
        assert!(said.contains(says), "{what}: {said}");
    }
}

/// Files that stay just below the limit of one part, or lie about their size.
#[test]
fn a_file_that_adds_up_is_refused_too() {
    let whole = || parts(&[("S", &rows(TABLE))], "", "");
    let mut texts = whole();
    texts[5].1 = format!("<sst>{}</sst>", "<si/>".repeat(6_000_000)).into_bytes();
    let mut styles = whole();
    styles[4].1 = vec![b' '; 40 << 20];
    let mut twice = whole();
    let book = String::from_utf8(twice[2].1.clone()).unwrap();
    let sheet = book.split("<sheets>").nth(1).unwrap();
    let sheet = sheet.split("</sheets>").next().unwrap();
    twice[2].1 = book.replace(sheet, &sheet.repeat(3)).into_bytes();
    // The size stands behind the checksum and the packed size, in the list at the end.
    let mut lie = simple(&rows(TABLE));
    let name = lie
        .windows(24)
        .rposition(|part| part == b"xl/worksheets/sheet1.xml");
    let size = name.unwrap() - 22;
    lie[size..size + 4].copy_from_slice(&10_u32.to_le_bytes());
    let mut sum = simple(&rows(TABLE));
    for at in 0..sum.len() - 46 {
        if &sum[at..at + 4] == b"PK\x01\x02" {
            sum[at + 24..at + 28].copy_from_slice(&(300_u32 << 20).to_le_bytes());
        }
    }
    for (what, book, says) in [
        ("texts", zipped(&texts), "more than 5,000,000 texts"),
        ("styles", zipped(&styles), "more than 32 MB"),
        ("twice", zipped(&twice), "damaged"),
        ("lie", lie, "damaged"),
        ("sum", sum, "more than 2 GB"),
    ] {
        let said = refused(&book, &[]);
        assert!(said.contains(says), "{what}: {said}");
    }
}

#[test]
fn a_link_to_another_file_stays_and_is_never_followed() {
    let mut all = parts(&[("S", &rows(TABLE))], "", "");
    let link = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath\" Target=\"file:///etc/hostname\" TargetMode=\"External\"/></Relationships>";
    all.push((
        "xl/externalLinks/_rels/externalLink1.xml.rels".to_owned(),
        link.as_bytes().to_vec(),
    ));
    let (made, _) = finished(&zipped(&all), &[]);
    assert_eq!(
        text_of(&made, "xl/externalLinks/_rels/externalLink1.xml.rels"),
        link
    );
    // A sheet that is somewhere else can't be read.
    let links = &mut all[3].1;
    *links = String::from_utf8(links.clone())
        .unwrap()
        .replace(
            "Target=\"worksheets/sheet1.xml\"",
            "Target=\"https://example.org/sheet1.xml\" TargetMode=\"External\"",
        )
        .into_bytes();
    assert!(refused(&zipped(&all), &[]).contains("outside of the file"));
}

#[test]
fn other_kinds_of_files_say_what_to_do() {
    let mut old = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".to_vec();
    assert!(refused(&old, &[]).contains("old Excel file (.xls)"));
    old.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
    assert!(refused(&old, &[]).contains("password"));
    let zip = |names: &[&str]| {
        zipped(
            &names
                .iter()
                .map(|name| ((*name).to_owned(), b"<x/>".to_vec()))
                .collect::<Vec<_>>(),
        )
    };
    assert!(refused(&zip(&["mimetype", "content.xml"]), &[]).contains("OpenDocument"));
    assert!(refused(&zip(&["[Content_Types].xml", "xl/workbook.bin"]), &[]).contains(".xlsb"));
    assert!(refused(&zip(&["[Content_Types].xml", "word/document.xml"]), &[]).contains("Word"));
    assert!(refused(&zip(&["photo.jpg"]), &[]).contains("isn't an Excel file"));
    assert!(refused(&simple("<sheetData/>"), &[]).contains("empty"));
}

#[test]
fn sheet_and_long_output_options_and_refusals() {
    let one: &[&[&str]] = &[&["Gene", "cDNA"], &["KRAS", "c.34G>A"]];
    let two_sheets = zipped(&parts(
        &[("Fullest", &rows(TABLE)), ("Mine", &rows(one))],
        "",
        "",
    ));
    for pick in ["Mine", "2"] {
        let (parts, done) = finished(&two_sheets, &["--sheet", pick]);
        assert_eq!(done.sent, ["KRAS c.34G>A"], "--sheet {pick}");
        assert_eq!(
            at(&text_of(&parts, SHEET), "C1"),
            None,
            "sheet 1 must stay untouched for --sheet {pick}"
        );
        let s2 = text_of(&parts, "xl/worksheets/sheet2.xml");
        super::check_kras_sheet(&s2)
            .unwrap_or_else(|e| panic!("--sheet {pick} sheet2 mismatch: {e}"));
    }

    let book = zipped(&parts(&[("Notes", &rows(TABLE))], "", ""));
    for bad in ["0", "99"] {
        let said = refused(&book, &["--sheet", bad]);
        assert!(
            said.to_ascii_lowercase().contains("sheet"),
            "--sheet {bad}: {said}"
        );
    }
    let said = super::refused(&["--sheet", "Notes", "-"], b"Gene\tcDNA\nKRAS\tc.34G>A\n");
    assert!(said.contains("Only an Excel file has sheets"), "{said}");
    check_long_output_files(&book);
}

fn check_long_output_files(book: &[u8]) {
    let number = FOLDERS.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("hgvs-output-long-{}-{number}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let csv_in = dir.join("in.csv");
    let xlsx_in = dir.join("in.xlsx");
    fs::write(&csv_in, "Gene,cDNA\nKRAS,c.34G>A\n").unwrap();
    fs::write(&xlsx_in, book).unwrap();

    let csv_out = dir.join("out.csv");
    let (out, _) = ask(
        recorded,
        &[
            csv_in.to_str().unwrap(),
            "--output",
            csv_out.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let csv_text = fs::read_to_string(&csv_out).unwrap();
    let csv_lines: Vec<_> = csv_text.lines().collect();
    assert_eq!(csv_lines.len(), 2, "{csv_text}");
    assert_eq!(
        csv_lines[0],
        format!("Gene,cDNA,{}", super::TABLE_HEADS.join(","))
    );
    let want_csv_prefix = format!(
        "KRAS,c.34G>A,check,\"{}\",{},\"{}",
        super::KRAS_G12S[1],
        super::KRAS_G12S[2..].join(","),
        super::data_prefix()
    );
    assert!(
        csv_lines[1].starts_with(&want_csv_prefix),
        "csv row mismatch:\n got: {}\nwant prefix: {want_csv_prefix}",
        csv_lines[1]
    );

    let xlsx_out = dir.join("out.xlsx");
    let (out, _) = ask(
        recorded,
        &[
            xlsx_in.to_str().unwrap(),
            "--output",
            xlsx_out.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    super::check_kras_workbook(&fs::read(&xlsx_out).unwrap())
        .unwrap_or_else(|e| panic!("out.xlsx mismatch: {e}"));

    let tsv_out = dir.join("out.tsv");
    let (out, _) = ask(
        recorded,
        &[
            xlsx_in.to_str().unwrap(),
            "--output",
            tsv_out.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_long_tsv_output(&fs::read_to_string(&tsv_out).unwrap());

    for (from, to, want) in [
        (&csv_in, &csv_in, "must not overwrite the input file"),
        (&csv_in, &dir, "path is a directory"),
        (&csv_in, &dir.join("bad.xlsx"), "can't become an Excel file"),
    ] {
        let (out, calls) = ask(
            recorded,
            &[from.to_str().unwrap(), "--output", to.to_str().unwrap()],
            b"",
        );
        assert_eq!((out.status.code(), calls.len()), (Some(2), 0));
        assert!(text(&out.stderr).contains(want), "{}", text(&out.stderr));
    }
    fs::remove_dir_all(&dir).unwrap();
}

fn assert_long_tsv_output(tsv_text: &str) {
    let tsv_lines: Vec<_> = tsv_text.lines().collect();
    assert_eq!(tsv_lines.len(), 3, "{tsv_text}");
    assert_eq!(
        tsv_lines[0],
        format!("Gene\tcDNA\t{}", super::TABLE_HEADS.join("\t"))
    );
    let row1: Vec<_> = tsv_lines[1].split('\t').collect();
    let want_r1: Vec<_> = ["KRAS", "c.34G>A"]
        .into_iter()
        .chain(*super::KRAS_G12S)
        .collect();
    assert_eq!(row1.len(), 15, "{row1:?}");
    assert_eq!(row1[..14], want_r1[..], "out.tsv row 1 mismatch");
    assert!(row1[14].starts_with(super::data_prefix()), "{row1:?}");
    let row2: Vec<_> = tsv_lines[2].split('\t').collect();
    assert_eq!(row2.len(), 15, "{row2:?}");
    assert_eq!(
        row2[..14],
        [
            "KRAS",
            "c.35G>A",
            "check",
            "The table names no transcript, so this is on NM_004985.5, the gene's default one, and nothing confirms it. ClinVar 12582 for tumors: somatic_clinical_impact: Tier I - Strong (for diagnosis (7), a better outlook (1); also Tier II - Potential, for diagnosis (3)), oncogenicity: Oncogenic.",
            "NM_004985.5:c.35G>A",
            "KRAS",
            "NM_004985.5:c.35G>A",
            "NP_004976.2:p.(Gly12Asp)",
            "NC_000012.12:g.25245350C>T",
            "12582",
            "Pathogenic/Likely pathogenic",
            "2",
            "",
            "0.00000273867",
        ],
        "out.tsv row 2 mismatch"
    );
    assert!(row2[14].starts_with(super::data_prefix()), "{row2:?}");
}

#[test]
fn debug_never_prints_workbook_contents() {
    const KEY: &str = "invented-key-for-this-test";
    let sheet_xml = format!(
        "<sheetData>\
         <row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>\
         <row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>{KEY}</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c></row>\
         </sheetData>"
    );
    let shared = format!("<si><t>Gene-{KEY}</t></si>");
    let bytes = zipped(&parts(&[("Sheet1", &sheet_xml)], &shared, ""));
    let workbook = hgvs_sh::excel::Workbook::open(bytes).unwrap();
    let grid = workbook.read(0).unwrap();
    assert!(
        !format!("{workbook:?}").contains(KEY),
        "Workbook Debug leaked content: {workbook:?}"
    );
    assert!(
        !format!("{grid:?}").contains(KEY),
        "Grid Debug leaked content: {grid:?}"
    );
    let added = vec![vec!["note".to_owned()], vec!["ok".to_owned()]];
    let mut making = hgvs_sh::excel::Making::new(0, 0);
    for stage in 0..4 {
        assert!(
            !format!("{making:?}").contains(KEY),
            "Making Debug leaked content at stage {stage}: {making:?}"
        );
        if making
            .step(&workbook, &grid, &added, &[])
            .unwrap()
            .is_some()
        {
            break;
        }
    }
    assert!(
        !format!("{making:?}").contains(KEY),
        "Making Debug leaked content after final stage: {making:?}"
    );
}

#[test]
fn crafted_workbook_xml_attributes_and_prefix_cannot_inject_xml() {
    // 1. Non-numeric s attribute with XML-encoded injection payload on header cell and empty cell C2.
    let evil_s = "0&quot;&gt;&lt;injected/&gt;&lt;c r=&quot;Z9";
    let crafted_style = format!(
        "<dimension ref=\"A1:C2\"/>\
         <sheetData>\
         <row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" s=\"{evil_s}\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>\
         <row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c><c r=\"C2\" s=\"{evil_s}\"/></row>\
         </sheetData>"
    );
    let (made, _) = finished(&simple(&crafted_style), &[]);
    let out_sheet = text_of(&made, SHEET);
    assert!(
        !out_sheet.contains("<injected") && !out_sheet.contains("r=\"Z9\""),
        "style attribute injected XML into sheet: {out_sheet}"
    );
    for (place, element, _) in cells(&out_sheet) {
        if !matches!(place.as_str(), "A1" | "B1" | "A2" | "B2") {
            assert!(
                !element.contains(" s=") && !element.contains("Z9"),
                "our cell {place} inherited crafted style: {element}"
            );
        }
    }
    assert_eq!(at(&out_sheet, "C1").as_deref(), Some("hgvs_status"));
    assert_eq!(at(&out_sheet, "C2").as_deref(), Some("check"));
    assert_eq!(at(&out_sheet, "E2").as_deref(), Some("NM_004985.5:c.34G>A"));

    // 1b. A valid numeric style on the header cell still carries over to our header cells.
    let numeric_style = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" s=\"1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c></row>",
        "</sheetData>"
    );
    let (made, _) = finished(&simple(numeric_style), &[]);
    let out_sheet = text_of(&made, SHEET);
    let c1 = cells(&out_sheet)
        .into_iter()
        .find(|(place, _, _)| place == "C1")
        .unwrap();
    assert!(c1.1.contains(" s=\"1\""), "numeric style lost: {}", c1.1);

    // 2. Single-quoted attributes on <dimension>, <col hidden="1">, and <row spans="1:2"> holding <, >, ".
    let crafted_attrs = concat!(
        "<dimension ref=\"A1:B2\" custom='a&lt;b\"c&gt;d'/>",
        "<cols><col min=\"1\" max=\"20\" hidden=\"1\" custom='x\"y&lt;z&gt;'/></cols>",
        "<sheetData>",
        "<row r=\"1\" spans=\"1:2\" custom='p\"q&lt;r&gt;'><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>",
        "<row r=\"2\" spans=\"1:2\"><c r=\"A2\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c></row>",
        "</sheetData>"
    );
    let (made, _) = finished(&simple(crafted_attrs), &[]);
    let out_sheet = text_of(&made, SHEET);
    assert!(
        out_sheet.contains("custom=\"a&lt;b&quot;c&gt;d\""),
        "dimension attribute not safely escaped: {out_sheet}"
    );
    assert!(
        out_sheet.contains("custom=\"x&quot;y&lt;z&gt;\""),
        "col attribute not safely escaped: {out_sheet}"
    );
    assert!(
        out_sheet.contains("custom=\"p&quot;q&lt;r&gt;\""),
        "row attribute not safely escaped: {out_sheet}"
    );
    assert_eq!(at(&out_sheet, "C1").as_deref(), Some("hgvs_status"));
    assert_eq!(at(&out_sheet, "C2").as_deref(), Some("check"));

    // 3. Crafted namespace prefix with illegal XML name characters must be refused, never copied.
    let bad_prefix = concat!(
        "<sheetData>",
        "<a\"b:row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></a\"b:row>",
        "<a\"b:row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c></a\"b:row>",
        "</sheetData>"
    );
    let err = refused(&simple(bad_prefix), &[]);
    assert!(
        err.contains("damaged"),
        "bad prefix should be refused as damaged: {err}"
    );

    // 4. Unknown entity in a rewritten <row> attribute must fail as damaged, never slip through.
    let bad_entity = concat!(
        "<sheetData>",
        "<row r=\"1\" spans=\"1:2\" custom=\"a&unknown;b\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c></row>",
        "</sheetData>"
    );
    let done = run(&simple(bad_entity), &[]);
    assert_ne!(done.code, Some(0), "bad entity must fail: {}", done.said);
    assert!(done.file.is_none(), "no file may be written on bad entity");
    assert!(done.said.contains("damaged"), "{}", done.said);
}

#[test]
fn hostile_xml_attribute_name_is_refused() {
    // Hostile XML name in an attribute on a rewritten element (accepted by quick-xml's scanner,
    // so only the XML name check stops it).
    let bad_attr_name = concat!(
        "<sheetData>",
        "<row r=\"1\" spans=\"1:2\" a:b:c=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c></row>",
        "</sheetData>"
    );
    let done = run(&simple(bad_attr_name), &[]);
    assert_ne!(
        done.code,
        Some(0),
        "hostile attribute name must fail: {}",
        done.said
    );
    assert!(
        done.file.is_none(),
        "no file may be written on bad attr name"
    );
    assert!(done.said.contains("damaged"), "{}", done.said);
}

#[test]
fn hostile_xml_element_name_is_refused() {
    // Hostile XML element name (accepted by quick-xml's scanner, so only the XML name check stops it).
    let bad_elem_name = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gene</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>cDNA</t></is></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>KRAS</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>c.34G&gt;A</t></is></c></row>",
        "</sheetData>",
        "<1bad$elem/>"
    );
    let done = run(&simple(bad_elem_name), &[]);
    assert_ne!(
        done.code,
        Some(0),
        "hostile element name must fail: {}",
        done.said
    );
    assert!(
        done.file.is_none(),
        "no file may be written on bad elem name"
    );
    assert!(done.said.contains("damaged"), "{}", done.said);
}
