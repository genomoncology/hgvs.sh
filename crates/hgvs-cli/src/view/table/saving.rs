//! Under which name a table is saved. What stands in it comes from the package.

use super::super::draw::{BOLD, DOUBT, FAULT, PLAIN, Page, QUIET, wrap};
use super::super::line::Line;
use super::super::saving::end_of;
use hgvs_sh::{shown_path, table::session::words};
use ratatui::crossterm::event::KeyCode;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(super) struct Saving {
    name: Line,
    fault: Option<String>,
    /// Why a file might go, until somebody says yes or no.
    asks: Option<(String, Option<String>)>,
    /// The open file is another one by now.
    has_changed: bool,
}

pub(super) enum After {
    Here,
    Back,
    /// Write it there, and whether another file may go for it.
    Save(PathBuf, bool),
}

/// Where a name leads: beside the open file, unless it says otherwise.
fn place(name: &str, open: &Path) -> PathBuf {
    open.with_file_name("").join(name.trim())
}

impl Saving {
    /// The name is that of the open file with "-checked" behind it, as on the website.
    pub(super) fn new(open: &Path, as_text: bool, has_changed: bool) -> Self {
        let part =
            |part: Option<&std::ffi::OsStr>| part.map(|part| part.to_string_lossy().into_owned());
        let stem = part(open.file_stem()).unwrap_or_default();
        let ending = part(open.extension()).filter(|_| !as_text);
        let ending = ending.unwrap_or_else(|| "csv".to_owned());
        Self {
            name: Line::new(format!("{stem}-checked.{ending}")),
            fault: None,
            asks: None,
            has_changed,
        }
    }

    pub(super) fn is_typing(&self) -> bool {
        self.asks.is_none()
    }

    pub(super) fn name(&self) -> &str {
        self.name.text.trim()
    }

    /// Say why there is no file. If only a yes is missing, ask for it.
    /// `gone` is what goes with the file that is there.
    pub(super) fn refuse(&mut self, code: &str, says: String, gone: Option<String>) {
        if code == "exists" {
            self.asks = Some((says, gone));
        } else {
            self.fault = Some(says);
        }
    }

    pub(super) fn press(&mut self, code: KeyCode, open: &Path) -> After {
        if self.asks.take().is_some() {
            return match code {
                KeyCode::Char('y') => After::Save(place(&self.name.text, open), true),
                _ => After::Here,
            };
        }
        self.fault = None;
        match code {
            KeyCode::Esc => return After::Back,
            KeyCode::Enter if self.name().is_empty() => {
                self.fault = Some("The file needs a name.".to_owned());
            }
            KeyCode::Enter => return After::Save(place(&self.name.text, open), false),
            _ => {
                self.name.press(code);
            }
        }
        After::Here
    }
}

pub(super) fn draw(
    saving: &Saving,
    table: &super::Table,
    notice: Option<&str>,
    page: &mut Page<'_>,
) {
    page.title("Save", &table.name);
    let wide = page.width() - 2;
    page.put(2, 2, "Name", PLAIN);
    let room = page.width().saturating_sub(10);
    match saving.asks {
        None if !table.is_saving() => saving.name.draw((8, 2), room, |_| false, page),
        _ => page.put(
            8,
            2,
            &super::super::draw::cut(&saving.name.text, room),
            BOLD,
        ),
    }
    let mut says = Vec::new();
    if let Some((why, gone)) = &saving.asks {
        says.push((format!("{why} y replaces it."), BOLD));
        says.extend(gone.clone().map(|text| (text, DOUBT)));
    } else if let Some(fault) = &saving.fault {
        says.push((fault.clone(), FAULT));
    } else if let Some(notice) = notice {
        says.push((notice.to_owned(), BOLD));
    } else if table.is_saving() {
        says.push(("Making the file…".to_owned(), BOLD));
    }
    if let Some(found) = &table.found {
        let rows = super::super::draw::counted(table.rows(), "row");
        let text = format!("Your table with all its {rows}, and our columns behind yours.");
        says.push((text, PLAIN));
        says.extend(words::open(found.summary.open).map(|text| (text, DOUBT)));
    }
    let no_room = table.plan.as_ref().and_then(|plan| plan.no_room.as_ref());
    says.extend(no_room.map(|text| (text.clone(), DOUBT)));
    let left = table.left_out(None).filter(|_| saving.asks.is_none());
    says.extend(left.map(|text| (text, DOUBT)));
    if saving.has_changed {
        let text = "The file changed since you opened it. This saves the rows as they were then.";
        says.push((text.to_owned(), DOUBT));
    }
    let to = place(&saving.name.text, &table.path);
    let folder = to.parent().unwrap_or(Path::new(""));
    let real = folder.canonicalize();
    let folder = shown_path(real.as_deref().unwrap_or(folder));
    says.push((format!("In {}", end_of(&folder, wide - 3)), QUIET));
    let (mut y, last) = (4, page.room().height.saturating_sub(1));
    for (text, style) in says {
        for line in wrap(&text, wide) {
            if y < last {
                page.put(1, y, &line, style);
            }
            y += 1;
        }
    }
    if saving.asks.is_some() {
        return page.keys(&[("y", "replace it"), ("Esc", "another name")], "");
    }
    if table.is_saving() {
        return page.keys(&[("Esc", "stop, and save nothing")], "");
    }
    page.keys(&[("Enter", "save"), ("Esc", "back")], "");
}
