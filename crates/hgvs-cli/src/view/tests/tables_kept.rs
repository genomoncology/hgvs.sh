//! What may go out about a table, and what of a person's own work is kept.

use super::stand_in::with;
use super::tables::{BOOK, OLD_NAME, PEOPLE, SIZES, answer, both, said, searched};
use super::{Desk, KeyCode, Seen};
use hgvs_loopback::{Action, Call};
use serde_json::{Value, json};
use std::{
    fs,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

#[path = "../../../tests/check_table/book.rs"]
#[expect(dead_code, reason = "The tests of the command use the rest of it.")]
pub(super) mod book;

const ENTER: KeyCode = KeyCode::Enter;
const ESC: KeyCode = KeyCode::Esc;
const ASKS: &str = "Look variants up?";

impl Seen {
    /// From the result to a row, by its place among all of them.
    fn open_row(&mut self, at: usize) -> &mut Self {
        self.keys(&[KeyCode::End, ENTER, KeyCode::Home]);
        self.keys(&vec![KeyCode::Down; at]).press(ENTER)
    }

    fn write_over(&mut self, text: &str) -> &mut Self {
        self.press(KeyCode::Char('n'));
        self.keys(&[KeyCode::Backspace; 40]).write(text)
    }

    /// From a row back to the choices, at the line for the changes.
    fn choose_change(&mut self) -> &mut Self {
        self.keys(&[ESC, ESC, KeyCode::Char('c')]);
        self.keys(&[KeyCode::Up; 9]).keys(&[KeyCode::Down; 3])
    }

    fn save(&mut self) -> &mut Self {
        self.keys(&[KeyCode::Char('s'), ENTER])
    }
}

fn refuses() -> Action {
    Action::Reply {
        status: 503,
        body: "no".to_owned(),
    }
}

/// Two sheets with their variants in the same rows.
fn two_sheets() -> Vec<u8> {
    let sheet = |change: &str| {
        book::rows(&[
            &["Gene", "cDNA"],
            &["KRAS", "c.34G>A"],
            &["KRAS", "c.35G>A"],
            &["KRAS", change],
        ])
    };
    let (first, second) = (sheet("c.34G>A"), sheet("c.35G>A"));
    book::zipped(&book::parts(
        &[("Lab one", &first), ("Lab two", &second)],
        "",
        "",
    ))
}

/* ---------- What goes out ---------- */

/// With another genome build another column can be read. That one isn't sent without a new yes.
#[test]
fn another_build_with_another_column_asks_again() {
    let table = "Variant GRCh38\tVariant GRCh37\nchr7:g.140453136A>T\tchr1:g.123456A>T\nchr9:g.5073770G>T\tchr1:g.765432G>C\n";
    let agrees = AtomicBool::new(false);
    let look = |seen: &mut Seen, _: &Desk| {
        seen.assert_has(&["Variant GRCh37 isn’t sent"]);
        seen.look()
            .press(KeyCode::Down)
            .assert_has(&["Enter choose GRCh37"]);
        seen.press(ENTER)
            .assert_has(&[ASKS, "chr1:g.123456A>T", "Variant GRCh38 isn’t sent"]);
        let answer = if agrees.load(Ordering::Relaxed) {
            'y'
        } else {
            'n'
        };
        seen.press(KeyCode::Char(answer));
    };
    for calls in both("builds.tsv", table, look) {
        assert!(calls.iter().all(|call| !call.body.contains("123456")));
    }
    agrees.store(true, Ordering::Relaxed);
    for calls in both("builds.tsv", table, look) {
        assert!(searched(&calls).contains(&"chr1:g.123456A>T".to_owned()));
    }
}

/// To save what somebody writes is no yes to look it up. A table without anything to ask for doesn't
/// even ask the service what it has.
#[test]
fn a_saved_draft_goes_nowhere() {
    let calls = both(
        "other.csv",
        "Gene,cDNA,Other\nKRAS,c.34G>A,foo\n",
        |seen, desk| {
            seen.keys(&[KeyCode::Down; 3]).press(KeyCode::Right);
            assert!(seen.marked().contains("Other"), "{}", seen.text());
            seen.press(ENTER).open_row(0);
            seen.write_over("c.35G>A");
            seen.control_c().assert_has(&["1 correction isn’t saved"]);
            seen.press(KeyCode::Char('s')).press(ENTER);
            seen.assert_has(&["Saved other-checked.csv"]);
            let saved = fs::read_to_string(desk.folder.join("other-checked.csv")).unwrap();
            assert!(
                saved.contains("Corrected by a person to 'c.35G>A'."),
                "{saved}"
            );
            assert!(saved.contains("wasn't asked yet"), "{saved}");
        },
    );
    assert!(calls.iter().all(Vec::is_empty), "{calls:?}");
}

/// Enter in the line for a correction is a yes to that text, but only for a service that somebody
/// said yes to.
#[test]
fn a_correction_asks_if_nobody_said_yes_before() {
    let calls = both(
        "other.csv",
        "Gene,cDNA,Other\nKRAS,c.34G>A,foo\n",
        |seen, _| {
            seen.keys(&[KeyCode::Down; 3]).press(KeyCode::Right);
            seen.press(ENTER).open_row(0);
            seen.write_over("c.35G>A").press(ENTER);
            seen.assert_has(&[ASKS, "KRAS c.35G>A"]);
            seen.press(ESC);
            seen.assert_has(&["Corrected to       c.35G>A", "Not looked up"]);
        },
    );
    assert!(calls.iter().all(Vec::is_empty), "{calls:?}");
}

/// Taken back, a row says again what the file says, which can be something that nobody agreed to.
#[test]
fn what_comes_back_with_a_row_asks_too() {
    let calls = both(
        "old.csv",
        "Gene,cDNA,Old\nKRAS,c.34G>A,c.34T>A\n",
        |seen, _| {
            seen.look().open_row(0);
            seen.write_over("c.35G>A").press(ENTER);
            seen.assert_lacks(&[ASKS]);
            seen.choose_change().press(KeyCode::Right);
            assert!(seen.marked().contains("Old"), "{}", seen.text());
            seen.press(ENTER).open_row(0);
            seen.press(KeyCode::Char('x'))
                .assert_has(&[ASKS, "c.34T>A"]);
            seen.press(ESC).assert_has(&["Not looked up"]);
        },
    );
    for calls in calls {
        assert!(!searched(&calls).contains(&"KRAS c.34T>A".to_owned()));
    }
}

/// A gene that comes from the row above isn't in the row that somebody corrects.
#[test]
fn a_gene_from_another_row_asks_first() {
    let table = "Gene,cDNA\nKRAS,c.34G>A\n,c.34G>A\n,c.34G>A\nBRAF,typo\n,typo\n";
    let calls = both("above.csv", table, |seen, _| {
        seen.look().open_row(4);
        seen.write_over("c.35G>A").press(ENTER);
        seen.assert_has(&[ASKS, "BRAF c.35G>A"]);
        seen.press(ESC);
    });
    for calls in calls {
        assert!(!searched(&calls).contains(&"BRAF c.35G>A".to_owned()));
    }
}

/// The first yes was for GRCh38. The same names on GRCh37 are something else.
#[test]
fn the_same_names_on_another_build_ask_again() {
    let calls = both("one.tsv", "Variant\nchr9:g.5073770G>T\n", |seen, _| {
        seen.keys(&[KeyCode::Right]);
        assert!(seen.marked().contains("GRCh38"));
        seen.look();
        // The table itself counts again, and it can be on the other build.
        seen.keys(&[ESC, KeyCode::Char('x')]);
        assert!(seen.marked().contains("guessed"));
        seen.press(ENTER);
        let asks = said(seen);
        let asked = "such as chr9:g.5073770G>T on GRCh37. Nothing else";
        assert!(asks.contains(ASKS) && asks.contains(asked), "{asks}");
        seen.press(ESC);
    });
    for calls in calls {
        let searches = calls.iter().filter(|call| call.path.ends_with("/search"));
        assert!(
            searches.clone().count() > 0
                && searches
                    .into_iter()
                    .all(|call| !call.body.contains("GRCh37"))
        );
    }
}

/// A column is the one at its place, whatever the headings say.
#[test]
fn a_heading_that_is_a_number_takes_no_other_columns_place() {
    let table = "Gene,cDNA,2\nKRAS,c.34G>A,c.34G>A\nKRAS,c.35G>A,c.35G>A\nKRAS,c.68-7T>A,c.34T>A\n";
    let calls = both("numbers.csv", table, |seen, _| {
        seen.keys(&[KeyCode::Down; 3]);
        seen.keys(&[KeyCode::Right, KeyCode::Left]);
        assert!(seen.marked().contains("‹ cDNA") && seen.marked().contains("yours"));
        seen.assert_has(&["2 holds DNA changes too"]);
        seen.look();
    });
    for calls in calls {
        let names = searched(&calls);
        assert!(names.contains(&"KRAS c.68-7T>A".to_owned()), "{names:?}");
        assert!(!names.contains(&"KRAS c.34T>A".to_owned()), "{names:?}");
    }
}

/// Of two columns with one heading, it says which one is sent and which one isn't.
#[test]
fn two_columns_with_one_heading_say_which_is_which() {
    both(
        "twice.csv",
        "Gene,cDNA,cDNA\nKRAS,c.34G>A,c.35G>A\n",
        |seen, _| {
            seen.keys(&[KeyCode::Down; 3]).press(KeyCode::Right);
            assert!(seen.marked().contains("cDNA (column 3)"), "{}", seen.text());
            seen.assert_has(&["cDNA (column 2) holds"]);
            seen.press(KeyCode::Left);
            assert!(seen.marked().contains("cDNA (column 2)"));
            seen.assert_has(&["cDNA (column 3) holds"]);
        },
    );
}

/* ---------- What is saved ---------- */

/// One file holds the corrections of one sheet. Another one in its place says what goes with the
/// first, and that stays unsaved.
#[test]
fn a_file_that_replaces_another_sheet_says_what_goes() {
    let bytes = two_sheets();
    both("labs.xlsx", &*bytes.leak(), |seen, _| {
        seen.press(ENTER).look().open_row(2);
        seen.write_over("c.35G>A").press(ENTER);
        seen.save().assert_has(&["Saved labs-checked.xlsx"]);
        assert_eq!(seen.app.unsaved_notes(), [""; 0]);
        seen.keys(&[ESC; 4]);
        assert!(seen.marked().starts_with("Lab one"), "{}", seen.text());
        seen.keys(&[KeyCode::Down, ENTER]).look().open_row(2);
        seen.write_over("c.34G>A").press(ENTER);
        seen.save();
        let asks = said(seen);
        assert!(asks.contains("y replaces it."), "{asks}");
        assert!(asks.contains("no file has then: Lab one, row 4."), "{asks}");
        seen.press(KeyCode::Char('y'))
            .assert_has(&["Saved labs-checked.xlsx"]);
        assert_eq!(seen.app.unsaved_notes(), ["Lab one, row 4: c.35G>A"]);
        seen.control_c()
            .assert_has(&["1 correction isn’t saved", "Lab one, row 4: c.35G>A"]);
    });
}

/// Another file for the second sheet leaves the first one where it is.
#[test]
fn each_sheet_can_have_its_own_file() {
    let bytes = two_sheets();
    both("labs.xlsx", &*bytes.leak(), |seen, _| {
        seen.press(ENTER).look().open_row(2);
        seen.write_over("c.35G>A").press(ENTER);
        seen.save().keys(&[ESC; 4]);
        seen.keys(&[KeyCode::Down, ENTER]).look().open_row(2);
        seen.write_over("c.34G>A").press(ENTER);
        seen.press(KeyCode::Char('s')).press(KeyCode::Home);
        seen.write("two-").press(ENTER);
        seen.assert_has(&["Saved two-labs-checked.xlsx"]);
        assert_eq!(seen.app.unsaved_notes(), [""; 0]);
        // Taken back, it is still in the file.
        seen.press(KeyCode::Char('x'));
        assert_eq!(seen.app.unsaved_notes(), ["Lab two, row 4: (taken back)"]);
    });
}

/// What is being written takes the place of its own row, and not of the same one on another sheet.
#[test]
fn a_draft_hides_no_correction_of_another_sheet() {
    let bytes = two_sheets();
    both("labs.xlsx", &*bytes.leak(), |seen, _| {
        seen.press(ENTER).look().open_row(2);
        seen.write_over("c.35G>A").press(ENTER);
        seen.keys(&[ESC; 4]);
        seen.keys(&[KeyCode::Down, ENTER]).look().open_row(2);
        seen.write_over("c.34G>A").press(ENTER);
        assert_eq!(
            seen.app.unsaved_notes(),
            ["Lab one, row 4: c.35G>A", "Lab two, row 4: c.34G>A"]
        );
        seen.press(KeyCode::Char('n')).press(KeyCode::Backspace);
        assert_eq!(
            seen.app.unsaved_notes(),
            [
                "Lab one, row 4: c.35G>A",
                "Lab two, row 4: c.34G> (was still being written)"
            ]
        );
    });
}

/// A row that is a heading now has no place for its correction. The correction stays unsaved.
#[test]
fn a_correction_that_the_choices_leave_out_stays_unsaved() {
    let table = "Gene,cDNA\nKRAS,c.34G>A\nKRAS,c.35G>A\nKRAS,c.34G>A\n";
    both("rows.csv", table, |seen, desk| {
        seen.look().open_row(0);
        seen.write_over("c.35G>A").press(ENTER);
        seen.choose_change().keys(&[KeyCode::Up, KeyCode::Up]);
        // The gene is the first column, and the headings stand in the second row.
        seen.keys(&[KeyCode::Right, KeyCode::Left]);
        seen.keys(&[KeyCode::Down; 9]).press(KeyCode::Right);
        assert!(seen.marked().contains("Headings in row") && seen.marked().contains('2'));
        seen.press(ENTER);
        if seen.text().contains(ASKS) {
            seen.press(KeyCode::Char('y'));
        }
        seen.assert_has(&["2  All rows"]);
        seen.assert_lacks(&["Corrected by you"]);
        seen.press(KeyCode::Char('s'));
        assert!(
            said(seen).contains("no file has then: row 2."),
            "{}",
            seen.text()
        );
        seen.press(ENTER);
        let saved = fs::read_to_string(desk.folder.join("rows-checked.csv")).unwrap();
        assert!(!saved.contains("Corrected"));
        seen.press(KeyCode::Char('q'))
            .assert_has(&["1 correction isn’t saved", "Row 2: c.35G>A"]);
        assert!(seen.app.quits.is_none());
    });
}

/// The file is the only place for a person's own text, so all of it stands there, and once.
#[test]
fn a_long_correction_is_saved_whole() {
    let long = "NM_004985.5:c.34_35delinsCAGAGGTCCAGTCAACGACCAAGCTT; so said the lab";
    both("people.tsv", PEOPLE, |seen, desk| {
        seen.look().open_row(0);
        seen.write_over(long).press(ENTER);
        seen.save().assert_has(&["Saved people-checked.tsv"]);
        let saved = fs::read_to_string(desk.folder.join("people-checked.tsv")).unwrap();
        let note = format!("Corrected by a person to '{long}'.");
        assert_eq!(saved.matches(&note).count(), 1, "{saved}");
        assert_eq!(saved.matches("Corrected by a person").count(), 1, "{saved}");
    });
}

/// A cell in Excel has an end. A correction that doesn't fit isn't shortened there.
#[test]
fn a_correction_that_no_cell_can_hold_is_refused() {
    let desk = Desk::new();
    let path = desk.put("everything.xlsx", BOOK);
    with(
        |_, call| answer(call),
        |url| {
            let mut seen = desk.table(url, &path, 80, 24);
            seen.press(ENTER).look().open_row(0);
            seen.press(KeyCode::Char('n'));
            seen.app.paste(&"c.35G>A ".repeat(4_200));
            seen.press(ENTER).save();
            let says = said(&seen);
            assert!(
                says.contains("is longer than a cell in Excel can be."),
                "{says}"
            );
            assert!(!desk.folder.join("everything-checked.xlsx").exists());
            assert_eq!(seen.app.unsaved_notes().len(), 1);
        },
    );
}

/// The open file stays, whatever other name it has.
#[test]
fn another_name_of_the_open_file_is_refused() {
    both("people.tsv", PEOPLE, |seen, desk| {
        let open = desk.folder.join("people.tsv");
        fs::hard_link(&open, desk.folder.join("people-checked.tsv")).unwrap();
        seen.look().save();
        assert!(said(seen).contains("it stays as it is."), "{}", seen.text());
        seen.press(KeyCode::Char('y'));
        fs::write(&open, "both").unwrap();
        let other = fs::read(desk.folder.join("people-checked.tsv")).unwrap();
        assert_eq!(other, b"both");
    });
}

/* ---------- What is finished, and which rows there are ---------- */

/// The names were found, but not what else belongs to them. That isn't finished, and l asks again.
#[test]
fn what_failed_after_the_names_is_asked_again() {
    for (width, height) in SIZES {
        let desk = Desk::new();
        let path = desk.put("one.csv", "Transcript,cDNA\nNM_004985.5,c.34G>A\n");
        let is_away = AtomicBool::new(true);
        with(
            |_, call| {
                if is_away.load(Ordering::Relaxed) && call.path.ends_with("/annotate") {
                    return refuses();
                }
                answer(call)
            },
            |url| {
                let mut seen = desk.table(url, &path, width, height);
                seen.look().press(KeyCode::Down);
                seen.assert_has(&["1 Not finished", "l go on"]);
                seen.press(KeyCode::Char('l'));
                seen.assert_lacks(&["Everything was looked up.", ASKS]);
                is_away.store(false, Ordering::Relaxed);
                seen.press(KeyCode::Char('l'))
                    .assert_lacks(&["Not finished", ASKS]);
                seen.press(KeyCode::Char('l'))
                    .assert_has(&["Everything was looked up."]);
            },
        );
    }
}

/// The service gave no answer about one variant of several. That is said, and l asks for it again.
#[test]
fn a_variant_that_the_service_failed_on_is_asked_again() {
    let desk = Desk::new();
    let path = desk.put("two.csv", "Gene,cDNA\nKRAS,c.34G>A\nKRAS,c.35G>A\n");
    let is_away = AtomicBool::new(true);
    let calls = with(
        |_, call| match answer(call) {
            Action::Reply { status, body }
                if is_away.load(Ordering::Relaxed) && call.path.ends_with("/search") =>
            {
                let mut body: Value = serde_json::from_str(&body).unwrap();
                body["results"][1] = json!({"input": "KRAS c.35G>A", "status": "error", "error": {"code": "service_unavailable", "message": "No answer."}});
                Action::Reply {
                    status,
                    body: body.to_string(),
                }
            }
            other => other,
        },
        |url| {
            let mut seen = desk.table(url, &path, 80, 24);
            seen.look().press(KeyCode::Down);
            seen.assert_has(&[
                "0 OK   1 To check   1 Not read",
                "1 lookup failed",
                "l go on",
            ]);
            is_away.store(false, Ordering::Relaxed);
            seen.press(KeyCode::Char('l'));
            seen.assert_lacks(&[ASKS, "Everything was looked up."]);
            seen.assert_has(&["0 OK   2 To check   0 Not read"]);
        },
    );
    assert_eq!(
        searched(&calls),
        ["KRAS c.34G>A", "KRAS c.35G>A", "KRAS c.35G>A"]
    );
}

/// Of a cell with two changes one has its answer, and the row and the counts say so alike.
#[test]
fn a_row_with_a_part_of_its_answers_isnt_finished() {
    for (width, height) in SIZES {
        let desk = Desk::new();
        let path = desk.put("two.csv", "Gene,cDNA\nKRAS,c.34G>A; c.35G>A\n");
        let searches = AtomicUsize::new(0);
        let is_one = |call: &Call| call.body.matches("KRAS").count() == 1;
        with(
            |_, call| {
                if !call.path.ends_with("/search") {
                    return answer(call);
                }
                // Too many at once first, and then one of them fails.
                match (is_one(call), searches.fetch_add(1, Ordering::Relaxed)) {
                    (false, _) => Action::Reply {
                        status: 413,
                        body: "no".to_owned(),
                    },
                    (true, _) if call.body.contains("c.35G>A") => refuses(),
                    _ => answer(call),
                }
            },
            |url| {
                let mut seen = desk.table(url, &path, width, height);
                seen.look();
                seen.assert_has(&["1 Not finished"]);
                seen.assert_lacks(&["Not looked up"]);
                seen.open_row(0)
                    .assert_has(&["Status             Not finished", "12584"]);
            },
        );
    }
}

/// An empty row between others is in the file but not in the list, and no number counts it.
#[test]
fn an_empty_row_is_in_no_number() {
    both(
        "empty.csv",
        "Gene,cDNA\nKRAS,c.34G>A\n,\nKRAS,c.35G>A\n",
        |seen, desk| {
            seen.assert_has(&["2 rows"]);
            seen.look().assert_has(&["2 rows", "2  All rows"]);
            seen.keys(&[KeyCode::End, ENTER, KeyCode::End]);
            assert!(seen.marked().starts_with('4'), "{}", seen.text());
            seen.assert_has(&["2 of 2"]);
            seen.press(ENTER).assert_has(&["Row 4"]);
            seen.save().assert_has(&["with 2 rows."]);
            let saved = fs::read_to_string(desk.folder.join("empty-checked.csv")).unwrap();
            assert_eq!(saved.lines().count(), 4, "the file has every row");
        },
    );
}

/// When reasons go, the mark is on a line that is there, for Enter as for the eye.
#[test]
fn enter_opens_the_line_that_is_marked() {
    let table = "Gene,cDNA\nKRAS,c.34T>A\nKRAS,c.35G>A\nKRAS,typo\n";
    both("typos.csv", table, |seen, _| {
        seen.look().open_row(0);
        seen.write_over("c.35G>A").press(ENTER);
        seen.press(ESC).keys(&[KeyCode::End, ENTER]);
        seen.write_over("c.35G>A").press(ENTER);
        seen.keys(&[ESC, ESC]);
        assert!(seen.marked().ends_with("All rows"), "{}", seen.text());
        seen.press(ENTER).assert_has(&["1 of 3"]);
    });
}

/* ---------- Its size and its pace ---------- */

/// A window can be as small as it likes on every screen, and what was open is there again after it.
#[test]
fn no_window_is_too_small_to_stay_open() {
    let desk = Desk::new();
    let bytes = two_sheets();
    let path = desk.put("labs.xlsx", bytes);
    with(
        |_, call| answer(call),
        |url| {
            let mut seen = desk.table(url, &path, 80, 24);
            let steps: [&[KeyCode]; 8] = [
                &[],
                &[ENTER],
                &[ENTER],
                &[KeyCode::Char('y')],
                &[KeyCode::End, ENTER],
                &[ENTER],
                &[KeyCode::Char('n')],
                &[ESC, KeyCode::Char('s')],
            ];
            for keys in steps {
                seen.keys(keys);
                let before = seen.text();
                let sizes = (1..=20).flat_map(|width| (1..=6).map(move |height| (width, height)));
                for (width, height) in sizes.chain([(1, 24), (39, 24), (80, 9)]) {
                    seen.resize(width, height);
                    let lines = seen.lines();
                    assert!(
                        lines[0].starts_with(&"Make"[..usize::from(width).min(4)]),
                        "{lines:?}"
                    );
                }
                seen.resize(80, 24);
                assert_eq!(seen.text(), before);
            }
        },
    );
}

/// A cell can hold a page of text. A letter in it still comes at once.
#[test]
fn a_letter_in_a_long_cell_comes_at_once() {
    let desk = Desk::new();
    let table = format!("Gene,cDNA\nKRAS,c.34G>A\nKRAS,{}\n", "c".repeat(20_000));
    let path = desk.put("long cell.csv", table);
    with(
        |_, call| answer(call),
        |url| {
            let mut seen = desk.table(url, &path, 80, 24);
            seen.look().open_row(1).press(KeyCode::Char('n'));
            seen.assert_has(&["Row 3 should say: "]);
            let since = Instant::now();
            seen.press(KeyCode::Char('x'));
            assert!(
                since.elapsed() < Duration::from_millis(400),
                "{:?}",
                since.elapsed()
            );
        },
    );
}

/// Whoever goes back to what they looked up isn't asked again.
#[test]
fn what_was_agreed_to_stays_agreed_to() {
    both("two.tsv", OLD_NAME, |seen, _| {
        seen.look();
        seen.press(ESC).keys(&[KeyCode::Down; 3]);
        seen.keys(&[KeyCode::Right, KeyCode::Left]);
        seen.press(ENTER).assert_lacks(&[ASKS]);
        seen.assert_has(&["2  All rows"]);
    });
}
