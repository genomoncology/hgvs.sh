//! Press keys and read the screen. What should stand there is written by hand.

mod asking;
mod choosing;
mod families;
mod looking_up;
mod notes;
mod stand_in;
mod tables;
mod tables_kept;

use super::app::App;
use super::draw::{self, Room};
use super::folder::{date, size};
use super::service::Service;
use hgvs_sh::VcfView;
use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    style::Modifier,
};
use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, SystemTime},
};

const HEAD: &str = "##fileformat=VCFv4.2\n##reference=GRCh38\n";
const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO";

/// No service, so that a test that needs none can reach none.
fn nobody() -> Service {
    Service::new(
        Err("There is no service here.".to_owned()),
        String::new(),
        false,
    )
}

/// A folder of its own for one test. It goes away with it.
struct Desk {
    folder: PathBuf,
}

impl Desk {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("hgvs-view-{}-{id}/here", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Self {
            folder: folder.canonicalize().unwrap(),
        }
    }

    fn put(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn open(&self, width: u16, height: u16) -> Seen {
        Seen::new(App::new(self.folder.clone(), None, nobody()), width, height)
    }

    fn open_file(&self, path: &Path, width: u16, height: u16) -> Seen {
        let view = VcfView::open(path).unwrap();
        let app = App::new(self.folder.clone(), Some((path.to_owned(), view)), nobody());
        Seen::new(app, width, height)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.folder.parent().unwrap());
    }
}

/// The viewer on a made screen.
struct Seen {
    app: App,
    terminal: Terminal<TestBackend>,
}

impl Seen {
    fn new(app: App, width: u16, height: u16) -> Self {
        let terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut seen = Self { app, terminal };
        seen.app.resize(Room::new(width, height));
        seen.rest();
        seen
    }

    /// Let it read until there is nothing more to do.
    fn rest(&mut self) {
        while !self.app.work() || self.app.is_busy() || self.app.is_waiting() {
            if !self.app.is_busy() {
                std::thread::park_timeout(Duration::from_micros(200));
            }
        }
        self.draw();
    }

    fn draw(&mut self) {
        self.terminal
            .draw(|frame| draw::draw(&self.app, true, frame))
            .unwrap();
        self.app.is_drawn();
    }

    fn press(&mut self, code: KeyCode) -> &mut Self {
        self.app.press(KeyEvent::new(code, KeyModifiers::NONE));
        self.rest();
        self
    }

    fn write(&mut self, text: &str) -> &mut Self {
        for sign in text.chars() {
            self.press(KeyCode::Char(sign));
        }
        self
    }

    fn resize(&mut self, width: u16, height: u16) {
        self.terminal.backend_mut().resize(width, height);
        self.app.resize(Room::new(width, height));
        self.rest();
    }

    fn lines(&self) -> Vec<String> {
        let buffer = self.terminal.backend().buffer();
        let width = usize::from(buffer.area.width);
        // Whoever draws over something takes its style away too.
        let is_mixed = |cell: &ratatui::buffer::Cell| {
            cell.modifier.contains(Modifier::BOLD.union(Modifier::DIM))
        };
        assert!(
            !buffer.content().iter().any(is_mixed),
            "bold and dim at once"
        );
        let line = |cells: &[ratatui::buffer::Cell]| {
            // A wide letter covers the cell behind it, whatever is left in there.
            let (mut text, mut covered) = (String::new(), 0);
            for cell in cells {
                if covered == 0 {
                    text += cell.symbol();
                    covered = ratatui::text::Span::raw(cell.symbol()).width();
                }
                covered = covered.saturating_sub(1);
            }
            text.trim_end().to_owned()
        };
        buffer.content().chunks(width).map(line).collect()
    }

    fn text(&self) -> String {
        self.lines().join("\n")
    }

    /// The line that stands out.
    fn marked(&self) -> String {
        let buffer = self.terminal.backend().buffer();
        let width = usize::from(buffer.area.width);
        let mut lines = buffer.content().chunks(width);
        let is_marked = |cells: &&[ratatui::buffer::Cell]| {
            let mut all = cells.iter();
            all.all(|cell| cell.modifier.contains(Modifier::REVERSED))
        };
        let cells = lines
            .find(is_marked)
            .unwrap_or_else(|| panic!("no line is marked in\n{}", self.text()));
        assert!(
            !lines.any(|cells| is_marked(&cells)),
            "two lines are marked"
        );
        let text: String = cells.iter().map(|cell| cell.symbol()).collect();
        text.trim().to_owned()
    }

    fn assert_has(&self, texts: &[&str]) {
        let screen = self.text();
        for text in texts {
            assert!(screen.contains(text), "'{text}' isn't in\n{screen}");
        }
    }

    fn assert_lacks(&self, texts: &[&str]) {
        let screen = self.text();
        for text in texts {
            assert!(!screen.contains(text), "'{text}' is in\n{screen}");
        }
    }
}

fn vcf(samples: &[&str], rows: &str) -> String {
    let mut text = format!("{HEAD}{COLUMNS}");
    if !samples.is_empty() {
        write!(text, "\tFORMAT\t{}", samples.join("\t")).unwrap();
    }
    text + "\n" + rows
}

/// As many rows, from position 1 on.
fn many(count: usize) -> String {
    let row = |at| format!("chr1\t{at}\t.\tG\tA\t50\tPASS\t.\n");
    vcf(&[], &(1..=count).map(row).collect::<String>())
}

/// Folders come first and then VCFs. Others are only counted. Enter and Esc lead in and back to
/// the same line, and the marked file's header says who is in it.
#[test]
fn a_folder_lists_what_can_be_opened() {
    let desk = Desk::new();
    desk.put("Zebra/one.vcf", vcf(&["S1"], ""));
    desk.put("archive/deep/two.vcf", vcf(&[], ""));
    desk.put("b.VCF.GZ", "");
    let trio = vcf(&["KID", "DAD", "MUM"], "");
    let trio = trio.replace(
        HEAD,
        &format!("{HEAD}##PEDIGREE=<Child=KID,Father=DAD,Mother=MUM>\n"),
    );
    desk.put("a.vcf", trio);
    desk.put("a.ped", "F KID DAD MUM 1 2\n");
    // The names of the parents alone say nothing about this file.
    desk.put(
        "other.ped",
        "F SIS DAD MUM 2 2\nF DAD 0 0 1 1\nF MUM 0 0 2 1\n",
    );
    desk.put("notes.txt", "");
    desk.put(".hidden.txt", "");
    desk.put("report.pdf", "");
    let mut seen = desk.open(80, 24);
    let lines = seen.lines();
    assert!(lines[0].ends_with("2 folders, 2 VCF files"), "{lines:?}");
    let names: Vec<_> = lines[2..7]
        .iter()
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(names, ["../", "archive/", "Zebra/", "a.vcf", "b.VCF.GZ"]);
    seen.assert_has(&["5 other files"]);
    seen.assert_lacks(&["notes.txt", "report.pdf"]);
    assert_eq!(seen.marked().split_whitespace().next(), Some("archive/"));

    seen.press(KeyCode::Down).press(KeyCode::Down);
    seen.assert_has(&[
        "3 people: KID (child), DAD (father), MUM (mother)",
        "GRCh38. Beside it: a.ped",
    ]);
    seen.assert_lacks(&["other.ped"]);
    seen.press(KeyCode::Up).press(KeyCode::Enter);
    seen.assert_has(&["one.vcf", "0 folders, 1 VCF file"]);
    seen.press(KeyCode::Esc);
    assert!(seen.marked().starts_with("Zebra/"));
    seen.press(KeyCode::Down).press(KeyCode::Enter);
    seen.assert_has(&["There is no variant in this file."]);
    seen.press(KeyCode::Esc);
    assert!(seen.marked().starts_with("a.vcf"));
}

/// The folder above marks the one that somebody came from. Esc undoes that, and says so where
/// there is nothing to go back to.
#[test]
fn back_leads_to_where_one_was() {
    let desk = Desk::new();
    desk.put("a.vcf", many(1));
    let mut seen = desk.open(80, 24);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["You started here."]);
    seen.press(KeyCode::Left);
    assert!(seen.marked().starts_with("here/"), "{}", seen.text());
    seen.press(KeyCode::Esc);
    seen.assert_has(&["a.vcf"]);
    seen.press(KeyCode::Left).press(KeyCode::Enter);
    seen.assert_has(&["a.vcf"]);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["You started here."]);
    seen.press(KeyCode::Char('q'));
    assert_eq!(seen.app.quits, Some(0));
}

#[test]
fn an_empty_folder_says_so() {
    let desk = Desk::new();
    desk.open(80, 24).assert_has(&[
        "No folder, VCF file or table is in here.",
        "0 folders, 0 VCF files",
    ]);
}

#[cfg(unix)]
#[test]
fn a_folder_or_file_without_permission_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let desk = Desk::new();
    let file = desk.put("closed.vcf", many(1));
    let folder = desk
        .put("locked/a.vcf", many(1))
        .parent()
        .unwrap()
        .to_owned();
    let allow =
        |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    allow(&file, 0o000);
    allow(&folder, 0o000);
    let mut seen = desk.open(80, 24);
    seen.press(KeyCode::Enter);
    let locked = seen.text();
    seen.press(KeyCode::Esc).press(KeyCode::Down);
    let closed = seen.text();
    seen.press(KeyCode::Enter);
    let kept = seen.text();
    allow(&folder, 0o700);
    assert!(
        locked.contains("This folder can't be read: Permission denied"),
        "{locked}"
    );
    assert!(closed.contains("Permission denied"), "{closed}");
    assert!(
        kept.contains("Name ") && kept.contains("Permission denied"),
        "{kept}"
    );
}

/// Letters narrow the list at once. Enter opens, and Esc shows all again with the same line marked.
#[test]
fn letters_narrow_a_folder_of_thousands() {
    let desk = Desk::new();
    for at in 0..3_000 {
        desk.put(&format!("run-{at:04}.vcf"), "");
    }
    desk.put("run-1234.vcf", many(2));
    let mut seen = desk.open(80, 24);
    seen.assert_has(&["3,000 VCF files"]);
    seen.press(KeyCode::Char('/')).write("N-12");
    seen.assert_has(&["/N-12", "100 VCF files", "run-1200.vcf"]);
    seen.write("34");
    assert!(seen.marked().starts_with("run-1234.vcf"));
    seen.assert_has(&["1 VCF file"]);
    seen.write("j");
    seen.assert_has(&["No name has these letters."]);
    seen.press(KeyCode::Backspace).press(KeyCode::Enter);
    seen.assert_has(&["2 variants", "chr1:1"]);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["/N-1234", "Esc show all"]);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["3,000 VCF files"]);
    assert!(seen.marked().starts_with("run-1234.vcf"));
    seen.press(KeyCode::End);
    assert!(seen.marked().starts_with("run-2999.vcf"));
    seen.press(KeyCode::PageUp);
    assert!(seen.marked().starts_with("run-2983.vcf"));
}

/// The website's columns and words. Two alleles of one row are two lines with the same number.
#[test]
fn a_file_shows_the_words_of_the_website() {
    let desk = Desk::new();
    let rows = "chr12\t123456789\trs1\tG\tA,T\t1234.64\tPASS\t.\tGT:DP:GQ:AD\t0/1:1040:99:7,1,0\n\
                chr1\t100\t.\tC\tT\t.\tLowQual;Near\t.\tGT:DP:GQ:AD\t1/1:4:9:0,4\n";
    let path = desk.put("one.vcf", vcf(&["S1"], rows));
    let mut seen = desk.open_file(&path, 120, 24);
    let lines = seen.lines();
    assert!(lines[0].starts_with(" one.vcf") && lines[0].ends_with("3 variants"));
    assert!(lines[1].starts_with(" GRCh38 · S1  ") && lines[1].ends_with("  l looks variants up"));
    let words = |line: usize| lines[line].split_whitespace().collect::<Vec<_>>();
    // Eleven columns fit in 120.
    assert_eq!(words(3), ["Genotype", "Allele", "Filter"]);
    assert_eq!(
        words(4).join(" "),
        "Position Reference Alternate Genotype Depth quality fraction Passed Quality ID names"
    );
    assert_eq!(
        words(5).join(" "),
        "chr12:123,456,789 G A Het 1,040 99 0.13 True 1,234.64 rs1 PASS"
    );
    assert_eq!(
        words(6).join(" "),
        "chr12:123,456,789 G T Ref 1,040 99 0.00 True 1,234.64 rs1 PASS"
    );
    assert_eq!(
        words(7).join(" "),
        "chr1:100 C T Hom 4 9 1.00 False – – LowQual…"
    );
    assert!(lines[23].ends_with("Row 1"), "{lines:?}");
    seen.press(KeyCode::Down);
    assert!(seen.lines()[23].ends_with("Row 1"));
    seen.press(KeyCode::Down);
    assert!(seen.lines()[23].ends_with("Row 2"));
    seen.resize(130, 24);
    seen.assert_has(&["LowQual;Near", "Filter names"]);
    seen.resize(80, 24);
    seen.assert_has(&["Open a row for 4 more columns."]);
}

/// A row can have no alternate allele, or one without bases.
#[test]
fn alleles_without_bases_stand_as_the_file_has_them() {
    let desk = Desk::new();
    let rows = "chr1\t1\t.\tG\t.\t.\t.\t.\nchr1\t2\t.\tG\t<DEL>,*\t0\t.\t.\n";
    let path = desk.put("odd.vcf", vcf(&[], rows));
    let seen = desk.open_file(&path, 80, 24);
    let words = |line: usize| {
        seen.lines()[line]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(words(5), "chr1:1 G . – – –");
    assert_eq!(words(6), "chr1:2 G <DEL> – 0 –");
    assert_eq!(words(7), "chr1:2 G * – 0 –");
}

/// The place, each person's reading, the header's words for a filter, and the line as it stands.
#[test]
fn a_row_opens_with_everything_that_the_file_says() {
    let desk = Desk::new();
    let head = format!(
        "{HEAD}##FILTER=<ID=LowQual,Description=\"Says \\\"low\\\", not no\">\n##PEDIGREE=<Child=KID,Father=DAD,Mother=MUM>\n##tumor_sample=T1\n##normal_sample=N1\n"
    );
    let rows = "chrM\t3243\trs9\tA\tG\t7\tLowQual;Odd\tX=1\tGT:DP:GQ:AD\t0/1:40:99:21,19\t0/0:30:98:30,0\t./.:.:.:.\t0/1:2000:97:1999,1\t0/0:5:9:.,.\n\
                chr1\t5\t.\tC\tT\t.\tPASS\t.\tGT:DP:GQ:AD\t1/1:4:9:0,4\t0/1:4:9:2,2\t0/1:4:9:2,2\t0/1:4:9:2,2\t0/1:4:9:2,2\n";
    let text = vcf(&["KID", "DAD", "MUM", "T1", "N1"], rows).replace(HEAD, &head);
    let path = desk.put("both.vcf", text);
    let mut seen = desk.open_file(&path, 80, 40);
    seen.assert_has(&["Child", "Father", "Mother", "KID", "One copy", "Not read"]);
    seen.press(KeyCode::Enter);
    let lines = seen.lines();
    assert!(lines[0].starts_with(" chrM:3,243 A>G"), "{lines:?}");
    assert!(lines[0].ends_with("both.vcf, row 1"), "{lines:?}");
    let squeezed: Vec<_> = lines
        .iter()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let expected = [
        "Who has it",
        "Copies Reads Quality",
        // Nobody has two copies of MT, so nobody has one of two either.
        "Child KID Has it 19 of 40 99",
        "Father DAD None 0 of 30 98",
        "Mother MUM Not read – –",
        "Share Reads Caller’s share",
        "Tumor T1 0.1% 1 of 2,000 –",
        "Normal N1 Not counted 5 reads –",
        "MT comes from the mother, so it doesn’t matter here what the father carries.",
        "",
        "In this file",
        "Position chrM:3,243",
        "Reference A",
        "Alternate G",
        "ID rs9",
        "Quality 7",
        "Passed False",
        "Filter names LowQual: Says \"low\", not no",
        "Odd, which the header doesn’t explain",
        "",
        "Its line in the file",
        "chrM 3243 rs9 A G 7 LowQual;Odd X=1 GT:DP:GQ:AD 0/1:40:99:21,19 0/0:30:98:30,0",
    ];
    assert_eq!(squeezed[2..2 + expected.len()], expected);
    seen.press(KeyCode::Right);
    seen.assert_has(&["chr1:5 C>T", "row 2", "Two copies", "4 of 4"]);
    seen.press(KeyCode::Right);
    seen.assert_has(&["row 2"]);
    seen.press(KeyCode::Esc);
    assert!(seen.marked().starts_with("chr1:5"));
}

/// A row's number leads there. So do the start, the end and a page.
#[test]
fn keys_lead_through_a_long_file() {
    let desk = Desk::new();
    let path = desk.put("long.vcf", many(50_000));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["50,000 variants"]);
    seen.press(KeyCode::Char('G'));
    assert!(seen.marked().starts_with("chr1:50,000"));
    seen.press(KeyCode::PageUp);
    assert!(seen.marked().starts_with("chr1:49,983"));
    seen.press(KeyCode::Char('/')).write("12,345");
    seen.assert_has(&["Go to 12,345", "A row, place or gene"]);
    seen.press(KeyCode::Enter);
    assert!(seen.marked().starts_with("chr1:12,345"));
    seen.press(KeyCode::Char('/'))
        .write("99999")
        .press(KeyCode::Enter);
    seen.assert_has(&["The file has 50,000 rows."]);
    assert!(seen.marked().starts_with("chr1:12,345"));
    seen.press(KeyCode::Char('/'))
        .write("BRAF")
        .press(KeyCode::Enter);
    seen.assert_has(&["genes haven't been looked up"]);
    seen.press(KeyCode::Esc);
    seen.press(KeyCode::Char('k')).press(KeyCode::Char('g'));
    assert!(seen.marked().starts_with("chr1:1 "));
}

/// A window that gets smaller keeps the marked line on the screen, and one that is too small says so.
#[test]
fn a_smaller_window_keeps_the_marked_row() {
    let desk = Desk::new();
    let path = desk.put("long.vcf", many(500));
    let mut seen = desk.open_file(&path, 120, 40);
    for _ in 0..25 {
        seen.press(KeyCode::Down);
    }
    for (width, height) in [(80, 24), (40, 10), (200, 60), (80, 12)] {
        seen.resize(width, height);
        assert!(
            seen.marked().starts_with("chr1:26 "),
            "{width}x{height}\n{}",
            seen.text()
        );
    }
    seen.resize(20, 5);
    seen.assert_has(&["Make the window"]);
    seen.resize(1, 1);
    seen.resize(80, 24);
    assert!(seen.marked().starts_with("chr1:26 "));
}

#[test]
fn a_file_cut_off_in_the_middle_shows_what_came_before() {
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write as _;
    let desk = Desk::new();
    let mut zip = GzEncoder::new(Vec::new(), Compression::default());
    zip.write_all(many(20_000).as_bytes()).unwrap();
    let whole = zip.finish().unwrap();
    let path = desk.put("cut.vcf.gz", &whole[..whole.len() / 2]);
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["chr1:1 ", "damaged or cut short"]);
    seen.assert_lacks(&["% read"]);
    seen.press(KeyCode::End);
    seen.assert_has(&["damaged or cut short"]);
    let row = seen.marked();
    assert!(
        row.starts_with("chr1:") && !row.starts_with("chr1:1 "),
        "{row}"
    );
}

#[test]
fn a_file_that_is_no_vcf_says_so_and_does_not_open() {
    let desk = Desk::new();
    desk.put("photo.vcf", [0x89, b'P', b'N', b'G', 0, 1, 2]);
    let mut seen = desk.open(80, 24);
    seen.assert_has(&["This isn't a VCF."]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["This isn't a VCF.", "1 VCF file", "photo.vcf"]);
    seen.assert_lacks(&["0 variants"]);
    seen.press(KeyCode::Char('/'));
    seen.press(KeyCode::Char('p'));
    seen.press(KeyCode::Enter);
    let told = seen.text().matches("This isn't a VCF.").count();
    assert_eq!(told, 1, "{}", seen.text());
}

/// A row that nobody can read is left out, and the line under the table says so.
#[test]
fn a_broken_row_is_counted() {
    let desk = Desk::new();
    let path = desk.put("odd.vcf", many(2) + "chr1\tnine\t.\tG\tA\t50\tPASS\t.\n");
    desk.open_file(&path, 120, 24).assert_has(&[
        "2 variants",
        "1 line isn’t shown. Line 6: Malformed VCF at row 3: invalid position 'nine'.",
    ]);
}

#[test]
fn a_file_without_people_has_no_columns_for_them() {
    let desk = Desk::new();
    let path = desk.put("sites.vcf", many(3));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_lacks(&["Genotype", "Depth"]);
    seen.assert_has(&["Position", "Passed", "Quality", "Filter names"]);
    seen.press(KeyCode::Enter);
    seen.assert_lacks(&["Who has it"]);
    seen.press(KeyCode::Esc).press(KeyCode::Esc);
    seen.assert_has(&["Nobody’s genotypes, only variants"]);
}

/// The table says whose values it shows, and a row opens with everybody.
#[test]
fn two_hundred_people_are_all_there() {
    let desk = Desk::new();
    let names: Vec<_> = (1..=200).map(|at| format!("P{at:03}")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let calls = |at| if at == 200 { "\t1/1:7" } else { "\t0/1:30" };
    let calls: String = (1..=200).map(calls).collect();
    let row = format!("chr1\t5\t.\tC\tT\t.\tPASS\t.\tGT:DP{calls}\n");
    let path = desk.put("all.vcf", vcf(&names, &row));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["GRCh38 · P001, one of 200 people"]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["P001", " 1 to 20 of "]);
    let mut found = std::collections::BTreeSet::new();
    for _ in 0..12 {
        found.extend(seen.lines().iter().filter_map(|line| {
            let mut words = line.split_whitespace();
            let name = words.next()?.to_owned();
            (words.next() == Some(if name == "P200" { "Hom" } else { "Het" })).then_some(name)
        }));
        seen.press(KeyCode::PageDown);
    }
    assert_eq!(found.len(), 200);
    seen.press(KeyCode::Esc).press(KeyCode::Esc);
    seen.assert_has(&["200 people: P001, P002,", "more"]);
}

/// Names and values that are longer than the screen end in a sign for the rest, in any script, and
/// nothing in them reaches the terminal as a command.
#[test]
fn long_foreign_and_hostile_texts_stay_in_their_place() {
    let desk = Desk::new();
    let long = format!("{}-the-end.vcf", "väldigt-långt-namn-試料-".repeat(6));
    let sample = "Пациент\u{1b}]0;x\u{7}名前";
    let rows = format!(
        "chr1\t7\t{}\tC\tT\t.\tBad\u{1b}[2J\tA=\u{202e}z\tGT\t0/1\nchr1\t8\t.\tC\t{}\t.\tPASS\t.\tGT\t0/1\n",
        "rs".repeat(200),
        "ACGT".repeat(500)
    );
    desk.put(&long, vcf(&["S"], ""));
    #[cfg(unix)]
    desk.put("a\u{1b}[31mred\u{202e}drow\u{9b}2J\u{200b}.vcf", "");
    let path = desk.put("x.vcf", vcf(&[sample], &rows));
    let mut screens = Vec::new();
    for width in [40, 80, 120] {
        let mut seen = desk.open(width, 24);
        screens.push(seen.text());
        seen.press(KeyCode::Down);
        seen.assert_has(&["väldigt", "…", "end.vcf"]);
        screens.push(seen.text());
        let mut seen = desk.open_file(&path, width, 24);
        seen.assert_has(&["Пациент"]);
        screens.push(seen.text());
        seen.press(KeyCode::Enter);
        for _ in 0..4 {
            screens.push(seen.text());
            seen.press(KeyCode::PageDown);
        }
        seen.press(KeyCode::Right);
        seen.assert_has(&[">ACGT"]);
    }
    for screen in screens {
        for sign in screen.chars().filter(|sign| *sign != '\n') {
            assert!(!hgvs_sh::cells::is_harmful(sign), "{sign:?} in\n{screen}");
        }
    }
}

/// What was shown is no longer in the file, so it has to be opened again.
#[test]
fn a_file_that_changes_is_opened_again() {
    let desk = Desk::new();
    let path = desk.put("live.vcf", many(30));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["30 variants"]);
    desk.put("live.vcf", many(31));
    seen.press(KeyCode::Down);
    seen.assert_has(&["changed while it was open", "Enter open it again"]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["31 variants"]);
    seen.assert_lacks(&["changed while"]);
    fs::remove_file(&path).unwrap();
    seen.press(KeyCode::Down).press(KeyCode::Enter);
    assert!(seen.text().contains("changed while") || seen.text().contains("No such file"));
    seen.press(KeyCode::Esc);
    seen.assert_has(&["0 VCF files"]);
}

/// Keys that wait for the end of a large file say so, and Esc stops the waiting.
#[test]
fn the_end_is_reached_once_it_is_read() {
    let desk = Desk::new();
    let path = desk.put("large.vcf", many(400_000));
    let mut seen = desk.open_file(&path, 80, 24);
    // The same again, one press at a time, while it is read.
    seen.app = App::new(
        desk.folder.clone(),
        Some((path.clone(), VcfView::open(&path).unwrap())),
        nobody(),
    );
    seen.app.resize(Room::new(80, 24));
    seen.draw();
    seen.assert_has(&["chr1:1 ", "% read"]);
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    seen.app.press(key(KeyCode::End));
    seen.draw();
    seen.assert_has(&["Reading to the end."]);
    seen.app.press(key(KeyCode::Esc));
    seen.draw();
    seen.assert_lacks(&["Reading to the end."]);
    seen.app.press(key(KeyCode::End));
    seen.rest();
    assert!(seen.marked().starts_with("chr1:400,000"), "{}", seen.text());
}

#[test]
fn help_names_the_keys_and_any_key_closes_it() {
    let desk = Desk::new();
    for (width, height) in [(80, 24), (120, 40)] {
        let path = desk.put("in/a.vcf", many(1));
        let mut seen = desk.open_file(&path, width, height);
        seen.press(KeyCode::Char('?'));
        seen.assert_has(&["Keys", "Everything about the variant", "Go to a row"]);
        // With one person there are no circles, and nobody to name.
        seen.assert_lacks(&["circles", "who is who"]);
        seen.press(KeyCode::Esc).press(KeyCode::Enter);
        seen.press(KeyCode::Char('?'));
        seen.assert_has(&["The variant before and after", "Esc back"]);
        seen.assert_lacks(&["Filter", "columns", "Save"]);
        // In a panel, its own line has all of its keys.
        seen.press(KeyCode::Esc).press(KeyCode::Esc);
        seen.press(KeyCode::Char('c')).press(KeyCode::Char('?'));
        seen.assert_has(&["Columns", "Space show or hide"]);
        fs::remove_dir_all(desk.folder.join("in")).unwrap();
        let mut seen = desk.open(width, height);
        seen.press(KeyCode::Char('?'));
        seen.assert_has(&["Keys", "Back to where you were", "Open the folder"]);
        seen.press(KeyCode::Esc);
        seen.assert_has(&["No folder, VCF file or table"]);
    }
}

/// Why a file can't be read stands there once, before and after Enter.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_says_so_once() {
    use std::os::unix::fs::PermissionsExt;
    let desk = Desk::new();
    let path = desk.put("a.vcf", many(1));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
    let mut seen = desk.open(80, 24);
    assert_eq!(seen.text().matches("Permission denied").count(), 1);
    seen.press(KeyCode::Enter);
    assert_eq!(seen.text().matches("Permission denied").count(), 1);
}

/// Over a slow line, Esc and the next key can arrive as one key with Alt.
#[test]
fn esc_and_a_quick_key_count_as_two() {
    let desk = Desk::new();
    desk.put("a.vcf", many(3));
    let mut seen = desk.open(80, 24);
    seen.press(KeyCode::Enter);
    let both = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::ALT);
    seen.app.press(both);
    seen.rest();
    seen.assert_has(&["1 VCF file"]);
    assert_eq!(seen.app.quits, Some(0));
}

#[test]
fn sizes_and_dates_are_short() {
    for (bytes, says) in [
        (0, "0 B"),
        (999, "999 B"),
        (1_000, "1.0 KB"),
        (9_949, "9.9 KB"),
        (9_950, "10 KB"),
        (999_499, "999 KB"),
        (999_500, "1.0 MB"),
        (156_000_000, "156 MB"),
        (1_250_000_000, "1.3 GB"),
    ] {
        assert_eq!(size(bytes), says, "{bytes}");
    }
    // From `date -u -d @SECONDS`.
    for (seconds, says) in [
        (0, "1970-01-01 00:00"),
        (951_782_399, "2000-02-28 23:59"),
        (951_782_400, "2000-02-29 00:00"),
        (1_798_335_120, "2026-12-27 01:32"),
        (4_102_444_799, "2099-12-31 23:59"),
    ] {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        assert_eq!(date(time), says, "{seconds}");
    }
}

/// Run by the next test, which looks at what is left of the terminal.
#[test]
#[ignore = "It crashes on purpose, in a terminal of its own"]
fn crash_with_the_terminal_taken() {
    let mut session = super::Session::start().unwrap();
    session.screen.draw(|_| ()).unwrap();
    panic!("crashed on purpose");
}

#[cfg(unix)]
#[test]
fn a_crash_gives_the_terminal_back_and_is_told_there() {
    let me = std::env::current_exe().unwrap();
    let name = "view::tests::crash_with_the_terminal_taken";
    let spec = serde_json::json!({
        "cmd": [me, "--ignored", "--exact", "--nocapture", name], "steps": [],
    });
    let out = std::process::Command::new("python3")
        .args([
            "-c",
            include_str!("../../tests/view/pty.py"),
            &spec.to_string(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let end: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let said = end["said"].as_str().unwrap();
    let (before, after) = said.split_once("\u{1b}[?1049l").unwrap();
    assert!(before.contains("\u{1b}[?1049h"), "{said:?}");
    assert!(
        said.contains("crashed on purpose") && !before.contains("crashed"),
        "{said:?}"
    );
    assert!(after.contains("\u{1b}[?25h"), "{said:?}");
    assert_eq!((&end["code"], &end["same"]), (&101.into(), &true.into()));
}
