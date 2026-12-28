//! What the viewer knows, and what each key does to it. Nothing here draws or touches a terminal.

use super::chosen::Chosen;
use super::draw::{self, FREQUENCY, Room};
use super::folder::{About, Folder, Kind};
use super::notes::{self, Noting};
use super::picture::{self, Led, Picture};
use super::saving::{self, Save};
use super::service::{Service, needs_build};
use super::table::Table;
use super::who::{self as roles, Told, Who};
use super::writing::{After, Writing};
use hgvs_sh::{
    Client, LookingUp, PedFile, Roles, Selection, VcfError, VcfView, ViewRow, shown_path,
    vcf::{InFile, Record, ViewColumn},
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// One go at reading. No key waits longer than this and the drawing.
const SLICE: Duration = Duration::from_millis(5);
/// How long the screen may wait for what a key asked for, before it is drawn without.
const PATIENCE: Duration = Duration::from_millis(20);

/// The marked line of a list, and the first one on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cursor {
    pub(super) mark: usize,
    pub(super) top: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Move {
    Up,
    Down,
    PageUp,
    PageDown,
    Start,
    End,
}

impl Move {
    pub(super) fn of(code: KeyCode, is_typing: bool) -> Option<Self> {
        Some(match code {
            KeyCode::Up => Self::Up,
            KeyCode::Down => Self::Down,
            KeyCode::PageUp => Self::PageUp,
            KeyCode::PageDown => Self::PageDown,
            KeyCode::Home => Self::Start,
            KeyCode::End => Self::End,
            KeyCode::Char('k') if !is_typing => Self::Up,
            KeyCode::Char('j') if !is_typing => Self::Down,
            KeyCode::Char('g') if !is_typing => Self::Start,
            KeyCode::Char('G') if !is_typing => Self::End,
            _ => return None,
        })
    }

    fn from(self, at: usize, page: usize) -> usize {
        match self {
            Self::Up => at.saturating_sub(1),
            Self::Down => at.saturating_add(1),
            Self::PageUp => at.saturating_sub(page),
            Self::PageDown => at.saturating_add(page),
            Self::Start => 0,
            Self::End => usize::MAX,
        }
    }
}

impl Cursor {
    pub(super) fn go(&mut self, way: Move, page: usize) {
        self.mark = way.from(self.mark, page);
        // A page turns as a whole, so that the mark stays where the eye is.
        if matches!(way, Move::PageUp | Move::PageDown) {
            self.top = way.from(self.top, page);
        }
    }

    /// Keep the mark in the list and on the screen.
    pub(super) fn fit(&mut self, total: usize, page: usize) -> Range<usize> {
        let page = page.max(1);
        self.mark = self.mark.min(total.saturating_sub(1));
        let lowest = (self.mark + 1).saturating_sub(page);
        self.top = self.top.clamp(lowest, self.mark);
        self.top = self.top.min(total.saturating_sub(page));
        self.top..total.min(self.top + page)
    }
}

/// Where somebody wants to go, once the file is read as far as that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goal {
    End,
    /// Where one was before something was chosen.
    Back(Cursor),
}

impl Goal {
    fn is_back(self) -> bool {
        matches!(self, Self::Back(_))
    }
}

/// What the table shows, and where in it one is. Every way back leads to one of these.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Place {
    selection: Selection,
    cursor: Cursor,
}

impl Place {
    pub(super) fn selection(&self) -> &Selection {
        &self.selection
    }
}

/// One variant in full.
#[derive(Debug, Default)]
pub(super) struct Whole {
    pub(super) scroll: usize,
    /// None while it is read from the file.
    pub(super) variant: Option<InFile>,
    /// What the service says about it. None if nothing is looked up.
    pub(super) record: Option<Record>,
    pub(super) note: String,
}

/// What stands over the table, or in its place.
#[derive(Debug)]
pub(super) enum Panel {
    Why(Box<super::why::Why>),
    Filter(Box<Writing>),
    /// The list of the columns.
    Columns(Cursor),
    /// Who is who.
    Who(Box<Who>),
    /// The line for a shell, or why there is none.
    Command(Result<String, String>),
    /// What to save, and where.
    Save(Box<Save>),
}

/// What somebody asked of a file. It outlasts a look into another one.
#[derive(Clone, Debug, Default)]
struct Asked {
    /// Who is who, and the PED file that says so.
    who: (Roles, Option<PedFile>),
    selection: Selection,
    columns: Chosen,
}

#[derive(Debug)]
pub(super) struct File {
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) view: VcfView,
    pub(super) cursor: Cursor,
    pub(super) goal: Option<Goal>,
    pub(super) restore: Option<Place>,
    /// A row, place or gene while somebody types it.
    pub(super) asks: Option<String>,
    /// The lines on the screen, from the top of the cursor on, as far as they are read.
    pub(super) rows: Vec<ViewRow>,
    pub(super) panel: Option<Panel>,
    /// The note that somebody writes. It stands over everything else, so that nothing takes it away.
    pub(super) noting: Option<Noting>,
    pub(super) picture: Picture,
    pub(super) columns: Chosen,
    /// The package's list that they are chosen from.
    known: Vec<ViewColumn>,
    /// The service, until the header is read.
    client: Option<Client>,
    /// The marked column, by its place in the package's list.
    pub(super) column: usize,
    /// The filter that `x` brings back.
    cleared: String,
    /// What was asked when the file was open before, until its header is read.
    earlier: Option<Asked>,
    pub(super) whole: Option<Whole>,
    pub(super) is_reading: bool,
    /// Why it couldn't be read further.
    pub(super) fault: Option<String>,
    /// It changed while it was open, so what it showed is no longer in it.
    pub(super) is_gone: bool,
}

impl File {
    fn new(
        path: PathBuf,
        mut view: VcfView,
        earlier: Option<Asked>,
        client: Option<Client>,
    ) -> Self {
        if let Some(Asked {
            who: (roles, ped), ..
        }) = &earlier
        {
            // The file may have changed since, and then the header alone counts.
            let _ = view.say_who(roles.clone(), ped.clone());
        }
        let name = path.file_name().map(Path::new).unwrap_or(&path);
        Self {
            name: shown_path(name),
            path,
            cursor: Cursor::default(),
            goal: None,
            asks: None,
            restore: None,
            rows: Vec::new(),
            panel: None,
            noting: None,
            picture: Picture::default(),
            columns: Chosen::default(),
            known: Vec::new(),
            client,
            column: 0,
            cleared: String::new(),
            earlier,
            whole: None,
            is_reading: true,
            fault: None,
            is_gone: false,
            view,
        }
    }

    /// Once the header is read: look variants up if somebody said yes to that. Then have the columns
    /// that there are, and ask what was asked when the file was open before.
    fn meet(&mut self, notice: &mut Option<String>) {
        if self.view.about().is_none() {
            return;
        }
        if let Some(client) = self.client.take()
            && let Err(error) = self.view.look_up(&client)
        {
            *notice = Some(if needs_build(&error) {
                "The header names no genome build, so nothing is looked up. l asks for it.".into()
            } else {
                error.to_string()
            });
        }
        if self.known != self.view.columns() {
            let now = self.view.columns();
            let follow = |at: usize| {
                let marked = self.known.get(at);
                now.iter().position(|one| Some(one) == marked)
            };
            self.column = follow(self.column).unwrap_or(0);
            let columns = self.columns.follow(&self.known, now);
            if let Some(Panel::Columns(cursor)) = &mut self.panel {
                let marked = self.columns.all.get(cursor.mark);
                let marked = marked.and_then(|(at, _)| follow(*at));
                let mut all = columns.all.iter();
                cursor.mark = all.position(|(at, _)| Some(*at) == marked).unwrap_or(0);
            }
            self.columns = columns;
            self.known = now.to_vec();
        }
        // What the service has decides which columns there are.
        if self.view.look_ups().now != LookingUp::Starting {
            self.ask_again(notice);
        }
    }

    /// The file may have changed since, and then what doesn't fit is left out.
    fn ask_again(&mut self, notice: &mut Option<String>) {
        let Some(earlier) = self.earlier.take() else {
            return;
        };
        self.view.select(&earlier.selection);
        if earlier.columns.all.len() == self.known.len() {
            self.columns = earlier.columns;
        }
        if let Some(says) = roles::changed(&self.view) {
            *notice = Some(says);
        }
        self.is_reading = true;
    }

    /// Where one is now.
    pub(super) fn place(&self) -> Place {
        Place {
            selection: self.view.selection(),
            cursor: self.cursor,
        }
    }

    /// Show again what stood there then, with the same row marked.
    pub(super) fn go_back(&mut self, place: &Place) {
        if self.view.selection() != place.selection {
            self.view.select(&place.selection);
            self.restart();
            self.is_reading = true;
        }
        self.goal = Some(Goal::Back(place.cursor));
    }

    fn asked(&self) -> Asked {
        let (roles, ped) = self.view.said_who();
        Asked {
            who: (roles.clone(), ped.cloned()),
            selection: self.view.selection(),
            columns: self.columns.clone(),
        }
    }

    /// The row that is marked, or open.
    pub(super) fn marked_row(&self) -> Option<&ViewRow> {
        self.rows
            .get(self.cursor.mark.checked_sub(self.cursor.top)?)
    }

    /// How many notes are lost if the file goes now.
    pub(super) fn unsaved(&self) -> usize {
        let unsaved = self.view.unsaved_notes();
        let draft = self.noting.as_ref().filter(|one| one.draft().is_some());
        // An unsaved note that is being changed is one note.
        let is_new = |one: &Noting| !unsaved.iter().any(|note| one.is_on(note));
        unsaved.len() + usize::from(draft.is_some_and(is_new))
    }

    /// How many rows the screen has room for.
    pub(super) fn page(&self, room: Room) -> usize {
        self.most(room) - self.star_line(room)
    }

    fn most(&self, room: Room) -> usize {
        if matches!(self.panel, Some(Panel::Filter(_))) {
            return room.rows(true);
        }
        let picture = self.picture.height(&self.view, room);
        room.rows(false).saturating_sub(picture).max(1)
    }

    /// The line under the table that explains a star beside a frequency. It is kept free while no
    /// star is there, so that no row jumps.
    pub(super) fn star_line(&self, room: Room) -> usize {
        let mut columns = self.view.columns().iter();
        let has_frequency = columns.any(|column| column.name == FREQUENCY);
        // Beside the circles of a small window, a row is worth more.
        let has_circles = self.picture.height(&self.view, room) > 0;
        let fewest = if has_circles { 8 } else { 1 };
        usize::from(has_frequency && self.most(room) > fewest)
    }

    /// Other rows stand there now, so begin with the first.
    pub(super) fn restart(&mut self) {
        self.restore = None;
        self.cursor = Cursor::default();
        self.goal = None;
    }

    /// Whether the service failed for a row on the screen.
    pub(super) fn lacks_answers(&self) -> bool {
        self.rows.iter().any(|row| row.state == Some("No answer"))
    }

    pub(super) fn total(&self) -> usize {
        self.view.total()
    }

    /// Read on, and go where somebody wanted to go. True if there is more to do.
    fn work(&mut self, room: Room, notice: &mut Option<String>) -> bool {
        // First of all, because reading on also sends what is asked for.
        let is_open = self.panel.is_none() && self.whole.is_none();
        self.picture.hide_unseen(&mut self.view, room, is_open);
        match self.view.read_on(SLICE) {
            Ok(more) => self.is_reading = more,
            Err(error) => {
                self.is_reading = false;
                // If it isn't even a VCF any more, the notes that were brought still wait here.
                let has_notes = self.view.about().is_none() && self.unsaved() > 0;
                self.is_gone = error.code() == "file_changed" || has_notes;
                self.fault = Some(error.to_string());
            }
        }
        self.meet(notice);
        saving::settle(self, notice);
        match self.goal {
            Some(Goal::End) if !self.is_reading => {
                self.cursor.mark = usize::MAX;
                self.goal = None;
            }
            Some(Goal::Back(cursor)) if self.total() > cursor.mark || !self.is_reading => {
                self.cursor = cursor;
                self.goal = None;
            }
            _ => {}
        }
        super::why::work(self, notice) || self.is_reading
    }

    /// Fetch what stands on the screen. True once it is there.
    fn fetch(&mut self, room: Room) -> bool {
        if self.panel.is_none() && self.whole.is_none() {
            self.picture.fetch(&mut self.view, room);
        }
        let columns = draw::shown(self, room);
        if !columns.iter().any(|one| one.at == self.column) {
            self.column = columns.first().map_or(0, |one| one.at);
        }
        let page = self.page(room);
        let shown = self.cursor.fit(self.total(), page);
        self.rows = self.view.rows(shown.start, shown.len().max(1));
        let has_offers = match &mut self.panel {
            Some(Panel::Filter(writing)) => writing.fetch(&mut self.view),
            Some(Panel::Save(save)) => save.fetch(&mut self.view),
            _ => true,
        };
        if let Some(whole) = &mut self.whole {
            whole.variant = self.view.variant(self.cursor.mark);
            whole.record = self.view.record(self.cursor.mark);
            let row = self.rows.get(self.cursor.mark - self.cursor.top);
            whole.note = row.map_or_else(String::new, |row| row.note.clone());
            let lines = draw::whole(whole, &self.view, room).len();
            whole.scroll = whole.scroll.min(lines.saturating_sub(room.text()));
            return self.fault.is_some() || whole.variant.is_some();
        }
        let has_page = shown.len() == page || !self.is_reading;
        // While the file is read there is no last count to wait for.
        let is_counted = (self.is_reading || !self.view.is_counting())
            && self.goal.is_none_or(|goal| !goal.is_back());
        let has_rows = has_page && has_offers && self.rows.len() >= shown.len();
        self.fault.is_some() || has_rows && is_counted
    }

    /// Go to the column beside the marked one.
    fn step_column(&mut self, room: Room, to_right: bool) {
        let places: Vec<_> = draw::shown(self, room).iter().map(|one| one.at).collect();
        let at = places.iter().position(|at| *at == self.column).unwrap_or(0);
        let next = if to_right {
            at + 1
        } else {
            at.saturating_sub(1)
        };
        if let Some(column) = places.get(next) {
            self.column = *column;
        }
    }
}

#[derive(Debug)]
pub(super) enum Screen {
    Folder(Folder),
    File(Box<File>),
    Table(Box<Table>),
}

#[derive(Debug)]
pub(super) struct App {
    /// The last one is on the screen. Back leads to the one before it.
    screens: Vec<Screen>,
    pub(super) helps: bool,
    /// What the last key couldn't do.
    pub(super) notice: Option<String>,
    pub(super) room: Room,
    /// A text for the terminal's clipboard.
    pub(super) copies: Option<String>,
    pub(super) service: Service,
    /// What was asked of the files that were open.
    asked: BTreeMap<PathBuf, Asked>,
    is_busy: bool,
    /// The code to end with, once somebody quits.
    pub(super) quits: Option<u8>,
    /// Where somebody wants to go though notes aren't saved, until that is answered.
    pub(super) leaves: Option<Way>,
}

/// A way out of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Back,
    /// With this code.
    Quit(u8),
}

impl App {
    /// Start in a folder, or in a file that lies in one.
    pub(super) fn new(folder: PathBuf, file: Option<(PathBuf, VcfView)>, service: Service) -> Self {
        let marked = file.as_ref().map(|(path, _)| path.as_path());
        let mut screens = vec![Screen::Folder(Folder::open(folder, marked))];
        let client = service.for_file();
        let file = file.map(|(path, view)| File::new(path, view, None, client));
        screens.extend(file.map(|file| Screen::File(Box::new(file))));
        Self {
            screens,
            helps: false,
            notice: None,
            room: Room::default(),
            copies: None,
            service,
            asked: BTreeMap::new(),
            is_busy: true,
            quits: None,
            leaves: None,
        }
    }

    /// Start in a table, with its folder behind it.
    pub(super) fn with_table(folder: PathBuf, path: PathBuf, service: Service) -> Self {
        let marked = Folder::open(folder.clone(), Some(&path));
        let mut app = Self::new(folder, None, service);
        app.screens = vec![Screen::Folder(marked)];
        app.open_table(path);
        app
    }

    pub(super) fn screen(&self) -> Option<&Screen> {
        self.screens.last()
    }

    /// Whether Back leads anywhere.
    pub(super) fn has_back(&self) -> bool {
        self.screens.len() > 1
    }

    /// Whether there is something to read now, or to draw.
    pub(super) fn is_busy(&self) -> bool {
        self.is_busy
    }

    /// Whether answers of the service are on their way.
    pub(super) fn is_waiting(&self) -> bool {
        match self.screen() {
            Some(Screen::File(file)) => file.view.is_waiting(),
            Some(Screen::Table(table)) => table.is_waiting(),
            _ => false,
        }
    }

    pub(super) fn resize(&mut self, room: Room) {
        if self.room != room {
            self.room = room;
            self.settle();
        }
    }

    /// Read a little. True if what stands on the screen is there.
    pub(super) fn work(&mut self) -> bool {
        let room = self.room;
        match self.screens.last_mut() {
            Some(Screen::Folder(folder)) => {
                self.is_busy = folder.work(SLICE);
                let total = folder.listed().len();
                folder.cursor.fit(total, room.names());
                !self.is_busy
            }
            Some(Screen::File(file)) => {
                let was_well = file.fault.is_none();
                let is_reading = file.work(room, &mut self.notice);
                let is_news = was_well && file.fault.is_some();
                if file.view.about().is_none() && file.fault.is_some() && !file.is_gone {
                    // Without a header there is nothing to show. The folder says why under its list.
                    self.back();
                    self.is_busy = true;
                    return true;
                }
                let is_there = file.fetch(room);
                self.is_busy = is_reading || !is_there || is_news;
                is_there
            }
            Some(Screen::Table(table)) => {
                self.is_busy = table.work(room, &mut self.notice);
                if table.is_over {
                    // The folder says why under its list.
                    self.back();
                    self.is_busy = true;
                    return true;
                }
                !self.is_busy
            }
            None => true,
        }
    }

    /// The screen was drawn, so a digit means what stands there.
    pub(super) fn is_drawn(&mut self) {
        if let Some(Screen::File(file)) = self.screens.last_mut() {
            file.picture.note();
        }
    }

    /// Get what a key asked for, unless that takes too long to wait for.
    pub(super) fn settle(&mut self) {
        let start = Instant::now();
        while !self.work() && self.is_busy && start.elapsed() < PATIENCE {}
    }

    /// True if what the key asked for was waited for.
    pub(super) fn press(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        self.notice = None;
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.code == KeyCode::Char('c') {
                self.leave_by(Way::Quit(130));
            }
            return false;
        }
        // Over a slow line, Esc and the key after it arrive as one with Alt. In a note that may as well
        // be a letter of a Mac, and a letter too many is no loss.
        let is_noting = self.file().is_some_and(|file| file.noting.is_some());
        if key.modifiers.contains(KeyModifiers::ALT) && !is_noting {
            self.act(KeyCode::Esc);
        }
        self.act(key.code);
        // Pasted text comes letter by letter, and only the last one is worth a look.
        let settles = !self.is_writing();
        if settles {
            self.settle();
        }
        settles
    }

    fn file(&self) -> Option<&File> {
        match self.screen() {
            Some(Screen::File(file)) => Some(file),
            _ => None,
        }
    }

    /// How many notes are lost if somebody leaves now.
    pub(super) fn unsaved(&self) -> usize {
        match self.screen() {
            Some(Screen::Table(table)) => table.unsaved(),
            _ => self.file().map_or(0, File::unsaved),
        }
    }

    /// What somebody can write here.
    pub(super) fn kept_here(&self) -> &'static str {
        match self.screen() {
            Some(Screen::Table(_)) => "correction",
            _ => "note",
        }
    }

    /// The notes that nobody saved, a line each, for whoever can still read them.
    pub(super) fn unsaved_notes(&self) -> Vec<String> {
        if let Some(Screen::Table(table)) = self.screen() {
            return table.left_behind();
        }
        let Some(file) = self.file() else {
            return Vec::new();
        };
        let line = |place: &str, note: &str| {
            let note = if note.is_empty() { "(taken out)" } else { note };
            format!("{}: {note}", draw::cut(place, 60))
        };
        let saved = file.view.unsaved_notes().into_iter().map(|one| {
            let change = format!("{}>{}", one.r#ref, one.alt);
            let place = format!("{}:{} {change}", one.chromosome, one.position);
            line(&place, &one.note)
        });
        let draft = file.noting.as_ref().and_then(Noting::draft);
        let draft = draft.map(|(place, note)| line(place, note) + " (was still being written)");
        saved.chain(draft).collect()
    }

    /// Go, unless notes would be lost. Then ask first.
    fn leave_by(&mut self, way: Way) {
        if self.unsaved() > 0 {
            self.helps = false;
            self.leaves = Some(way);
        } else {
            self.go_by(way);
        }
    }

    fn go_by(&mut self, way: Way) {
        match way {
            Way::Back => self.back(),
            Way::Quit(code) => self.quits = Some(code),
        }
    }

    /// A key while the question about unsaved notes stands there. Every other key changes nothing.
    fn answer_leaving(&mut self, way: Way, code: KeyCode) {
        match code {
            KeyCode::Esc => self.leaves = None,
            KeyCode::Char('x') => {
                self.leaves = None;
                self.go_by(way);
            }
            KeyCode::Char('s') => {
                self.leaves = None;
                if let Some(Screen::Table(table)) = self.screens.last_mut() {
                    table.keep(&mut self.notice);
                }
                if let Some(Screen::File(file)) = self.screens.last_mut() {
                    notes::keep(file, &mut self.notice);
                    // While it is being saved, that goes on.
                    if file.noting.is_none() && !matches!(file.panel, Some(Panel::Save(_))) {
                        file.whole = None;
                        file.goal = None;
                        file.panel = Some(Panel::Save(Box::new(Save::new(file))));
                    }
                }
            }
            _ => {}
        }
    }

    /// Somebody pasted a text. Where nobody writes it does nothing, because its letters aren't keys.
    pub(super) fn paste(&mut self, text: &str) {
        self.notice = None;
        if self.leaves.is_some() || self.helps || self.service.asks.is_some() {
            return;
        }
        if let Some(Screen::File(file)) = self.screens.last_mut()
            && let Some(noting) = &mut file.noting
        {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            return noting.line.insert(&text);
        }
        if self.is_typing() {
            for sign in text.chars().filter(|sign| !sign.is_control()) {
                self.act(KeyCode::Char(sign));
            }
        }
    }

    /// Whether a letter is a letter, and no key.
    fn is_typing(&self) -> bool {
        match self.screen() {
            Some(Screen::Folder(folder)) => folder.is_typing,
            Some(Screen::Table(table)) => table.is_typing(),
            Some(Screen::File(file)) => {
                let is_naming = match &file.panel {
                    Some(Panel::Who(_)) => true,
                    Some(Panel::Save(save)) => save.is_typing(&file.view),
                    _ => false,
                };
                file.noting.is_some() || file.asks.is_some() || is_naming || self.is_writing()
            }
            None => false,
        }
    }

    fn is_writing(&self) -> bool {
        let Some(Screen::File(file)) = self.screen() else {
            return false;
        };
        matches!(file.panel, Some(Panel::Filter(_)))
    }

    fn act(&mut self, code: KeyCode) {
        if let Some(way) = self.leaves {
            return self.answer_leaving(way, code);
        }
        if self.helps {
            self.helps = false;
            if code == KeyCode::Char('q') {
                self.leave_by(Way::Quit(0));
            }
            return;
        }
        if self.service.asks.is_some() {
            return self.answer(code);
        }
        let is_typing = self.is_typing();
        let is_saving = matches!(
            self.file().and_then(|file| file.panel.as_ref()),
            Some(Panel::Save(_))
        );
        match code {
            KeyCode::Char('q') if !is_typing => return self.leave_by(Way::Quit(0)),
            KeyCode::Char('?') if !is_typing => return self.helps = true,
            KeyCode::Char('l') if !is_typing && !is_saving => return self.look_up(),
            _ => {}
        }
        match self.screens.last_mut() {
            Some(Screen::Folder(_)) => self.in_folder(code),
            Some(Screen::Table(table)) => {
                let stays = table.press(code, self.room, &mut self.notice);
                if !stays {
                    self.leave_by(Way::Back);
                }
            }
            Some(Screen::File(file)) if file.noting.is_some() => {
                notes::press(file, code, &mut self.notice);
            }
            Some(Screen::File(file)) if file.is_gone && !is_saving => self.in_gone_file(code),
            Some(Screen::File(file)) if file.asks.is_some() => {
                super::why::type_in(file, code, &mut self.notice)
            }
            Some(Screen::File(file)) if file.whole.is_some() => {
                in_variant(file, code, self.room, &mut self.notice);
            }
            Some(Screen::File(file)) if file.panel.is_some() => {
                let after = in_panel(file, code, self.room, &mut self.notice);
                if after == After::Asks {
                    self.look_up();
                }
            }
            Some(Screen::File(file)) => {
                if code == KeyCode::Esc
                    && let Some(place) = file.restore.take()
                {
                    return file.go_back(&place);
                }
                // An answer that is waited for comes before what was chosen.
                let looks_up = file.view.look_ups().now;
                let is_busy =
                    file.goal.is_some() || matches!(looks_up, LookingUp::Waits | LookingUp::Runs);
                let is_busy = is_busy || file.view.only_notes();
                let led = match code {
                    KeyCode::Esc if is_busy && file.picture.mark.is_none() => Led::Nowhere,
                    _ => picture::press(file, code, self.room, &mut self.notice),
                };
                match led {
                    Led::Nowhere => self.in_file(code),
                    Led::Asks => self.look_up(),
                    Led::Here => {}
                }
            }
            None => {}
        }
    }

    fn look_up(&mut self) {
        if let Some(Screen::Table(table)) = self.screens.last_mut() {
            return table.start(&mut self.notice);
        }
        let Some(Screen::File(file)) = self.screens.last_mut() else {
            return;
        };
        if file.view.about().is_some() && !file.is_gone {
            let lacks_answers = file.lacks_answers();
            self.service
                .turn(&mut file.view, lacks_answers, &mut self.notice);
        }
    }

    /// A key while a question about look-ups stands there.
    fn answer(&mut self, code: KeyCode) {
        let Some(Screen::File(file)) = self.screens.last_mut() else {
            return self.service.asks = None;
        };
        let is_on = self.service.answer(code, &mut file.view, &mut self.notice);
        if self.service.asks.is_none() {
            picture::go_on(file, is_on, &mut self.notice);
        }
        if is_on && let Some(Panel::Filter(writing)) = &mut file.panel {
            // It asked for look-ups, and now it works.
            writing.change(&mut file.view);
        }
    }

    fn in_folder(&mut self, code: KeyCode) {
        let page = self.room.names();
        let Some(Screen::Folder(folder)) = self.screens.last_mut() else {
            return;
        };
        if let Some(way) = Move::of(code, folder.is_typing) {
            return folder.cursor.go(way, page);
        }
        match code {
            KeyCode::Char(letter) if folder.is_typing => {
                folder.narrow.push(letter);
                folder.cursor = Cursor::default();
            }
            KeyCode::Backspace if folder.is_typing => {
                folder.narrow.pop();
                folder.cursor = Cursor::default();
            }
            KeyCode::Char('/') => folder.is_typing = true,
            KeyCode::Esc if folder.is_typing || !folder.narrow.is_empty() => {
                folder.widen();
            }
            KeyCode::Esc => self.back(),
            KeyCode::Left => {
                if let Some(above) = folder.path.parent().map(Path::to_owned) {
                    self.go_to(above);
                }
            }
            KeyCode::Enter | KeyCode::Right => self.enter(),
            _ => {}
        }
    }

    /// Open what is marked.
    fn enter(&mut self) {
        let Some(Screen::Folder(folder)) = self.screens.last_mut() else {
            return;
        };
        folder.is_typing = false;
        let Some(entry) = folder.marked() else {
            return;
        };
        let path = entry.path.clone();
        match entry.kind {
            Kind::File => {}
            Kind::Table => return self.open_table(path),
            _ => return self.go_to(path),
        }
        // Its header is read already, most often.
        let view = match folder.about.take() {
            Some((of, About::Reading(view) | About::Known(view, _))) if of == path => Ok(*view),
            _ => VcfView::open(&path),
        };
        self.show(path, view);
    }

    pub(super) fn open_table(&mut self, path: PathBuf) {
        let client = self.service.client.clone();
        let table = Table::new(path, client, self.service.always);
        self.screens.push(Screen::Table(Box::new(table)));
    }

    fn show(&mut self, path: PathBuf, view: Result<VcfView, VcfError>) {
        match view {
            Ok(view) => {
                let earlier = self.asked.remove(&path);
                let file = File::new(path, view, earlier, self.service.for_file());
                self.screens.push(Screen::File(Box::new(file)));
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    /// Show another folder. If one just came from there, that is the way back.
    fn go_to(&mut self, path: PathBuf) {
        let before = self.screens.iter().rev().nth(1);
        if matches!(before, Some(Screen::Folder(folder)) if folder.path == path) {
            return self.back();
        }
        let marked = match self.screen() {
            Some(Screen::Folder(folder)) => Some(folder.path.clone()),
            _ => None,
        };
        self.screens
            .push(Screen::Folder(Folder::open(path, marked.as_deref())));
    }

    fn back(&mut self) {
        if !self.has_back() {
            self.notice = Some("You started here. ← opens the folder above, q quits.".to_owned());
            return;
        }
        self.leave();
        if let Some(Screen::Folder(folder)) = self.screens.last_mut() {
            folder.refresh();
        }
    }

    /// Take the last screen away. A filter is there again when its file is opened again.
    fn leave(&mut self) {
        if let Some(Screen::File(file)) = self.screens.pop() {
            self.asked.insert(file.path.clone(), file.asked());
        }
    }

    fn in_file(&mut self, code: KeyCode) {
        let room = self.room;
        let Some(Screen::File(file)) = self.screens.last_mut() else {
            return;
        };
        let page = file.page(room);
        if let Some(way) = Move::of(code, false) {
            file.goal = matches!(way, Move::End).then_some(Goal::End);
            return file.cursor.go(way, page);
        }
        let looks_up = file.view.look_ups().now;
        match code {
            KeyCode::Enter if looks_up == LookingUp::Waits => file.view.look_all_up(),
            KeyCode::Enter if !file.rows.is_empty() => {
                file.goal = None;
                file.whole = Some(Whole::default());
            }
            KeyCode::Char('/') => file.asks = Some(String::new()),
            KeyCode::Esc if file.goal.is_some() => file.goal = None,
            KeyCode::Esc if matches!(looks_up, LookingUp::Waits | LookingUp::Runs) => {
                file.view.stop_looking_all_up();
            }
            KeyCode::Esc if file.view.only_notes() => notes::show_only(file, &mut self.notice),
            KeyCode::Esc => self.leave_by(Way::Back),
            // Everything else needs the columns.
            _ if file.view.about().is_none() => {}
            KeyCode::Left | KeyCode::Right => file.step_column(room, code == KeyCode::Right),
            KeyCode::Char('f') => {
                file.goal = None;
                file.panel = Some(Panel::Filter(Box::new(Writing::new(
                    &file.view,
                    file.place(),
                ))));
            }
            KeyCode::Char('x') => {
                let filter = file.view.typed().to_owned();
                self.notice = Some(
                    match (filter.as_str(), file.cleared.as_str()) {
                        ("", "") => "There is no filter. f adds one.",
                        ("", _) => "The filter is back.",
                        _ => "The filter is off. x brings it back.",
                    }
                    .to_owned(),
                );
                let other = std::mem::replace(&mut file.cleared, filter.clone());
                let other = if filter.is_empty() {
                    other
                } else {
                    String::new()
                };
                if file.view.set_filter(&other).is_ok() && other != filter {
                    file.restart();
                }
            }
            KeyCode::Char('n') => notes::begin(file, &mut self.notice),
            KeyCode::Char('N') => notes::show_only(file, &mut self.notice),
            KeyCode::Char('s') => {
                file.goal = None;
                file.panel = Some(Panel::Save(Box::new(Save::new(file))));
            }
            KeyCode::Char('o') => match file.view.sort_by(file.column) {
                Ok(true) => file.restart(),
                Ok(false) => {
                    let text = "This column has no order. ← and → lead to another.";
                    self.notice = Some(text.to_owned());
                }
                Err(error) => self.notice = Some(error.to_string()),
            },
            KeyCode::Char('c') => file.panel = Some(Panel::Columns(Cursor::default())),
            KeyCode::Char('w') => match file.view.about().map_or(0, |about| about.people.len()) {
                0 | 1 => {
                    let text = "It takes at least two people, and this file doesn’t have them.";
                    self.notice = Some(text.to_owned());
                }
                _ => file.panel = Some(Panel::Who(Box::new(Who::new(&file.view)))),
            },
            KeyCode::Char('y') => {
                let command = file.view.command().map_err(|error| match error.code() {
                    "file_changed" => format!("{error} {}", roles::READ_AGAIN),
                    _ => error.to_string(),
                });
                let flags = match file.view.look_ups().address {
                    Some(_) => self.service.flags.as_str(),
                    None => "",
                };
                let command = command.map(|command| command + flags);
                self.copies = command.as_ref().ok().cloned();
                file.panel = Some(Panel::Command(command));
            }
            _ => {}
        }
    }

    fn in_gone_file(&mut self, code: KeyCode) {
        let Some(Screen::File(file)) = self.screens.last() else {
            return;
        };
        let path = file.path.clone();
        match code {
            KeyCode::Enter => match file.view.reopen() {
                Ok(view) => {
                    self.leave();
                    self.show(path, Ok(view));
                }
                Err(error) => self.notice = Some(error.to_string()),
            },
            KeyCode::Esc => self.leave_by(Way::Back),
            KeyCode::Char('s') if file.view.note_counts().variants > 0 => {
                if let Some(Screen::File(file)) = self.screens.last_mut() {
                    file.whole = None;
                    file.panel = Some(Panel::Save(Box::new(Save::new(file))));
                }
            }
            _ => {}
        }
    }
}

fn in_panel(file: &mut File, code: KeyCode, room: Room, notice: &mut Option<String>) -> After {
    match &mut file.panel {
        Some(Panel::Why(_)) => super::why::press(file, code, room, notice),
        Some(Panel::Filter(writing)) => {
            let before = file.view.selection();
            let typed = file.view.typed().to_owned();
            let after = writing.press(code, &mut file.view, room);
            if after == After::Asks {
                return after;
            }
            if after == After::Dropped {
                let place = std::mem::take(&mut writing.before);
                file.go_back(&place);
                if file.view.typed().is_empty() && !typed.is_empty() {
                    *notice = Some("No filter, as before. x brings yours back.".to_owned());
                    file.cleared = typed;
                }
            } else if file.view.selection() != before {
                file.restart();
            }
            if after != After::Goes {
                file.panel = None;
            }
        }
        Some(Panel::Who(who)) => match who.press(code, &mut file.view, notice) {
            Told::GoesOn => {}
            Told::Dropped => file.panel = None,
            Told::Done => {
                file.panel = None;
                file.picture = Picture::default();
                file.restart();
            }
        },
        Some(Panel::Columns(cursor)) => {
            let goes_on = file.columns.press(cursor, code, room, notice);
            if !goes_on {
                file.panel = None;
            }
        }
        Some(Panel::Save(save)) => {
            let stays = saving::press(save, code, &mut file.view, notice);
            if !stays {
                saving::close(file);
            }
        }
        Some(Panel::Command(_)) => file.panel = None,
        None => {}
    }
    After::Goes
}

fn in_variant(file: &mut File, code: KeyCode, room: Room, notice: &mut Option<String>) {
    if code == KeyCode::Char('n') {
        return notes::begin(file, notice);
    }
    let Some(whole) = &mut file.whole else {
        return;
    };
    if let Some(way) = Move::of(code, false) {
        whole.scroll = way.from(whole.scroll, room.text());
        return;
    }
    let other = match code {
        KeyCode::Right => Move::Down,
        KeyCode::Left => Move::Up,
        KeyCode::Esc => return file.whole = None,
        _ => return,
    };
    whole.scroll = 0;
    file.cursor.go(other, 1);
}
