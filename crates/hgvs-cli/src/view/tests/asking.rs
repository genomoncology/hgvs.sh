//! Filter, sort and choose columns, as keys and what then stands on the screen.

use super::{App, Desk, HEAD, KeyCode, KeyEvent, KeyModifiers, Room, Seen, VcfView, many, vcf};
use ratatui::style::{Color, Modifier};

/// Six rows about one person: depths 5, 30, 12, none, 88 and 40.
fn six(desk: &Desk) -> Seen {
    let rows = "chr1\t10\trs1\tG\tA\t50\tPASS\t.\tGT:DP:GQ\t0/1:5:20\n\
                chr1\t20\t.\tG\tT\t.\tPASS\t.\tGT:DP:GQ\t1/1:30:99\n\
                chr2\t5\trs2\tC\tT\t9\tLowQual\t.\tGT:DP:GQ\t0/1:12:9\n\
                chr10\t7\t.\tA\tG\t70\tPASS\t.\tGT:DP:GQ\t0/1:.:.\n\
                chrX\t3\t.\tT\tC\t10\tLowQual;Near me\t.\tGT:DP:GQ\t0/1:88:50\n\
                chrX\t9\t.\tT\tG\t80\tPASS\t.\tGT:DP:GQ\t0/0:40:99\n";
    let path = desk.put("six.vcf", vcf(&["S1"], rows));
    desk.open_file(&path, 80, 24)
}

impl Seen {
    pub(super) fn filter(&mut self, text: &str) -> &mut Self {
        self.press(KeyCode::Char('f')).write(text)
    }

    /// The places in the table, from the top.
    pub(super) fn places(&self) -> Vec<String> {
        let lines = self.lines();
        // A row with a note has a sign before it.
        let first = |line: &String| {
            let word = line.split_whitespace().next()?;
            Some(word.trim_start_matches('•').to_owned())
        };
        let places = lines.iter().filter_map(first);
        places.filter(|word| word.starts_with("chr")).collect()
    }

    /// The letters of the line with this number that have the style.
    fn with(&self, line: usize, modifier: Modifier) -> String {
        let buffer = self.terminal.backend().buffer();
        let width = usize::from(buffer.area.width);
        let cells = buffer.content().chunks(width).nth(line).unwrap().iter();
        let cells = cells.filter(|cell| cell.modifier.contains(modifier));
        cells.map(|cell| cell.symbol()).collect()
    }
}

/// Whoever knows the words types them, and the rows follow with each letter that makes sense.
#[test]
fn a_filter_works_while_it_is_typed() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.assert_has(&["6 variants", "No filter. f adds one."]);
    seen.filter("depth >= ");
    seen.assert_has(&["6 variants", "Depth goes from 5 to 88 here."]);
    seen.write("1");
    seen.assert_has(&["5 of 6 variants", "1 variant lacks a value"]);
    seen.write("2");
    seen.assert_has(&["4 of 6 variants"]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["Filter  depth >= 12", "x clears it", "4 of 6 variants"]);
    assert_eq!(seen.places(), ["chr1:20", "chr2:5", "chrX:3", "chrX:9"]);
    assert!(seen.marked().starts_with("chr1:20"));
    assert!(seen.lines()[23].ends_with("Row 2"));
}

/// The same from the lists alone: a column, a value with its count, and a second condition.
#[test]
fn a_filter_is_chosen_from_lists() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.press(KeyCode::Char('f'));
    seen.assert_has(&["pass ", "FILTER is PASS.", "depth", "Enter done"]);
    seen.write("gen");
    seen.press(KeyCode::Down);
    assert!(seen.marked().starts_with("genotype"), "{}", seen.text());
    seen.press(KeyCode::Enter);
    seen.assert_has(&[
        "Filter  genotype",
        "= het     4 variants",
        "= hom     1 variant",
        "= ref     1 variant",
        "Counts are for the whole file.",
        "One of several",
    ]);
    seen.press(KeyCode::Down).press(KeyCode::Enter);
    seen.assert_has(&[
        "Filter  genotype = het",
        "4 of 6 variants",
        "Another condition",
    ]);
    seen.press(KeyCode::Down)
        .press(KeyCode::Enter)
        .write("filt")
        .press(KeyCode::Tab);
    seen.assert_has(&[
        "genotype = het and filter",
        "= PASS",
        "2 variants",
        "= \"Near me\"",
        "Counts are for the variants that meet the other conditions.",
    ]);
    seen.press(KeyCode::Down);
    while !seen.marked().contains("Near me") {
        seen.press(KeyCode::Down);
    }
    seen.press(KeyCode::Enter).press(KeyCode::Enter);
    seen.assert_has(&[
        "Filter  genotype = het and filter = \"Near me\"",
        "1 of 6 variants",
    ]);
    assert_eq!(seen.places(), ["chrX:3"]);
}

/// The wrong word is underlined, the engine says what is wrong with it, and the last filter that
/// worked goes on.
#[test]
fn a_mistake_is_shown_where_it_is() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.filter("pass");
    seen.assert_has(&["4 of 6 variants"]);
    // In the middle.
    seen.write(" and dept > 5 and gq > 1");
    seen.assert_has(&[
        "Unknown field 'dept' at character 10. Did you mean 'depth'?",
        "4 of 6 variants",
    ]);
    assert_eq!(seen.with(2, Modifier::UNDERLINED), "dept");
    // At the start.
    seen.press(KeyCode::Home).write("un");
    seen.assert_has(&["Unknown field 'unpass'", "4 of 6 variants"]);
    assert_eq!(seen.with(2, Modifier::UNDERLINED), "unpass");
    seen.press(KeyCode::Backspace).press(KeyCode::Backspace);
    seen.assert_lacks(&["unpass"]);
    // Both mended, by the arrows alone.
    for _ in 0.."pass and dept".len() {
        seen.press(KeyCode::Right);
    }
    seen.write("h");
    seen.assert_has(&["2 of 6 variants"]);
    seen.assert_lacks(&["Unknown"]);
    // At the end: nobody is told off while writing, but Enter wants to know.
    seen.press(KeyCode::End).write(" and");
    seen.assert_lacks(&["Expected"]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&[
        "Expected a field after 'and', but the filter ends.",
        "2 of 6 variants",
    ]);
    seen.write(" quality > x");
    seen.assert_has(&["Expected a number at character 45, found 'x'."]);
    assert_eq!(seen.with(2, Modifier::UNDERLINED), "x");
}

#[test]
fn a_filter_that_keeps_nothing_says_so() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.filter("depth > 1000").press(KeyCode::Enter);
    seen.assert_has(&["0 of 6 variants", "No variant meets this filter."]);
    seen.press(KeyCode::Enter)
        .press(KeyCode::Down)
        .press(KeyCode::Char('o'));
    seen.assert_has(&["0 of 6 variants"]);
}

/// One condition alone, all at once, the last one back, and Back itself never loses any.
#[test]
fn a_filter_is_taken_back() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.filter("pass and depth >= 20 and gq > 1")
        .press(KeyCode::Enter);
    seen.assert_has(&["2 of 6 variants"]);
    seen.press(KeyCode::Char('f'));
    seen.assert_has(&["Take out  Passed", "Take out  Depth 20 or more"]);
    seen.press(KeyCode::Down);
    while !seen.marked().contains("Depth 20") {
        seen.press(KeyCode::Down);
    }
    seen.press(KeyCode::Enter);
    seen.assert_has(&["pass and gq > 1", "3 of 6 variants"]);
    seen.assert_lacks(&["Depth 20 or more"]);
    seen.press(KeyCode::Esc);
    seen.assert_has(&["Filter  pass and depth >= 20 and gq > 1", "2 of 6 variants"]);

    seen.press(KeyCode::Char('x'));
    seen.assert_has(&["6 variants", "No filter.", "x brings it back"]);
    seen.press(KeyCode::Char('x'));
    seen.assert_has(&["Filter  pass and depth >= 20 and gq > 1", "2 of 6 variants"]);

    seen.press(KeyCode::Enter);
    seen.assert_has(&["chr1:20 G>T"]);
    seen.press(KeyCode::Right);
    seen.assert_has(&["chrX:9 T>G"]);
    seen.press(KeyCode::Esc);
    assert_eq!(seen.places(), ["chr1:20", "chrX:9"]);
    seen.press(KeyCode::Char('o'));
    seen.press(KeyCode::Esc);
    seen.assert_has(&["1 VCF file"]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&[
        "pass and depth >= 20 and gq > 1",
        "2 of 6 variants",
        "Position▲",
    ]);
}

/// Esc drops what was typed, and `x` has it still.
#[test]
fn a_dropped_filter_can_be_had_again() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.filter("pass").press(KeyCode::Esc);
    seen.assert_has(&["6 variants", "x brings yours back"]);
    seen.press(KeyCode::Char('x'));
    seen.assert_has(&["Filter  pass", "4 of 6 variants"]);
    // Brackets show how a mix is read.
    seen.press(KeyCode::Char('f'))
        .write("or gq > 9 and depth > 80");
    seen.assert_has(&["Read as pass or (gq > 9 and depth > 80)", "5 of 6 variants"]);
}

#[test]
fn values_in_other_scripts_and_in_quotes_are_found() {
    let desk = Desk::new();
    let rows = "chr1\t1\tтест\tC\tT\t.\tSB \"q\"\t.\nchr1\t2\t名前\tC\tT\t.\tPASS\t.\n";
    let path = desk.put("x.vcf", vcf(&[], rows));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.filter("id = 名");
    seen.assert_has(&["名前"]);
    seen.press(KeyCode::Tab);
    seen.assert_has(&["Filter  id = 名前", "1 of 2 variants", "chr1:2"]);
    // In the middle of other scripts too, every letter counts as one.
    for _ in 0..3 {
        seen.press(KeyCode::Left);
    }
    seen.press(KeyCode::Delete);
    seen.assert_has(&["id = 前"]);
    seen.press(KeyCode::Esc)
        .press(KeyCode::Char('f'))
        .write("filter ");
    seen.assert_has(&["= \"SB \\\"q\\\"\""]);
    seen.press(KeyCode::Down);
    while !seen.marked().contains("SB") {
        seen.press(KeyCode::Down);
    }
    seen.press(KeyCode::Enter).press(KeyCode::Enter);
    seen.assert_has(&["1 of 2 variants", "chr1:1 "]);
}

/// What needs the service is in the list and says so. Without a yes it is no filter.
#[test]
fn what_is_looked_up_says_so() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    for (typed, name) in [
        ("clinvar", "clinvar"),
        ("clinvar has Benign", "clinvar"),
        ("gnomad_max_af < 0.01", "gnomad_max_af"),
        ("pass and gene = TP53", "gene"),
        ("consequence ", "consequence"),
        ("rare", "rare"),
        ("two_hits", "two_hits"),
    ] {
        seen.filter(typed);
        let sentence = format!("{name} has to be looked up, and look-ups are off.");
        seen.assert_has(&[&sentence]);
        seen.press(KeyCode::Esc);
    }
    seen.assert_has(&["6 variants"]);
    seen.filter("gen");
    seen.assert_has(&["gene ", "Looked up. The gene symbol of a transcript."]);
}

/// Up, down and as in the file, with those without a value last, and a sign in the heading.
#[test]
fn a_column_sorts_the_rows() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    let in_file = [
        "chr1:10", "chr1:20", "chr2:5", "chr10:7", "chrX:3", "chrX:9",
    ];
    assert_eq!(seen.with(4, Modifier::UNDERLINED), "Position");
    for _ in 0..4 {
        seen.press(KeyCode::Right);
    }
    assert_eq!(seen.with(4, Modifier::UNDERLINED), "Depth");
    seen.press(KeyCode::Down).press(KeyCode::Char('o'));
    seen.assert_has(&["Depth▲"]);
    let up = [
        "chr1:10", "chr2:5", "chr1:20", "chrX:9", "chrX:3", "chr10:7",
    ];
    assert_eq!(seen.places(), up);
    assert!(seen.marked().starts_with("chr1:10"));
    seen.press(KeyCode::Char('/'))
        .write("4")
        .press(KeyCode::Enter);
    assert!(seen.marked().starts_with("chr10:7"), "{}", seen.text());
    seen.press(KeyCode::Char('o'));
    seen.assert_has(&["Depth▼"]);
    let down = [
        "chrX:3", "chrX:9", "chr1:20", "chr2:5", "chr1:10", "chr10:7",
    ];
    assert_eq!(seen.places(), down);
    seen.press(KeyCode::Char('o'));
    seen.assert_lacks(&["▼", "▲"]);
    assert_eq!(seen.places(), in_file);

    // The position is the chromosome first, in its own order.
    for _ in 0..9 {
        seen.press(KeyCode::Left);
    }
    seen.press(KeyCode::Char('o')).press(KeyCode::Char('o'));
    let mut back = in_file;
    back.reverse();
    assert_eq!(seen.places(), back);
    seen.press(KeyCode::Right).press(KeyCode::Char('o'));
    seen.assert_has(&["This column has no order.", "Position▼"]);
}

/// Hide, show, move, and as it was. The last column stays.
#[test]
fn columns_are_chosen() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.assert_lacks(&["ID", "quality"]);
    seen.press(KeyCode::Char('c'));
    seen.assert_has(&["[x] Genotype quality                No room"]);
    seen.assert_has(&["What isn’t in the table stands in an opened row."]);
    // Everything between the position and the ID goes.
    for _ in 0..9 {
        seen.press(KeyCode::Down).press(KeyCode::Char(' '));
    }
    assert!(seen.marked().starts_with("[ ] ID"), "{}", seen.text());
    seen.press(KeyCode::Char(' ')).press(KeyCode::Left);
    seen.press(KeyCode::Enter);
    let heading = |seen: &Seen| {
        seen.lines()[4]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(heading(&seen), "Position ID Filter names");
    seen.assert_has(&["rs1", "Near me", "Open a row for 8 more columns."]);

    seen.press(KeyCode::Char('c')).press(KeyCode::Char(' '));
    seen.press(KeyCode::End).press(KeyCode::Char(' '));
    seen.press(KeyCode::Home);
    while !seen.marked().contains("[x]") {
        seen.press(KeyCode::Down);
    }
    seen.press(KeyCode::Char(' '));
    seen.assert_has(&["One column has to stay.", "[x] ID"]);
    seen.press(KeyCode::Esc);
    assert_eq!(heading(&seen), "ID");
    seen.press(KeyCode::Char('o'));
    seen.assert_has(&["This column has no order."]);
    seen.press(KeyCode::Char('c'))
        .press(KeyCode::Char('r'))
        .press(KeyCode::Esc);
    for _ in 0..4 {
        seen.press(KeyCode::Right);
    }
    seen.press(KeyCode::Char('o')).press(KeyCode::Char('c'));
    while !seen.marked().contains("] Depth") {
        seen.press(KeyCode::Down);
    }
    seen.press(KeyCode::Char(' ')).press(KeyCode::Esc);
    seen.assert_has(&["Sorted by depth, which isn’t in the table."]);
    seen.press(KeyCode::Char('c'))
        .press(KeyCode::Char('r'))
        .press(KeyCode::Esc);
    assert!(heading(&seen).starts_with("Position Reference Alternate Genotype Depth"));
    let steps = [
        (
            KeyCode::Left,
            "Position Reference Alternate Depth▲ Genotype",
        ),
        (
            KeyCode::Right,
            "Position Reference Alternate Genotype Depth",
        ),
    ];
    for (key, columns) in steps {
        seen.press(KeyCode::Char('c'));
        while !seen.marked().contains("] Depth") {
            seen.press(KeyCode::Down);
        }
        seen.press(key).press(KeyCode::Esc);
        assert!(heading(&seen).starts_with(columns), "{}", seen.text());
    }
}

/// The line for a shell has all that was asked, and goes to the terminal's clipboard.
#[test]
fn the_command_is_shown_and_copied() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.filter("depth >= 12 and filter = \"Near me\"")
        .press(KeyCode::Enter);
    seen.press(KeyCode::Char('o'));
    seen.app
        .press(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
    let copied = seen.app.copies.take().unwrap();
    let file = desk.folder.join("six.vcf");
    assert_eq!(
        copied,
        format!(
            "hgvs vcf --filter 'depth >= 12 and filter = \"Near me\"' --sort 'chromosome, position' {} --no-lookup",
            file.display()
        )
    );
    seen.rest();
    seen.assert_has(&["hgvs vcf --filter 'depth >= 12", "It sends nothing."]);
    // By hand, a shell takes the lines as one, however narrow they are.
    #[cfg(unix)]
    for width in [80, 47, 40] {
        seen.resize(width, 24);
        let lines = seen.lines();
        let lines: Vec<_> = lines[2..]
            .iter()
            .take_while(|line| !line.is_empty())
            .collect();
        assert!(lines.len() > 1);
        let words = |command: &str| {
            let mut shell = std::process::Command::new("sh");
            shell
                .args(["-c", &format!("printf '%s\\n' {command}")])
                .output()
                .unwrap()
                .stdout
        };
        let lines: Vec<_> = lines.iter().map(|line| line.as_str()).collect();
        assert_eq!(words(&lines.join("\n")), words(&copied), "{lines:?}");
    }
    seen.press(KeyCode::Esc);
    seen.assert_has(&["1 of 6 variants"]);
}

/// A name that would change the screen can't stand in a command that one copies.
#[cfg(unix)]
#[test]
fn a_hostile_name_gives_no_command() {
    let desk = Desk::new();
    let path = desk.put("a\u{1b}[2J.vcf", many(1));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.press(KeyCode::Char('y'));
    seen.assert_has(&["There is no command"]);
    assert_eq!(seen.app.copies, None);
}

/// The table has one person's values, and so has the filter. The command names the person.
#[test]
fn a_filter_reads_the_person_in_the_table() {
    let desk = Desk::new();
    let rows = "chr1\t1\t.\tC\tT\t.\tPASS\t.\tGT:DP\t0/1:9\t0/1:70\t0/1:70\n\
                chr1\t2\t.\tC\tT\t.\tPASS\t.\tGT:DP\t0/1:80\t0/1:7\t0/1:7\n";
    let path = desk.put("many.vcf", vcf(&["it's A", "B", "C"], rows));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.filter("depth > 50").press(KeyCode::Enter);
    seen.assert_has(&["1 of 2 variants", "chr1:2", "it's A, one of 3 people"]);
    seen.press(KeyCode::Char('y'));
    seen.assert_has(&["--sample 'it'\\''s A'"]);
    seen.press(KeyCode::Esc).press(KeyCode::Char('f'));
    seen.write("and father.depth > 1").press(KeyCode::Enter);
    seen.assert_has(&["father", "1 of 2 variants"]);
}

/// A family's own words are offered where the header names one, and nowhere else.
#[test]
fn a_family_has_words_of_its_own() {
    let desk = Desk::new();
    let head = format!("{HEAD}##PEDIGREE=<Child=KID,Father=DAD,Mother=MUM>\n");
    let rows = "chr1\t1\t.\tC\tT\t.\tPASS\t.\tGT:DP:GQ:AD\t0/1:40:99:20,20\t0/0:40:99:40,0\t0/0:40:99:40,0\n\
                chr1\t2\t.\tC\tT\t.\tPASS\t.\tGT:DP:GQ:AD\t0/1:44:99:22,22\t0/1:41:99:20,21\t0/0:40:99:40,0\n";
    let text = vcf(&["KID", "DAD", "MUM"], rows).replace(HEAD, &head);
    let path = desk.put("trio.vcf", text);
    let mut seen = desk.open_file(&path, 120, 40);
    seen.filter("new").press(KeyCode::Tab);
    seen.assert_has(&["Filter  new_in_child", "1 of 2 variants", "chr1:1"]);
    seen.press(KeyCode::Esc).filter("father.genotype ");
    seen.assert_has(&["= het  ", "= ref  ", "1 variant"]);
    seen.write("= het").press(KeyCode::Enter);
    seen.assert_has(&["1 of 2 variants", "chr1:2"]);
    // The child's reads have an order, and the father's don't.
    for _ in 0..4 {
        seen.press(KeyCode::Right);
    }
    seen.press(KeyCode::Char('x'))
        .press(KeyCode::Char('o'))
        .press(KeyCode::Char('o'));
    seen.assert_has(&["Reads▼"]);
    assert_eq!(seen.places(), ["chr1:2", "chr1:1"]);
    seen.press(KeyCode::Char('c'));
    seen.assert_has(&["Child, KID", "Child: reads", "Father, DAD"]);

    let mut seen = six(&desk);
    seen.filter("new_in_child");
    seen.assert_has(&["child"]);
    seen.assert_lacks(&["No parent"]);
    assert_eq!(seen.with(2, Modifier::UNDERLINED), "new_in_child");
}

/// A long text moves with the place where one writes, and a small window has room for both.
#[test]
fn a_small_window_has_room_for_the_filter() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    for (width, height) in [(40, 10), (60, 12)] {
        seen.resize(width, height);
        seen.filter("depth >= 1 and depth >= 2 and depth >= 3 and gq > 30");
        seen.assert_has(&["gq > 30", "3 of 6 variants", "chr1:20", "Enter done"]);
        seen.press(KeyCode::Home);
        seen.assert_has(&["Filter  depth >= 1"]);
        assert_eq!(seen.with(2, Modifier::REVERSED), "d");
        seen.press(KeyCode::Esc);
    }
    seen.resize(20, 5);
    seen.press(KeyCode::Char('f'))
        .press(KeyCode::Down)
        .press(KeyCode::Enter);
    seen.resize(80, 24);
    seen.assert_has(&["Filter  genotype"]);
}

/// Nothing says anything by its color alone.
#[test]
fn a_mistake_shows_without_a_color() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.filter("nothing = 1");
    let buffer = seen.terminal.backend().buffer();
    let red = buffer.content().iter().filter(|cell| cell.fg == Color::Red);
    let marks = Modifier::BOLD.union(Modifier::UNDERLINED);
    assert!(red.clone().count() > 10);
    assert!(red.into_iter().all(|cell| cell.modifier.intersects(marks)));
}

/// The first hits stand there before the file is read, another filter takes over at once, and all
/// is counted in the end.
#[test]
fn a_filter_changes_while_the_file_is_read() {
    let desk = Desk::new();
    let path = desk.put("large.vcf", many(300_000));
    let mut seen = desk.open_file(&path, 80, 24);
    let view = VcfView::open(&path).unwrap();
    seen.app = App::new(
        desk.folder.clone(),
        Some((path.clone(), view)),
        super::nobody(),
    );
    seen.app.resize(Room::new(80, 24));
    let type_in = |seen: &mut Seen, text: &str| {
        for sign in text.chars() {
            seen.app
                .press(KeyEvent::new(KeyCode::Char(sign), KeyModifiers::NONE));
        }
        while !seen.app.work() {}
        seen.draw();
    };
    type_in(&mut seen, "fposition > 99");
    seen.assert_has(&["% read", "chr1:100 ", " of "]);
    type_in(&mut seen, "9");
    seen.assert_has(&["% read", "chr1:1,000 "]);
    seen.assert_lacks(&["chr1:100 "]);
    seen.rest();
    seen.assert_has(&["299,001 of 300,000 variants", "goes from 1 to 300,000"]);
    seen.press(KeyCode::Enter).press(KeyCode::End);
    assert!(seen.marked().starts_with("chr1:300,000"));
}

/// Lines that can't be read stay in sight beside a filter that leaves some out.
#[test]
fn a_filter_hides_no_unreadable_line() {
    let desk = Desk::new();
    let rows = "chr1\t1\t.\tC\tT\t.\tPASS\t.\nchr1\tx\t.\tC\tT\t.\tPASS\t.\n";
    let path = desk.put("bad.vcf", vcf(&[], rows));
    let mut seen = desk.open_file(&path, 120, 24);
    seen.filter("quality > 1").press(KeyCode::Enter);
    seen.assert_has(&[
        "No variant meets this filter. 1 variant lacks a value",
        "1 line isn’t shown. Line ",
    ]);
}

#[test]
fn why_goes_to_the_allele_and_removes_only_unmet_conditions() {
    let desk = Desk::new();
    for (w, h) in [(80, 24), (120, 40)] {
        let mut seen = six(&desk);
        seen.resize(w, h);
        seen.filter("pass and (depth >= 20 or gq > 30)")
            .press(KeyCode::Enter);
        let before = seen.places();
        seen.write("/chrX:9 T>G").press(KeyCode::Enter);
        assert!(seen.marked().starts_with("chrX:9 "), "{}", seen.text());
        for asked in ["/1", "/1:10"] {
            seen.write(asked).press(KeyCode::Enter);
            seen.assert_has(&[
                "Row 1, chr1:10 G>A, is hidden",
                "depth >= 20",
                "It has 5.",
                "gq > 30",
                "It has 20.",
                "Enter remove",
            ]);
            seen.press(KeyCode::Enter);
            seen.assert_has(&["Filter  pass", "Esc restore"]);
            assert_eq!(seen.places(), ["chr1:10", "chr1:20", "chr10:7", "chrX:9"]);
            assert!(seen.marked().starts_with("chr1:10 "), "{}", seen.text());
            seen.press(KeyCode::Esc);
            assert_eq!(seen.places(), before);
            assert!(seen.marked().starts_with("chrX:9 "), "{}", seen.text());
        }
        seen.write("/1:10 G>C").press(KeyCode::Enter);
        seen.assert_has(&["doesn't have 1:10 G>C"]);
        assert!(
            seen.text()
                .contains("  Nearby:\n    Row 1, chr1:10 G>A.\n    Row 2, chr1:20 G>T.")
        );
        seen.press(KeyCode::Esc);
        assert_eq!(seen.places(), before);
    }
}

#[test]
fn why_selects_the_right_alternate_at_a_shared_place() {
    let desk = Desk::new();
    let path = desk.put("two.vcf", vcf(&[], "chr7\t20\t.\tC\tG,T\t30\tPASS\t.\n"));
    let mut seen = desk.open_file(&path, 80, 24);
    seen.filter("alt = G").press(KeyCode::Enter);
    seen.write("/7:20").press(KeyCode::Enter);
    seen.assert_has(&["7:20 C>G, is listed", "7:20 C>T, is hidden", "It has T."]);
    seen.press(KeyCode::Down).press(KeyCode::Enter);
    assert!(seen.marked().contains("T"), "{}", seen.text());
    seen.press(KeyCode::Esc);
    assert_eq!(seen.places(), ["chr7:20"]);
}

#[test]
fn why_remembers_a_circle_and_the_filter_beside_it() {
    let desk = Desk::new();
    let path = super::families::shared(&desk, "family-boy");
    let mut seen = desk.open_file(&path, 120, 40);
    seen.key("w").press(KeyCode::Enter);
    seen.filter("depth >= 10").press(KeyCode::Enter);
    seen.key("1").key("/7").press(KeyCode::Enter);
    seen.assert_has(&[
        "Row 7, chr2:700 A>C, is hidden",
        "father.genotype = ref",
        "It has het.",
    ]);
    seen.press(KeyCode::Enter);
    assert!(seen.marked().starts_with("chr2:700"), "{}", seen.text());
    assert!(
        seen.typed().contains("depth >= 10") && seen.typed().contains("mother.genotype = ref"),
        "{}",
        seen.typed()
    );
    seen.press(KeyCode::Esc);
    seen.assert_has(&["Only    Child only · depth >= 10", "5 of 24 variants"]);
}

#[test]
fn why_explains_a_row_left_out_by_showing_only_notes() {
    let desk = Desk::new();
    let mut seen = six(&desk);
    seen.key("ncheck")
        .press(KeyCode::Enter)
        .key("N/2")
        .press(KeyCode::Enter);
    seen.assert_has(&["Row 2, chr1:20 G>T, is hidden", "has a note"]);
    seen.press(KeyCode::Enter);
    assert!(seen.marked().starts_with("chr1:20"), "{}", seen.text());
    seen.press(KeyCode::Esc);
    assert_eq!(seen.places(), ["chr1:10"]);
}
