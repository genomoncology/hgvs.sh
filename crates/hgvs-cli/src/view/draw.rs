//! Draws what the viewer knows. The colors are the terminal's own, and none says anything alone.

use super::app::{App, File, Goal, Panel, Screen, Way, Whole};
use super::folder::{About, Entry, Folder, Kind, date, size};
use super::service::{Asks, BUILDS};
use super::writing::Writing;
use super::{notes, picture, saving, table, who as roles};
use hgvs_sh::{
    LookUps, LookingUp, VcfAbout, VcfView, ViewRow,
    cells::is_harmful,
    shown_path,
    vcf::{PersonInFile, Record, Role, ViewColumn, present::frequency_star},
};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
};

pub(super) const PLAIN: Style = Style::new();
pub(super) const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
/// For what is there on every row, or says that there is nothing.
pub(super) const QUIET: Style = Style::new().add_modifier(Modifier::DIM);
/// The marked line. Every terminal can turn its two colors round, and one style has no holes.
pub(super) const MARKED: Style = Style::new()
    .fg(Color::Reset)
    .remove_modifier(Modifier::DIM)
    .add_modifier(Modifier::REVERSED);

/// No line of a file is shown further than this, because nobody reads it on a screen.
const LONGEST: usize = 20_000;

const FOLDER: Style = BOLD.fg(Color::Blue);
pub(super) const FAULT: Style = BOLD.fg(Color::Red);
pub(super) const DOUBT: Style = PLAIN.fg(Color::Yellow);
/// The wrong part of a text. The line under it shows also without a color.
pub(super) const WRONG: Style = PLAIN.fg(Color::Red).add_modifier(Modifier::UNDERLINED);

/// The size of the window, and how much of each list fits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Room {
    pub(super) width: usize,
    pub(super) height: usize,
}

impl Room {
    pub(super) fn new(width: u16, height: u16) -> Self {
        Self {
            width: width.into(),
            height: height.into(),
        }
    }

    /// The names of a folder: all but the title, the headings, the rule, five lines about the
    /// marked file and the keys.
    pub(super) fn names(self) -> usize {
        self.height.saturating_sub(8).max(1)
    }

    /// The rows of a file: all but the title, who it is about, the filter, two lines of headings, one
    /// for a notice and the keys. The list for somebody who writes a filter takes about half.
    pub(super) fn rows(self, is_writing: bool) -> usize {
        let list = if is_writing { self.offers() + 1 } else { 0 };
        self.height.saturating_sub(7 + list).max(1)
    }

    /// What can come next in a filter.
    pub(super) fn offers(self) -> usize {
        (self.height.saturating_sub(8) / 2).max(1)
    }

    /// The lines of one variant: all but the title, a blank line on each side and the keys.
    pub(super) fn text(self) -> usize {
        self.height.saturating_sub(4).max(1)
    }
}

/// A text of a file. Nothing in it can steer the terminal.
pub(super) fn clean(text: &str) -> String {
    let sign = |sign| if is_harmful(sign) { ' ' } else { sign };
    text.chars().map(sign).collect()
}

pub(super) fn width(text: &str) -> usize {
    Span::raw(text).width()
}

/// The signs of a text, each with its width. A letter and its accents are one.
pub(super) fn signs(text: &str) -> Vec<(String, usize)> {
    let span = Span::raw(text);
    let signs = span.styled_graphemes(PLAIN);
    signs
        .map(|sign| (sign.symbol.to_owned(), width(sign.symbol)))
        .collect()
}

/// As many signs as fit.
fn take<'a>(signs: impl Iterator<Item = &'a (String, usize)>, room: usize) -> Vec<&'a str> {
    let mut used = 0;
    let fits = |(sign, width): &'a (String, usize)| {
        used += width;
        (used <= room).then_some(sign.as_str())
    };
    signs.map_while(fits).collect()
}

/// The text in this many columns. One that is longer ends in a sign for the rest.
pub(super) fn cut(text: &str, room: usize) -> String {
    // What is far too long needs no look at its end.
    let head: String = text.chars().take(room.saturating_mul(4).max(64)).collect();
    let is_whole = head.len() == text.len();
    let head = clean(&head);
    if is_whole && width(&head) <= room {
        return head;
    }
    let mut kept = take(signs(&head).iter(), room.saturating_sub(1)).concat();
    if room > 0 {
        kept.push('…');
    }
    kept
}

/// The same for a name, whose end says as much as its start.
fn cut_name(text: &str, room: usize) -> String {
    let text = clean(text);
    if width(&text) <= room {
        return text;
    }
    let signs = signs(&text);
    let end = room.saturating_sub(1) / 2;
    let start = take(signs.iter(), room.saturating_sub(1) - end).concat();
    let mut end = take(signs.iter().rev(), end);
    end.reverse();
    format!("{start}…{}", end.concat())
}

/// The text in lines of this many columns, broken at a space if there is one near.
pub(super) fn wrap(text: &str, room: usize) -> Vec<String> {
    let (signs, room) = (signs(&clean(text)), room.max(2));
    let (mut lines, mut rest) = (Vec::new(), signs.as_slice());
    while !rest.is_empty() {
        let mut end = take(rest.iter(), room).len().max(1);
        if end < rest.len() {
            let near = rest.iter().take(end + 1).rposition(|(sign, _)| sign == " ");
            end = near
                .map_or(end, |at| at + 1)
                .max(end.saturating_sub(24))
                .max(1);
        }
        let (line, others) = rest.split_at(end);
        let line: String = line.iter().map(|(sign, _)| sign.as_str()).collect();
        lines.push(line.trim_end().to_owned());
        rest = others;
    }
    lines
}

/// A count with a comma for each thousand.
pub(super) fn count(number: usize) -> String {
    hgvs_sh::grouped(number as u64)
}

pub(super) fn counted(number: usize, one: &str) -> String {
    let end = if number == 1 { "" } else { "s" };
    format!("{} {one}{end}", count(number))
}

/// The part of the screen that is drawn on, one line at a time.
pub(super) struct Page<'a> {
    buffer: &'a mut Buffer,
    area: Rect,
}

impl Page<'_> {
    pub(super) fn width(&self) -> usize {
        self.area.width.into()
    }

    /// What there is room for. The window may be another size than when the rows were fetched, and
    /// everything is laid out for the one that is drawn now.
    pub(super) fn room(&self) -> Room {
        Room::new(self.area.width, self.area.height)
    }

    /// Write from a column on. What doesn't fit is left out.
    pub(super) fn put(&mut self, x: usize, y: usize, text: &str, style: Style) {
        let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
            return;
        };
        if x < self.area.width && y < self.area.height {
            let room = usize::from(self.area.width - x);
            self.buffer.set_stringn(x, y, text, room, style);
        }
    }

    /// Write into this line, and into the free ones above it if the text needs them and fits then.
    /// Gives back how many it took.
    pub(super) fn put_up(&mut self, y: usize, free: usize, text: &str, style: Style) -> usize {
        let room = self.width().saturating_sub(2);
        let mut lines = wrap(text, room);
        if lines.len() > free + 1 {
            lines = vec![cut(text, room)];
        }
        for (at, line) in lines.iter().rev().enumerate() {
            self.put(1, y - at, line, style);
        }
        lines.len()
    }

    /// Write so that it ends in the last column but one. Gives back where it starts.
    pub(super) fn put_right(&mut self, y: usize, text: &str, style: Style) -> usize {
        let start = self.width().saturating_sub(width(text) + 1);
        self.put(start, y, text, style);
        start
    }

    pub(super) fn mark(&mut self, y: usize) {
        self.mark_part(0, y, self.width());
    }

    pub(super) fn mark_part(&mut self, x: usize, y: usize, wide: usize) {
        if let [Ok(x), Ok(y), Ok(wide)] = [x, y, wide].map(u16::try_from) {
            let line = Rect::new(x, y, wide, 1).intersection(self.area);
            self.buffer.set_style(line, MARKED);
        }
    }

    /// The first line: where one is, and at the right what there is to say about it.
    pub(super) fn title(&mut self, name: &str, about: &str) {
        let start = self.put_right(0, about, PLAIN);
        let name = cut_name(name, start.saturating_sub(3));
        self.put(1, 0, &name, BOLD);
    }

    /// The last line: the keys that work here, as many as there is room for. Where help is offered, it
    /// and the way out always have room.
    pub(super) fn keys(&mut self, keys: &[(&str, &str)], about: &str) {
        let y = self.area.height.saturating_sub(1).into();
        let end = self.put_right(y, about, QUIET);
        let wide = |(key, does): &(&str, &str)| width(key) + width(does) + 3;
        let has_help = keys.iter().any(|(key, _)| *key == "?");
        let (last, first): (Vec<_>, Vec<_>) =
            (keys.iter()).partition(|(key, _)| has_help && ["?", "q"].contains(key));
        // Two columns stand behind each. Behind the last one they can be off the screen.
        let end = if about.is_empty() { end + 2 } else { end };
        let mut room = end.saturating_sub(1 + last.iter().map(wide).sum::<usize>());
        let fits = |one: &(&str, &str)| {
            let is_in = wide(one) <= room;
            room = room.saturating_sub(wide(one));
            is_in
        };
        let mut x = 1;
        for one in first.into_iter().take_while(fits).chain(last) {
            self.put(x, y, one.0, BOLD);
            self.put(x + width(one.0) + 1, y, one.1, QUIET);
            x += wide(&one);
        }
    }
}

pub(super) fn draw(app: &App, has_colors: bool, frame: &mut Frame<'_>) {
    draw_page(app, frame);
    if !has_colors {
        // Crossterm would leave the color out and end the bold letters and the line with it.
        for cell in &mut frame.buffer_mut().content {
            cell.fg = Color::Reset;
        }
    }
}

fn draw_page(app: &App, frame: &mut Frame<'_>) {
    let area = frame.area();
    let mut page = Page {
        area,
        buffer: frame.buffer_mut(),
    };
    if area.width < 40 || area.height < 10 {
        page.put(0, 0, "Make the window larger.", PLAIN);
        return;
    }
    if let Some(way) = app.leaves {
        let what = app.kept_here();
        let named = match app.screen() {
            Some(Screen::Table(table)) => table.left_behind(),
            _ => Vec::new(),
        };
        return notes::draw_leaving(app.unsaved(), what, &named, way != Way::Back, &mut page);
    }
    if app.helps {
        let own = match app.screen() {
            Some(Screen::File(file)) if file.whole.is_some() => vec![IN_A_VARIANT],
            Some(Screen::File(file)) => help_in_a_file(file),
            Some(Screen::Table(table)) => vec![table::help(table)],
            _ => vec![IN_A_FOLDER],
        };
        return help(&own.concat(), &mut page);
    }
    if let Some(asks) = &app.service.asks {
        return draw_question(app, asks, &mut page);
    }
    match app.screen() {
        Some(Screen::Folder(folder)) => draw_folder(app, folder, &mut page),
        Some(Screen::Table(open)) => table::draw(open, app.notice.as_deref(), &mut page),
        Some(Screen::File(file)) if file.whole.is_some() => draw_variant(app, file, &mut page),
        Some(Screen::File(file)) if !file.is_gone => match &file.panel {
            Some(Panel::Why(panel)) => super::why::draw(panel, &mut page),
            Some(Panel::Columns(_)) => draw_columns(app, file, &mut page),
            Some(Panel::Who(who)) => roles::draw(who, file, &mut page),
            Some(Panel::Command(command)) => {
                let address = file.view.look_ups().address;
                draw_command(command.as_deref(), address.as_deref(), &mut page);
            }
            Some(Panel::Save(save)) => saving::draw(save, file, app.notice.as_deref(), &mut page),
            _ => draw_file(app, file, &mut page),
        },
        Some(Screen::File(file)) => match &file.panel {
            Some(Panel::Save(save)) => saving::draw(save, file, app.notice.as_deref(), &mut page),
            _ => draw_file(app, file, &mut page),
        },
        None => {}
    }
}

pub(super) type Keys = &'static [(&'static str, &'static str)];

const EVERYWHERE: Keys = &[
    ("↑ ↓  or  k j", "One line up or down"),
    ("PgUp PgDn", "One page"),
    ("Home End  or  g G", "The start and the end"),
    ("Esc", "Back to where you were"),
    ("?", "These keys"),
    ("q", "Quit"),
];
const IN_A_FOLDER: Keys = &[
    ("Enter  or  →", "Open the folder or the file"),
    ("←", "The folder that holds this one"),
    ("/", "Type letters to list only the names that have them"),
];
const IN_A_FILE: Keys = &[
    ("Enter", "Everything about the variant"),
    ("f  x", "Filter, and clear it or bring it back"),
    (
        "← →  o",
        "Another column, and sort by it: up, down, then not",
    ),
    ("n  N", "Write a note, and list only the rows with one"),
    ("s", "Save the rows and your notes in a file"),
    ("/", "Go to a row, place or gene, or see why it isn’t there"),
    ("l", "Look variants up, or stop. It asks before it sends"),
    ("c", "Choose the columns"),
    ("y", "The hgvs vcf command that finds these rows"),
];
const WITH_PEOPLE: Keys = &[("w", "Say who is who in the file")];
const WITH_CIRCLES: Keys = &[
    ("1 to 9", "Show only this part, and again for all"),
    (
        "Tab",
        "The lists beside the circles: parts, questions, charts",
    ),
    ("v", "Hide the circles, and show them"),
];
const IN_A_VARIANT: Keys = &[
    ("← →", "The variant before and after"),
    ("n", "Write a note on it"),
    ("l", "Look variants up, or stop. It asks before it sends"),
];

/// A key that can do nothing in this file isn't named.
fn help_in_a_file(file: &File) -> Vec<Keys> {
    let mut all = vec![IN_A_FILE];
    all.extend(has_people(file).then_some(WITH_PEOPLE));
    all.extend((!file.view.rings().is_empty()).then_some(WITH_CIRCLES));
    all
}

/// Whether somebody can say who is who.
fn has_people(file: &File) -> bool {
    file.view
        .about()
        .is_some_and(|about| about.people.len() > 1)
}

fn help(own: &[(&str, &str)], page: &mut Page<'_>) {
    page.title("Keys", "");
    let is_roomy = usize::from(page.area.height) > EVERYWHERE.len() + own.len() + 6;
    let mut y = 1;
    for (heading, keys) in [("On this screen", own), ("Everywhere", EVERYWHERE)] {
        // A blank line before each heading, if there is room.
        y += usize::from(is_roomy);
        page.put(1, y, heading, BOLD);
        for (key, does) in keys {
            y += 1;
            page.put(3, y, key, PLAIN);
            page.put(22, y, does, PLAIN);
        }
        y += 1;
    }
    page.keys(&[("Esc", "back"), ("q", "quit")], "");
}

/* ---------- Look-ups ---------- */

/// What somebody has to say before anything is looked up.
fn draw_question(app: &App, asks: &Asks, page: &mut Page<'_>) {
    let room = page.width() - 2;
    let mut y = 2;
    // Gives back where the next text starts.
    let mut say = |page: &mut Page<'_>, text: &str, style: Style| {
        for line in wrap(text, room) {
            page.put(1, y, &line, style);
            y += 1;
        }
        y += 1;
        y
    };
    match asks {
        Asks::Yes => {
            let client = app.service.client.as_ref();
            let address = client.map_or_else(|_| String::new(), |client| client.target());
            page.title("Look variants up?", "");
            let text = format!(
                "This sends the chromosome, position, bases and genome build of variants to {address}, and never names, genotypes or notes."
            );
            say(page, &text, BOLD);
            say(
                page,
                "It adds genes, changes, ClinVar and frequencies for the rows on the screen and some above and below, and for all rows if you filter or sort by them.",
                PLAIN,
            );
            say(
                page,
                "A yes holds until you quit. With --lookup the viewer starts with it.",
                QUIET,
            );
            page.keys(
                &[("y", "yes, look them up"), ("Esc", "no, send nothing")],
                "",
            );
        }
        Asks::Build(cursor) => {
            page.title("Which genome build is this file on?", "");
            let text = "Its header doesn’t say, and the service has to know. A wrong build gives wrong answers, so ask whoever made the file if you aren’t sure.";
            let y = say(page, text, PLAIN);
            for (at, build) in BUILDS.iter().enumerate() {
                page.put(3, y + at, build, PLAIN);
                if at == cursor.mark {
                    page.mark(y + at);
                }
            }
            page.keys(
                &[
                    ("↑↓", "move"),
                    ("Enter", "take it"),
                    ("Esc", "send nothing"),
                ],
                "",
            );
        }
    }
}

/// How far the look-ups are, if that matters to somebody now.
fn looking_up(file: &File, looks: &LookUps) -> Option<(String, Style)> {
    let time = looks.time.map_or_else(String::new, |left| {
        format!(", {}", hgvs_sh::rough_time(left))
    });
    let left = counted(looks.left, "variant");
    let missing = if looks.rows > 0 { "rows" } else { "counts" };
    let address = looks.address.as_deref().unwrap_or_default();
    Some(match looks.now {
        LookingUp::Off | LookingUp::On => return None,
        LookingUp::Starting => (format!("Asking {address} what it has…"), BOLD),
        LookingUp::Waits => {
            let so_far = if file.is_reading { " so far" } else { "" };
            // In a list, Enter chooses and Esc leads back to the table.
            let keys = match file.picture.mark {
                Some(_) => "l starts.",
                None => "Enter starts, Esc doesn’t.",
            };
            let text = format!("{left} to look up{so_far}{time}. {keys}");
            (text, BOLD)
        }
        LookingUp::Runs => {
            let all = count(looks.done + looks.left);
            let time = if time.is_empty() {
                time
            } else {
                format!("{time} left")
            };
            (
                format!("{} of {all} looked up{time}. Esc stops.", count(looks.done)),
                BOLD,
            )
        }
        LookingUp::Stopped => (
            format!(
                "{left} {} looked up, so {missing} can be missing. l goes on.",
                if looks.left == 1 {
                    "isn’t"
                } else {
                    "aren’t"
                }
            ),
            DOUBT,
        ),
        LookingUp::Silent => {
            let fault = looks.fault.as_deref().unwrap_or_default();
            (format!("No answer. l asks again. {fault}"), FAULT)
        }
    })
}

/* ---------- A folder ---------- */

fn draw_folder(app: &App, folder: &Folder, page: &mut Page<'_>) {
    let listed = folder.listed();
    let files = listed.iter().filter(|entry| entry.kind == Kind::File);
    let tables = listed.iter().filter(|entry| entry.kind == Kind::Table);
    let tables = match tables.count() {
        0 => String::new(),
        tables => format!(", {}", counted(tables, "table")),
    };
    let folders = listed.iter().filter(|entry| entry.kind == Kind::Folder);
    let path = shown_path(&folder.path);
    // Windows puts this before a whole path.
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let files = files.count();
    page.title(
        path,
        &format!(
            "{}, {}{tables}",
            counted(folders.count(), "folder"),
            counted(files, "VCF file")
        ),
    );
    page.put(1, 1, "Name", QUIET);
    page.put_right(1, "Size  Changed (UTC)   ", QUIET);
    let rows = page.room().names();
    let mut cursor = folder.cursor;
    for (y, at) in cursor.fit(listed.len(), rows).enumerate() {
        if let Some(entry) = listed.get(at) {
            draw_entry(entry, y + 2, page);
        }
        if at == cursor.mark {
            page.mark(y + 2);
        }
    }
    if let Some(fault) = &folder.fault {
        page.put(1, 3, &cut(fault, page.width() - 2), FAULT);
    } else if !listed.iter().any(|entry| entry.kind != Kind::Above) {
        let text = match folder.narrow.text.is_empty() {
            true => "No folder, VCF file or table is in here.",
            false => "No name has these letters.",
        };
        page.put(1, listed.len() + 3, text, PLAIN);
    }
    let y = rows + 2;
    if let Some(notice) = &app.notice {
        page.put(1, y, &cut(notice, page.width() - 2), BOLD);
    } else if folder.is_typing || !folder.narrow.text.is_empty() {
        let hidden = folder.entries.len().saturating_sub(listed.len());
        let end = page.put_right(y, &format!("hides {}", count(hidden)), QUIET);
        let room = end.saturating_sub(4);
        page.put(1, y, "/", BOLD);
        if folder.is_typing {
            folder.narrow.draw((2, y), room, |_| false, page);
        } else {
            page.put(2, y, &cut(&folder.narrow.text, room), PLAIN);
        }
    } else if folder.others > 0 {
        page.put(1, y, &counted(folder.others, "other file"), QUIET);
    }
    draw_about(folder, y + 1, page);
    if folder.is_typing {
        return page.keys(
            &[("Enter", "open"), ("↑↓", "move"), ("Esc", "show all")],
            "",
        );
    }
    let mut keys = vec![("↑↓", "move"), ("Enter", "open")];
    if !folder.narrow.text.is_empty() {
        keys.push(("Esc", "show all"));
    } else if app.has_back() {
        keys.push(("Esc", "back"));
    }
    keys.extend([
        ("←", "folder above"),
        ("/", "narrow"),
        ("?", "help"),
        ("q", "quit"),
    ]);
    page.keys(&keys, "");
}

fn draw_entry(entry: &Entry, y: usize, page: &mut Page<'_>) {
    let when = entry.changed.map(date).unwrap_or_default();
    let start = page.width().saturating_sub(28);
    let (name, style) = match entry.kind {
        Kind::File | Kind::Table => (entry.name.clone(), PLAIN),
        // With the slash it is a folder also without a color.
        _ => (format!("{}/", entry.name), FOLDER),
    };
    page.put(1, y, &cut_name(&name, start.saturating_sub(2)), style);
    page.put(page.width().saturating_sub(17), y, &when, QUIET);
    if matches!(entry.kind, Kind::File | Kind::Table) {
        page.put(start, y, &format!("{:>8}", size(entry.size)), PLAIN);
    }
}

/// What the header of the marked file says. Its place is always there, so that nothing jumps.
fn draw_about(folder: &Folder, y: usize, page: &mut Page<'_>) {
    let room = page.width() - 2;
    page.put(0, y, &"─".repeat(page.width()), QUIET);
    let Some(entry) = folder.marked() else {
        return;
    };
    let name = match entry.kind {
        Kind::Above => "The folder that holds this one".to_owned(),
        _ => entry.name.clone(),
    };
    page.put(1, y + 1, &cut_name(&name, room), BOLD);
    if entry.kind == Kind::Table {
        let text = "A table. Enter reads it and shows its columns before anything is sent.";
        page.put(1, y + 2, &cut(text, room), PLAIN);
    }
    let about = folder.about.as_ref().filter(|(of, _)| *of == entry.path);
    match about.map(|(_, about)| about) {
        Some(About::Known(view, peds)) => {
            let Some(about) = view.about() else { return };
            page.put(1, y + 2, &people(about, room), PLAIN);
            let mut said = build(about);
            if !peds.is_empty() {
                said = format!("{said}. Beside it: {}", peds.join(", "));
            }
            page.put(1, y + 3, &cut(&said, room), PLAIN);
        }
        Some(About::Reading(_)) => page.put(1, y + 2, "Reading its header…", QUIET),
        Some(About::Fault(fault)) => {
            for (line, text) in wrap(fault, room).iter().take(2).enumerate() {
                page.put(1, y + 2 + line, text, FAULT);
            }
        }
        None => {}
    }
}

fn build(about: &VcfAbout) -> String {
    let build = about.build.as_deref();
    build.map_or_else(|| "Its header names no genome build".to_owned(), clean)
}

/// The people in a file, as many as fit.
fn people(about: &VcfAbout, room: usize) -> String {
    let all = about.people.len();
    let mut said = match all {
        0 => return "Nobody’s genotypes, only variants".to_owned(),
        1 => "1 person: ".to_owned(),
        _ => format!("{} people: ", count(all)),
    };
    for (at, (name, role)) in about.people.iter().enumerate() {
        let role = role.map_or_else(String::new, |role| format!(" ({})", role.name()));
        let name = format!("{}{}{role}", if at > 0 { ", " } else { "" }, clean(name));
        let more = format!(", and {} more", count(all - at));
        // The last one needs no room for how many more there are.
        let after = if at + 1 == all { 0 } else { width(&more) };
        if width(&said) + width(&name) + after > room {
            if at == 0 {
                return cut(&(said + &name), room);
            }
            return said + &more;
        }
        said += &name;
    }
    said
}

/* ---------- The table ---------- */

/// The one number for how common a variant is.
pub(super) const FREQUENCY: &str = "gnomad_any_group_af";

/// How wide a column is, whatever stands in it, so that nothing jumps from page to page.
fn wide(column: &ViewColumn) -> usize {
    match column.name {
        "position" => 17,
        "ref" | "alt" => 9,
        "genotype" | "gq" | "allele_fraction" => 8,
        "depth" => 6,
        "pass" => 6,
        "quality" => 8,
        "gene" | FREQUENCY => 9,
        "hgvs_c" => 13,
        "protein" | "transcript" | "consequence" => 16,
        "clinvar" | "clinvar_tumor" | "clinvar_tumor_use" => 22,
        "hgvs_g" => 26,
        "id" => 12,
        "filter" => 8,
        // What a person has, and in how many reads.
        _ => 10,
    }
}

/// A column on the screen.
pub(super) struct Shown<'a> {
    /// Its place in a row's cells.
    pub(super) at: usize,
    column: &'a ViewColumn,
    x: usize,
    wide: usize,
}

/// The columns that fit, in their order.
pub(super) fn shown(file: &File, room: Room) -> Vec<Shown<'_>> {
    let (width, room) = (room.width, room.width.saturating_sub(1));
    let chosen = file.columns.all.iter().filter(|(_, is_shown)| *is_shown);
    let columns = file.view.columns();
    let columns: Vec<_> = chosen
        .filter_map(|(at, _)| Some((*at, columns.get(*at)?)))
        .collect();
    let kept = if file.columns.is_own {
        // Whoever chose wants the first ones.
        let mut used = 0;
        let fits = |(_, column): &(usize, &ViewColumn)| {
            used += wide(column) + 2;
            used <= room + 2
        };
        columns.into_iter().take_while(fits).collect()
    } else {
        fitting(&columns, room)
    };
    let used: usize = kept.iter().map(|(_, column)| wide(column) + 2).sum();
    let (mut x, mut left) = (1, width.saturating_sub(used));
    let place = |(at, column): (usize, &'_ ViewColumn)| {
        // Those with the longest words take what is left.
        let more = match column.name {
            "clinvar" => left.min(22),
            "filter" => left,
            _ => 0,
        };
        left -= more;
        let (start, wide) = (x, wide(column) + more);
        x += wide + 2;
        (at, start, wide)
    };
    let places: Vec<_> = kept.iter().copied().map(place).collect();
    let shown = |((at, x, wide), (_, column))| Shown {
        at,
        column,
        x,
        wide,
    };
    places.into_iter().zip(kept).map(shown).collect()
}

/// Those that fit if nobody chose. If the readings of all people fit, they come before the rest.
fn fitting<'a>(columns: &[(usize, &'a ViewColumn)], room: usize) -> Vec<(usize, &'a ViewColumn)> {
    let is_reads = |column: &ViewColumn| column.name == "reads";
    let looks_up = columns.iter().any(|(_, column)| column.looks_up());
    let has_people = columns.iter().any(|(_, column)| column.sample.is_some());
    // At first what decides whether a row matters, then the rest.
    let rank = |column: &ViewColumn| match column.name {
        "position" | "gene" | "hgvs_c" | "clinvar" | FREQUENCY => 0,
        // The change says the same.
        "ref" | "alt" => 10 * usize::from(looks_up),
        "consequence" if !has_people => 1,
        "genotype" | "depth" | "allele_fraction" => 2,
        "consequence" => 4,
        "reads" => 5,
        "pass" => 6,
        "gq" => 7,
        "quality" => 8,
        "filter" => 9,
        "id" => 11,
        _ if column.looks_up() => 12,
        // A person.
        _ => 3,
    };
    let mut ranks: Vec<_> = columns.iter().map(|(_, column)| rank(column)).collect();
    ranks.sort_unstable();
    ranks.dedup();
    let (mut kept, mut used) = (Vec::new(), 0);
    for wanted in ranks {
        let group = columns.iter().filter(|(_, one)| rank(one) == wanted);
        let group: Vec<_> = group.collect();
        let whole: usize = group.iter().map(|(_, one)| wide(one) + 2).sum();
        // The numbers of reads of some people alone would look as if the others had none.
        if group.iter().any(|(_, one)| is_reads(one)) && used + whole > room + 2 {
            continue;
        }
        for (at, column) in group {
            if used + wide(column) <= room {
                used += wide(column) + 2;
                kept.push((*at, *column));
            }
        }
    }
    kept.sort_by_key(|(at, _)| *at);
    kept
}

fn is_number(column: &ViewColumn) -> bool {
    let names = ["depth", "gq", "allele_fraction", "quality", FREQUENCY];
    names.contains(&column.name)
}

/// Whether this says that somebody doesn't have the variant, or that nobody knows.
fn is_nothing(text: &str) -> bool {
    let words = [
        "–",
        "None",
        "Ref",
        "0%",
        "Not read",
        "No genotype",
        "Not counted",
        "Looking up…",
        "Not looked up",
        "No answer",
        "Not seen",
        "Zero copies",
        "No record",
        "None found",
        "No classification",
    ];
    words.contains(&text) || text.starts_with("0 of ")
}

/// Such words stay in the background, and so does what is so for most rows.
fn cell_style(column: &ViewColumn, text: &str) -> Style {
    match (column.name, text) {
        ("pass", "False") => DOUBT,
        ("pass", _) => QUIET,
        (_, "No answer" | "Refused" | "Can’t be looked up") => DOUBT,
        ("clinvar", text) if text.starts_with("Pathogenic") || text.starts_with("Likely path") => {
            BOLD
        }
        _ if is_nothing(text) => QUIET,
        _ => PLAIN,
    }
}

fn draw_file(app: &App, file: &File, page: &mut Page<'_>) {
    let progress = file.view.progress();
    let mut said = counted(progress.results, "variant");
    if !file.view.filter().is_empty() {
        let all = counted(progress.variants, "variant");
        said = format!("{} of {all}", count(progress.results));
        if file.view.look_ups().rows > 0 {
            said += " so far";
        }
    }
    if file.is_reading && progress.bytes_read < progress.bytes_total {
        let part = 100 * progress.bytes_read / progress.bytes_total;
        said += &format!(", {part}% read");
    }
    let counts = notes::counts(file);
    if let Some(notes) = counts.filter(|notes| width(notes) + width(&said) + 16 < page.width()) {
        said = format!("{notes} · {said}");
    }
    page.title(&file.name, &said);
    draw_whose(file, page);
    let writing = match &file.panel {
        Some(Panel::Filter(writing)) => Some(writing),
        _ => None,
    };
    let mut y = 3;
    match writing {
        Some(writing) => {
            draw_writing(page.room(), file, writing, page);
            y += page.room().offers() + 1;
        }
        None if file.view.only_notes() => draw_only_notes(file, page),
        None if picture::is_picked(file) => picture::draw_choice(file, 2, page),
        None => draw_filter(file, page),
    }
    if writing.is_none() && file.panel.is_none() {
        picture::draw(file, y, page);
        y += file.picture.height(&file.view, page.room());
    }
    let columns = shown(file, page.room());
    let star = file.star_line(page.room());
    let end = if file.picture.is_alone(page.room()) {
        y - star
    } else {
        for shown in &columns {
            draw_heading(shown, file, y, page);
        }
        draw_rows(file, &columns, y + 2, page);
        y + 2 + file.page(page.room())
    };
    if let Some(noting) = &file.noting {
        return notes::draw(noting, end + star, page);
    }
    if let Some(typed) = &file.asks {
        return super::why::draw_asking(typed, end + star, page);
    }
    let starred = !file.picture.is_alone(page.room()) && has_star(file, &columns);
    let notice = below(app, file, &columns, page.room(), starred);
    let said = notice.map_or(0, |(text, style)| {
        page.put_up(end + star, star, &text, style)
    });
    let lines = wrap(&frequency_star(), page.width() - 2);
    // In a small window it needs the line of a notice too, and stands there again after that.
    if starred && lines.len() + said <= star + 1 {
        for (at, line) in lines.iter().enumerate() {
            page.put(1, end + at, line, QUIET);
        }
    }
    if file.is_gone {
        return page.keys(&gone_keys(file), "");
    }
    if let Some(writing) = writing {
        let keys = if writing.mark.is_some() {
            [("Enter", "take it"), ("↑↓", "move"), ("Esc", "as before")]
        } else {
            [("Enter", "done"), ("↓", "choose"), ("Esc", "as before")]
        };
        return page.keys(&keys, "");
    }
    if file.picture.mark.is_some() {
        return page.keys(&picture::keys(file), "");
    }
    let mut cursor = file.cursor;
    let top = cursor.fit(file.total(), file.page(page.room())).start;
    let row = file.rows.get(cursor.mark - top);
    let about = row.map_or_else(String::new, |row| format!("Row {}", count(row.row)));
    page.keys(&table_keys(file), &about);
}

/// The keys for a file that is another one now. The notes go along to that, or into a file.
fn gone_keys(file: &File) -> Vec<(&'static str, &'static str)> {
    let mut keys = vec![("Enter", "open it again")];
    if file.view.note_counts().variants > 0 {
        keys.push(("s", "save the notes"));
    }
    keys.extend([("Esc", "back"), ("q", "quit")]);
    keys
}

/// The keys that matter most stand first, because the others may have no room.
fn table_keys(file: &File) -> Vec<(&'static str, &'static str)> {
    if file.restore.is_some() {
        return vec![
            ("Esc", "restore filter"),
            ("Enter", "open"),
            ("f", "filter"),
            ("?", "help"),
        ];
    }
    let mut keys = vec![("Enter", "open")];
    let home = file.picture.circles.as_ref().map(|one| one.home);
    if picture::is_picked(file) {
        keys.push(("Esc", "show all"));
    }
    if has_people(file) && file.view.rings().is_empty() {
        keys.push(("w", "who is who"));
    }
    if home.is_some() {
        keys.extend(picture::digits(file).map(|digits| (digits, "choose")));
        keys.push(("Tab", "more"));
    }
    if home.is_none() && !file.view.rings().is_empty() {
        keys.push(("v", "who carries what"));
    }
    keys.extend([("f", "filter"), ("n", "note"), ("s", "save")]);
    if !picture::is_picked(file) {
        keys.push(("Esc", "back"));
    }
    if home.is_none() {
        keys.push(("o", "sort"));
    }
    keys.extend([
        ("?", "help"),
        ("q", "quit"),
        ("c", "columns"),
        ("/", "row, place or gene"),
        ("y", "command"),
    ]);
    if home.is_some() {
        keys.push(("v", "hide the circles"));
    }
    keys
}

/* ---------- The filter ---------- */

const FILTER: &str = "Filter";
/// Where the text of a filter starts.
const TEXT: usize = 9;

/// The filter while only its rows with a note are listed.
fn draw_only_notes(file: &File, page: &mut Page<'_>) {
    let end = page.put_right(2, "N shows the others too", QUIET);
    let text = match file.view.filter() {
        "" => "Only rows with a note".to_owned(),
        filter => format!("Only rows with a note, of {filter}"),
    };
    page.put(1, 2, &cut(&text, end.saturating_sub(3)), BOLD);
}

fn draw_filter(file: &File, page: &mut Page<'_>) {
    let filter = file.view.filter();
    if filter.is_empty() {
        if file.view.about().is_some() {
            page.put(1, 2, "No filter. f adds one.", QUIET);
        }
        return;
    }
    let end = page.put_right(2, "f changes it, x clears it", QUIET);
    page.put(1, 2, FILTER, QUIET);
    page.put(TEXT, 2, &cut(filter, end.saturating_sub(TEXT + 2)), PLAIN);
}

/// The text that somebody writes, what is wrong with it, and what can come next.
fn draw_writing(room: Room, file: &File, writing: &Writing, page: &mut Page<'_>) {
    page.put(1, 2, FILTER, QUIET);
    let mistake = writing.mistake();
    let is_wrong = |letter: usize| {
        mistake
            .is_some_and(|fault| letter >= fault.position && letter < fault.position + fault.length)
    };
    let wide = page.width().saturating_sub(TEXT + 2);
    writing.line.draw((TEXT, 2), wide, is_wrong, page);
    let mut lines = Vec::new();
    if let Some(fault) = mistake {
        let mut says = fault.message.clone();
        if file.view.look_ups().address.is_none() && VcfView::needs_look_ups(&writing.line.text) {
            says += " Enter asks about that.";
        }
        lines = wrap(&says, page.width() - 2);
    }
    let offers = writing.offers.as_ref();
    let reading = file
        .view
        .filter_reading()
        .filter(|_| writing.fault.is_none());
    if let Some(first) = lines.first() {
        page.put(1, 3, first, FAULT);
    } else if let Some(reading) = reading {
        let text = format!("Read as {reading}");
        page.put(1, 3, &cut(&text, page.width() - 2), QUIET);
    } else if let Some(offers) = offers.filter(|offers| !offers.about.is_empty()) {
        page.put(1, 3, &cut(&offers.about, page.width() - 2), QUIET);
    } else if offers.is_some_and(|offers| offers.is_counting) {
        page.put(1, 3, "Counting what the file has…", QUIET);
    }
    let total = writing.total(&file.view);
    let is_free = lines.is_empty() && reading.is_none();
    if total > room.offers() && is_free && offers.is_none_or(|offers| offers.about.is_empty()) {
        let text = format!("{} choices. Letters find one, ↓ shows more.", count(total));
        page.put(1, 3, &cut(&text, page.width() - 2), QUIET);
    }
    for (y, line) in lines.iter().enumerate().skip(1).take(room.offers()) {
        if total == 0 {
            page.put(1, y + 3, line, FAULT);
        }
    }
    draw_offers(room, file, writing, total, page);
}

fn draw_offers(room: Room, file: &File, writing: &Writing, total: usize, page: &mut Page<'_>) {
    let is_off = file.view.look_ups().address.is_none();
    let offers = writing.offers.iter().flat_map(|offers| &offers.list);
    let mut lines: Vec<(String, String, Style)> = offers
        .map(|offer| {
            let says = match offer.count {
                Some(number) => counted(number, "variant"),
                None if offer.looks_up && is_off => format!("Looked up. {}", offer.says),
                None => offer.says.clone(),
            };
            let style = if offer.looks_up && is_off {
                QUIET
            } else {
                PLAIN
            };
            (offer.text.clone(), says, style)
        })
        .collect();
    let conditions = writing.conditions(&file.view).into_iter();
    lines.extend(conditions.map(|says| ("Take out".to_owned(), says.to_owned(), PLAIN)));
    let longest = lines.iter().map(|(text, ..)| width(&clean(text))).max();
    let says = lines.iter().map(|(_, says, _)| width(says)).max();
    let most = page.width().saturating_sub(says.unwrap_or(0) + 6);
    let wide = longest.unwrap_or(0).clamp(8, most.max(page.width() / 3));
    let mut cursor = writing.mark.unwrap_or_default();
    for (y, at) in cursor.fit(total, room.offers()).enumerate() {
        let Some((text, says, style)) = lines.get(at) else {
            continue;
        };
        page.put(3, y + 4, &cut(text, wide), *style);
        let x = 3 + wide + 2;
        page.put(x, y + 4, &cut(says, page.width() - x - 1), QUIET);
        if writing.mark.is_some_and(|cursor| cursor.mark == at) {
            page.mark(y + 4);
        }
    }
}

/* ---------- The columns ---------- */

fn draw_columns(app: &App, file: &File, page: &mut Page<'_>) {
    page.title("Columns", &file.name);
    let text = "What isn’t in the table stands in an opened row.";
    page.put(1, 1, text, QUIET);
    let Some(Panel::Columns(cursor)) = &file.panel else {
        return;
    };
    let shown = shown(file, page.room());
    let columns = file.view.columns();
    let mut cursor = *cursor;
    let lines = cursor.fit(file.columns.all.len(), page.room().text());
    for (y, at) in lines.enumerate() {
        let Some((place, is_on)) = file.columns.all.get(at) else {
            continue;
        };
        let Some(column) = columns.get(*place) else {
            continue;
        };
        let mut name = column.label.clone();
        if let Some(sample) = &column.sample {
            name = format!("{name}, {sample}");
        } else if let Some(person) = place.checked_sub(1).and_then(|before| columns.get(before))
            && person.sample.is_some()
        {
            // The heading stands beside the person's.
            name = format!("{}: {}", person.label, name.to_lowercase());
        }
        let is_there = shown.iter().any(|one| one.at == *place);
        let sign = if *is_on { "[x]" } else { "[ ]" };
        let says = if *is_on && !is_there { "No room" } else { "" };
        let style = if is_there { PLAIN } else { QUIET };
        page.put(1, y + 2, sign, style);
        page.put(5, y + 2, &cut(&name, 30), style);
        page.put(37, y + 2, says, QUIET);
        if at == cursor.mark {
            page.mark(y + 2);
        }
    }
    if let Some(notice) = &app.notice {
        page.put(1, page.room().text() + 2, notice, BOLD);
    } else if !columns.iter().any(ViewColumn::looks_up) {
        let text = "Genes, ClinVar, frequencies and more have to be looked up. l does that.";
        page.put(1, page.room().text() + 2, text, QUIET);
    }
    page.keys(
        &[
            ("Space", "show or hide"),
            ("← →", "move it"),
            ("r", "as at first"),
            ("Esc", "done"),
        ],
        "",
    );
}

/* ---------- The command ---------- */

fn draw_command(command: Result<&str, &String>, address: Option<&str>, page: &mut Page<'_>) {
    page.title("The command for these rows", "");
    let room = page.width() - 2;
    let mut y = 2;
    match command {
        Ok(command) => {
            // From the first column on, so that only the command is marked with the mouse.
            for line in shell_lines(command, page.width()) {
                page.put(0, y, &line, BOLD);
                y += 1;
            }
            let sends = match address {
                Some(address) => format!("It looks variants up at {address}, as you do here."),
                None => "It sends nothing. Leave out --no-lookup to add genes, ClinVar and more."
                    .to_owned(),
            };
            let about = [
                "If your terminal allows it, the command is in the clipboard now.",
                sends.as_str(),
            ];
            for line in about.iter().flat_map(|text| wrap(text, room)) {
                y += 1;
                page.put(1, y, &line, QUIET);
            }
        }
        Err(fault) => {
            for line in wrap(fault, room) {
                page.put(1, y, &line, FAULT);
                y += 1;
            }
        }
    }
    page.keys(&[("Esc", "back")], "");
}

/// A command in lines that a shell takes as one again. A quoted text that goes on in the next line
/// ends in this one.
fn shell_lines(command: &str, room: usize) -> Vec<String> {
    let signs = signs(command);
    let (mut lines, mut rest, mut is_quoted) = (Vec::new(), signs.as_slice(), false);
    while !rest.is_empty() {
        let mut line = String::from(if is_quoted { "'" } else { "" });
        let fits = take(rest.iter(), room.saturating_sub(3)).len().max(1);
        let is_last = fits == rest.len();
        let space = rest.iter().take(fits).rposition(|(sign, _)| sign == " ");
        let end = if is_last {
            fits
        } else {
            space.map_or(fits, |at| at + 1)
        };
        let (part, others) = rest.split_at(end);
        let mut before = "";
        for (sign, _) in part {
            is_quoted ^= sign == "'" && (is_quoted || before != "\\");
            before = sign;
            line.push_str(sign);
        }
        if !is_last {
            line.push_str(if is_quoted { "'\\" } else { "\\" });
        }
        lines.push(line);
        rest = others;
    }
    lines
}

/* ---------- What stands in the table ---------- */

/// The second line: the genome build, and whose values these are.
fn draw_whose(file: &File, page: &mut Page<'_>) {
    let Some(about) = file.view.about() else {
        return page.put(
            1,
            1,
            if file.fault.is_some() {
                ""
            } else {
                "Reading its header…"
            },
            QUIET,
        );
    };
    let whose = match (file.view.sample(), about.people.len()) {
        (None, 0) => String::new(),
        (None, _) => {
            let by = roles::sources(&file.view).unwrap_or_default();
            format!(" · who is who by {by}")
        }
        (Some(name), 1) => format!(" · {name}"),
        (Some(name), all) => {
            let all = count(all);
            format!(" · {name}, one of {all} people")
        }
    };
    let text = format!("{}{whose}", build(about));
    let looks = file.view.look_ups();
    let where_to = match (looks.address, looks.clinvar) {
        _ if looks.now == LookingUp::Off => "l looks variants up".to_owned(),
        (Some(address), Some(month)) => format!("ClinVar {month} from {address}"),
        (address, _) => address.unwrap_or_default(),
    };
    let end = page.put_right(1, &where_to, QUIET);
    page.put(1, 1, &cut(&text, end.saturating_sub(3)), QUIET);
}

/// Two lines: a long name in both, a person's role over the sample, or a short name in the second.
fn draw_heading(shown: &Shown<'_>, file: &File, y: usize, page: &mut Page<'_>) {
    let (column, x, room) = (shown.column, shown.x, shown.wide);
    let style = if shown.at == file.column {
        PLAIN.add_modifier(Modifier::UNDERLINED)
    } else {
        QUIET
    };
    let label = column.label.as_str();
    let (first, second) = match (&column.sample, label.split_once(' ')) {
        (Some(sample), _) => (label, sample.as_str()),
        (None, Some(parts)) if width(label) > room => parts,
        _ => ("", label),
    };
    for (y, text) in [(y, first), (y + 1, second)] {
        let text = cut(text, room);
        let start = if is_number(column) {
            x + room - width(&text)
        } else {
            x
        };
        page.put(start, y, &text, style);
        // Behind the last line of the label, where there is always a gap.
        if text == second
            && let Some((_, is_down)) = file.view.sorted().filter(|(at, _)| *at == shown.at)
        {
            let sign = if is_down { "▼" } else { "▲" };
            page.put(start + width(&text), y, sign, PLAIN);
        }
    }
}

fn draw_rows(file: &File, columns: &[Shown<'_>], top: usize, page: &mut Page<'_>) {
    let mut cursor = file.cursor;
    let shown = cursor.fit(file.total(), file.page(page.room()));
    let is_away = matches!(file.panel, Some(Panel::Filter(_))) || file.picture.mark.is_some();
    for (y, at) in shown.enumerate() {
        match file.rows.get(y) {
            Some(row) => draw_row(row, columns, y + top, page),
            None => page.put(1, y + top, "…", QUIET),
        }
        if file.rows.get(y).is_some_and(|row| !row.note.is_empty()) {
            page.put(0, y + top, "•", BOLD);
        }
        // While the keys go to a list, the marked line is there.
        if at == cursor.mark && !is_away {
            page.mark(y + top);
        }
    }
}

fn draw_row(row: &ViewRow, columns: &[Shown<'_>], y: usize, page: &mut Page<'_>) {
    // ClinVar's column says why nothing is there, or else the first one that needs a lookup.
    let says = columns.iter().find(|one| one.column.name == "clinvar");
    let says = says.or_else(|| columns.iter().find(|one| one.column.looks_up()));
    let says = says.map(|one| one.at);
    let said = |shown: &Shown<'_>| {
        let text = row.cells.get(shown.at)?;
        Some(match row.state {
            Some(state) if says == Some(shown.at) && text == "–" => state,
            _ => text,
        })
    };
    // How much more room the frequency needs. Without its end nobody could tell what it says, so it
    // starts in the column before it.
    let more = |shown: &Shown<'_>| match said(shown) {
        Some(text) if shown.column.name == FREQUENCY => width(text).saturating_sub(shown.wide),
        _ => 0,
    };
    for (at, shown) in columns.iter().enumerate() {
        let Some(text) = said(shown) else {
            continue;
        };
        let own = if at == 0 { 0 } else { more(shown) };
        // One of the two columns between them can go.
        let next = columns.get(at + 1).map_or(0, more).saturating_sub(1);
        let said = cut(text, (shown.wide + own).saturating_sub(next));
        let start = if is_number(shown.column) {
            shown.x + shown.wide - width(&said)
        } else {
            shown.x
        };
        page.put(start, y, &said, cell_style(shown.column, text));
    }
}

/// Whether a frequency on the screen has a star that has to be explained.
fn has_star(file: &File, columns: &[Shown<'_>]) -> bool {
    let frequency = columns.iter().find(|one| one.column.name == FREQUENCY);
    frequency.is_some_and(|one| {
        let mut cells = file.rows.iter().filter_map(|row| row.cells.get(one.at));
        cells.any(|cell| cell.ends_with('*'))
    })
}

/// The line under the table, for what matters most now.
fn below(
    app: &App,
    file: &File,
    shown: &[Shown<'_>],
    room: Room,
    starred: bool,
) -> Option<(String, Style)> {
    if let Some(notice) = &app.notice {
        return Some((notice.clone(), BOLD));
    }
    if let Some(fault) = &file.fault {
        let brings = match file.view.note_counts().unsaved {
            0 => "",
            _ => " Your notes go along.",
        };
        let brings = if file.is_gone { brings } else { "" };
        return Some((format!("{fault}{brings}"), FAULT));
    }
    match file.goal {
        Some(Goal::End) => {
            return Some(("Reading to the end. Esc stops waiting.".to_owned(), BOLD));
        }
        Some(Goal::Back(_)) | None => {}
    }
    if let Some(about) = picture::about(file) {
        return Some((about.to_owned(), PLAIN));
    }
    let looks = file.view.look_ups();
    if let Some(said) = looking_up(file, &looks) {
        return Some(said);
    }
    let progress = file.view.progress();
    let sorted = file.view.sorted();
    let label = sorted.and_then(|(at, _)| file.view.columns().get(at));
    let label = label.map_or_else(String::new, |column| column.label.to_lowercase());
    if sorted.is_some() && !progress.done {
        return Some((format!("Sorting by {label}…"), BOLD));
    }
    let row = file.marked_row().filter(|row| !row.note.is_empty());
    if let Some(row) = row.filter(|_| file.picture.mark.is_none()) {
        return Some((format!("• {}", row.note.replace('\n', "↵")), PLAIN));
    }
    if let Some(text) = missed(file) {
        return Some((text, DOUBT));
    }
    if !file.is_reading && file.total() == 0 {
        let text = match file.view.filter() {
            _ if file.view.only_notes() => "No row with a note is among these.",
            "" => "There is no variant in this file.",
            _ if picture::is_picked(file) => "No variant is in what you chose.",
            _ => "No variant meets this filter.",
        };
        return Some((text.to_owned(), PLAIN));
    }
    if file.picture.is_alone(room) {
        return None;
    }
    if sorted.is_some_and(|(at, _)| !shown.iter().any(|one| one.at == at)) {
        let text = format!("Sorted by {label}, which isn’t in the table.");
        return Some((text, QUIET));
    }
    let hidden = file.view.columns().len() - shown.len();
    let text = format!("Open a row for {}.", counted(hidden, "more column"));
    (hidden > 0 && !starred).then_some((text, QUIET))
}

/// The variants and lines that aren't in the table though they might belong there.
fn missed(file: &File) -> Option<String> {
    let progress = file.view.progress();
    let mut said = Vec::new();
    let failed = progress.failed + file.view.look_ups().failed;
    if failed > 0 {
        let failed = counted(failed, "variant");
        said.push(format!("{failed} got no answer. l asks again."));
    } else if file.lacks_answers() {
        said.push("Some rows got no answer. l asks again.".to_owned());
    } else if progress.unknown > 0 {
        let lack = match progress.unknown {
            1 => "lacks a value that the filter asks for.",
            _ => "lack a value that the filter asks for.",
        };
        if progress.results == 0 {
            said.push("No variant meets this filter.".to_owned());
        }
        said.push(format!("{} {lack}", counted(progress.unknown, "variant")));
    }
    let bad = file.view.unreadable();
    if let Some(first) = bad.first.first() {
        let lines = match bad.count {
            1 => "1 line isn’t shown".to_owned(),
            count => format!("{count} lines aren’t shown"),
        };
        said.push(format!("{lines}. Line {}: {}", first.line, first.reason));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/* ---------- One variant ---------- */

/// Pieces of one line, each with its column.
pub(super) type Line = Vec<(usize, String, Style)>;

/// `start` is the column of what stands beside the name.
pub(super) fn fact(name: &str, says: &str, start: usize, room: usize) -> Vec<Line> {
    let mut lines: Vec<Line> = wrap(says, room.saturating_sub(start))
        .into_iter()
        .map(|text| vec![(start, text, PLAIN)])
        .collect();
    if let Some(first) = lines.first_mut() {
        first.insert(0, (1, name.to_owned(), QUIET));
    }
    lines
}

/// Everything about a variant, as lines that can be scrolled.
pub(super) fn whole(open: &Whole, view: &VcfView, room: Room) -> Vec<Line> {
    let Some(variant) = &open.variant else {
        return Vec::new();
    };
    let room = room.width.saturating_sub(1);
    let label = |name: &str| {
        let mut all = view.columns().iter();
        let found = all.find(|column| column.name == name);
        found.map_or_else(String::new, |column| column.label.clone())
    };
    let heading = |text: &str| vec![(1, text.to_owned(), BOLD)];
    let mut lines = open
        .record
        .as_ref()
        .map_or_else(Vec::new, |one| record(one, room));
    // Under what the service says, everything stands in its two columns.
    let start = if lines.is_empty() { 20 } else { RECORD };
    if !open.note.is_empty() {
        let mut note = vec![heading("Your note")];
        let text = open.note.lines().flat_map(|line| wrap(line, room - 1));
        note.extend(text.map(|text| vec![(1, text, PLAIN)]));
        note.push(Vec::new());
        lines.splice(0..0, note);
    }
    lines.push(heading("In this file"));
    for (name, says) in [
        ("position", &variant.place),
        ("ref", &variant.reference),
        ("alt", &variant.alternate),
        ("id", &variant.id),
        ("quality", &variant.quality),
        ("pass", &variant.passed),
    ] {
        lines.extend(fact(&label(name), says, start, room));
    }
    for (at, (name, meaning)) in variant.filters.iter().enumerate() {
        let says = match meaning {
            Some(meaning) => format!("{name}: {meaning}"),
            None if name == "PASS" => name.clone(),
            None => format!("{name}, which the header doesn’t explain"),
        };
        let label = if at == 0 {
            label("filter")
        } else {
            String::new()
        };
        lines.extend(fact(&label, &says, start, room));
    }
    if !variant.people.is_empty() {
        let mut people = vec![heading("Who has it")];
        people.extend(who(&variant.people, room));
        for text in variant.note.iter().flat_map(|note| wrap(note, room - 1)) {
            people.push(vec![(1, text, PLAIN)]);
        }
        if variant.people.len() > 1 && variant.people.iter().any(|p| p.role.is_some()) {
            people.push(Vec::new());
            lines.splice(0..0, people);
        } else {
            lines.push(Vec::new());
            lines.extend(people);
        }
    }
    lines.extend([Vec::new(), heading("Its line in the file")]);
    let shown: String = variant.line.chars().take(LONGEST).collect();
    lines.extend(
        wrap(&shown, room - 1)
            .into_iter()
            .map(|text| vec![(1, text, PLAIN)]),
    );
    if shown.len() < variant.line.len() {
        lines.push(vec![(
            1,
            "The rest of the line is too long to show.".to_owned(),
            QUIET,
        )]);
    }
    lines
}

/// Where the facts of a record stand, behind the longest name of a group.
const RECORD: usize = 25;

/// What the service says about the variant.
fn record(record: &Record, room: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    for text in record.without.iter().flat_map(|why| wrap(why, room - 1)) {
        lines.push(vec![(1, text, PLAIN)]);
    }
    if !lines.is_empty() {
        lines.push(Vec::new());
    }
    for part in &record.parts {
        lines.push(vec![(1, cut(&part.title, room - 1), BOLD)]);
        for (label, says) in &part.facts {
            if label.is_empty() {
                let text = wrap(says, room - 1).into_iter();
                lines.extend(text.map(|text| vec![(1, text, PLAIN)]));
            } else {
                lines.extend(fact(label, says, RECORD, room));
            }
        }
        lines.push(Vec::new());
    }
    lines
}

/// What each person has. Families, tumors and people without a role have headings of their own.
fn who(people: &[PersonInFile], room: usize) -> Vec<Line> {
    let is_tumor = |role| matches!(role, Role::Tumor | Role::Normal);
    let longest = people.iter().map(|person| width(&clean(&person.sample)));
    // The rest needs 56 columns.
    let wide = longest
        .max()
        .unwrap_or(0)
        .clamp(6, room.saturating_sub(66).clamp(12, 40));
    let kind = |person: &PersonInFile| person.role.map(is_tumor);
    let (mut lines, mut before) = (Vec::new(), None);
    for person in people {
        if before != Some(kind(person)) {
            before = Some(kind(person));
            let headings = match kind(person) {
                Some(true) => ["Share", "Reads", "Caller’s share", ""],
                Some(false) => ["Copies", "Reads", "Quality", ""],
                None => ["Genotype", "Reads", "Genotype quality", "Allele fraction"],
            };
            lines.push(columns("", headings.map(str::to_owned), wide, QUIET));
        }
        let role = person.role.map_or("", |role| match role {
            Role::Child => "Child",
            Role::Father => "Father",
            Role::Mother => "Mother",
            Role::Tumor => "Tumor",
            Role::Normal => "Normal",
        });
        let last = match kind(person) {
            Some(true) => [person.caller_share.clone(), String::new()],
            Some(false) => [person.quality.clone(), String::new()],
            None => [person.quality.clone(), person.share.clone()],
        };
        let [third, fourth] = last;
        let cells = [person.has.clone(), person.reads.clone(), third, fourth];
        let style = if is_nothing(&person.has) {
            QUIET
        } else {
            PLAIN
        };
        let mut line = columns(role, cells, wide, style);
        line.push((9, cut(&person.sample, wide), PLAIN));
        lines.push(line);
    }
    // Without a role nothing stands before the name.
    if people.iter().all(|person| person.role.is_none()) {
        for piece in lines.iter_mut().flatten().filter(|(x, _, _)| *x > 1) {
            piece.0 -= 8;
        }
    }
    lines
}

fn columns(role: &str, cells: [String; 4], wide: usize, style: Style) -> Line {
    let start = 9 + wide + 2;
    let places = [start, start + 14, start + 28, start + 46];
    let cells = places
        .into_iter()
        .zip(cells)
        .map(|(x, text)| (x, text, style));
    [(1, role.to_owned(), QUIET)]
        .into_iter()
        .chain(cells)
        .collect()
}

fn draw_variant(app: &App, file: &File, page: &mut Page<'_>) {
    let Some(open) = &file.whole else { return };
    let variant = open.variant.as_ref();
    let title = variant.map_or_else(
        || "Reading it from the file…".to_owned(),
        |variant| {
            let short = |allele: &str| cut(allele, (page.width() / 5).min(20));
            let (reference, alternate) = (&variant.reference, &variant.alternate);
            format!(
                "{} {}>{}",
                variant.place,
                short(reference),
                short(alternate)
            )
        },
    );
    let row = variant.map_or_else(String::new, |one| format!(", row {}", count(one.row)));
    let name = cut_name(&file.name, page.width() / 3);
    page.title(&title, &format!("{name}{row}"));
    let lines = whole(open, &file.view, page.room());
    let rows = page.room().text();
    for (y, line) in lines.iter().skip(open.scroll).take(rows).enumerate() {
        for (x, text, style) in line {
            page.put(*x, y + 2, text, *style);
        }
    }
    let (y, free) = (rows + 2, rows.saturating_sub(lines.len()));
    let about = if lines.len() > rows {
        let last = lines.len().min(open.scroll + rows);
        format!(
            "{} to {} of {}",
            open.scroll + 1,
            count(last),
            count(lines.len())
        )
    } else {
        String::new()
    };
    if let Some(noting) = &file.noting {
        return notes::draw(noting, y, page);
    }
    let looks = file.view.look_ups();
    if let Some(fault) = &file.fault {
        page.put_up(y, free, fault, FAULT);
    } else if let Some(notice) = &app.notice {
        page.put_up(y, free, notice, BOLD);
    } else if looks.now == LookingUp::Off {
        let text = "ClinVar, frequency and names have to be looked up. l does that.";
        page.put(1, y, text, QUIET);
    } else if looks.now == LookingUp::Silent
        && let Some((text, style)) = looking_up(file, &looks)
    {
        page.put_up(y, free, &text, style);
    }
    if file.is_gone {
        return page.keys(&gone_keys(file), "");
    }
    page.keys(
        &[
            ("← →", "other variants"),
            ("Esc", "back"),
            ("n", "note"),
            ("↑↓", "scroll"),
            ("?", "help"),
            ("q", "quit"),
        ],
        &about,
    );
}
