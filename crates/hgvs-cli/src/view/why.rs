//! The go-to line, a search in short steps and the way back.
use super::app::{File, Panel};
use super::draw::{self, BOLD, PLAIN, Page, Room};
use super::line::Line;
use hgvs_sh::vcf::session::{Explanation, Search, Verdict};
use ratatui::crossterm::event::KeyCode;

#[derive(Debug)]
pub(super) enum Why {
    Finding(Search),
    Showing {
        answer: Explanation,
        selected: usize,
        scroll: usize,
    },
    Going(usize, String),
}

pub(super) fn type_in(file: &mut File, code: KeyCode, notice: &mut Option<String>) {
    let Some(typed) = &mut file.asks else { return };
    match code {
        KeyCode::Esc => file.asks = None,
        KeyCode::Enter => {
            if !typed.text.trim().is_empty() {
                match Search::new(&typed.text) {
                    Ok(search) => {
                        file.goal = None;
                        file.panel = Some(Panel::Why(Box::new(Why::Finding(search))));
                    }
                    Err(fault) => *notice = Some(fault.message),
                }
            }
            file.asks = None;
        }
        _ => {
            typed.press(code);
        }
    }
}

pub(super) fn draw_asking(typed: &Line, y: usize, page: &mut Page<'_>) {
    page.put(1, y, "Go to", BOLD);
    typed.draw((7, y), page.width() - 8, |_| false, page);
    let keys = [("Enter", "go there"), ("Esc", "stay here")];
    page.keys(&keys, "A row, place or gene");
}

pub(super) fn work(file: &mut File, notice: &mut Option<String>) -> bool {
    let Some(Panel::Why(panel)) = &mut file.panel else {
        return false;
    };
    if file.fault.is_some() {
        file.panel = None;
        return false;
    }
    match panel.as_mut() {
        Why::Finding(search) => {
            let Some(answer) = file.view.why(search) else {
                return true;
            };
            if let [v] = answer.variants.as_slice()
                && v.answer == Verdict::Listed
                && !answer.incomplete
            {
                **panel = Why::Going(v.location.row, v.location.alternate.clone());
            } else if answer.variants.is_empty()
                && let Some(row) = search.row()
            {
                *notice = Some(answer.file_rows.map_or_else(
                    || format!("Row {row} can't be read."),
                    crate::vcf::why::file_size,
                ));
                file.panel = None;
                return false;
            } else {
                **panel = Why::Showing {
                    answer,
                    selected: 0,
                    scroll: 0,
                };
                return false;
            }
        }
        Why::Showing { .. } => return false,
        Why::Going(..) => (),
    }
    if let Why::Going(row, alt) = panel.as_ref() {
        if let Some(line) = file.view.line_of(*row, alt) {
            file.cursor.mark = line;
        } else if file.is_reading {
            return true;
        } else {
            *notice = Some(format!("Row {row} isn't listed yet."))
        }
        file.panel = None;
    }
    false
}

pub(super) fn press(file: &mut File, code: KeyCode, room: Room, notice: &mut Option<String>) {
    if code == KeyCode::Esc {
        file.panel = None;
        return;
    }
    let before = file.place();
    let Some(Panel::Why(panel)) = &mut file.panel else {
        return;
    };
    let Why::Showing {
        answer,
        selected,
        scroll,
    } = panel.as_mut()
    else {
        return;
    };
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            *selected = selected.saturating_sub(1);
            *scroll = 0
        }
        KeyCode::Down | KeyCode::Char('j') => {
            *selected = (*selected + 1).min(answer.variants.len().saturating_sub(1));
            *scroll = 0
        }
        KeyCode::PageDown => *scroll = scroll.saturating_add(room.text()),
        KeyCode::PageUp => *scroll = scroll.saturating_sub(room.text()),
        KeyCode::Enter => {
            let Some(v) = answer.variants.get(*selected) else {
                return;
            };
            if v.answer == Verdict::Waiting {
                if let Ok(search) = Search::new(&answer.asked) {
                    **panel = Why::Finding(search)
                }
                return;
            }
            let going = Why::Going(v.location.row, v.location.alternate.clone());
            if v.answer == Verdict::Hidden {
                if let Err(error) = file.view.reveal(v) {
                    *notice = Some(error.to_string());
                    file.panel = None;
                    return;
                }
                file.restart();
                file.restore = Some(before);
            }
            file.panel = Some(Panel::Why(Box::new(going)));
        }
        _ => (),
    }
}

pub(super) fn draw(panel: &Why, page: &mut Page<'_>) {
    let Why::Showing {
        answer,
        selected,
        scroll,
    } = panel
    else {
        page.title("Finding the variant…", "");
        return page.keys(&[("Esc", "cancel")], "");
    };
    let item = answer.variants.get(*selected);
    let title = match item.map(|v| v.answer) {
        Some(Verdict::Hidden) => "Why this variant is hidden",
        Some(Verdict::Waiting) => "Waiting for a look-up",
        Some(Verdict::Listed) => "In the list",
        None if answer.incomplete => "Gene search",
        None => "No match",
    };
    let width = page.width().saturating_sub(4);
    page.title(title, &draw::cut(&answer.asked, width / 2));
    let mut rows = Vec::new();
    let mut start = 0;
    for (i, text) in crate::vcf::why::lines(answer, true).iter().enumerate() {
        let marked = i == *selected && item.is_some();
        if marked {
            start = rows.len()
        }
        for line in text.lines().flat_map(|s| draw::wrap(s, width)) {
            rows.push((line, marked));
        }
        rows.push((String::new(), false));
    }
    if let Some(v) = item.filter(|v| v.answer == Verdict::Hidden) {
        let question = if v.remaining.is_empty() {
            "No filter".to_owned()
        } else {
            format!("Filter  {}", v.remaining)
        };
        rows.push((
            draw::cut(&format!("After Enter    {question}"), width),
            false,
        ));
    }
    let height = page.room().text();
    let from = start
        .saturating_add(*scroll)
        .min(rows.len().saturating_sub(height));
    for (i, (line, marked)) in rows.iter().skip(from).take(height).enumerate() {
        if *marked && from + i == start {
            page.put(0, i + 2, "›", BOLD)
        }
        page.put(2, i + 2, line, if *marked { BOLD } else { PLAIN });
    }
    let mut keys = Vec::new();
    if let Some(v) = item {
        keys.push((
            "Enter",
            match v.answer {
                Verdict::Listed => "go there",
                Verdict::Hidden => "remove unmet conditions",
                Verdict::Waiting => "check again",
            },
        ));
    }
    if answer.variants.len() > 1 {
        keys.push(("↑↓", "choose"))
    }
    if rows.len() > height {
        keys.push(("PgUp/PgDn", "scroll"))
    }
    keys.push(("Esc", "back"));
    page.keys(&keys, "");
}
