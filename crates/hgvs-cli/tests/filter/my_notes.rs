//! A person's own notes: written beside a variant in a page, kept in the file that they save, and
//! there again when that file is opened. The command is the judge of every saved file.

use super::in_a_page::{Page, complete};
use super::{HEADER, pipe, service};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::cell::RefCell;

const START: &str = "##fileformat=VCFv4.2\n##reference=GRCh38\n##INFO=<ID=AC,Number=A,Type=Integer,Description=\"Copies\">\n";
const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tone\ttwo\n";
/// The line that says whose notes these are.
const OURS: &str = "##INFO=<ID=HGVS_my_note,Number=A,Type=String,Description=\"A person's own note on this allele, percent-encoded\">\n";
const ROWS: &str = "chr1\t100\trs1\tG\tT,C\t50\tPASS\tAC=1,1\tDP\t40\t5\n\
    chr1\t200\t.\tA\tC\t50\tPASS\t.\tDP\t30\t6\n\
    chr1\t300\t.\tC\tA\t50\tq10\tAC=2;DB\tDP\t10\t7\n\
    chr1\t400\t.\tC\t<DEL>\t50\tPASS\tDB\tDP\t20\t8\n";

fn file() -> String {
    format!("{START}{COLUMNS}{ROWS}")
}

/// Reads only the file, so that nothing is looked up.
const FILE_ONLY: &[&str] = &["position", "alt", "hgvs_my_note"];

fn open<'a>(vcf: &'a str, ask: &Value) -> Page<'a> {
    Page::open(&service, vcf, ask).unwrap()
}

fn write(page: &mut Page<'_>, row: usize, alt: &str, text: &str) {
    let call = json!({"do": "set_note", "row": row, "alt": alt, "text": text});
    page.ask(&call).unwrap();
}

/// The place, the allele and the note of each variant that is listed.
fn listed(page: &mut Page<'_>, noted: bool) -> Vec<(u64, String, String)> {
    let call = json!({"do": "page", "from": 0, "count": 100, "noted": noted});
    let shown = page.wait(&call).unwrap();
    let entries = shown["entries"].as_array().unwrap();
    assert_eq!(shown["total"], entries.len());
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let entry = |entry: &Value| {
        let row = entry["row"].as_u64().unwrap();
        (row, text(&entry["alt"]), text(&entry["note"]))
    };
    entries.iter().map(entry).collect()
}

/// The notes that a page shows, without the variants that have none.
fn notes(page: &mut Page<'_>) -> Vec<(u64, String, String)> {
    let mut found = listed(page, false);
    found.retain(|(.., note)| !note.is_empty());
    assert_eq!(found, listed(page, true), "the list of those with a note");
    found
}

fn counts(page: &mut Page<'_>) -> (u64, u64) {
    let mine = page.progress()["myNotes"].take();
    let count = |name: &str| mine[name].as_u64().unwrap();
    (count("variants"), count("unsaved"))
}

fn save(page: &mut Page<'_>, format: &str) -> String {
    page.save_as(format, &Value::Null).unwrap()
}

/// A saved table can have columns after a person's own note.
fn saved_notes(table: &str) -> impl Iterator<Item = &str> {
    let mut lines = table.lines();
    let column = lines
        .next()
        .unwrap()
        .split('\t')
        .position(|key| key == "hgvs_my_note")
        .unwrap();
    lines.map(move |line| line.split('\t').nth(column).unwrap())
}

/// The INFO column of each row.
fn info(vcf: &str) -> Vec<&str> {
    let rows = vcf.lines().filter(|line| !line.starts_with('#'));
    rows.map(|row| row.split('\t').nth(7).unwrap()).collect()
}

/// The command keeps the notes of a file as they are, and its table has them as the page's does.
fn command_agrees(vcf: &str, args: &[&str]) {
    let said = |form: &[&str]| {
        let full = |call: &Call| complete(&service, call);
        let output = pipe(full, vcf, &[form, args].concat()).0;
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let ask = match args {
        [] => json!({}),
        ["--filter", filter, "--sample", sample] => json!({"filter": filter, "sample": sample}),
        _ => panic!("no such question"),
    };
    let mut page = open(vcf, &ask);
    assert_eq!(
        save(&mut page, "vcf"),
        said(&["vcf", "-", "--out-format", "vcf"])
    );
    assert_eq!(save(&mut page, "tsv"), said(&["--tsv", "vcf", "-"]));
}

const SIGNS: &str = "Ask, again; a=b & c|d: 100% \"sure\"\n\u{fc}ber \u{1f9ec}\ttab";

#[test]
fn each_allele_keeps_its_own_note_through_a_saved_vcf() {
    let vcf = file();
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    write(&mut page, 1, "T", SIGNS);
    write(&mut page, 1, "C", ".");
    write(&mut page, 4, "<DEL>", "  too long  ");
    let noted = vec![
        (1, "T".into(), SIGNS.into()),
        (1, "C".into(), ".".into()),
        (4, "<DEL>".into(), "too long".into()),
    ];
    assert_eq!(notes(&mut page), noted);
    assert_eq!(counts(&mut page), (3, 3));
    let saved = save(&mut page, "vcf");
    assert_eq!(counts(&mut page), (3, 0));
    let signs = "Ask%2C%20again%3B%20a%3Db%20%26%20c%7Cd:%20100%25%20\"sure\"%0A\u{fc}ber%20\u{1f9ec}%09tab";
    let head = |line: &str| saved.contains(line);
    assert!(head(&format!("{START}{OURS}")), "{saved}");
    let kept: Vec<_> = info(&saved).into_iter().map(without_ours).collect();
    assert_eq!(
        kept,
        [
            &*format!("AC=1,1;HGVS_my_note={signs},%2E"),
            "",
            "AC=2;DB",
            "DB;HGVS_my_note=too%20long",
        ]
    );
    let mut again = open(&saved, &json!({"columns": FILE_ONLY}));
    assert_eq!(notes(&mut again), noted);
    assert_eq!(counts(&mut again), (3, 0));
    command_agrees(&saved, &[]);
    command_agrees(&saved, &["--filter", "depth > 15", "--sample", "one"]);
}

/// The parts of an INFO column that aren't the answers of a lookup.
fn without_ours(info: &str) -> String {
    let parts = info.split(';').filter(|part| {
        *part != "." && (!part.starts_with("HGVS_") || part.starts_with("HGVS_my_note"))
    });
    parts.collect::<Vec<_>>().join(";")
}

#[test]
fn a_saved_file_is_changed_only_where_a_note_was() {
    let vcf = file();
    let mut page = open(&vcf, &json!({}));
    write(&mut page, 1, "C", "one");
    write(&mut page, 2, "C", "two");
    let first = save(&mut page, "vcf");
    let mut page = open(&first, &json!({}));
    assert_eq!(save(&mut page, "vcf"), first, "nothing was changed");
    write(&mut page, 1, "T", "three");
    write(&mut page, 1, "C", "ONE");
    write(&mut page, 2, "C", " ");
    assert_eq!(counts(&mut page), (2, 3));
    let second = save(&mut page, "vcf");
    let wanted = first
        .replace("HGVS_my_note=.,one", "HGVS_my_note=three,ONE")
        .replace("HGVS_my_note=two;", "");
    assert_eq!(second, wanted);
    let mut page = open(&second, &json!({}));
    let kept = [
        (1, "T".into(), "three".into()),
        (1, "C".into(), "ONE".into()),
    ];
    assert_eq!(notes(&mut page), kept);
    // The same text again is no change.
    write(&mut page, 1, "C", "two");
    write(&mut page, 1, "C", "ONE");
    assert_eq!(counts(&mut page), (2, 0));
    assert_eq!(save(&mut page, "vcf"), second);
}

#[test]
fn notes_that_another_program_wrote_stay_as_they_are() {
    // Someone typed a comma, a program left the space, and a sign that no text has stays encoded.
    let row = |info: &str| format!("chr1\t100\t.\tG\tT\t50\tPASS\t{info}\tDP\t40\t5\n");
    let texts = [
        ("HGVS_my_note=yes, or no;DB", "yes, or no"),
        ("HGVS_my_note=100%", "100%"),
        ("HGVS_my_note=a%2", "a%2"),
        ("HGVS_my_note=%FF%zz", "%FF%zz"),
        ("HGVS_my_note=red%1B[31m", "red%1B[31m"),
        ("HGVS_my_note=.", ""),
        ("HGVS_my_note=", ""),
        ("HGVS_my_note", ""),
        ("DB;HGVS_my_notes=1;XHGVS_my_note=2", ""),
    ];
    let rows: String = texts.iter().map(|(info, _)| row(info)).collect();
    let vcf = format!("{START}{OURS}{COLUMNS}{rows}");
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    let shown: Vec<_> = listed(&mut page, false)
        .into_iter()
        .map(|it| it.2)
        .collect();
    assert_eq!(shown, texts.map(|(_, note)| note));
    let saved = save(&mut page, "vcf");
    for ((was, _), is) in texts.iter().zip(info(&saved)) {
        let is: Vec<_> = is.split(';').filter(|part| !is_answer(part)).collect();
        assert_eq!(is.join(";"), *was);
    }
}

fn is_answer(part: &str) -> bool {
    ["HGVS_status", "HGVS_names", "HGVS_clinvar"]
        .iter()
        .any(|start| part.starts_with(start))
}

/// What another program says of its own field with our name.
const THEIRS: &str = "##INFO=<ID=HGVS_my_note,Number=1,Type=Integer,Description=\"Note number\">\n";
const SECOND: &str = "##INFO=<ID=HGVS_my_note_2,Number=A,Type=String,Description=\"A person's own note on this allele, percent-encoded\">\n";

#[test]
fn another_programs_field_of_the_same_name_is_left_alone() {
    let rows = ROWS.replace("AC=1,1", "AC=1,1;HGVS_my_note=7");
    let vcf = format!("{START}{THEIRS}{COLUMNS}{rows}");
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    assert_eq!(notes(&mut page), []);
    write(&mut page, 1, "T", "mine");
    let saved = save(&mut page, "vcf");
    assert!(
        saved.contains(&format!("{START}{THEIRS}{SECOND}")),
        "{saved}"
    );
    let first = info(&saved)[0];
    assert!(
        first.starts_with("AC=1,1;HGVS_my_note=7;HGVS_my_note_2=mine,.;"),
        "{first}"
    );
    let mut again = open(&saved, &json!({"columns": FILE_ONLY}));
    assert_eq!(notes(&mut again), [(1, "T".into(), "mine".into())]);
    write(&mut again, 1, "T", "changed");
    let twice = save(&mut again, "vcf");
    assert_eq!(twice, saved.replace("=mine", "=changed"));
    command_agrees(&saved, &[]);
}

/// Other programs drop our line from the header, or write one of their own. The notes are there
/// all the same, and the next saved file says again what they are.
#[test]
fn notes_outlive_a_program_that_changes_the_header() {
    let start = START
        .lines()
        .take(2)
        .fold(String::new(), |all, line| all + line + "\n");
    let dummy = "##INFO=<ID=HGVS_my_note,Number=1,Type=String,Description=\"Dummy\">\n";
    let short = "##INFO=<ID=HGVS_my_note,Number=A,Type=String,Description=\"Note\">\n";
    let one = ROWS.replace("AC=1,1", "AC=1,1;HGVS_my_note=Ask%2C%20again,%2E");
    let two = one.replace("=Ask", "=7;HGVS_my_note_2=Ask");
    // Every INFO line is gone, or only ours.
    let cases = [
        (START, "", &one, OURS),
        (&*start, "", &one, OURS),
        (START, dummy, &one, OURS),
        (START, short, &one, short),
        (START, THEIRS, &two, &*format!("{THEIRS}{SECOND}")),
        (&*start, "", &two, SECOND),
        (
            START,
            &*format!("{dummy}{}", dummy.replace("note", "note_2")),
            &two,
            &*format!("{dummy}{SECOND}"),
        ),
    ];
    for (start, head, rows, wanted) in cases {
        // The first row has no note of ours, so the field is only known further on.
        let info = if rows.contains("note_2") {
            "HGVS_my_note=5"
        } else {
            "."
        };
        let rows = format!("chr1\t50\t.\tG\tT\t50\tPASS\t{info}\tDP\t40\t5\n{rows}");
        let vcf = format!("{start}{head}{COLUMNS}{rows}");
        let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
        let kept = vec![
            (2, "T".to_owned(), "Ask, again".to_owned()),
            (2, "C".to_owned(), ".".to_owned()),
        ];
        assert_eq!(notes(&mut page), kept, "{head}");
        assert_eq!(counts(&mut page), (2, 0));
        assert!(
            saved_notes(&save(&mut page, "tsv")).any(|n| n == "Ask, again"),
            "{head}"
        );
        write(&mut page, 3, "C", "new");
        let saved = save(&mut page, "vcf");
        assert!(
            saved.contains(&format!("{start}{wanted}")),
            "{wanted}\n{saved}"
        );
        let ids = saved.matches("##INFO=<ID=HGVS_my_note").count();
        assert_eq!(ids, wanted.lines().count(), "{saved}");
        let key = if rows.contains("note_2") {
            "HGVS_my_note_2"
        } else {
            "HGVS_my_note"
        };
        assert_eq!(saved.matches(&format!(";{key}=")).count(), 1, "{saved}");
        assert!(saved.contains(&format!("\t{key}=new")), "{saved}");
        let mut again = open(&saved, &json!({"columns": FILE_ONLY}));
        assert_eq!(notes(&mut again).len(), 3);
        command_agrees(&saved, &[]);
    }
}

/// The command writes its first lines before it has seen every row. So it can't add a column for
/// a field that the header doesn't name, but it never leaves the notes out without a word.
#[test]
fn the_command_says_when_a_table_lacks_notes() {
    let rows = ROWS.replace("AC=1,1", "AC=1,1;HGVS_my_note=one,two");
    let vcf = format!("{START}{COLUMNS}{rows}");
    let run = |args: &[&str]| {
        let output = pipe(|call: &Call| complete(&service, call), &vcf, args).0;
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        (text(output.stdout), text(output.stderr))
    };
    let told = "2 of your own notes aren't in this table, because the header of the file doesn't name their field. Add hgvs_my_note to --columns to see them.";
    for quiet in [&[][..], &["--quiet"]] {
        let (table, said) = run(&[quiet, &["--tsv", "vcf", "-"]].concat());
        assert!(
            !table.contains("hgvs_my_note") && said.contains(told),
            "{said}"
        );
    }
    let columns = [
        "--tsv",
        "vcf",
        "-",
        "--columns",
        "position,alt,hgvs_my_note",
    ];
    let (table, said) = run(&columns);
    assert!(
        table.starts_with("position\talt\thgvs_my_note\n100\tT\tone\n100\tC\ttwo\n"),
        "{table}"
    );
    assert!(!said.contains("your own notes"), "{said}");
    // Whoever chose other columns left them out on purpose, and a VCF has them.
    for args in [
        &["--tsv", "vcf", "-", "--columns", "position"][..],
        &["vcf", "-", "--out-format", "vcf"],
    ] {
        assert!(!run(args).1.contains("your own notes"));
    }
}

#[test]
fn a_note_on_a_row_that_the_filter_hides_is_told_and_can_be_saved() {
    let vcf = file();
    // A deletion without its bases can't be looked up, so nobody knows whether it matches.
    let filters = [
        ("pass", vec!["100", "200", "400"]),
        ("pass and clinvar = missing", vec!["100", "200"]),
    ];
    for (filter, shown) in filters {
        let mut page = open(&vcf, &json!({"filter": filter}));
        write(&mut page, 3, "A", "hidden");
        write(&mut page, 2, "C", "shown");
        // The list with notes is a part of the list.
        assert_eq!(listed(&mut page, true), [(2, "C".into(), "shown".into())]);
        for format in ["vcf", "tsv"] {
            let to_save = page
                .wait(&json!({"do": "to_save", "format": format}))
                .unwrap();
            assert_eq!(to_save["hiddenNotes"], 1, "{format}");
        }
        let saved = save(&mut page, "vcf");
        assert!(!saved.contains("hidden"), "{saved}");
        assert_eq!(counts(&mut page), (2, 1));
        let more = json!({"do": "to_save", "format": "vcf", "withHiddenNotes": true});
        assert_eq!(page.wait(&more).unwrap()["hiddenNotes"], 0);
        let whole = page.save_with_hidden_notes("vcf").unwrap();
        let places = |text: &str| -> Vec<String> {
            let rows = text.lines().filter(|line| line.starts_with("chr1"));
            rows.map(|row| row.split('\t').nth(1).unwrap().to_owned())
                .collect()
        };
        assert_eq!(places(&saved), shown);
        let mut all = shown.clone();
        all.insert(2, "300");
        assert_eq!(places(&whole), all, "in the file's order");
        let row = info(&whole)[2];
        assert!(row.contains("HGVS_my_note=hidden;HGVS_matched=0"), "{row}");
        assert_eq!(counts(&mut page), (2, 0));
        let table = page.save_with_hidden_notes("tsv").unwrap();
        let row = table
            .lines()
            .skip(1)
            .zip(saved_notes(&table))
            .find(|(line, _)| line.contains("\t300\t"))
            .unwrap();
        assert!(row.0.contains("\tno\t") && row.1 == "hidden", "{row:?}");
        assert_eq!(
            table.lines().count(),
            all.len() + 2,
            "a heading and two alleles"
        );
    }
}

#[test]
fn a_hidden_row_that_nobody_could_judge_says_so() {
    let vcf = file().replace("\tDP\t10\t7", "\tDP\t.\t7");
    let mut page = open(&vcf, &json!({"filter": "depth > 15", "sample": "one"}));
    write(&mut page, 3, "A", "look again");
    let whole = page.save_with_hidden_notes("vcf").unwrap();
    assert!(info(&whole)[2].contains("HGVS_matched=."), "{whole}");
    let table = page.save_with_hidden_notes("tsv").unwrap();
    let row = table.lines().find(|line| line.contains("\t300\t")).unwrap();
    assert!(row.contains("\tunknown\t"), "{row}");
}

#[test]
fn the_other_allele_of_a_row_has_its_note_in_a_vcf_and_not_in_a_table() {
    let vcf = file();
    let mut page = open(
        &vcf,
        &json!({"filter": "alt = C and depth > 35", "sample": "one"}),
    );
    write(&mut page, 1, "T", "beside it");
    let hidden = |page: &mut Page<'_>, format: &str| {
        let call = json!({"do": "to_save", "format": format});
        page.wait(&call).unwrap()["hiddenNotes"].clone()
    };
    assert_eq!(
        (hidden(&mut page, "vcf"), hidden(&mut page, "tsv")),
        (json!(0), json!(1))
    );
    assert!(!save(&mut page, "tsv").contains("beside it"));
    assert_eq!(counts(&mut page), (1, 1));
    assert!(save(&mut page, "vcf").contains("HGVS_my_note=beside%20it,."));
    assert_eq!(counts(&mut page), (1, 0));
}

#[test]
fn a_sorted_table_puts_hidden_notes_in_their_order() {
    let vcf = file();
    let ask = json!({"filter": "pass", "sort": "depth desc", "sample": "one"});
    let mut page = open(&vcf, &ask);
    write(&mut page, 3, "A", "least");
    write(&mut page, 4, "<DEL>", "third");
    write(&mut page, 1, "T", "first");
    let order: Vec<_> = listed(&mut page, true).into_iter().map(|it| it.0).collect();
    assert_eq!(order, [1, 4]);
    let table = page.save_with_hidden_notes("tsv").unwrap();
    let notes = saved_notes(&table);
    assert_eq!(
        notes.collect::<Vec<_>>(),
        ["first", "", "", "third", "least"]
    );
}

#[test]
fn a_table_has_the_notes_in_a_column_and_none_runs_as_a_formula() {
    let vcf = file();
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    let usual = save(&mut page, "tsv");
    assert!(!usual.contains("hgvs_my_note"), "no note, no column");
    write(&mut page, 1, "T", "=1+1");
    write(&mut page, 1, "C", "two\nlines\tand a tab");
    write(&mut page, 2, "C", "\"open");
    write(&mut page, 3, "A", "@SUM(A1)");
    let chosen = page.save("tsv").unwrap();
    let wanted = "position\talt\thgvs_my_note\n100\tT\t'=1+1\n100\tC\ttwo lines and a tab\n200\tC\t'\"open\n300\tA\t'@SUM(A1)\n400\t<DEL>\t\n";
    assert_eq!(chosen, wanted);
    assert_eq!(
        counts(&mut page),
        (4, 1),
        "the table lost the tab and newline"
    );
    let mine = page.ask(&json!({"do": "my_notes"})).unwrap();
    let pending: Vec<_> = mine
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["saved"] == false)
        .collect();
    assert_eq!(
        pending,
        [
            &json!({"row": 1, "chromosome": "chr1", "position": 100, "ref": "G", "alt": "C", "note": "two\nlines\tand a tab", "saved": false})
        ]
    );
    let table = save(&mut page, "tsv");
    let lines = table.lines().zip(usual.lines());
    let ends = [
        "hgvs_my_note",
        "'=1+1",
        "two lines and a tab",
        "'\"open",
        "'@SUM(A1)",
        "",
    ];
    for ((line, before), end) in lines.zip(ends) {
        let (prefix, warning) = before.rsplit_once('\t').unwrap();
        assert_eq!(line, format!("{prefix}\t{end}\t{warning}"));
    }
    write(&mut page, 1, "C", "two lines and a tab");
    assert_eq!(counts(&mut page), (4, 0), "this file holds them");
    // A table without the column holds no note.
    write(&mut page, 1, "T", "new");
    page.save_as("tsv", &json!(["position"])).unwrap();
    assert_eq!(counts(&mut page), (4, 1));
    // The page itself shows what was typed.
    write(&mut page, 1, "T", "=1+1");
    assert_eq!(notes(&mut page)[0].2, "=1+1");
}

#[test]
fn a_table_holds_one_space_for_an_imported_pair_of_line_break_characters() {
    let vcf = format!(
        "{START}{COLUMNS}chr1\t100\t.\tG\tT\t50\tPASS\tHGVS_my_note=left%0D%0Aright\tDP\t40\t5\n"
    );
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    assert_eq!(
        page.save("tsv").unwrap(),
        "position\talt\thgvs_my_note\n100\tT\tleft right\n"
    );
    for (text, saved) in [("left  right", false), ("left right", true)] {
        write(&mut page, 1, "T", text);
        assert_eq!(
            page.ask(&json!({"do": "my_notes"})).unwrap(),
            json!([{"row": 1, "chromosome": "chr1", "position": 100, "ref": "G", "alt": "T", "note": text, "saved": saved}])
        );
        assert_eq!(counts(&mut page), (1, u64::from(!saved)));
    }
}

#[test]
fn a_table_that_flattens_a_note_leaves_the_exact_copy_beside_it() {
    let vcf = file();
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    write(&mut page, 2, "C", "two\nlines");
    page.save("tsv").unwrap();
    assert_eq!(counts(&mut page), (1, 1), "only a table has it");
    page.save("vcf").unwrap();
    assert_eq!(counts(&mut page), (1, 0));
    page.save("tsv").unwrap();
    assert_eq!(counts(&mut page), (1, 0), "the VCF is still there");
    write(&mut page, 2, "C", "another");
    page.save("tsv").unwrap();
    write(&mut page, 2, "C", "two\nlines");
    assert_eq!(counts(&mut page), (1, 1), "a newer file says another text");
}

#[test]
fn the_newest_file_covering_an_allele_decides_which_text_is_saved() {
    let vcf = file();
    let mut page = open(
        &vcf,
        &json!({"columns": FILE_ONLY, "filter": "position = 200"}),
    );
    write(&mut page, 2, "C", "first");
    assert_eq!(
        page.save("tsv").unwrap(),
        "position\talt\thgvs_my_note\n200\tC\tfirst\n"
    );
    write(&mut page, 2, "C", "second");
    assert_eq!(
        page.save("tsv").unwrap(),
        "position\talt\thgvs_my_note\n200\tC\tsecond\n"
    );
    for (text, saved) in [("second", true), ("first", false)] {
        write(&mut page, 2, "C", text);
        assert_eq!(
            page.ask(&json!({"do": "my_notes"})).unwrap(),
            json!([{"row": 2, "chromosome": "chr1", "position": 200, "ref": "A", "alt": "C", "note": text, "saved": saved}])
        );
        assert_eq!(counts(&mut page), (1, u64::from(!saved)));
    }
}

#[test]
fn a_saved_empty_cell_confirms_a_removal() {
    let vcf = file();
    let mut page = open(
        &vcf,
        &json!({"columns": FILE_ONLY, "filter": "position = 200"}),
    );
    write(&mut page, 2, "C", "before");
    assert_eq!(
        page.save("tsv").unwrap(),
        "position\talt\thgvs_my_note\n200\tC\tbefore\n"
    );
    write(&mut page, 2, "C", "");
    assert_eq!(
        page.ask(&json!({"do": "my_notes"})).unwrap(),
        json!([{"row": 2, "chromosome": "chr1", "position": 200, "ref": "A", "alt": "C", "note": "", "saved": false}])
    );
    assert_eq!(
        page.save("tsv").unwrap(),
        "position\talt\thgvs_my_note\n200\tC\t\n"
    );
    assert_eq!(page.ask(&json!({"do": "my_notes"})).unwrap(), json!([]));
    assert_eq!(counts(&mut page), (0, 0));
}

#[test]
fn a_note_outlives_every_new_question() {
    let vcf = file();
    let ask = |sample: &str, filter: &str| json!({"do": "ask", "ask": {"sample": sample, "filter": filter, "columns": FILE_ONLY}});
    let mut page = open(&vcf, &ask("one", "depth > 15")["ask"]);
    write(&mut page, 1, "T", "kept");
    // The values of somebody else are read from the file again.
    for call in [
        ask("two", "depth > 1"),
        ask("one", ""),
        ask("two", "depth > 4"),
    ] {
        page.ask(&call).unwrap();
        page.work().unwrap();
        assert_eq!(notes(&mut page), [(1, "T".into(), "kept".into())]);
        assert_eq!(counts(&mut page), (1, 1));
    }
    let saved = page.save("vcf").unwrap();
    // A changed note isn't replaced by the one that is read again.
    let mut page = open(&saved, &ask("one", "")["ask"]);
    write(&mut page, 1, "T", "changed");
    page.ask(&ask("two", "")).unwrap();
    page.work().unwrap();
    assert_eq!(notes(&mut page), [(1, "T".into(), "changed".into())]);
    assert_eq!(counts(&mut page), (1, 1));
}

#[test]
fn a_file_that_goes_away_leaves_the_notes() {
    let vcf = file();
    let mut page = open(&vcf, &json!({"sample": "one", "columns": FILE_ONLY}));
    write(&mut page, 1, "C", "still here");
    let other = json!({"do": "ask", "ask": {"sample": "two", "filter": "depth > 1"}});
    page.ask(&other).unwrap();
    page.ask(&json!({"do": "lose_file", "message": "gone"}))
        .unwrap_err();
    let mine = page.ask(&json!({"do": "my_notes"})).unwrap();
    let wanted = json!([{"row": 1, "chromosome": "chr1", "position": 100, "ref": "G", "alt": "C", "note": "still here", "saved": false}]);
    assert_eq!(mine, wanted);
}

#[test]
fn a_note_changed_while_a_file_is_saved_is_not_in_it() {
    let vcf = file();
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    write(&mut page, 1, "T", "before");
    page.ask(&json!({"do": "save", "format": "vcf"})).unwrap();
    write(&mut page, 1, "T", "after");
    write(&mut page, 2, "C", "late");
    let saved = page.finish_saving().unwrap();
    assert!(
        saved.contains("=before,.") && !saved.contains("late"),
        "{saved}"
    );
    assert_eq!(counts(&mut page), (2, 2));
    // A save that somebody stops holds nothing.
    page.ask(&json!({"do": "save", "format": "vcf"})).unwrap();
    page.ask(&json!({"do": "stop_saving"})).unwrap();
    assert_eq!(counts(&mut page), (2, 2));
}

#[test]
fn a_note_for_no_variant_is_refused() {
    let vcf = file();
    let mut page = open(&vcf, &json!({}));
    for (row, alt) in [(1, "A"), (9, "T"), (0, "T")] {
        let call = json!({"do": "set_note", "row": row, "alt": alt, "text": "lost"});
        assert_eq!(page.ask(&call).unwrap_err()["code"], "usage");
    }
    assert_eq!(counts(&mut page), (0, 0));
}

/// While the file is read, for the first time or for another person, a row is known as soon as the
/// reading has come to it. Until then nobody can say that the file has no such row.
#[test]
fn a_row_is_known_once_the_reading_has_come_to_it() {
    use std::fmt::Write;
    let mut vcf = format!("{START}{COLUMNS}chr1\tnot a number\t.\tA\tC\t.\t.\t.\tDP\t1\t2\n");
    for row in 2..20_000 {
        writeln!(vcf, "chr1\t{row}\t.\tA\tC\t50\tPASS\t.\tDP\t30\t6").unwrap();
    }
    vcf += "chr1\t20000\t.\tA\tC\t50\tPASS\tHGVS_my_note=theirs\tDP\t30\t6\n";
    let ask = |sample: &str| json!({"columns": FILE_ONLY, "sample": sample});
    let note = |row: usize, alt: &str, text: &str| json!({"do": "set_note", "row": row, "alt": alt, "text": text});
    let line = |row: usize| json!({"do": "line", "row": row});
    let refuses = |page: &mut Page<'_>, call: &Value, code: &str| {
        assert_eq!(page.ask(call).unwrap_err()["code"], code, "{call}");
    };
    let known = |page: &mut Page<'_>| {
        let rows = [0, 1, 2, 20_000, 20_001].into_iter();
        rows.filter(|row| page.ask(&json!({"do": "knows_row", "row": row})).unwrap() == true)
            .collect::<Vec<_>>()
    };
    let start = || Page::start(&service, &vcf, &ask("one"), None).unwrap();
    let mut page = start();
    for (sample, before) in [
        ("one", vec![]),
        ("two", vec![(20_000, "theirs".to_owned())]),
    ] {
        page.ask(&json!({"do": "ask", "ask": ask(sample)})).unwrap();
        assert_eq!(known(&mut page), [0]);
        page.read_a_part().unwrap();
        assert_eq!(known(&mut page), [0, 1, 2]);
        page.ask(&note(2, "C", sample)).unwrap();
        let told = [vec![(2, sample.to_owned())], before].concat();
        assert_eq!(notes_told(&mut page), told);
        for call in [note(2, "T", "?"), note(1, "C", "?"), line(1), line(0)] {
            refuses(&mut page, &call, "usage");
        }
        // The later rows of the file can have notes. So a save waits for them.
        let save = json!({"do": "save", "format": "tsv", "columns": FILE_ONLY});
        assert_eq!(page.ask(&save), Ok(Value::Null));
        let text = page.wait(&line(2)).unwrap();
        assert!(text.as_str().unwrap().starts_with("chr1\t2\t"), "{text}");
        page.read().unwrap();
        assert_eq!(known(&mut page), [0, 1, 2, 20_000, 20_001]);
        for call in [note(20_001, "C", "?"), line(20_001)] {
            refuses(&mut page, &call, "usage");
        }
        page.wait(&save).unwrap();
        assert!(
            page.finish_saving()
                .unwrap()
                .ends_with("20000\tC\ttheirs\n")
        );
    }
    // Lost while it is read again, the reason is the file. Lost while it is read for the first time,
    // the rows that were read stay.
    let lose = json!({"do": "lose_file", "message": "gone"});
    page.ask(&json!({"do": "ask", "ask": ask("one")})).unwrap();
    for (mut page, is_first) in [(page, false), (start(), true)] {
        page.read_a_part().unwrap();
        refuses(&mut page, &lose, "io_error");
        assert_eq!(known(&mut page), [0, 1, 2, 20_000, 20_001]);
        for row in [1, 20_000] {
            let code = if is_first && row == 1 {
                "usage"
            } else {
                "io_error"
            };
            refuses(&mut page, &note(row, "C", "?"), code);
            refuses(&mut page, &line(row), code);
        }
        assert_eq!(page.ask(&note(2, "C", "kept")).is_ok(), is_first);
        let kept = if is_first { "kept" } else { "two" };
        assert_eq!(notes_told(&mut page)[0], (2, kept.to_owned()));
    }
}

/// The row and the text of each note, also when the file is gone.
fn notes_told(page: &mut Page<'_>) -> Vec<(u64, String)> {
    let told = page.ask(&json!({"do": "my_notes"})).unwrap();
    let one = |one: &Value| {
        (
            one["row"].as_u64().unwrap(),
            one["note"].as_str().unwrap().to_owned(),
        )
    };
    told.as_array().unwrap().iter().map(one).collect()
}

#[test]
fn no_note_is_ever_sent() {
    let sent = RefCell::new(Vec::new());
    let mut vcf = file();
    for _ in 0..2 {
        let asks = [
            json!({}),
            json!({"filter": "clinvar = missing", "columns": ["position", "clinvar", "hgvs_my_note"]}),
        ];
        let mut last = String::new();
        for ask in asks {
            let mut page = Page::start(&service, &vcf, &ask, None).unwrap();
            page.read().unwrap();
            write(&mut page, 1, "T", "secret words");
            write(&mut page, 3, "A", "secret words");
            listed(&mut page, false);
            page.ask(&json!({"do": "save", "format": "vcf"})).unwrap();
            loop {
                let batch = page.ask(&json!({"do": "next_lookup", "most": 2})).unwrap();
                if batch.is_null() {
                    break;
                }
                sent.borrow_mut()
                    .push(batch["body"].as_str().unwrap().to_owned());
                let reply = page.answer(&batch);
                page.ask(&reply).unwrap();
                page.read().unwrap();
            }
            last = page.finish_saving().unwrap();
        }
        assert!(last.contains("secret"), "{last}");
        vcf = last;
    }
    let sent = sent.into_inner();
    assert!(!sent.is_empty());
    for body in sent {
        assert!(!body.contains("secret") && !body.contains("note"), "{body}");
    }
}

/// Every variant is in two genes.
fn two_genes(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let (status, body, headers) = service(call);
    let mut reply: Value = serde_json::from_str(&body).unwrap();
    for row in reply["results"].as_array_mut().unwrap() {
        let name = |gene: &str, number: u8| {
            let hgvs_c = format!("NM_00000{number}.1:c.1A>T");
            json!({"transcript": format!("NM_00000{number}.1"), "gene": gene, "canonical": true, "hgvs_c": hgvs_c})
        };
        row["names"] = json!([name("AAA", 1), name("ZZZ", 2)]);
        row["names_available"] = json!(2);
    }
    (status, reply.to_string(), headers)
}

#[test]
fn a_hidden_variant_keeps_every_line_when_a_table_is_sorted_by_gene() {
    let vcf = file();
    // ClinVar's answer hides it, so it was looked up.
    let ask = json!({"filter": "clinvar = Pathogenic", "sort": "gene desc"});
    let mut page = Page::open(&two_genes, &vcf, &ask).unwrap();
    write(&mut page, 3, "A", "both genes");
    let table = page.save_with_hidden_notes("tsv").unwrap();
    let hidden: Vec<_> = table
        .lines()
        .skip(1)
        .zip(saved_notes(&table))
        .filter_map(|(line, note)| (note == "both genes").then_some(line))
        .collect();
    let has = |gene: &str| hidden.iter().any(|line| line.contains(gene));
    assert!(
        hidden.len() == 2 && has("\tAAA\t") && has("\tZZZ\t"),
        "{table}"
    );
}

#[test]
fn a_hidden_variant_that_the_family_rules_out_is_not_looked_up_for_the_table() {
    // The mother has two copies, so only another change of the same row could be its partner.
    let columns = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tD\tM";
    let row = "1\t100\t.\tA\tC\t50\tPASS\t.\tGT\t0/1\t0/0\t1/1";
    let vcf = format!("{HEADER}{columns}\n{row}\n");
    let asked = std::sync::Mutex::new(0);
    let counting = |call: &Call| {
        *asked.lock().unwrap() += 1;
        service(call)
    };
    let roles = json!({"child": "K", "father": "D", "mother": "M"});
    let ask = json!({"filter": "two_hits", "roles": roles});
    let mut page = Page::open(&counting, &vcf, &ask).unwrap();
    write(&mut page, 1, "C", "mine");
    let table = page.save_with_hidden_notes("tsv").unwrap();
    assert!(table.contains("mine"), "{table}");
    assert_eq!(*asked.lock().unwrap(), 0);
}

#[test]
fn a_note_written_while_the_file_is_counted_counts() {
    let vcf = file();
    let mut page = Page::start(&service, &vcf, &json!({"filter": "pass"}), None).unwrap();
    let call = json!({"do": "to_save", "format": "vcf", "withHiddenNotes": true});
    page.read().unwrap();
    // The first call only starts to count.
    assert!(page.ask(&call).unwrap().is_null());
    page.ask(&json!({"do": "step"})).unwrap();
    write(&mut page, 3, "A", "just now");
    assert_eq!(page.wait(&call).unwrap()["hiddenNotes"], 0);
}

#[test]
fn a_sign_that_turns_the_text_around_is_in_no_table() {
    let vcf = file();
    let mut page = open(&vcf, &json!({"columns": FILE_ONLY}));
    let typed = "abc\u{202e}def \u{1f469}\u{200d}\u{1f52c}";
    write(&mut page, 2, "C", typed);
    assert_eq!(
        notes(&mut page)[0].2,
        typed,
        "the page and the VCF keep what was typed"
    );
    let table = page.save("tsv").unwrap();
    assert!(
        table.contains("\tabc def \u{1f469}\u{200d}\u{1f52c}\n"),
        "{table:?}"
    );
}

#[test]
fn a_file_without_a_note_in_it_says_nothing_of_notes() {
    let vcf = file();
    let mut page = open(&vcf, &json!({"filter": "pass"}));
    let before = (save(&mut page, "vcf"), save(&mut page, "tsv"));
    write(&mut page, 3, "A", "hidden");
    assert_eq!((save(&mut page, "vcf"), save(&mut page, "tsv")), before);
}
