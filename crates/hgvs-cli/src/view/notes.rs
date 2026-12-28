//! Notes on variants, and the question before unsaved ones are lost. Until they are saved they are
//! only in this window.

use super::app::File;
use super::draw::{BOLD, PLAIN, Page, QUIET, count, cut, width, wrap};
use super::line::Line;
use hgvs_sh::vcf::Note;
use ratatui::crossterm::event::KeyCode;

/// A note while somebody writes it.
#[derive(Debug)]
pub(super) struct Noting {
    row: usize,
    alt: String,
    /// The variant in a few signs.
    name: String,
    was: String,
    pub(super) line: Line,
}

impl Noting {
    /// The change so far, if there is one: the variant and what is written.
    pub(super) fn draft(&self) -> Option<(&str, &str)> {
        (self.line.text != self.was).then_some((&self.name, &self.line.text))
    }

    /// Whether this is about the same variant.
    pub(super) fn is_on(&self, note: &Note) -> bool {
        (self.row, &self.alt) == (note.row, &note.alt)
    }
}

/// Write on the marked row, or on the one that is open.
pub(super) fn begin(file: &mut File, notice: &mut Option<String>) {
    let Some(row) = file.marked_row() else {
        return *notice = Some("The row is still being read.".to_owned());
    };
    let cell = |name: &str| {
        let mut columns = file.view.columns().iter();
        let at = columns.position(|column| column.name == name);
        let cell = at.and_then(|at| row.cells.get(at));
        cell.map_or_else(String::new, |cell| cut(cell, 12))
    };
    let name = format!("{} {}>{}", cell("position"), cell("ref"), cell("alt"));
    file.noting = Some(Noting {
        row: row.row,
        alt: row.alt.clone(),
        name,
        was: row.note.clone(),
        line: Line::new(row.note.clone()),
    });
}

pub(super) fn press(file: &mut File, code: KeyCode, notice: &mut Option<String>) {
    match code {
        KeyCode::Enter => keep(file, notice),
        KeyCode::Esc => file.noting = None,
        _ => {
            if let Some(noting) = &mut file.noting {
                noting.line.press(code);
            }
        }
    }
}

/// Keep what is written. If that can't be, it stays in its line.
pub(super) fn keep(file: &mut File, notice: &mut Option<String>) {
    let Some(noting) = &file.noting else { return };
    if noting.draft().is_some() {
        let text = &noting.line.text;
        if let Err(error) = file.view.set_note(noting.row, &noting.alt, text) {
            return *notice = Some(error.to_string());
        }
        let counts = file.view.note_counts();
        if counts.unsaved == 1 {
            *notice = Some("It’s only in this window until you save. s does that.".to_owned());
        }
        if counts.variants == 0 && file.view.only_notes() {
            show_only(file, notice);
        }
    }
    file.noting = None;
}

/// List only the rows with a note, or all again. The marked row stays marked if it is still there.
pub(super) fn show_only(file: &mut File, notice: &mut Option<String>) {
    let is_on = !file.view.only_notes();
    if is_on && file.view.note_counts().variants == 0 {
        return *notice = Some("There is no note yet. n writes one.".to_owned());
    }
    let row = file
        .marked_row()
        .filter(|row| !is_on || !row.note.is_empty());
    let marked = row.map(|row| (row.row, row.alt.clone()));
    file.view.show_only_notes(is_on);
    file.restart();
    let line = marked.and_then(|(row, alt)| file.view.line_of(row, &alt));
    file.cursor.mark = line.unwrap_or(0);
}

/// How many there are, and how many of them would be lost now.
pub(super) fn counts(file: &File) -> Option<String> {
    let counts = file.view.note_counts();
    let ends = |number: usize| if number == 1 { "note" } else { "notes" };
    Some(match (counts.variants, counts.unsaved) {
        (0, 0) => return None,
        (_, unsaved) if unsaved > 0 => format!("{} unsaved {}", count(unsaved), ends(unsaved)),
        (all, _) => format!("{} {}", count(all), ends(all)),
    })
}

/// The line that somebody writes in, and its keys.
pub(super) fn draw(noting: &Noting, y: usize, page: &mut Page<'_>) {
    let name = format!("Note on {}:", noting.name);
    let name = cut(&name, page.width() / 2);
    page.put(1, y, &name, BOLD);
    let x = width(&name) + 2;
    let wide = page.width().saturating_sub(x + 1);
    noting.line.draw((x, y), wide, |_| false, page);
    let esc = if noting.was.is_empty() {
        "write none"
    } else {
        "leave the old one"
    };
    let keys = [("Enter", "keep it"), ("Esc", esc)];
    page.keys(&keys, "Only here until you save");
}

/// Somebody is about to leave, and so many notes or corrections are in no file.
pub(super) fn draw_leaving(
    unsaved: usize,
    one: &str,
    named: &[String],
    quits: bool,
    page: &mut Page<'_>,
) {
    let (title, what, it) = match unsaved {
        1 => (format!("1 {one} isn’t saved"), format!("{one} is"), "it"),
        _ => {
            let title = format!("{} {one}s aren’t saved", count(unsaved));
            (title, format!("{one}s are"), "them")
        }
    };
    page.title(&title, "");
    let does = if quits {
        "Quitting"
    } else {
        "Closing the file"
    };
    let text = format!("Your {what} only in this window. {does} loses {it}.");
    let mut y = 2;
    for line in wrap(&text, page.width() - 2) {
        page.put(1, y, &line, PLAIN);
        y += 1;
    }
    let does = if quits { "Quit" } else { "Close it" };
    let (save, leave) = (format!("Save {it}"), format!("{does} without {it}"));
    let keys = [("s", save.as_str()), ("x", &leave), ("Esc", "Stay here")];
    for (at, (key, does)) in keys.iter().enumerate() {
        page.put(3, y + 1 + at, key, BOLD);
        page.put(8, y + 1 + at, does, PLAIN);
    }
    let y = y + keys.len() + 2;
    let room = page.room().height.saturating_sub(y + 2);
    let shown = if named.len() > room {
        room.saturating_sub(1)
    } else {
        room
    };
    for (at, line) in named.iter().take(shown).enumerate() {
        page.put(1, y + at, &cut(line, page.width() - 2), PLAIN);
    }
    if named.len() > shown && room > 0 {
        let more = format!("and {} more", count(named.len() - shown));
        page.put(1, y + shown, &more, PLAIN);
    }
    page.put(
        1,
        page.room().height.saturating_sub(1),
        "s, x or Esc",
        QUIET,
    );
}
