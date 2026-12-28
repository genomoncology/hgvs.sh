//! What somebody chooses is what happens, whatever comes in meanwhile, and the way back leads to
//! exactly where one was. What is chosen, marked or asked for is always in sight.

use super::stand_in::{made, reply, with};
use super::{App, Desk, HEAD, KeyCode, PathBuf, Room, Seen, fs, nobody};
use super::{TestBackend, vcf};
use hgvs_loopback::{Action, Call};
use hgvs_sh::VcfView;
use ratatui::Terminal;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const TRIO: &str = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n";
const PAIR: &str = "##tumor_sample=T1\n##normal_sample=N1\n";
const TAB: KeyCode = KeyCode::Tab;

/// A file with this in its header, and one line for each of these: a position, and what each person
/// has.
fn told(desk: &Desk, head: &str, people: &[&str], rows: &str) -> PathBuf {
    let text = vcf(people, rows).replace(HEAD, &format!("{HEAD}{head}"));
    desk.put("told.vcf", text)
}

fn row(at: usize, cells: &str) -> String {
    format!("chr1\t{at}\t.\tG\tA\t.\tPASS\t.\tGT:DP:GQ:AD\t{cells}\n")
}

const HAS: &str = "0/1:40:99:20,20";
const LACKS: &str = "0/0:40:99:40,0";

/// A family's file that has its first badly read answer at the end.
fn late_doubt(desk: &Desk) -> PathBuf {
    let new = [HAS, LACKS, LACKS].join("\t");
    let mut rows: String = (1..=40_000).map(|at| row(at, &new)).collect();
    rows += &row(50_000, &["0/1:200:99:199,1", LACKS, LACKS].join("\t"));
    told(desk, TRIO, &["KID", "DAD", "MUM"], &rows)
}

impl Seen {
    /// The viewer while the file is still read, once this stands on the screen.
    fn early(app: App, (width, height): (u16, u16), text: &str) -> Self {
        let terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut seen = Self { app, terminal };
        seen.app.resize(Room::new(width, height));
        seen.draw();
        while !seen.text().contains(text) {
            seen.app.work();
            seen.draw();
        }
        seen
    }

    /// Another size of the window that nobody heard of yet.
    fn shrink(&mut self, width: u16, height: u16) {
        self.terminal.backend_mut().resize(width, height);
        self.draw();
    }

    pub(super) fn keys(&mut self, codes: &[KeyCode]) -> &mut Self {
        for code in codes {
            self.press(*code);
        }
        self
    }
}

fn open(desk: &Desk, path: &PathBuf) -> App {
    let view = VcfView::open(path).unwrap();
    App::new(desk.folder.clone(), Some((path.clone(), view)), nobody())
}

/// How many variants were sent.
fn sent(calls: &[Call]) -> usize {
    let bodies = calls.iter().filter(|call| call.path == "/annotate");
    let count = |call: &Call| {
        let body: serde_json::Value = serde_json::from_str(&call.body).unwrap();
        body["variants"].as_array().unwrap().len()
    };
    bodies.map(count).sum()
}

/// While the prompt stands there, the list gets another line above the chosen one.
#[test]
fn a_yes_goes_on_with_the_same_question() {
    let look = |url: &str| {
        let desk = Desk::new();
        let path = late_doubt(&desk);
        let app = desk.app_beside(url, &path);
        let mut seen = Seen::early(app, (80, 24), "Child only");
        seen.touch(TAB);
        seen.touch(TAB);
        seen.assert_has(&["4 Two hits in one gene", "% read"]);
        seen.touch(KeyCode::Char('4'));
        seen.assert_has(&["Look variants up?"]);
        seen.rest();
        seen.press(KeyCode::Char('y'));
        seen.assert_has(&["Only    two_hits", "Two hits in one gene"]);
    };
    with(|_, call| reply(call, made), look);
}

/// The mark stays on its question, and a digit means the line that one saw with it.
#[test]
fn a_new_line_moves_no_mark() {
    let desk = Desk::new();
    let path = late_doubt(&desk);
    let mut seen = Seen::early(open(&desk, &path), (80, 24), "Child only");
    for key in [TAB, TAB, KeyCode::Down, KeyCode::Down] {
        seen.touch(key);
    }
    seen.assert_has(&["3 On X, from the mother", "% read"]);
    assert!(seen.marked_pick().starts_with("3 On X"));
    seen.rest();
    assert!(seen.marked_pick().starts_with("4 On X"), "{}", seen.text());

    let mut seen = Seen::early(open(&desk, &path), (80, 24), "Child only");
    seen.touch(TAB);
    seen.touch(TAB);
    seen.assert_has(&["2 From both parents", "% read"]);
    // The other line comes, but nothing is drawn before the key.
    while !seen.app.work() || seen.app.is_busy() {}
    seen.touch(KeyCode::Char('2'));
    seen.rest();
    // Nobody has it, so it can't be chosen, and nothing else is.
    seen.assert_has(&["There is no such variant."]);
    seen.assert_lacks(&["Only  "]);
}

/// Enter applies what one saw, though the file is another one by now. The command would read that
/// other one, so there is none.
#[test]
fn enter_applies_the_pedigree_on_the_screen() {
    let desk = Desk::new();
    let path = super::families::shared(&desk, "family-boy");
    let ped = fs::read_to_string(desk.folder.join("family.ped")).unwrap();
    let other = "FAM\tDAD\tKID\tMUM\t1\t2\nFAM\tKID\t0\t0\t1\t1\nFAM\tMUM\t0\t0\t2\t1\n";
    let mut seen = desk.open_file(&path, 80, 24);
    seen.key("w").press(KeyCode::Enter);
    seen.assert_counts(&[("Child only", "6"), ("Father only", "1")]);
    // Another pedigree at the same path is another answer.
    desk.put("family.ped", other);
    seen.key("w").press(KeyCode::Enter);
    seen.assert_counts(&[("Child only", "1"), ("Father only", "6")]);
    seen.key("1y");
    seen.assert_has(&["--ped "]);
    // It changes while somebody looks at it.
    seen.press(KeyCode::Esc).key("w");
    desk.put("family.ped", &ped);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["family.ped has changed since. w reads it again."]);
    seen.assert_counts(&[("Child only", "1"), ("Father only", "6")]);
    seen.key("y");
    seen.assert_has(&["family.ped has changed since, so a command", "w reads it"]);
    seen.assert_lacks(&["hgvs vcf --"]);
    // Another look into the file starts with what one saw, and says so too.
    seen.keys(&[KeyCode::Esc; 3]);
    seen.press(KeyCode::Enter);
    seen.assert_has(&["family.ped has changed since. w reads it again."]);
    seen.assert_counts(&[("Child only", "1"), ("Father only", "6")]);
    seen.key("w").press(KeyCode::Enter);
    seen.assert_counts(&[("Child only", "6"), ("Father only", "1")]);
    seen.assert_lacks(&["has changed"]);
}

/// The letters of a name need no file any more, and a long pedigree is there at once.
#[test]
fn a_pedigree_is_read_once() {
    let desk = Desk::new();
    let path = super::families::shared(&desk, "family-boy");
    let mut ped = fs::read_to_string(desk.folder.join("family.ped")).unwrap();
    for at in 0..30_000 {
        writeln!(ped, "OTHER\tP{at}\tF{at}\tM{at}\t1\t1").unwrap();
    }
    desk.put("family.ped", ped);
    let mut seen = desk.open_file(&path, 80, 24);
    let took = seen.touch(KeyCode::Char('w'));
    assert!(took.as_secs() < 4, "{took:?}");
    fs::remove_file(desk.folder.join("family.ped")).unwrap();
    seen.press(KeyCode::Down);
    for letter in "dad".chars() {
        let took = seen.touch(KeyCode::Char(letter));
        assert!(took.as_millis() < 500, "{took:?}");
    }
    seen.assert_lacks(&["Cannot read"]);
    seen.assert_has(&["DAD", "by you"]);
}

/// Whoever cancels a change to the filter has everything as before: what was chosen, and the row.
#[test]
fn esc_brings_the_whole_question_back() {
    let look = |url: &str| {
        let desk = Desk::new();
        let path = super::families::shared(&desk, "family-boy");
        let mut seen = desk.beside(url, &path, 120, 40);
        seen.key("w").press(KeyCode::Enter).yes();
        seen.filter("depth >= 10").press(KeyCode::Enter).key("1");
        seen.keys(&[TAB, TAB, TAB]);
        while !seen.marked_pick().starts_with("45–64") {
            seen.press(KeyCode::Down);
        }
        seen.press(KeyCode::Enter).press(KeyCode::Down);
        let before = seen.text();
        seen.assert_has(&["Child only · Share of reads, %: 45–64 · depth >= 10"]);
        // Take the part out, and think again.
        seen.key("f").press(KeyCode::Down);
        while !seen.marked().contains("Child only") {
            seen.press(KeyCode::Down);
        }
        seen.press(KeyCode::Enter);
        seen.press(KeyCode::Esc);
        assert_eq!(seen.text(), before);
        // Two hits push every choice out.
        seen.key("f");
        for _ in 0..12 {
            seen.press(KeyCode::Backspace);
        }
        seen.write("two_hits").press(KeyCode::Esc);
        assert_eq!(seen.text(), before);
    };
    with(|_, call| reply(call, made), look);
}

/// Back from two hits leads to the same row and the same words, with the circles in sight or not.
#[test]
fn back_from_two_hits_needs_no_circles() {
    let look = |url: &str| {
        let desk = Desk::new();
        let both = [HAS, HAS, LACKS].join("\t");
        let rows: String = (1..=9).map(|at| row(at, &both)).collect();
        let path = told(&desk, TRIO, &["KID", "DAD", "MUM"], &rows);
        let filter = "position = 2 or position = 3 or position > 4";
        for (width, height) in [(80, 24), (60, 16)] {
            for hides in [false, true] {
                let mut seen = desk.beside(url, &path, width, height);
                seen.yes().filter(filter).press(KeyCode::Enter);
                seen.press(KeyCode::Down).press(KeyCode::Down);
                let before = (seen.marked(), seen.places());
                assert!(before.0.starts_with("chr1:5"));
                seen.keys(&[TAB, TAB]).key("4");
                assert!(seen.typed().ends_with("and two_hits"));
                seen.assert_has(&["Esc show"]);
                if hides {
                    seen.key("v");
                    seen.press(KeyCode::Esc);
                    // In a small window `v` led to the list, and Esc out of it.
                    if height < 24 {
                        seen.press(KeyCode::Esc);
                    }
                } else {
                    seen.press(KeyCode::Esc);
                }
                assert_eq!((seen.marked(), seen.places()), before, "{}", seen.text());
                seen.assert_has(&["Filter  position = 2 or posi"]);
                assert_eq!(seen.typed(), filter);
            }
        }
    };
    with(|_, call| reply(call, made), look);
}

/// A window can shrink between the look at its size and the drawing.
#[test]
fn every_screen_fits_into_a_smaller_frame() {
    let desk = Desk::new();
    let path = super::families::shared(&desk, "family-and-tumor");
    let ways: [&[KeyCode]; 12] = [
        &[],
        &[KeyCode::Char('1')],
        &[TAB, KeyCode::End],
        &[TAB, TAB, KeyCode::End],
        &[TAB, TAB, TAB, KeyCode::End],
        &[TAB, TAB, TAB, TAB, KeyCode::End],
        &[KeyCode::Char('w')],
        &[KeyCode::Char('f')],
        &[KeyCode::Char('c'), KeyCode::End],
        &[KeyCode::Char('y')],
        &[KeyCode::Enter, KeyCode::End],
        &[KeyCode::Char('?')],
    ];
    for way in ways {
        for (width, height) in [(120, 40), (80, 24), (60, 16)] {
            let mut seen = desk.open_file(&path, width, height);
            seen.keys(way);
            for width in [1, 39, 40, 41, 60, 79, 80, 81, 120, 200] {
                for height in [1, 9, 10, 11, 12, 16, 23, 24, 25, 40, 60] {
                    seen.shrink(width, height);
                }
            }
        }
    }
}

/// The charts go along with the mark, so that nobody chooses what isn't there.
#[test]
fn a_marked_bar_is_always_in_sight() {
    let look = |url: &str| {
        let desk = Desk::new();
        let path = super::families::shared(&desk, "family-boy");
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.key("w").press(KeyCode::Enter).yes();
        seen.keys(&[TAB, TAB, TAB]);
        seen.assert_has(&["Missense"]);
        for (width, height) in [(40, 10), (60, 12), (79, 11)] {
            seen.resize(width, height);
            seen.press(KeyCode::Home);
            let mut bars = vec![seen.marked_pick()];
            for _ in 0..14 {
                seen.press(KeyCode::Down);
                let bar = seen.marked_pick();
                if bars.last() != Some(&bar) {
                    bars.push(bar);
                }
            }
            // Six shares and eight effects, each in sight while it is marked.
            assert_eq!(bars.len(), 14, "{bars:?}");
            assert!(bars[5].starts_with("without"), "{bars:?}");
            assert!(bars[13].starts_with("not known"), "{bars:?}");
        }
        while !seen.marked_pick().starts_with("Missense") {
            seen.press(KeyCode::Up);
        }
        seen.press(KeyCode::Enter);
        seen.assert_has(&["Effects: missense"]);
    };
    with(|_, call| reply(call, made), look);
}

/// Numbers that can still grow say so, however little room there is.
#[test]
fn so_far_always_has_room() {
    let desk = Desk::new();
    let new = [HAS, LACKS, LACKS, HAS, LACKS].join("\t");
    let rows: String = (1..=30_000).map(|at| row(at, &new)).collect();
    let people = ["KID", "DAD", "MUM", "T1", "N1"];
    let path = told(&desk, &format!("{TRIO}{PAIR}"), &people, &rows);
    for size in [(80, 24), (120, 40), (40, 10), (60, 16)] {
        for tabs in 1..=4 {
            let mut seen = Seen::early(open(&desk, &path), size, "% read");
            for _ in 0..tabs {
                seen.touch(TAB);
            }
            seen.assert_has(&["% read", "so far", "Family", "Questions", "Tumor", "Charts"]);
        }
    }
}

/// What isn't in sight asks for nothing.
#[test]
fn a_hidden_chart_sends_nothing() {
    let new = [HAS, LACKS, LACKS].join("\t");
    let rows: String = (1..=1_000).map(|at| row(at, &new)).collect();
    let ways: [&[KeyCode]; 3] = [
        &[KeyCode::Char('v')],
        &[KeyCode::Left, KeyCode::Esc],
        &[KeyCode::Esc, KeyCode::Char('v')],
    ];
    for way in ways {
        let look = |url: &str| {
            let desk = Desk::new();
            let path = told(&desk, TRIO, &["KID", "DAD", "MUM"], &rows);
            let mut seen = desk.beside(url, &path, 80, 24);
            seen.yes().keys(&[TAB, TAB, TAB]);
            seen.assert_has(&["to look up", "l starts"]);
            seen.keys(way);
            seen.assert_lacks(&["to look up"]);
            seen.press(KeyCode::Enter);
            seen.assert_has(&["told.vcf, row 1"]);
        };
        let calls = with(|_, call| reply(call, made), look);
        assert!(sent(&calls) < 200, "{} sent", sent(&calls));
    }
}

/// An opened row covers the chart. Back at the chart, the yes from before still counts.
#[test]
fn a_covered_chart_sends_nothing() {
    let new = [HAS, LACKS, LACKS].join("\t");
    let rows: String = (1..=3_000).map(|at| row(at, &new)).collect();
    let count = AtomicUsize::new(0);
    let answer = |_, call: &Call| {
        count.fetch_add(1, Ordering::SeqCst);
        match reply(call, made) {
            Action::Reply { status, body } if call.path == "/annotate" => Action::Delayed {
                delay: Duration::from_millis(40),
                status,
                body,
            },
            other => other,
        }
    };
    let look = |url: &str| {
        let desk = Desk::new();
        let path = told(&desk, TRIO, &["KID", "DAD", "MUM"], &rows);
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.yes().keys(&[TAB, TAB, TAB]);
        seen.assert_has(&["to look up"]);
        for key in [KeyCode::Char('l'), KeyCode::Esc, KeyCode::Enter] {
            seen.touch(key);
        }
        // Those on their way come in, and no other goes out.
        seen.rest();
        let sent = count.load(Ordering::SeqCst);
        assert!(sent < 25, "{sent}");
        seen.press(KeyCode::Esc);
        seen.assert_lacks(&["to look up"]);
        assert!(count.load(Ordering::SeqCst) >= 30);
    };
    with(answer, look);
}

/// A yes to the look-ups of one table is no yes to those that the circles over it would need.
#[test]
fn a_yes_is_for_what_was_asked() {
    let new = [HAS, LACKS, LACKS].join("\t");
    let none = [LACKS, LACKS, HAS].join("\t");
    let cells = |at: usize| if at.is_multiple_of(2) { &new } else { &none };
    let rows: String = (1..=1_200).map(|at| row(at, cells(at))).collect();
    let look = |url: &str| {
        let desk = Desk::new();
        let path = told(&desk, TRIO, &["KID", "DAD", "MUM"], &rows);
        let mut seen = desk.beside(url, &path, 80, 24);
        seen.yes().key("1").key("v");
        seen.filter("rare").press(KeyCode::Enter);
        seen.assert_has(&["Enter starts"]);
        seen.press(KeyCode::Enter);
        seen.assert_lacks(&["to look up"]);
        // The circles count the other half too.
        seen.key("v");
        seen.assert_has(&["to look up", "Enter starts"]);
    };
    let calls = with(|_, call| reply(call, made), look);
    assert!(
        (500..1_000).contains(&sent(&calls)),
        "{} sent",
        sent(&calls)
    );
}

/// A child and a tumor can both be there though a parent or the normal sample isn't.
#[test]
fn a_chart_knows_whose_it_is() {
    let desk = Desk::new();
    let cells = "0/1:40:99:30,10";
    for (head, people, cells, bar) in [
        (
            format!("{TRIO}##tumor_sample=T1\n"),
            vec!["KID", "DAD", "MUM", "T1"],
            [HAS, LACKS, LACKS, cells].join("\t"),
            "45–64",
        ),
        (
            format!("##PEDIGREE=<ID=KID,Mother=MUM>\n{PAIR}"),
            vec!["KID", "MUM", "T1", "N1"],
            [HAS, LACKS, cells, LACKS].join("\t"),
            "25–44",
        ),
    ] {
        let path = told(&desk, &head, &people, &row(5, &cells));
        let mut seen = desk.open_file(&path, 80, 24);
        seen.keys(&[KeyCode::Tab, KeyCode::Left]);
        seen.assert_has(&["Share of reads, %"]);
        seen.assert_lacks(&["so far", "…"]);
        seen.assert_counts(&[(bar, "BAR"), ("1–24", "0")]);
        while !seen.marked_pick().starts_with(bar) {
            seen.press(KeyCode::Down);
        }
        seen.press(KeyCode::Enter);
        assert_eq!(seen.places(), ["chr1:5"]);
    }
}

/// The list and the table are about the same people, also after a look into the folder.
#[test]
fn the_list_is_about_the_people_in_the_table() {
    let desk = Desk::new();
    let path = super::families::shared(&desk, "family-and-tumor");
    let mut seen = desk.open_file(&path, 80, 24);
    seen.keys(&[TAB, TAB, TAB]).press(KeyCode::Esc);
    seen.assert_counts(&[("Only in the tumor", "2"), ("Only in the normal", "1")]);
    seen.press(KeyCode::Esc).press(KeyCode::Enter);
    seen.assert_counts(&[("Only in the tumor", "2"), ("Only in the normal", "1")]);
    seen.assert_lacks(&["Child only"]);

    // Who the child is changes under the list of the tumor, and the family stands there again.
    let mut seen = desk.open_file(&path, 80, 24);
    seen.keys(&[TAB, TAB, TAB]).press(KeyCode::Esc).key("w");
    while !seen.marked().contains("The child is") {
        seen.press(KeyCode::Down);
    }
    seen.keys(&[KeyCode::Right, KeyCode::Enter]);
    seen.assert_has(&["Child only"]);
    seen.keys(&[TAB, TAB]);
    seen.assert_has(&["New in the child"]);
}

/// The values of a filter change places once the whole file is counted. The marked one stays marked.
#[test]
fn a_marked_value_stays_marked() {
    let desk = Desk::new();
    let line = |at: usize, name: &str| format!("chr1\t{at}\t.\tG\tA\t.\t{name}\t.\n");
    let rows: String = (1..=80_000)
        .map(|at| line(at, if at <= 20_000 { "First" } else { "Last" }))
        .collect();
    let path = desk.put("values.vcf", vcf(&[], &rows));
    let mut seen = Seen::early(open(&desk, &path), (80, 24), "% read");
    seen.touch(KeyCode::Char('f'));
    for letter in "filter = ".chars() {
        seen.touch(KeyCode::Char(letter));
    }
    // The values of the first rows.
    while !seen.app.work() {}
    seen.touch(KeyCode::Down);
    while !seen.marked().contains("First") {
        seen.touch(KeyCode::Down);
    }
    seen.assert_has(&["% read"]);
    let before = seen
        .lines()
        .iter()
        .position(|one| one.trim().starts_with("First"));
    seen.rest();
    let after = seen
        .lines()
        .iter()
        .position(|one| one.trim().starts_with("First"));
    assert!(before.is_some());
    assert_ne!(before, after, "{}", seen.text());
    assert!(seen.marked().contains("First"), "{}", seen.text());
    seen.press(KeyCode::Enter).press(KeyCode::Enter);
    seen.assert_has(&["Filter  filter = First", "20,000 of 80,000 variants"]);
}

/// The service brings columns while somebody chooses among those of the file.
#[test]
fn a_marked_column_stays_marked() {
    let answer = |_, call: &Call| match reply(call, made) {
        Action::Reply { status, body } => Action::Delayed {
            delay: Duration::from_millis(400),
            status,
            body,
        },
        other => other,
    };
    let look = |url: &str| {
        let desk = Desk::new();
        let path = told(&desk, TRIO, &["KID", "DAD", "MUM"], &row(5, HAS));
        let mut seen = desk.beside(url, &path, 80, 40);
        for key in [KeyCode::Char('l'), KeyCode::Char('y'), KeyCode::Char('c')] {
            seen.touch(key);
        }
        while !seen.marked().contains("Quality") {
            seen.touch(KeyCode::Down);
        }
        seen.assert_lacks(&["ClinVar stars"]);
        seen.rest();
        seen.assert_has(&["Gene"]);
        assert!(seen.marked().contains("Quality"), "{}", seen.text());
    };
    with(answer, look);
}
