//! Notes, the file that they are saved in, and every way in which one could get lost.

use super::stand_in::{made, reply, with};
use super::{
    App, Desk, KeyCode, KeyEvent, KeyModifiers, PathBuf, Room, Seen, fs, many, nobody, vcf,
};
use hgvs_loopback::{Action, Call};
use hgvs_sh::VcfView;
use std::sync::atomic::{AtomicBool, Ordering};

const ENTER: KeyCode = KeyCode::Enter;
const ESC: KeyCode = KeyCode::Esc;
const DOWN: KeyCode = KeyCode::Down;
const RIGHT: KeyCode = KeyCode::Right;

impl Seen {
    /// Write this over whatever note is there.
    fn note(&mut self, text: &str) -> &mut Self {
        self.key("n");
        for _ in 0..80 {
            self.press(KeyCode::Backspace);
        }
        self.key(text).press(ENTER)
    }

    pub(super) fn control_c(&mut self) -> &mut Self {
        self.app
            .press(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        self.rest();
        self
    }

    /// Give the file that is saved this name.
    fn name(&mut self, name: &str) -> &mut Self {
        while !self
            .lines()
            .iter()
            .any(|line| line.contains("Enter save  ↑↓ move  Esc"))
        {
            self.press(DOWN);
        }
        for _ in 0..60 {
            self.press(KeyCode::Backspace);
        }
        self.key(name)
    }
}

fn names(desk: &Desk) -> Vec<String> {
    let files = fs::read_dir(&desk.folder).unwrap();
    let mut names: Vec<_> = files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn read(desk: &Desk, name: &str) -> String {
    fs::read_to_string(desk.folder.join(name)).unwrap()
}

/// Three rows, and the second has two alternates.
fn few(desk: &Desk) -> PathBuf {
    let rows = "chr1\t10\t.\tG\tA\t50\tPASS\t.\nchr1\t20\t.\tC\tT,G\t10\tPASS\t.\nchr1\t30\t.\tG\tA\t50\tlow\t.\n";
    desk.put("few.vcf", vcf(&[], rows))
}

/// Write, change and remove a note on a row, on one of two alternates, and in an opened row. Esc
/// leaves the old one, the row has a mark, and the counts stand over the table.
#[test]
fn a_note_is_written_changed_and_removed() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 80, 24);
    seen.assert_lacks(&["•", "note ·"]);
    seen.press(DOWN).press(DOWN).key("n");
    seen.assert_has(&[
        "Note on chr1:20 C>G:",
        "Enter keep it",
        "Only here until saved",
    ]);
    seen.key("ask Ann, q l s?").press(ENTER);
    seen.assert_has(&["1 unsaved note · 4 variants", "•chr1:20"]);
    let marked = |seen: &Seen| {
        seen.lines()
            .iter()
            .filter(|line| line.starts_with('•'))
            .count()
    };
    assert_eq!(marked(&seen), 1);
    // Its text stands under the table while the row is marked.
    seen.press(DOWN).press(KeyCode::Up);
    seen.assert_has(&["• ask Ann, q l s?"]);
    seen.press(KeyCode::Up);
    seen.assert_lacks(&["ask Ann"]);

    seen.press(DOWN).press(ENTER);
    seen.assert_has(&["Your note", "ask Ann, q l s?"]);
    seen.key("n").key(" No!").press(ESC);
    // A letter is put in and taken out where one writes.
    seen.key("n")
        .press(KeyCode::Left)
        .key("X")
        .press(KeyCode::Backspace);
    seen.press(KeyCode::Left)
        .press(KeyCode::Delete)
        .key("s")
        .press(ENTER);
    seen.assert_lacks(&["No!"]);
    seen.key("n")
        .press(KeyCode::Home)
        .key("Please ")
        .press(ENTER);
    seen.assert_has(&["Please ask Ann, q l s?"]);
    seen.press(ESC);
    seen.assert_has(&["1 unsaved note", "• Please ask Ann"]);
    seen.note("");
    seen.assert_lacks(&["•", "unsaved"]);
    seen.key("q");
    assert_eq!(seen.app.quits, Some(0));
}

/// A long note moves under the place where one writes, and line breaks of another program stay.
#[test]
fn a_long_note_and_one_of_several_lines_stay_whole() {
    let desk = Desk::new();
    let info = "HGVS_my_note=first%0Asecond";
    let head = "##INFO=<ID=HGVS_my_note,Number=A,Type=String,Description=\"A person's own note on this allele, percent-encoded\">\n";
    let text = vcf(&[], &format!("chr1\t1\t.\tG\tA\t.\tPASS\t{info}\n"));
    let path = desk.put("own.vcf", text.replace("#CHROM", &format!("{head}#CHROM")));
    let mut seen = desk.open_file(&path, 80, 24);
    // What the file has is in a file.
    seen.assert_has(&["1 note · 1 variant", "• first↵second"]);
    seen.key("n").key("!").press(ENTER).press(ENTER);
    seen.assert_has(&["first\n second!"]);
    seen.press(ESC).key("n").key(&"long ".repeat(30)).key("end");
    seen.assert_has(&["long end"]);
    seen.press(KeyCode::Home);
    seen.assert_has(&["first↵second"]);
}

/// A note outlasts sorting, filtering, look-ups, other people and the opened row.
#[test]
fn a_note_outlasts_whatever_is_asked() {
    let look = |url: &str| {
        let desk = Desk::new();
        let path = super::families::shared(&desk, "family-boy");
        let mut seen = desk.beside(url, &path, 120, 40);
        seen.press(DOWN).press(DOWN);
        let marked = seen.marked();
        let row = marked.split_whitespace().next().unwrap().to_owned();
        seen.note("mine");
        let is_there = |seen: &Seen| {
            let lines = seen.lines();
            let line = lines.iter().find(|line| line.starts_with('•'));
            line.is_some_and(|line| line.contains(&row))
        };
        assert!(is_there(&seen), "{}", seen.text());
        seen.key("w").press(ENTER);
        assert!(is_there(&seen), "{}", seen.text());
        seen.key("w")
            .press(RIGHT)
            .press(DOWN)
            .press(RIGHT)
            .press(ENTER);
        assert!(is_there(&seen), "{}", seen.text());
        seen.yes();
        assert!(is_there(&seen), "{}", seen.text());
        seen.key("o").key("o");
        assert!(is_there(&seen), "{}", seen.text());
        seen.filter("position = 1").press(ENTER);
        seen.assert_has(&["1 unsaved note"]);
        assert!(!is_there(&seen));
        seen.key("x").key("N");
        assert!(is_there(&seen), "{}", seen.text());
        assert_eq!(seen.places().len(), 1);
    };
    with(|_, call| reply(call, made), look);
}

/// N lists only the rows with a note and leads back to the same row. The last note that goes brings
/// the others back.
#[test]
fn only_the_rows_with_a_note() {
    let desk = Desk::new();
    let path = desk.put("many.vcf", many(2_000));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("N");
    seen.assert_has(&["There is no note yet. n writes one."]);
    for row in ["7", "900", "1500"] {
        seen.key("/")
            .key(row)
            .press(ENTER)
            .note(&format!("number {row}"));
    }
    seen.key("N");
    seen.assert_has(&["Only rows with a note", "3 unsaved notes · 2,000 variants"]);
    assert_eq!(seen.places(), ["chr1:7", "chr1:900", "chr1:1,500"]);
    assert!(seen.marked().contains("chr1:1,500"));
    seen.press(KeyCode::Up).press(ENTER);
    seen.assert_has(&["Your note", "number 900"]);
    seen.press(ESC).press(ESC);
    assert!(seen.marked().contains("chr1:900 "), "{}", seen.text());
    seen.assert_has(&["chr1:899 ", "f adds one"]);

    seen.filter("position > 1000").press(ENTER).key("N");
    assert_eq!(seen.places(), ["chr1:1,500"]);
    seen.assert_has(&["Only rows with a note, of position > 1000"]);
    seen.key("o").key("o");
    assert_eq!(seen.places(), ["chr1:1,500"]);
    // The way back out of the filter keeps to the notes.
    seen.key("f").key(" and position < 9").press(ESC);
    assert_eq!(seen.places(), ["chr1:1,500"]);
    seen.press(ESC).key("o").key("x").key("N").note("").note("");
    assert_eq!(seen.places(), ["chr1:1,500"]);
    seen.note("");
    seen.assert_lacks(&["Only rows", "•"]);
    assert!(seen.places().len() > 5);
}

/// The words before a save, a name that is taken, and the file that is open.
#[test]
fn a_file_is_saved_under_a_new_name() {
    let desk = Desk::new();
    let path = few(&desk);
    let was = fs::read(&path).unwrap();
    let mut seen = desk.open_file(&path, 80, 24);
    seen.filter("quality > 20").press(ENTER).note("first");
    seen.key("s");
    seen.assert_has(&[
        "The 2 rows of this filter",
        "few-filtered.vcf",
        "2 variants, 1 with your note. It has what your file has",
        "In ",
    ]);
    seen.press(ENTER);
    seen.assert_has(&[
        "Saved few-filtered.vcf with 2 variants.",
        "1 note ·",
        "Filter  quality > 20",
    ]);
    let saved = read(&desk, "few-filtered.vcf");
    assert!(
        saved.contains("chr1\t10\t.\tG\tA\t50\tPASS\tHGVS_my_note=first;HGVS_matched=1\n"),
        "{saved}"
    );
    assert!(!saved.contains("chr1\t20"));
    assert_eq!(names(&desk), ["few-filtered.vcf", "few.vcf"]);

    // The next name is new, too. An older file goes only after a yes that names it.
    seen.note("second").key("s");
    seen.assert_has(&["few-filtered-2.vcf"]);
    seen.name("few-filtered.vcf").press(ENTER);
    seen.assert_has(&["few-filtered.vcf is there already, in "]);
    seen.press(ESC);
    assert_eq!(read(&desk, "few-filtered.vcf"), saved);
    seen.press(ENTER).key("y");
    seen.assert_has(&["Saved few-filtered.vcf"]);
    assert!(read(&desk, "few-filtered.vcf").contains("=second;"));

    for (name, says) in [
        ("few.vcf", "That is the file that is open"),
        ("nowhere/a.vcf", "There is no folder"),
        ("a.txt", "The name has to end in"),
        ("", "The file needs a name."),
    ] {
        seen.key("s").name(name).press(ENTER);
        seen.assert_has(&[says]);
        seen.press(ESC);
    }
    assert_eq!(fs::read(&path).unwrap(), was);
    seen.key("q");
    assert_eq!(seen.app.quits, Some(0));
}

/// Another program takes the name after the question. That file stays.
#[test]
fn a_name_that_is_taken_meanwhile_is_not_replaced() {
    let desk = Desk::new();
    let path = desk.put("large.vcf", many(30_000));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.note("mine").key("s").touch(ENTER);
    seen.assert_has(&["Saving large-copy.vcf"]);
    desk.put("large-copy.vcf", "theirs");
    seen.rest();
    seen.assert_has(&["large-copy.vcf isn’t saved: ", "is there already", "y "]);
    assert_eq!(read(&desk, "large-copy.vcf"), "theirs");
    assert_eq!(names(&desk), ["large-copy.vcf", "large.vcf"]);
    seen.press(ESC).press(ESC);
    seen.assert_has(&["1 unsaved note"]);
}

/// Rows with a note that the filter hides go along, unless somebody says no. Then the notes stay
/// unsaved.
#[test]
fn hidden_notes_go_along_or_are_named() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 80, 24);
    seen.note("hidden");
    seen.press(KeyCode::End).note("seen");
    seen.filter("position > 25").press(ENTER).key("s");
    seen.assert_has(&[
        "Hidden notes",
        "With 1 variant that the filter hides",
        "2 variants, 2 with your note.",
    ]);
    seen.press(DOWN).press(DOWN).press(RIGHT);
    seen.assert_has(&[
        "Without 1 variant",
        "1 variant, 1 with your note.",
        "The filter hides 1 variant with a note. That stays unsaved.",
    ]);
    seen.press(ENTER);
    seen.assert_has(&["with 1 variant. 1 note still unsaved.", "1 unsaved note"]);
    seen.key("q");
    seen.assert_has(&["1 note isn’t saved"]);
    seen.press(ESC).key("s").press(ENTER);
    assert!(read(&desk, "few-filtered-2.vcf").contains("=hidden"));
    seen.key("q");
    assert_eq!(seen.app.quits, Some(0));
}

/// Only the rows with a note, all rows in spite of a filter, and the notes alone. The table is the
/// same afterwards.
#[test]
fn what_to_save_can_be_chosen() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 80, 24);
    seen.note("one, \"two\"").press(DOWN).note("=1+1");
    seen.filter("position < 25")
        .press(ENTER)
        .press(DOWN)
        .press(DOWN);
    let before = (seen.marked(), seen.places());
    let positions = |text: &str| -> Vec<String> {
        let rows = text.lines().filter(|line| line.starts_with("chr1"));
        rows.map(|line| line.split('\t').nth(1).unwrap().to_owned())
            .collect()
    };
    seen.key("s").press(RIGHT);
    seen.assert_has(&[
        "Only the rows with a note",
        "few-notes.vcf",
        "2 variants, 2 with your note.",
    ]);
    seen.press(ENTER);
    // A row keeps all its alternates.
    assert_eq!(positions(&read(&desk, "few-notes.vcf")), ["10", "20"]);
    assert_eq!((seen.marked(), seen.places()), before);

    seen.key("s").press(KeyCode::Left);
    seen.assert_has(&[
        "All rows, without the filter",
        "few-copy.vcf",
        "4 variants, 2 with",
    ]);
    seen.press(ENTER);
    assert_eq!(positions(&read(&desk, "few-copy.vcf")), ["10", "20", "30"]);
    assert_eq!((seen.marked(), seen.places()), before);
    seen.assert_has(&["Filter  position < 25"]);

    seen.key("s").press(RIGHT).press(RIGHT);
    seen.assert_has(&["The notes alone", "few-notes.csv"]);
    seen.press(ENTER);
    assert_eq!(
        read(&desk, "few-notes.csv"),
        "\u{feff}Row,Chromosome,Position,ID,Reference,Alternate,Note\r\n1,chr1,10,.,G,A,\"one, \"\"two\"\"\"\r\n2,chr1,20,.,C,T,'=1+1\r\n"
    );

    // With the list of notes on screen, those are what is offered.
    seen.key("N").key("s");
    seen.assert_has(&["Only the rows with a note"]);
}

/// Every sort of file has the same rows. A table says that it can't keep a line break.
#[test]
fn each_sort_of_file() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 80, 24);
    seen.key("n");
    seen.app.paste("two\r\nlines");
    seen.press(ENTER);
    let sorts = ["vcf", "vcf.gz", "tsv", "csv", "xlsx"];
    for (at, ending) in sorts.iter().enumerate() {
        seen.key("s").press(DOWN);
        for _ in 0..at {
            seen.press(RIGHT);
        }
        let name = format!("few-copy.{ending}");
        seen.assert_has(&[&name]);
        if at >= 2 {
            seen.assert_has(&["1 note has line breaks or tabs. A table makes spaces of them"]);
        }
        seen.press(ENTER);
        seen.assert_has(&[&format!("Saved {name} with 4 variants.")]);
    }
    let rows = |separator: char| -> Vec<Vec<String>> {
        let ending = if separator == ',' { "csv" } else { "tsv" };
        let text = read(&desk, &format!("few-copy.{ending}"));
        let text = text.trim_start_matches('\u{feff}').to_owned();
        text.lines()
            .map(|line| line.split(separator).map(str::to_owned).collect())
            .collect()
    };
    assert_eq!(rows(','), rows('\t'));
    assert_eq!(rows(',').len(), 5);
    assert!(rows(',')[1].contains(&"two lines".to_owned()));
    let packed = VcfView::open(desk.folder.join("few-copy.vcf.gz")).unwrap();
    let app = App::new(
        desk.folder.clone(),
        Some((desk.folder.join("few-copy.vcf.gz"), packed)),
        nobody(),
    );
    Seen::new(app, 80, 24).assert_has(&["1 note · 4 variants", "• two↵lines"]);
    assert!(
        fs::read(desk.folder.join("few-copy.xlsx"))
            .unwrap()
            .starts_with(b"PK")
    );
}

/// Every way out asks first, once. Nothing but its own keys answers.
#[test]
fn nobody_leaves_unsaved_notes_unasked() {
    let desk = Desk::new();
    let path = few(&desk);
    type Leave = dyn Fn(&mut Seen);
    let ways: [(&Leave, Option<u8>); 4] = [
        (
            &|seen| {
                seen.key("q");
            },
            Some(0),
        ),
        (
            &|seen| {
                seen.key("?q");
            },
            Some(0),
        ),
        (
            &|seen| {
                seen.control_c();
            },
            Some(130),
        ),
        (
            &|seen| {
                seen.press(ESC);
            },
            None,
        ),
    ];
    for (leave, code) in ways {
        let mut seen = desk.open_file(&path, 80, 24);
        seen.note("keep me").press(DOWN);
        let table = seen.text();
        leave(&mut seen);
        seen.assert_has(&[
            "1 note isn’t saved",
            "only in this window",
            "s save it",
            "Esc stay here",
        ]);
        // An impatient person presses it again, and that's no answer.
        seen.control_c().key("qny").press(ENTER);
        seen.assert_has(&["1 note isn’t saved"]);
        assert_eq!(seen.app.quits, None);
        seen.press(ESC);
        assert_eq!(seen.text(), table);

        leave(&mut seen);
        seen.key("s");
        seen.assert_has(&["Save", "few-copy.vcf"]);
        seen.press(ESC);
        leave(&mut seen);
        seen.key("x");
        assert_eq!(seen.app.quits, code);
        if code.is_none() {
            seen.assert_has(&["1 VCF file"]);
            seen.press(ENTER);
            seen.assert_lacks(&["unsaved"]);
        }
    }
}

/// A note that is still being written counts, and stays as it is.
#[test]
fn a_half_written_note_is_not_lost() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 80, 24);
    seen.key("n").key("half a th").control_c();
    seen.assert_has(&["1 note isn’t saved"]);
    seen.press(ESC).key("ought");
    seen.assert_has(&["Note on chr1:10 G>A: half a thought"]);
    // A letter of a Mac arrives with Alt, and Esc and a letter over a slow line do too.
    seen.app
        .press(KeyEvent::new(KeyCode::Char('å'), KeyModifiers::ALT));
    seen.rest();
    seen.assert_has(&["half a thoughtå"]);
    seen.control_c().key("s").press(ENTER);
    assert!(read(&desk, "few-copy.vcf").contains("=half%20a%20thought"));
    seen.control_c();
    assert_eq!(seen.app.quits, Some(130));
    // Nothing is written, so nothing is asked.
    let mut seen = desk.open_file(&desk.folder.join("few.vcf"), 80, 24);
    seen.key("n").control_c();
    assert_eq!(seen.app.quits, Some(130));
}

/// A pasted text is a text. Outside a line to write in it does nothing.
#[test]
fn a_pasted_text_presses_no_keys() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 80, 24);
    seen.key("n");
    seen.app.paste("seen before\nq and x");
    seen.rest();
    seen.assert_has(&["seen before↵q and x"]);
    seen.press(ENTER);
    let table = seen.text();
    seen.app.paste("q\nx\nnnn");
    seen.rest();
    assert_eq!(seen.app.quits, None);
    seen.assert_has(&["1 unsaved note", "• seen before"]);
    assert_eq!(seen.places().len(), 4, "{table}");
    // It answers no question either, and changes nothing behind it.
    seen.key("n").control_c();
    seen.key("q");
    let asked = seen.text();
    seen.app.paste("x");
    seen.rest();
    assert_eq!((seen.text(), seen.app.quits), (asked, None));
    seen.press(ESC).press(ESC);
    seen.key("f");
    seen.app.paste("position = 10\n");
    seen.rest();
    assert_eq!(seen.places().len(), 1);
}

/// The file changes on the disk. Its notes go along to the same rows, and one that has no row any
/// more is kept, told and can be saved alone.
#[test]
fn a_changed_file_takes_no_note_along() {
    let desk = Desk::new();
    let path = few(&desk);
    let mut seen = desk.open_file(&path, 80, 24);
    seen.note("stays").press(KeyCode::End).note("strays");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace("chr1\t30\t.\tG", "chr1\t33\t.\tG") + "chr1\t40\t.\tG\tA\t.\tPASS\t.\n",
    )
    .unwrap();
    seen.rest();
    seen.assert_has(&[
        "changed while it was open",
        "Your notes go along.",
        "s save the notes",
    ]);
    seen.key("q");
    seen.assert_has(&["2 notes aren’t saved"]);
    seen.press(ESC).press(ENTER);
    seen.assert_has(&["5 variants", "2 unsaved notes", "• stays"]);
    seen.key("s");
    seen.assert_has(&["Of 1 note nobody can tell the row, because your file changed."]);
    seen.press(ENTER);
    seen.assert_has(&["1 note still unsaved"]);
    seen.press(ESC);
    seen.assert_has(&["1 note isn’t saved"]);
    seen.key("s").press(KeyCode::Left);
    seen.assert_has(&["The notes alone"]);
    seen.press(ENTER);
    let alone = read(&desk, "few-notes.csv");
    assert!(alone.contains("3,chr1,30,.,G,A,strays"), "{alone}");
    seen.key("q");
    assert_eq!(seen.app.quits, Some(0));
}

/// What stands at the file's place is no VCF any more, or nothing. The notes can still be saved.
#[test]
fn notes_outlast_their_file() {
    for is_gone in [true, false] {
        let desk = Desk::new();
        let path = few(&desk);
        let mut seen = desk.open_file(&path, 80, 24);
        seen.note("last copy");
        if is_gone {
            fs::remove_file(&path).unwrap();
        } else {
            fs::write(&path, "now a letter\n").unwrap();
        }
        seen.rest();
        seen.press(ENTER);
        seen.assert_has(&["s save the notes"]);
        seen.press(ESC);
        seen.assert_has(&["1 note isn’t saved"]);
        seen.key("s");
        seen.assert_has(&["The notes alone", "few-notes.csv"]);
        seen.press(ENTER);
        assert!(read(&desk, "few-notes.csv").contains("last copy"));
        seen.press(ESC);
        seen.assert_has(&["Name "]);
    }
}

/// The file changes while a note is written or a file is saved. The note stays in its line, and
/// nothing is left of the other file.
#[test]
fn a_file_that_changes_in_between_loses_nothing() {
    let desk = Desk::new();
    let path = desk.put("large.vcf", many(30_000));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.note("one").press(DOWN).key("n").key("tw");
    fs::write(&path, many(3)).unwrap();
    seen.rest();
    seen.key("o").press(ENTER);
    seen.assert_has(&["2 unsaved notes", "changed while it was open"]);
    seen.press(ENTER);
    seen.assert_has(&["3 variants", "2 unsaved notes"]);

    let path = desk.put("other.vcf", many(30_000));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.note("one").key("s").touch(ENTER);
    fs::write(&path, many(3)).unwrap();
    seen.rest();
    seen.assert_has(&["other-copy.vcf isn’t saved", "The notes alone"]);
    assert_eq!(names(&desk), ["large.vcf", "other.vcf"]);
    seen.press(ESC).press(ENTER);
    seen.assert_has(&["3 variants", "1 unsaved note"]);
}

/// A folder without the right to write. The notes stay, and another name can be given.
#[cfg(unix)]
#[test]
fn a_failed_save_keeps_the_notes() {
    use std::os::unix::fs::PermissionsExt;
    let desk = Desk::new();
    let path = few(&desk);
    let locked = desk.put("locked/x", "").parent().unwrap().to_owned();
    let allow = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let mut seen = desk.open_file(&path, 80, 24);
    seen.note("still here")
        .key("s")
        .name("locked/a.vcf")
        .press(ENTER);
    let said = seen.text();
    seen.name("a.vcf").press(ENTER);
    allow(0o700);
    assert!(
        said.contains("a.vcf isn’t saved: Permission denied"),
        "{said}"
    );
    seen.assert_has(&["Saved a.vcf", "1 note ·"]);
}

/// A long save shows how far it is. Esc stops it, and nothing of the file stays, also if somebody
/// leaves in between.
#[test]
fn a_long_save_can_be_stopped() {
    let desk = Desk::new();
    let path = desk.put("large.vcf", many(100_000));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.note("mine").key("s").touch(ENTER);
    // The disk has a thread of its own, and that may begin later.
    let has_begun = || names(&desk).iter().any(|name| name.ends_with(".tmp"));
    while !seen.text().contains("█") || !has_begun() {
        seen.app.work();
        seen.draw();
        seen.assert_lacks(&["Saved"]);
    }
    seen.assert_has(&[
        "Saving large-copy.vcf",
        " of 100,000 variants written",
        "Esc stop",
    ]);
    seen.touch(ESC);
    seen.assert_has(&["Stopped. No file was saved."]);
    assert_eq!(names(&desk), ["large.vcf"]);
    // Ctrl+C asks, and the saving goes on meanwhile.
    seen.touch(ENTER);
    seen.app
        .press(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    seen.draw();
    seen.assert_has(&["1 note isn’t saved"]);
    seen.key("x");
    assert_eq!(seen.app.quits, Some(130));
    drop(seen);
    assert_eq!(
        names(&desk).len(),
        1 + usize::from(desk.folder.join("large-copy.vcf").exists())
    );

    let mut seen = desk.open_file(&path, 80, 24);
    seen.note("mine").key("s").name("whole.vcf").press(ENTER);
    seen.assert_has(&["Saved whole.vcf with 100,000 variants."]);
    assert_eq!(read(&desk, "whole.vcf").lines().count(), 100_000 + 4);
}

/// What is missing is counted before and looked up during the save. A service that falls silent
/// stops it until somebody asks again.
#[test]
fn a_save_looks_up_what_is_missing() {
    let is_silent = AtomicBool::new(false);
    let answer = |_, call: &Call| match is_silent.load(Ordering::SeqCst) {
        true if call.path == "/annotate" => Action::Reply {
            status: 503,
            body: "{}".into(),
        },
        _ => reply(call, made),
    };
    let look = |url: &str| {
        let desk = Desk::new();
        let path = desk.put("some.vcf", many(1_000));
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.yes().key("s");
        seen.assert_has(&[
            "Look-ups",
            "With them",
            "1,000 variants. First ",
            " to look up",
        ]);
        seen.press(DOWN).press(DOWN).press(RIGHT);
        seen.assert_has(&["Without them", "nothing that is looked up"]);
        seen.press(ENTER);
        seen.assert_has(&["Saved some-copy.vcf"]);
        assert!(!read(&desk, "some-copy.vcf").contains("GENE"));

        is_silent.store(true, Ordering::SeqCst);
        seen.key("s").touch(ENTER);
        while !seen.text().contains("l ask again") {
            seen.app.work();
            seen.draw();
        }
        assert!(!desk.folder.join("some-copy-2.vcf").exists());
        is_silent.store(false, Ordering::SeqCst);
        seen.touch(KeyCode::Char('l'));
        seen.rest();
        seen.assert_has(&["Saved some-copy-2.vcf with 1,000 variants."]);
        let saved = read(&desk, "some-copy-2.vcf");
        assert_eq!(
            saved.lines().filter(|line| line.contains("GENE")).count(),
            1_000
        );
    };
    with(answer, look);
}

/// The panels fit into the smallest window, and a smaller one breaks nothing.
#[test]
fn notes_and_saving_fit_into_a_small_window() {
    let desk = Desk::new();
    let path = few(&desk);
    for (width, height) in [(40, 10), (60, 16), (120, 40)] {
        let mut seen = desk.open_file(&path, width, height);
        seen.key("n")
            .key("a note that is longer than the window is wide");
        seen.assert_has(&["is wide", "Enter keep it"]);
        seen.press(ENTER)
            .filter("position > 15")
            .press(ENTER)
            .key("s");
        seen.assert_has(&[
            "What",
            "As",
            "Name",
            "few-filtered.vcf",
            "4 variants",
            "Enter save",
        ]);
        seen.press(ESC).key("q");
        seen.assert_has(&["1 note isn’t saved", "s save it", "Esc stay here"]);
        seen.press(ESC).key("s");
        for (width, height) in [(40, 10), (10, 3), (1, 1)] {
            seen.terminal.backend_mut().resize(width, height);
            seen.draw();
        }
        seen.app.resize(Room::new(width, height));
    }
}

impl Seen {
    /// Save the notes without the rows, over whatever has the name.
    fn alone(&mut self, name: &str) -> &mut Self {
        self.key("s");
        while !self.text().contains("The notes alone") {
            self.press(KeyCode::Left);
        }
        self.name(name).press(ENTER);
        if self.text().contains("y replace it") {
            self.key("y");
        }
        self.assert_has(&[&format!("Saved {name}")]);
        self
    }

    /// Whether somebody who quits now is asked. It leads back.
    fn assert_asks(&mut self, count: usize) -> &mut Self {
        self.key("q");
        assert_eq!(self.app.quits, None, "{}", self.text());
        self.assert_has(&[match count {
            1 => "1 note isn’t saved".to_owned(),
            _ => format!("{count} notes aren’t saved"),
        }
        .as_str()]);
        self.press(ESC)
    }
}

/// Only the last file counts. What an earlier one held may be gone.
#[test]
fn a_replaced_file_holds_no_older_note() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 100, 30);
    seen.note("first").alone("a.csv").note("second");
    seen.alone("a.csv").note("first").assert_asks(1);
    seen.alone("a.csv");
    // A table without that row goes over the notes.
    seen.filter("position > 25").press(ENTER).key("s");
    seen.press(DOWN).press(DOWN).press(RIGHT);
    seen.assert_has(&["Without 1 variant"]);
    seen.name("a.csv").press(ENTER).key("y");
    seen.assert_has(&["Saved a.csv with 1 variant. 1 note still unsaved."]);
    assert!(!read(&desk, "a.csv").contains("first"));
    seen.assert_asks(1);
}

/// A note that was taken out counts until a file has its row without it.
#[test]
fn a_removed_note_is_a_change() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 100, 30);
    seen.note("old").key("s").press(ENTER);
    let saved = desk.folder.join("few-copy.vcf");
    let mut seen = desk.open_file(&saved, 100, 30);
    seen.note("").press(DOWN).note("new").alone("a.csv");
    seen.assert_has(&["1 note still unsaved"]);
    seen.assert_asks(1);
    seen.key("s").press(ENTER).key("q");
    assert_eq!(seen.app.quits, Some(0));
    assert!(!read(&desk, "few-copy-2.vcf").contains("old"));
}

/// The same words on another variant are another note.
#[test]
fn a_note_is_saved_with_its_own_variant() {
    let desk = Desk::new();
    let path = few(&desk);
    let mut seen = desk.open_file(&path, 100, 30);
    seen.note("same");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("chr1\t10\t", "chr1\t11\t")).unwrap();
    seen.rest();
    seen.press(ENTER);
    seen.assert_lacks(&["•"]);
    seen.alone("a.csv").note("same").assert_asks(1);
}

/// After a change on the disk a note goes to its variant, and never to a neighbor. If several rows
/// fit it goes to none.
#[test]
fn a_note_finds_its_row_or_none() {
    let desk = Desk::new();
    let twins = |first: &str, second: &str| {
        format!("chr1\t20\t{first}\tPASS\t.\nchr1\t20\t{second}\tPASS\t.\n")
    };
    let above = "chr1\t5\t.\tG\tA\t.\tPASS\t.\n";
    let cases = [
        // The ID tells them apart, also if the row says something else by now.
        (
            twins("beta\tA\tT\t1", "gamma\tA\tT\t1"),
            twins("beta\tA\tT\t1", "gamma\tA\tT\t9"),
            Some("gamma\tA\tT\t9"),
        ),
        // A row without an ID could be any of them, and the one with the same ID is it.
        (
            twins(".\tA\tT\t1", "gamma\tA\tT\t1"),
            twins(".\tA\tT\t1", "gamma\tA\tT\t9"),
            Some("gamma\tA\tT\t9"),
        ),
        // Without IDs the whole row does.
        (
            twins(".\tA\tT\t1", ".\tA\tT\t2"),
            twins(".\tA\tT\t1", ".\tA\tT\t2"),
            Some(".\tA\tT\t2"),
        ),
        (
            twins(".\tA\tT\t1", ".\tA\tT\t1"),
            twins(".\tA\tT\t1", ".\tA\tT\t1"),
            None,
        ),
        // Its row is gone, and what is left is another one.
        (
            twins("beta\tA\tT\t1", "gamma\tA\tT\t1"),
            "chr1\t20\tbeta\tA\tT\t1\tPASS\t.\n".to_owned(),
            None,
        ),
    ];
    for (at, (was, now, goes_to)) in cases.into_iter().enumerate() {
        let path = desk.put(&format!("case-{at}.vcf"), vcf(&[], &was));
        let mut seen = desk.open_file(&path, 100, 30);
        seen.press(DOWN).note("mine");
        fs::write(&path, vcf(&[], &(above.to_owned() + &now))).unwrap();
        seen.rest();
        seen.press(ENTER);
        seen.assert_has(&["1 unsaved note"]);
        seen.key("s").name("a.vcf").press(ENTER);
        if seen.text().contains("y replace it") {
            seen.key("y");
        }
        let saved = read(&desk, "a.vcf");
        let noted: Vec<_> = saved
            .lines()
            .filter(|line| line.contains("my_note=mine"))
            .collect();
        match goes_to {
            Some(row) => {
                assert_eq!(noted.len(), 1, "{at} {saved}");
                assert!(noted[0].contains(row), "{at} {saved}");
                seen.key("q");
            }
            None => {
                assert!(noted.is_empty(), "{at} {saved}");
                seen.assert_has(&["1 note still unsaved"]);
                seen.assert_asks(1).key("s");
                seen.assert_has(&["Of 1 note nobody can tell the row"]);
                seen.press(ESC).alone("a.csv").key("q");
                assert!(read(&desk, "a.csv").contains(",A,T,mine"));
            }
        }
        assert_eq!(seen.app.quits, Some(0), "{at} {}", seen.text());
    }
}

/// The question says which file goes, wherever the name leads.
#[test]
fn the_question_names_the_folder_of_the_file() {
    let desk = Desk::new();
    let path = few(&desk);
    desk.put("below/a.tsv", "theirs");
    let mut seen = desk.open_file(&path, 200, 30);
    seen.key("s").name("below/a.tsv").press(ENTER);
    let folder = desk.folder.join("below").canonicalize().unwrap();
    let folder = folder.to_string_lossy();
    seen.assert_has(&[
        &format!("a.tsv is there already, in {folder}. y replaces it."),
        &format!("In {folder}"),
    ]);
    seen.press(ESC);
    assert_eq!(read(&desk, "below/a.tsv"), "theirs");
}

/// A row carries all its alternates into a VCF. That is said first, and a note that somebody leaves
/// out is in no sort of file.
#[test]
fn what_goes_along_is_said_and_what_stays_out_is_out() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 100, 30);
    seen.press(DOWN).press(DOWN).note("onG");
    seen.filter("alt = \"T\"").press(ENTER).key("s");
    seen.assert_has(&[
        "With 1 variant that the filter hides",
        "2 variants, 1 with your note.",
        "Also in the file, beside the rows of your choice: chr1:20 C>G with your note.",
    ]);
    // Chosen for a table, it stays so for a VCF.
    seen.press(DOWN).press(RIGHT).press(RIGHT);
    seen.press(DOWN).press(RIGHT);
    seen.assert_has(&["Without 1 variant", "1 variant. "]);
    seen.assert_lacks(&["Also in the file"]);
    seen.press(KeyCode::Up)
        .press(KeyCode::Left)
        .press(KeyCode::Left);
    seen.assert_has(&[
        "few-filtered.vcf",
        "Without 1 variant",
        "1 variant. ",
        "Also in the file, beside the rows of your choice: chr1:20 C>G.",
    ]);
    seen.press(ENTER);
    let saved = read(&desk, "few-filtered.vcf");
    assert!(!saved.contains("onG"), "{saved}");
    assert!(saved.contains("HGVS_matched=1,0"), "{saved}");
    seen.assert_asks(1);
    // The notes alone have a count, too.
    seen.key("s").press(RIGHT).press(RIGHT);
    seen.assert_has(&["The notes alone", "1 note, each with its variant"]);
    // Whoever keeps only noted rows takes the other alternates along as well.
    seen.press(ESC).key("x").key("s").press(RIGHT);
    seen.assert_has(&[
        "Only the rows with a note",
        "rows of your choice: chr1:20 C>T.",
    ]);
}

/// Enter saves nothing before it stands there what the file will have.
#[test]
fn enter_waits_until_it_is_said() {
    let look = |url: &str| {
        let desk = Desk::new();
        let path = desk.put("some.vcf", many(5_000));
        let mut seen = desk.beside(url, &path, 100, 30);
        seen.yes().filter("gene != \"none\"").press(ENTER).key("s");
        seen.assert_has(&["The table still needs", "Enter does that first."]);
        seen.press(ENTER);
        assert_eq!(names(&desk), ["some.vcf"]);
        seen.assert_has(&["5,000 variants. All of it is looked up."]);
        seen.press(ENTER);
        seen.assert_has(&["Saved some-filtered.vcf with 5,000 variants."]);
    };
    with(|_, call| reply(call, made), look);
}

/// No cell of the notes runs as a formula.
#[test]
fn the_notes_alone_protect_every_cell() {
    let desk = Desk::new();
    let rows = "=1+1\t10\t@id\tG\tA\t50\tPASS\t.\n";
    let path = desk.put("odd.vcf", vcf(&[], rows));
    let mut seen = desk.open_file(&path, 100, 30);
    seen.note("-2+3").alone("a.csv");
    let saved = read(&desk, "a.csv");
    assert!(
        saved.ends_with("\r\n1,'=1+1,10,'@id,G,A,'-2+3\r\n"),
        "{saved}"
    );
}

/// Once all is written nothing can be stopped, and nobody says so.
#[test]
fn a_whole_file_is_not_stopped() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 100, 30);
    // The disk is mostly the last to be done with so small a file, but not each time.
    let mut is_met = false;
    for _ in 0..200 {
        seen.key("s").touch(ENTER);
        let is_whole = seen.text().contains("Saving ") && !seen.text().contains("Esc stop");
        if is_whole {
            seen.touch(ESC);
            seen.assert_lacks(&["Stopped"]);
            is_met = true;
        }
        seen.rest();
        seen.assert_has(&["No filter.", "4 variants"]);
        if is_met {
            break;
        }
    }
    assert!(is_met);
}

/// The command can't ask for the noted rows, so none is copied. N and Esc keep to the alternate.
#[test]
fn the_noted_rows_have_no_command_and_lead_back() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 100, 30);
    seen.press(DOWN).press(DOWN).note("onG");
    seen.key("N").key("y");
    seen.assert_has(&["only the rows with a note"]);
    assert_eq!(seen.app.copies, None);
    seen.press(ESC).press(ESC);
    seen.assert_lacks(&["Only rows with a note"]);
    seen.key("n");
    seen.assert_has(&["Note on chr1:20 C>G: onG"]);
    // It is one note, however far it is.
    seen.key("!").control_c();
    seen.assert_has(&["1 note isn’t saved"]);
    seen.press(ESC).press(ESC).key("NN").key("n");
    seen.assert_has(&["Note on chr1:20 C>G: onG"]);
}

/// The panel knows every name that a file is written for.
#[test]
fn every_ending_has_its_name() {
    let desk = Desk::new();
    let mut seen = desk.open_file(&few(&desk), 100, 30);
    seen.key("s").name("a.vcf.bgz");
    seen.assert_has(&["VCF, packed"]);
    seen.press(ENTER);
    let saved = fs::read(desk.folder.join("a.vcf.bgz")).unwrap();
    assert!(saved.starts_with(&[31, 139]));
}

/// Two notes want the one row that is left. Neither may take the other's place.
#[test]
fn two_notes_never_share_a_row() {
    let desk = Desk::new();
    let row = "chr1\t20\t.\tA\tT\t1\tPASS\t.\n";
    let path = desk.put("twins.vcf", vcf(&[], &row.repeat(2)));
    let mut seen = desk.open_file(&path, 100, 30);
    seen.note("one").press(DOWN).note("two");
    fs::write(&path, vcf(&[], row)).unwrap();
    seen.rest();
    seen.press(ENTER);
    seen.assert_has(&["1 variant", "2 unsaved notes"]);
    seen.assert_lacks(&["•"]);
    seen.alone("a.csv").key("q");
    assert_eq!(seen.app.quits, Some(0));
    let saved = read(&desk, "a.csv");
    assert!(saved.contains(",one\r\n") && saved.contains(",two\r\n"));
}
