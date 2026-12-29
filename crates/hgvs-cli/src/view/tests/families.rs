//! Families and tumors: who is who, the circles, the questions and the charts, as keys and what then
//! stands on the screen. The numbers are those of the shared cases, which were counted by hand.

use super::stand_in::{case, from_case, reply, with};
use super::{Desk, HEAD, KeyCode, Modifier, PathBuf, Seen, fs, vcf};
use ratatui::style::Color;
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// A shared file, in a folder of its own.
pub(super) fn shared(desk: &Desk, name: &str) -> PathBuf {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/files");
    let from = files.join(name);
    if let Ok(ped) = fs::read(from.join("family.ped")) {
        desk.put("family.ped", ped);
    }
    desk.put("family.vcf", fs::read(from.join("variants.vcf")).unwrap())
}

impl Seen {
    pub(super) fn key(&mut self, keys: &str) -> &mut Self {
        self.write(keys)
    }

    /// The filter as somebody typed it.
    pub(super) fn typed(&self) -> String {
        match self.app.screen() {
            Some(super::super::app::Screen::File(file)) => file.view.typed().to_owned(),
            _ => String::new(),
        }
    }

    /// The lines of the list, each with its number as the last word.
    pub(super) fn listed(&self, name: &str) -> String {
        let lines = self.lines();
        // Over the lists stands what was chosen.
        let found = lines.iter().skip(3).find_map(|line| line.split_once(name));
        let rest = found.unwrap_or_else(|| panic!("no '{name}' in\n{}", self.text()));
        let word = rest.1.split_whitespace().next().unwrap_or("");
        let word = if word.starts_with('█') { "BAR" } else { word };
        word.to_owned()
    }

    pub(super) fn assert_counts(&self, counts: &[(&str, &str)]) {
        for (name, count) in counts {
            assert_eq!(self.listed(name), *count, "{name} in\n{}", self.text());
        }
    }

    /// The line of the list that has the keys.
    pub(super) fn marked_pick(&self) -> String {
        let buffer = self.terminal.backend().buffer();
        let width = usize::from(buffer.area.width);
        let lines = buffer.content().chunks(width);
        let text = |cells: &[ratatui::buffer::Cell]| {
            let marked = cells.iter();
            let marked = marked.filter(|cell| cell.modifier.contains(Modifier::REVERSED));
            marked.map(|cell| cell.symbol()).collect::<String>()
        };
        let found = lines.map(text).find(|text| text.trim().len() > 6);
        found.expect("nothing is marked").trim().to_owned()
    }

    /// How many signs of the circles are filled to the brim, as in the chosen part.
    fn filled(&self) -> usize {
        self.text().matches('⣿').count()
    }
}

const PARTS: [&str; 9] = [
    "Child only",
    "Child and father",
    "Child and mother",
    "All three",
    "Father only",
    "Mother only",
    "Father and mother",
    "Not settled",
    "In none of them",
];

fn assert_parts(seen: &Seen, counts: [&str; 9]) {
    let all: Vec<_> = PARTS.into_iter().zip(counts).collect();
    seen.assert_counts(&all);
}

/// Nothing says who is who but the PED file beside it. It is offered, and Enter takes it.
#[test]
fn a_girls_family_has_circles_once_somebody_says_who_is_who() {
    let desk = Desk::new();
    let path = shared(&desk, "family-girl");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["GIRL, one of 4 people", "w who is who", "Genotype"]);
    seen.assert_lacks(&["Child only", "who is who by"]);
    // Until then the keys of the circles say what is missing.
    seen.key("v");
    seen.assert_has(&["Circles need child, father and mother", "w names them."]);
    seen.key("w");
    seen.assert_has(&["PED file", "GIRL", "a girl", "by family.ped", "not said"]);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["GIRL, one of 4 people"]);
    seen.key("w").press(KeyCode::Enter);
    seen.assert_has(&[
        "who is who by family.ped",
        "9 variants",
        "Child",
        "GIRL",
        "MUM",
    ]);
    assert_parts(&seen, ["1", "2", "1", "2", "0", "0", "0", "2", "1"]);
    // At least eight rows of the table are left.
    assert_eq!(seen.places().len(), 8);
    // A girl has two X, so nobody asks about her only one.
    seen.press(KeyCode::Tab).press(KeyCode::Right);
    seen.assert_counts(&[("New in the child", "2"), ("From both parents", "1")]);
    seen.assert_counts(&[("  unclear", "1")]);
    seen.assert_lacks(&["On X, from the mother"]);
    // The command says it too, once it asks something.
    seen.press(KeyCode::Esc).key("1y");
    seen.assert_has(&["--ped ", "family.ped"]);
}

/// The keys keep their line, and a number that chooses nothing says what does.
#[test]
fn a_number_without_a_part_says_where_the_parts_are() {
    let desk = Desk::new();
    let path = shared(&desk, "family-girl");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w").press(KeyCode::Enter);
    let keys = " Enter open  1-9 choose  Tab more  f filter  n note  ? help  q quit";
    assert!(seen.lines()[23].starts_with(keys), "{}", seen.text());
    let places = seen.places();
    let says = "No part with this number is on the screen. Tab leads to the parts.";
    // Hidden circles, and then the charts, which have no numbers.
    for keys in ["v1", "v\t\t\t1"] {
        for key in keys.chars() {
            seen.press(match key {
                '\t' => KeyCode::Tab,
                key => KeyCode::Char(key),
            });
        }
        seen.assert_has(&[says, "9 variants"]);
    }
    assert_eq!(seen.places(), places);
    // The way that it says.
    seen.press(KeyCode::Tab);
    seen.key("1");
    seen.assert_has(&["Only    Child only"]);
    seen.key("?");
    seen.assert_has(&["Say who is who", "Show only this part", "Hide the circles"]);
}

/// Every question of a boy's family, with what isn't certain under it.
#[test]
fn a_boys_family_has_every_question() {
    let desk = Desk::new();
    let path = shared(&desk, "family-boy");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w").press(KeyCode::Enter);
    assert_parts(&seen, ["6", "4", "2", "4", "1", "1", "1", "4", "1"]);
    seen.press(KeyCode::Tab).press(KeyCode::Tab);
    seen.assert_counts(&[
        ("New in the child", "6"),
        ("read badly", "2"),
        ("quality unknown", "1"),
        ("unclear", "2"),
        ("From both parents", "2"),
        ("On X, from the mother", "1"),
        ("Two hits in one gene", "not"),
    ]);
    assert!(seen.marked_pick().starts_with("1 New in the child"));
    seen.assert_has(&["No parent who could pass it on has it"]);
    // Enter shows the answers, and the keys are the table's again.
    seen.press(KeyCode::Down).press(KeyCode::Enter);
    seen.assert_has(&["Only    New in the child, read badly", "2 of 24 variants"]);
    assert_eq!(seen.places(), ["chr1:200", "chr1:300"]);
    assert!(seen.marked().starts_with("chr1:200"));
    seen.key("7");
    seen.assert_has(&["Only    On X, from the mother", "1 of 24 variants"]);
    assert_eq!(seen.places(), ["chrX:50,000,100"]);
}

/// A part is chosen by its key, looks chosen without a color, and one Esc leads back to the same
/// row with everybody, however many were chosen in between.
#[test]
fn a_part_is_chosen_and_left() {
    let desk = Desk::new();
    let path = shared(&desk, "family-boy");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w").press(KeyCode::Enter);
    for _ in 0..12 {
        seen.press(KeyCode::Down);
    }
    let (before, places) = (seen.marked(), seen.places());
    assert_eq!(seen.filled(), 0);
    seen.key("1");
    seen.assert_has(&[
        "Only    Child only",
        "Esc shows the whole family",
        "6 of 24 variants",
        "▶1 ●○○ Child only",
        "Esc show all",
    ]);
    assert!(seen.filled() > 10, "{}", seen.text());
    assert!(seen.marked().starts_with("chr1:100"));
    // The others keep their numbers, so that one can go on.
    assert_parts(&seen, ["6", "4", "2", "4", "1", "1", "1", "4", "1"]);
    seen.key("3").key("5");
    seen.assert_has(&["Only    Father only", "1 of 24 variants", "▶5 ○●○"]);
    seen.assert_lacks(&["▶1", "▶3"]);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["No filter. f adds one.", "24 variants"]);
    seen.assert_lacks(&["▶", " of 24"]);
    assert_eq!((seen.marked(), seen.places()), (before.clone(), places));
    // The same key again does the same.
    seen.key("4").key("4");
    seen.assert_lacks(&["▶", " of 24"]);
    assert_eq!(seen.marked(), before);
    // And then Esc leads out of the file.
    seen.press(KeyCode::Esc);
    seen.assert_has(&["1 VCF file"]);
}

/// The names stand at their circles, and each number in its own part.
#[test]
fn the_numbers_stand_in_the_circles() {
    let desk = Desk::new();
    let path = shared(&desk, "family-boy");
    for (width, height) in [(80, 24), (120, 40)] {
        let mut seen = desk.open_file(&path, width, height);
        seen.key("w").press(KeyCode::Enter);
        let lines = seen.lines();
        let end = lines
            .iter()
            .position(|line| line.trim_start().starts_with("Father"))
            .unwrap();
        let circles = lines[3..=end].iter();
        // The list at the right starts behind the circles.
        let at = lines[3].split_once("Parts").unwrap().0.chars().count() - 1;
        let numbers = circles.map(|line| {
            let line: String = line.chars().take(at).collect();
            let words = line.split(|sign: char| !sign.is_ascii_digit());
            words
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        });
        let numbers: Vec<_> = numbers.filter(|line| !line.is_empty()).collect();
        assert_eq!(numbers, ["6", "4 2", "4", "1 1", "1"], "{}", seen.text());
        assert!(lines[3].contains("Child"));
        assert!(lines[end].trim_start().starts_with("Father"));
    }
}

/// What nobody has can't be chosen, and a key says so.
#[test]
fn an_empty_part_is_not_chosen() {
    let desk = Desk::new();
    let path = shared(&desk, "family-girl");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w").press(KeyCode::Enter).key("5");
    seen.assert_has(&["There is no such variant.", "9 variants"]);
    seen.assert_lacks(&["▶"]);
    // Beside a filter a part can get empty while it is chosen. The way back stays.
    seen.key("1").filter("position < 5").press(KeyCode::Enter);
    seen.assert_has(&["Only    Child only · position < 5", "0 of 9 variants", "▶1"]);
    seen.assert_has(&["No variant is in what you chose."]);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["Filter  position < 5", "No variant meets this filter."]);
}

/// The circles count within a typed filter, a part stands beside it, and each goes by its own key.
#[test]
fn a_part_stands_beside_a_filter() {
    let desk = Desk::new();
    let path = shared(&desk, "family-boy");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w").press(KeyCode::Enter);
    seen.filter("depth >= 10").press(KeyCode::Enter);
    assert_parts(&seen, ["5", "4", "2", "4", "1", "1", "1", "3", "1"]);
    seen.key("1");
    seen.assert_has(&["Only    Child only · depth >= 10", "5 of 24 variants"]);
    // The editor has only what was typed.
    seen.key("f");
    seen.assert_has(&["Filter  depth >= 10"]);
    seen.assert_lacks(&["genotype = ref"]);
    seen.press(KeyCode::Esc).key("x");
    seen.assert_has(&[
        "Only    Child only",
        "6 of 24 variants",
        "The filter is off.",
    ]);
    seen.key("x").key("y");
    // Where its lines end depends on how long the folder's name is.
    let command = seen.text().replace("'\\\n'", "").replace("\\\n", "");
    for part in ["father.genotype = ref", "depth >= 10", "--no-lookup"] {
        assert!(command.contains(part), "{part} isn't in\n{command}");
    }
    seen.press(KeyCode::Esc).press(KeyCode::Esc);
    seen.assert_has(&["Filter  depth >= 10", "22 of 24 variants"]);
    // Somebody who types a part's words has chosen it too, and its key takes them out.
    seen.key("x")
        .filter("new_in_child and well_read")
        .press(KeyCode::Enter);
    seen.press(KeyCode::Tab).press(KeyCode::Tab);
    seen.assert_has(&["▶1 New in the child", "6 of 24 variants"]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["No filter. f adds one."]);
    // Another file and back: all of it is there again.
    seen.key("1").filter("depth >= 10").press(KeyCode::Enter);
    let before = seen.text();
    seen.press(KeyCode::Down)
        .press(KeyCode::Esc)
        .press(KeyCode::Esc);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["who is who by family.ped", "Filter  depth >= 10"]);
    assert!(before.contains("New in the child"));
}

/// The answers are typed or turned to. What a person says counts more than the header, and nobody is
/// two people at once.
#[test]
fn a_person_says_who_is_who() {
    let desk = Desk::new();
    let row =
        |place: u32, cells: &str| format!("chr1\t{place}\t.\tC\tT\t.\tPASS\t.\tGT\t{cells}\n");
    let rows = row(1, "0/1\t0/0\t0/0") + &row(2, "0/0\t0/1\t0/0") + &row(3, "0/0\t0/1\t0/0");
    let path = desk.put("trio.vcf", vcf(&["Ann", "Bob", "Cy"], &rows));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w");
    seen.assert_lacks(&["PED file", "by "]);
    assert!(seen.marked().starts_with("Child"));
    // Letters find a sample, and arrows go through them.
    seen.key("bo").press(KeyCode::Down).press(KeyCode::Right);
    seen.press(KeyCode::Down).press(KeyCode::Left);
    seen.assert_has(&["Bob", "Ann", "Cy", "by you"]);
    seen.press(KeyCode::Down).press(KeyCode::Right);
    seen.assert_has(&["a girl"]);
    // Two people with one sample stop here.
    seen.press(KeyCode::Up).key("bob");
    seen.assert_has(&["'Bob' is both the child and the mother."]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["Who is who"]);
    for _ in 0..3 {
        seen.press(KeyCode::Backspace);
    }
    seen.key("cy").press(KeyCode::Enter);
    seen.assert_has(&["who is who by you"]);
    seen.assert_counts(&[("Child only", "2"), ("Father only", "1")]);
    seen.key("1y");
    seen.assert_has(&["--child Bob --father Ann --mother Cy --sex female"]);

    // The header has the child as Ann.
    let head = format!("{HEAD}##PEDIGREE=<ID=Ann,Father=Bob,Mother=Cy>\n");
    let text = vcf(&["Ann", "Bob", "Cy"], &rows).replace(HEAD, &head);
    let path = desk.put("told.vcf", text);
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_counts(&[("Child only", "1"), ("Father only", "2")]);
    seen.key("w");
    seen.assert_has(&["by the file’s header"]);
    seen.key("bob").press(KeyCode::Down).key("ann");
    seen.press(KeyCode::Down).key("cy");
    seen.assert_has(&["What you say here counts."]);
    seen.press(KeyCode::Enter);
    seen.assert_counts(&[("Child only", "2"), ("Father only", "1")]);
    seen.key("1y");
    seen.assert_has(&["The command cannot override people"]);
}

/// Without a father there are no circles, but both others have their columns.
#[test]
fn a_missing_parent_leaves_no_circles() {
    let desk = Desk::new();
    let head = format!("{HEAD}##PEDIGREE=<ID=KID,Mother=MUM>\n");
    let rows =
        "chr1\t1\t.\tC\tT\t.\tPASS\t.\tGT\t0/1\t0/0\nchr1\t2\t.\tC\tT\t.\tPASS\t.\tGT\t0/1\t0/1\n";
    let path = desk.put("two.vcf", vcf(&["KID", "MUM"], rows).replace(HEAD, &head));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["Child", "Mother", "KID", "MUM"]);
    seen.assert_lacks(&["Father", "Child only"]);
    seen.press(KeyCode::Tab);
    seen.assert_has(&["Circles need child, father and mother"]);
    seen.key("1");
    seen.assert_has(&["2 variants"]);
    // A filter that needs the mother goes with her, and the screen says so.
    seen.filter("mother.genotype = ref").press(KeyCode::Enter);
    seen.assert_has(&["1 of 2 variants"]);
}

#[test]
fn one_person_has_no_circles() {
    let desk = Desk::new();
    let path = shared(&desk, "single-sample");
    let mut seen = desk.open_file(&path, 80, 24);
    let before = seen.text();
    assert!(!before.contains("who is who") && !before.contains("Tab"));
    seen.key("v");
    seen.assert_has(&["One person is in this file."]);
    seen.key("w");
    seen.assert_has(&["It takes at least two people"]);
    seen.press(KeyCode::Down).press(KeyCode::Up);
    assert_eq!(seen.text(), before);
}

/// Two circles, their parts, and the shares of the tumor's reads as bars that filter.
#[test]
fn a_tumor_has_two_circles_and_bars() {
    let desk = Desk::new();
    let rows = |at: u32, normal: &str, tumor: &str| {
        format!("chr1\t{at}\t.\tC\tT\t.\tPASS\t.\tGT:DP:AD\t{normal}\t{tumor}\n")
    };
    let text = rows(1, "0/0:40:40,0", "0/1:100:90,10")
        + &rows(2, "0/0:40:40,0", "0/1:100:50,50")
        + &rows(3, "0/1:40:20,20", "0/1:100:52,48")
        + &rows(4, "0/1:40:20,20", "0/0:100:100,0");
    let head = format!("{HEAD}##tumor_sample=T1\n##normal_sample=N1\n");
    let path = desk.put("pair.vcf", vcf(&["N1", "T1"], &text).replace(HEAD, &head));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["Tumor", "Normal", "Parts", "Charts", "1-5 choose"]);
    seen.assert_lacks(&["Questions", "Father"]);
    seen.assert_counts(&[
        ("Only in the tumor", "2"),
        ("In both", "1"),
        ("Only in the normal", "1"),
        ("Not settled", "0"),
    ]);
    seen.key("1");
    seen.assert_has(&["Only    Only in the tumor", "Esc shows both samples"]);
    assert_eq!(seen.places(), ["chr1:1", "chr1:2"]);
    // The bars follow the part. One of them filters beside it, and the same again takes it back.
    seen.press(KeyCode::Tab).press(KeyCode::Right);
    seen.assert_has(&[
        "Share of reads, %",
        "Effects have to be",
        "looked up. l asks.",
    ]);
    seen.assert_counts(&[
        ("1–24", "BAR"),
        ("25–44", "0"),
        ("45–64", "BAR"),
        ("without a share", "0"),
    ]);
    seen.press(KeyCode::Down);
    assert!(seen.marked_pick().starts_with("1–24"));
    seen.press(KeyCode::Enter);
    seen.assert_has(&["Only in the tumor · Share of reads, %: 1–24", "▶1–24"]);
    assert_eq!(seen.places(), ["chr1:1"]);
    seen.press(KeyCode::Tab);
    assert!(seen.marked_pick().starts_with("1–24"));
    seen.press(KeyCode::Enter);
    assert_eq!(seen.places(), ["chr1:1", "chr1:2"]);
    seen.assert_lacks(&["▶1–24", "Share of reads, %:"]);
    seen.press(KeyCode::Tab).press(KeyCode::Down);
    seen.press(KeyCode::Enter).press(KeyCode::Esc);
    seen.assert_has(&["4 variants", "No filter. f adds one."]);
}

/// A file can have both. Another pair of circles takes along what was chosen in the first.
#[test]
fn a_family_and_a_tumor_take_turns() {
    let desk = Desk::new();
    let path = shared(&desk, "family-and-tumor");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.assert_has(&["Family  Questions  Tumor  Charts"]);
    seen.assert_counts(&[
        ("Child only", "2"),
        ("Child and father", "1"),
        ("In none of them", "1"),
    ]);
    seen.key("2");
    assert_eq!(seen.places(), ["chr1:200"]);
    seen.press(KeyCode::Tab)
        .press(KeyCode::Tab)
        .press(KeyCode::Tab);
    seen.assert_counts(&[
        ("Only in the tumor", "2"),
        ("In both", "1"),
        ("Only in the normal", "1"),
    ]);
    seen.assert_has(&["4 variants", "No filter. f adds one."]);
    seen.press(KeyCode::Tab);
    // These are the tumor's shares.
    seen.assert_counts(&[
        ("1–24", "BAR"),
        ("25–44", "0"),
        ("45–64", "BAR"),
        ("65–100", "BAR"),
    ]);
    seen.press(KeyCode::Left).key("3");
    seen.assert_has(&["Only    Only in the normal", "1 of 4 variants"]);
    seen.press(KeyCode::Esc)
        .filter("depth >= 60 or position = 400")
        .press(KeyCode::Enter)
        .key("1");
    seen.assert_has(&["Only    Only in the tumor · tumor.depth", "2 of 4 variants"]);
    assert_eq!(seen.places(), ["chr1:100", "chr1:200"]);
    seen.key("f");
    seen.assert_has(&["Filter  depth >= 60 or position = 400"]);
}

/// In a smaller window the parts are a list in place of the table, and `v` leads there.
#[test]
fn a_small_window_has_a_list() {
    let desk = Desk::new();
    let path = shared(&desk, "family-boy");
    let mut seen = desk.open_file(&path, 60, 16);
    seen.key("w").press(KeyCode::Enter);
    seen.assert_has(&["v who carries what"]);
    seen.assert_lacks(&["Child only", "⠤"]);
    assert_eq!(seen.places().len(), 9);
    seen.key("v");
    assert_parts(&seen, ["6", "4", "2", "4", "1", "1", "1", "4", "1"]);
    seen.press(KeyCode::Down).press(KeyCode::Enter);
    seen.assert_has(&["Only    Child and father", "4 of 24 variants"]);
    seen.assert_lacks(&["Mother only"]);
    seen.key("v");
    seen.assert_has(&["▶2 ●●○ Child and father"]);
    seen.press(KeyCode::Esc).press(KeyCode::Esc);
    seen.assert_has(&["24 variants", "No filter"]);
    // Shorter still, the list goes along with the marked line.
    seen.resize(44, 10);
    seen.key("v").press(KeyCode::End);
    assert!(seen.marked_pick().starts_with("9"), "{}", seen.text());
    seen.assert_has(&["In none of them"]);
    seen.press(KeyCode::Esc);
    // A window can be small in one direction only.
    for (width, height) in [(79, 24), (60, 40), (80, 23)] {
        seen.resize(width, height);
        seen.assert_lacks(&["Child only"]);
    }
    // Large again, the circles are there, and `v` hides them.
    seen.resize(80, 24);
    seen.assert_has(&["Child only"]);
    seen.key("v");
    seen.assert_lacks(&["Child only"]);
    seen.key("v");
    seen.assert_has(&["Child only"]);
}

/// Without a color, each person has a name and each part a sign of its own.
#[test]
fn circles_show_without_a_color() {
    let desk = Desk::new();
    let path = shared(&desk, "family-boy");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w").press(KeyCode::Enter).key("1");
    let app = &seen.app;
    seen.terminal
        .draw(|frame| super::draw::draw(app, false, frame))
        .unwrap();
    let mut cells = seen.terminal.backend().buffer().content().iter();
    assert!(cells.all(|cell| cell.fg == Color::Reset));
    let signs = ["●○○", "●●○", "●○●", "●●●", "○●○", "○○●", "○●●"];
    for (sign, part) in signs.into_iter().zip(PARTS) {
        seen.assert_has(&[&format!("{sign} {part}")]);
    }
    seen.assert_has(&["▶1 ●○○ Child only"]);
    assert!(seen.filled() > 10);
}

/// While a long file is read, the parts have numbers that say "so far", every key is quick, and a
/// chosen part shows its first rows.
#[test]
fn a_long_file_is_counted_while_it_is_read() {
    let desk = Desk::new();
    let head = format!("{HEAD}##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n");
    let cells = [
        "0/1\t0/0\t0/0",
        "0/1\t0/1\t0/0",
        "0/0\t0/0\t0/1",
        "0/1\t0/1\t0/1",
    ];
    let row = |at: usize| format!("chr1\t{at}\t.\tC\tT\t.\tPASS\t.\tGT\t{}\n", cells[at % 4]);
    let rows: String = (1..=200_000).map(row).collect();
    let path = desk.put(
        "long.vcf",
        vcf(&["KID", "DAD", "MUM"], &rows).replace(HEAD, &head),
    );
    let view = hgvs_sh::VcfView::open(&path).unwrap();
    let app = super::App::new(desk.folder.clone(), Some((path, view)), super::nobody());
    let terminal = ratatui::Terminal::new(super::TestBackend::new(80, 24)).unwrap();
    let mut seen = Seen { app, terminal };
    seen.app.resize(super::Room::new(80, 24));
    let number = |seen: &Seen, name: &str| {
        let text = seen.listed(name).replace(',', "");
        text.parse::<usize>().unwrap_or(0)
    };
    while number_is_missing(&seen) {
        seen.app.work();
        seen.draw();
    }
    seen.assert_has(&["% read", "so far"]);
    assert!(number(&seen, "All three") < 50_000);
    let mut slowest = Duration::ZERO;
    for key in ['1', 'j', '4', 'v', 'v', '4', '2'] {
        let start = Instant::now();
        let key = super::KeyEvent::new(KeyCode::Char(key), super::KeyModifiers::NONE);
        seen.app.press(key);
        seen.draw();
        slowest = slowest.max(start.elapsed());
    }
    seen.assert_has(&["Only    Child and father", "% read"]);
    assert!(slowest < Duration::from_millis(500), "{slowest:?}");
    // What was counted doesn't go back while the new question catches up.
    assert!(number(&seen, "All three") > 0);
    seen.rest();
    seen.assert_has(&["50,000 of 200,000 variants"]);
    seen.assert_lacks(&["so far"]);
    assert_parts(
        &seen,
        [
            "50,000", "50,000", "0", "50,000", "0", "50,000", "0", "0", "0",
        ],
    );
}

fn number_is_missing(seen: &Seen) -> bool {
    let text = seen.text();
    !text.contains("Child only") || ["…", "0", ""].contains(&&*seen.listed("All three"))
}

#[test]
fn damaged_effect_in_the_viewer() {
    let (_, replies) = case("family-boy");
    let answer = from_case(&replies);
    let mixed = |name: &str, at| {
        if name.starts_with("chr1|100|") {
            serde_json::json!({})
        } else {
            answer(name, at)
        }
    };
    with(
        |_, call| reply(call, mixed),
        |url| {
            let desk = Desk::new();
            let path = shared(&desk, "family-boy");
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.key("w").press(KeyCode::Enter);
            seen.yes();
            for _ in 0..3 {
                seen.press(KeyCode::Tab);
            }
            seen.press(KeyCode::Esc);
            seen.assert_has(&["Missense    ████████ 6"]);
            seen.assert_has(&["1 variant got no answer. l asks again."]);
        },
    );
}

/// Two hits need genes, so the key asks for look-ups first. Beside them nothing else can be chosen,
/// and the screen says why.
#[test]
fn two_hits_and_effects_are_looked_up() {
    let (_, replies) = case("family-boy");
    let look = |url: &str| {
        let desk = Desk::new();
        let path = shared(&desk, "family-boy");
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.key("w").press(KeyCode::Enter);
        seen.press(KeyCode::Tab).press(KeyCode::Tab).key("8");
        seen.assert_has(&["Look variants up?"]);
        // After a no, a later yes chooses nothing.
        seen.press(KeyCode::Esc);
        seen.yes();
        seen.assert_has(&["24 variants", "No filter. f adds one."]);
        // After a yes, the choice that asked is made.
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.key("w").press(KeyCode::Enter);
        seen.press(KeyCode::Tab).press(KeyCode::Tab).key("8y");
        seen.assert_has(&["Only    two_hits", "Esc shows the whole family", "▶"]);
        let count = seen.listed("Two hits in one gene");
        seen.assert_has(&[&format!("{count} of 24 variants")]);
        seen.key("1");
        seen.assert_has(&["Both hits have to stay in the table"]);
        seen.assert_has(&["Only    two_hits"]);
        seen.press(KeyCode::Esc);
        seen.assert_has(&["24 variants", "No filter. f adds one."]);
        // The effects of what the child carries.
        seen.press(KeyCode::Tab).press(KeyCode::Tab);
        seen.assert_counts(&[
            ("Missense", "BAR"),
            ("without a share", "0"),
            ("none given", "1"),
        ]);
        seen.press(KeyCode::Home);
        for _ in 0..6 {
            seen.press(KeyCode::Down);
        }
        assert!(seen.marked_pick().starts_with("Missense"));
        seen.press(KeyCode::Enter);
        seen.assert_has(&["Only    Effects: missense", "7 of 24 variants"]);
    };
    with(|_, call| reply(call, from_case(&replies)), look);
}

#[test]
fn the_first_screen_starts_with_reads_only_when_roles_are_known() {
    for (name, reads) in [
        (
            "family-boy",
            &[
                "Child KID One copy 20 of 40",
                "Father DAD None 0 of 40",
                "Mother MUM None 0 of 40",
            ][..],
        ),
        (
            "family-girl",
            &[
                "Child GIRL Two copies 40 of 40",
                "Father DAD",
                "20 of 40",
                "Mother MUM One copy 20 of 40",
            ],
        ),
        (
            "tumor-normal",
            &["Tumor T1 25% 20 of 80", "Normal N1 0% 0 of 80"],
        ),
        (
            "family-and-tumor",
            &[
                "Child KID One copy 20 of 40",
                "Tumor T1 75% 60 of 80",
                "Normal N1 0% 0 of 80",
            ],
        ),
        ("single-sample", &[]),
    ] {
        let desk = Desk::new();
        let path = shared(&desk, name);
        let mut seen = desk.open_file(&path, 100, 32);
        if name == "family-boy" || name == "family-girl" {
            seen.press(KeyCode::Enter);
            assert_eq!(seen.lines()[2].trim(), "In this file");
            seen.press(KeyCode::Esc).key("w").press(KeyCode::Enter);
        }
        seen.press(KeyCode::Enter);
        let first = if reads.is_empty() {
            "In this file"
        } else {
            "Who has it"
        };
        assert_eq!(seen.lines()[2].trim(), first, "{}", seen.text());
        assert_eq!(seen.text().matches("Who has it").count(), 1);
        let text = seen.text().split_whitespace().collect::<Vec<_>>().join(" ");
        for read in reads {
            assert!(text.contains(read), "{name}: {text}");
        }
    }
}
