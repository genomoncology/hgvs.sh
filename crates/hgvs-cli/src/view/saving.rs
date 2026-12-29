//! What to save, as what, and under which name. What the file will have comes from the package.

use super::app::{File, Panel, Place};
use super::draw::{BOLD, DOUBT, FAULT, PLAIN, Page, QUIET, count, counted, cut, width, wrap};
use super::line::Line;
use hgvs_sh::{
    BeforeSaving, LookingUp, SaveAs, SaveFormat, SaveWhat, SavingNow, VcfError, VcfView, shown_path,
};
use ratatui::crossterm::event::KeyCode;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    /// The rows in the table.
    Rows,
    /// Of these, those with a note.
    Noted,
    /// Every row, whatever the filter says.
    All,
    /// The notes without the rows. That works for a file that is gone, too.
    Alone,
}

impl What {
    fn kind(self, has_filter: bool) -> &'static str {
        match self {
            Self::Rows if has_filter => "filtered",
            Self::Rows | Self::All => "copy",
            Self::Noted | Self::Alone => "notes",
        }
    }
}

/// The lines of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    What,
    Sort,
    LookUps,
    Hidden,
    Name,
}

#[derive(Debug)]
pub(super) struct Save {
    /// The table to go back to.
    home: Place,
    has_filter: bool,
    whats: Vec<What>,
    what: What,
    looks_up: bool,
    with_hidden: bool,
    name: Line,
    /// Somebody wrote the name, so it stays.
    is_own: bool,
    at: Of,
    /// How many rows the table has.
    rows: usize,
    /// None until it is counted. Replies change it a little, and then the last one stays so long.
    before: Option<BeforeSaving>,
    /// How many variants with a note the filter hides.
    hidden: usize,
    fault: Option<String>,
    /// Why a file might go, until somebody says yes or no.
    asks: Option<String>,
}

impl Save {
    pub(super) fn new(file: &File) -> Self {
        let view = &file.view;
        let has_filter = !view.filter().is_empty();
        let mut whats = Vec::new();
        if !file.is_gone {
            whats.push(What::Rows);
        }
        if view.note_counts().variants > 0 {
            if !file.is_gone {
                whats.push(What::Noted);
            }
            whats.push(What::Alone);
        }
        if has_filter && !file.is_gone {
            whats.push(What::All);
        }
        let first = whats.first().copied().unwrap_or(What::Alone);
        let mut save = Self {
            home: file.place(),
            has_filter,
            what: if view.only_notes() && !file.is_gone {
                What::Noted
            } else {
                first
            },
            whats,
            looks_up: is_on(view),
            with_hidden: true,
            name: Line::default(),
            is_own: false,
            at: Of::What,
            rows: 0,
            before: None,
            hidden: 0,
            fault: None,
            asks: None,
        };
        let same = SaveFormat::of(&file.name).map_or(SaveFormat::Vcf, |(format, _)| format);
        save.offer(view, same);
        save
    }

    /// Whether letters go into a name now.
    pub(super) fn is_typing(&self, view: &VcfView) -> bool {
        self.at == Of::Name && view.saving().is_none() && self.asks.is_none()
    }

    fn format(&self) -> Option<SaveFormat> {
        SaveFormat::of(self.name.text.trim()).map(|(format, _)| format)
    }

    /// Another ending, and a new name for this unless somebody wrote one.
    fn offer(&mut self, view: &VcfView, format: SaveFormat) {
        let is_alone = self.what == What::Alone;
        let format = if is_alone { SaveFormat::Csv } else { format };
        let name = if self.is_own {
            let name = self.name.text.trim();
            let stem = SaveFormat::of(name).map_or(name, |(_, stem)| stem);
            format!("{stem}{}", format.ending().0)
        } else {
            let path = view.new_name(self.what.kind(self.has_filter), format);
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        self.name = Line::new(name);
        // What stood there was about another file.
        self.before = None;
    }

    fn lines(&self, view: &VcfView) -> Vec<Of> {
        let mut lines = vec![Of::What];
        if self.what != What::Alone {
            lines.push(Of::Sort);
            if is_on(view) {
                lines.push(Of::LookUps);
            }
            if self.hidden > 0 {
                lines.push(Of::Hidden);
            }
        }
        lines.push(Of::Name);
        lines
    }

    /// Say why there is no file. If only a yes is missing, ask for it.
    fn refuse(&mut self, error: &VcfError) {
        let says = Some(error.to_string());
        if error.code() == "exists" {
            self.asks = says;
        } else {
            self.fault = says;
        }
    }

    fn wish(&self, view: &VcfView) -> SaveAs {
        SaveAs {
            path: view.path().with_file_name("").join(self.name.text.trim()),
            what: match self.what {
                What::Rows | What::All => SaveWhat::Rows,
                What::Noted => SaveWhat::Noted,
                What::Alone => SaveWhat::Notes,
            },
            with_hidden_notes: self.with_hidden,
            look_up: self.looks_up && is_on(view),
            replace: false,
        }
    }

    /// Have what the file will have. True once it is known, or can't be.
    pub(super) fn fetch(&mut self, view: &mut VcfView) -> bool {
        if self.what != What::All {
            self.rows = view.progress().results;
        }
        if view.saving().is_some() {
            return true;
        }
        if self.name.text.trim().is_empty() {
            self.before = None;
            self.fault = Some("The file needs a name.".to_owned());
            return true;
        }
        match view.before_saving(&self.wish(view)) {
            Ok(before) => {
                let is_known = before.is_some() || waits(view);
                self.before = before.or(self.before.take());
                if let Some(before) = &self.before {
                    self.hidden = before.hidden_notes;
                }
                is_known
            }
            Err(error) => {
                self.before = None;
                self.fault = Some(error.to_string());
                true
            }
        }
    }

    /// The next answer of the marked line, or the one before.
    fn turn(&mut self, view: &mut VcfView, to_right: bool) {
        let next = |at: usize, count: usize| (at + if to_right { 1 } else { count - 1 }) % count;
        match self.at {
            Of::What => {
                let at = self.whats.iter().position(|one| *one == self.what);
                let at = next(at.unwrap_or(0), self.whats.len().max(1));
                self.what = self.whats.get(at).copied().unwrap_or(self.what);
                let home = self.home.selection();
                match self.what {
                    What::All => view.select(&home.unfiltered()),
                    _ => view.select(home),
                }
                self.offer(view, self.format().unwrap_or(SaveFormat::Vcf));
            }
            Of::Sort => {
                let all = SaveFormat::ALL;
                let at = all.iter().position(|one| Some(*one) == self.format());
                let at = next(at.unwrap_or(0), all.len());
                self.offer(view, all.get(at).copied().unwrap_or(SaveFormat::Vcf));
            }
            Of::LookUps => self.looks_up = !self.looks_up,
            Of::Hidden => self.with_hidden = !self.with_hidden,
            Of::Name => {}
        }
        // Enter waits for the count of this.
        self.before = None;
    }
}

fn is_on(view: &VcfView) -> bool {
    let looks = view.look_ups();
    looks.address.is_some() && looks.now != LookingUp::Off
}

/// Whether the filter or the sort needs look-ups that nobody said yes to.
fn waits(view: &VcfView) -> bool {
    matches!(view.look_ups().now, LookingUp::Waits | LookingUp::Stopped)
}

/// False once somebody goes back to the table.
pub(super) fn press(
    save: &mut Save,
    code: KeyCode,
    view: &mut VcfView,
    notice: &mut Option<String>,
) -> bool {
    if let Some(now) = view.saving() {
        match code {
            KeyCode::Esc if now.can_stop => {
                view.stop_saving();
                *notice = Some("Stopped. No file was saved.".to_owned());
            }
            KeyCode::Char('l') => view.ask_again_for_saving(),
            _ => {}
        }
        return true;
    }
    if save.asks.take().is_some() {
        if code == KeyCode::Char('y') {
            begin(save, true, view);
        }
        return true;
    }
    save.fault = None;
    match code {
        KeyCode::Esc => return false,
        KeyCode::Enter if save.before.is_some() => begin(save, false, view),
        KeyCode::Enter if waits(view) => view.look_all_up(),
        KeyCode::Up | KeyCode::Down | KeyCode::Tab | KeyCode::BackTab => {
            let lines = save.lines(view);
            let at = lines.iter().position(|one| *one == save.at).unwrap_or(0);
            let at = match code {
                KeyCode::Up | KeyCode::BackTab => at.saturating_sub(1),
                _ => at + 1,
            };
            save.at = lines.get(at).copied().unwrap_or(save.at);
        }
        _ if save.at == Of::Name => {
            let is_new = save.name.press(code);
            if is_new {
                save.is_own = true;
                save.before = None;
            }
        }
        KeyCode::Left | KeyCode::Right => save.turn(view, code == KeyCode::Right),
        _ => {}
    }
    true
}

/// Write the file. Whether another one may go is asked for exactly this name.
fn begin(save: &mut Save, replace: bool, view: &mut VcfView) {
    let wish = SaveAs {
        replace,
        ..save.wish(view)
    };
    if let Err(error) = view.save_as(&wish) {
        save.refuse(&error);
    }
}

fn name_of(path: &Path) -> String {
    shown_path(path.file_name().map_or(path, Path::new))
}

/// See what came of the saving. The table comes back once the file is there.
pub(super) fn settle(file: &mut File, notice: &mut Option<String>) {
    let Some(result) = file.view.take_saved() else {
        return;
    };
    match result {
        Ok(saved) => {
            let left = file.view.note_counts().unsaved;
            let name = name_of(&saved.path);
            let mut text = format!("Saved {name} with {}.", saved.says);
            if left > 0 {
                text += &format!(" {} still unsaved.", counted(left, "note"));
            }
            *notice = Some(text);
            close(file);
        }
        Err(error) => {
            if file.is_gone {
                // Its rows are gone, and the notes alone can still be saved.
                file.panel = Some(Panel::Save(Box::new(Save::new(file))));
            }
            if let Some(Panel::Save(save)) = &mut file.panel {
                save.refuse(&error);
            }
        }
    }
}

/// Show the table as it was before.
pub(super) fn close(file: &mut File) {
    if let Some(Panel::Save(save)) = file.panel.take() {
        file.go_back(&save.home);
    }
}

/* ---------- The drawing ---------- */

pub(super) fn draw(save: &Save, file: &File, notice: Option<&str>, page: &mut Page<'_>) {
    page.title("Save", &file.name);
    let view = &file.view;
    if let Some(now) = view.saving() {
        return draw_progress(save, file, &now, page);
    }
    let is_low = page.room().height < 16;
    let mut y = if is_low { 1 } else { 2 };
    for line in save.lines(view) {
        draw_line(save, line, view, y, page);
        y += 1;
    }
    let wide = page.width() - 2;
    // Where the name leads, and not where the open file is.
    let wish = save.wish(view);
    let folder = wish.path.parent().unwrap_or(Path::new(""));
    let real = folder.canonicalize();
    let mut says = Vec::new();
    if let Some(why) = &save.asks {
        says.push((format!("{why} y replaces it."), BOLD));
    } else if let Some(fault) = &save.fault {
        says.push((fault.clone(), FAULT));
    } else if let Some(notice) = notice {
        says.push((notice.to_owned(), BOLD));
    }
    says.extend(about(save, file));
    if !is_low {
        let folder = shown_path(real.as_deref().unwrap_or(folder));
        says.push((format!("In {}", end_of(&folder, wide - 3)), QUIET));
        y += 1;
    }
    let last = page.room().height.saturating_sub(1);
    for (text, style) in says {
        for line in wrap(&text, wide) {
            if y < last {
                page.put(1, y, &line, style);
            }
            y += 1;
        }
    }
    if save.asks.is_some() {
        return page.keys(&[("y", "replace it"), ("Esc", "another name")], "");
    }
    let mut keys = vec![("Enter", "save"), ("↑↓", "move")];
    if save.at != Of::Name {
        keys.push(("← →", "change"));
    }
    keys.push(("Esc", "back"));
    page.keys(&keys, "");
}

/// The end of a folder's name says more than its start.
pub(super) fn end_of(text: &str, wide: usize) -> String {
    let mut from = 0;
    while width(text.get(from..).unwrap_or_default()) > wide - usize::from(from > 0) {
        let rest = text.get(from..).unwrap_or_default();
        from += rest.chars().next().map_or(1, char::len_utf8);
    }
    let start = if from > 0 { "…" } else { "" };
    format!("{start}{}", text.get(from..).unwrap_or_default())
}

/// What the file will have.
fn about(save: &Save, file: &File) -> Vec<(String, ratatui::style::Style)> {
    let view = &file.view;
    let Some(before) = &save.before else {
        let looks = view.look_ups();
        let left = counted(looks.left, "variant");
        let text = if save.fault.is_some() {
            return Vec::new();
        } else if file.is_reading && !view.is_read() {
            "The file is still being read. What this will have is known after that.".to_owned()
        } else if waits(view) {
            format!("The table still needs {left} looked up. Enter does that first.")
        } else if looks.left > 0 {
            format!("Looking up: {left} left.")
        } else {
            "Counting what it will have…".to_owned()
        };
        return vec![(text, QUIET)];
    };
    let mut says = vec![(before.says.clone(), PLAIN)];
    says.extend(before.lacks.iter().map(|text| (text.clone(), DOUBT)));
    says
}

fn draw_line(save: &Save, line: Of, view: &VcfView, y: usize, page: &mut Page<'_>) {
    const ANSWER: usize = 16;
    let (name, answer) = match line {
        Of::What => {
            let rows = match (view.is_read(), save.rows) {
                (true, 1) => "1 row".to_owned(),
                (true, rows) => format!("{} rows", count(rows)),
                (false, _) => "rows".to_owned(),
            };
            let what = match save.what {
                What::Rows if save.has_filter => format!("The {rows} of this filter"),
                What::Rows => format!("All {rows}"),
                What::Noted => "Only the rows with a note".to_owned(),
                What::All => "All rows, without the filter".to_owned(),
                What::Alone => "The notes alone, without rows".to_owned(),
            };
            ("What", what)
        }
        Of::Sort => {
            let format = save.format();
            (
                "As",
                format.map_or("–", |format| format.ending().1).to_owned(),
            )
        }
        Of::LookUps => {
            let text = if save.looks_up {
                "With them"
            } else {
                "Without them"
            };
            ("Look-ups", text.to_owned())
        }
        Of::Hidden => {
            let rows = counted(save.hidden, "variant");
            let text = match save.with_hidden {
                true => format!("With {rows} that the filter hides"),
                false => format!("Without {rows} that the filter hides"),
            };
            ("Hidden notes", text)
        }
        Of::Name => {
            page.put(2, y, "Name", PLAIN);
            let wide = page.width().saturating_sub(ANSWER + 2);
            if save.at == Of::Name && save.asks.is_none() {
                save.name.draw((ANSWER, y), wide, |_| false, page);
            } else {
                page.put(ANSWER, y, &cut(&save.name.text, wide), BOLD);
            }
            return;
        }
    };
    page.put(2, y, name, PLAIN);
    let wide = page.width().saturating_sub(ANSWER + 2).min(40);
    page.put(ANSWER, y, &cut(&answer, wide), BOLD);
    if save.at == line {
        page.put(ANSWER - 2, y, "‹", PLAIN);
        page.put(ANSWER + wide, y, "›", PLAIN);
        page.mark(y);
    }
}

fn draw_progress(save: &Save, file: &File, now: &SavingNow, page: &mut Page<'_>) {
    let wide = page.width() - 2;
    page.put(
        1,
        2,
        &cut(&format!("Saving {}", save.name.text.trim()), wide),
        BOLD,
    );
    let progress = file.view.progress();
    let text = match now.all {
        Some(all) => format!("{} of {} written", count(now.done), counted(all, "variant")),
        None if !file.view.is_read() => {
            let part = 100 * progress.bytes_read / progress.bytes_total.max(1);
            format!("First the file is read: {part}%")
        }
        None => format!(
            "Looking up: {} left",
            counted(file.view.look_ups().left, "variant")
        ),
    };
    page.put(1, 4, &text, PLAIN);
    if let Some(all) = now.all {
        let bar = wide.min(50) * now.done / all.max(1);
        page.put(1, 5, &"█".repeat(bar), QUIET);
    }
    let mut keys = Vec::new();
    if now.can_stop {
        keys.push(("Esc", "stop, and save nothing"));
    }
    if let Some(why) = &now.silence {
        for (at, line) in wrap(why, wide).iter().take(3).enumerate() {
            page.put(1, 7 + at, line, FAULT);
        }
        keys.insert(0, ("l", "ask again"));
    }
    page.keys(&keys, "");
}
