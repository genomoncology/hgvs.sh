//! Browse folders and read a VCF or a table in the terminal. What the cells say comes from the package.

mod app;
mod chosen;
mod draw;
mod folder;
mod line;
mod notes;
mod picture;
mod saving;
mod service;
mod table;
#[cfg(test)]
mod tests;
mod who;
mod why;
mod writing;

use super::{Options, people, report, signals, terminal};
use app::{App, Cursor};
use clap::{ArgGroup, Args};
use draw::Room;
use hgvs_sh::{
    ClientOptions, ErrorEnvelope, Roles, SettingFailure, SettingOrigin, VcfError, VcfView,
    shown_path,
};
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyModifiers},
        execute,
    },
};
use service::Service;
use std::{
    io::{self, IsTerminal, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

/// How often to look whether the file changed, or somebody ended the program from outside.
const IDLE: Duration = Duration::from_millis(250);
/// How often to look whether the service answered.
const SOON: Duration = Duration::from_millis(15);
/// How often the count is drawn while a file is read.
const TICK: Duration = Duration::from_millis(100);

#[derive(Args)]
#[command(group = ArgGroup::new("reads_sample").args(["path"]))]
pub(super) struct View {
    /// Folder to start in, or a VCF file or a table to open: CSV, TSV, Excel or JSON Lines.
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,
    /// Look variants up from the start. It sends the chromosome, position, bases and genome build of
    /// variants to the service, and never names, genotypes or notes, and of a table the genes,
    /// transcripts and changes. Without it the viewer asks first.
    #[arg(long)]
    lookup: bool,
    #[command(flatten)]
    people: people::Options,
}

/// The service as `hgvs vcf` has it. Nothing is sent to it here.
fn service(cli: &Options, is_agreed: bool) -> Result<Service, SettingFailure> {
    let options = ClientOptions {
        url: cli.url.clone(),
        allow_insecure_http: cli.allows_insecure_http(),
        config: cli.config.clone(),
        profile: cli.profile.clone(),
        parallel: cli.parallel,
        max_retries: cli.max_retries,
        timeout_ms: cli.timeout,
        ..ClientOptions::default()
    };
    let client = super::resolve_settings(&[(&options, SettingOrigin::Flag)], &[]);
    let client = client.and_then(|settings| {
        super::connect(&settings).map_err(|failure| SettingFailure {
            failure,
            origin: None,
        })
    });
    let client = match client {
        Err(error) if is_agreed => return Err(error),
        client => client.map_err(|error| error.failure.to_string()),
    };
    let config = cli.config.as_ref().map(|path| path.display().to_string());
    let named = [
        ("--url", cli.url.as_ref()),
        ("--config", config.as_ref()),
        ("--profile", cli.profile.as_ref()),
    ];
    let mut flags = String::new();
    for (name, value) in named {
        if let Some(value) = value {
            flags += &format!(" {name} '{}'", value.replace('\'', "'\\''"));
        }
    }
    if cli.allow_insecure_http {
        flags += " --allow-insecure-http";
    }
    Ok(Service::new(client, flags, is_agreed))
}

impl View {
    pub(super) fn run(&self, cli: &Options, json: bool) -> io::Result<ExitCode> {
        let refuse = |message: String| Ok(report(json, 2, &ErrorEnvelope::new("usage", &message)));
        if self.path == Path::new("-")
            || !io::stdin().is_terminal()
            || !terminal::stdout_is_terminal()
            || std::env::var_os("TERM").is_some_and(|name| name == "dumb")
        {
            return refuse(
                "hgvs view needs a terminal for its input and output. In a pipe, use `hgvs vcf FILE --no-lookup --tsv` instead.".to_owned(),
            );
        }
        let unread = |error: &dyn std::fmt::Display| {
            let path = shown_path(&self.path);
            format!("Can't open '{path}': {error}. Check the path and permissions.")
        };
        let path = match self.path.canonicalize() {
            Ok(path) => path,
            Err(error) => return refuse(unread(&error)),
        };
        let service = match service(cli, self.lookup) {
            Ok(service) => service,
            Err(error) => {
                let code = super::setting_exit_code(&error);
                return Ok(report(json, code, &error.failure.body));
            }
        };
        let app = if path.is_dir() {
            if self.people.ped().is_some() || self.people.roles() != Roles::default() {
                let text = "Who is who can only be said about a file, and this is a folder.";
                return refuse(text.to_owned());
            }
            if let Err(error) = std::fs::read_dir(&path) {
                return refuse(unread(&error));
            }
            App::new(path, None, service)
        } else if path
            .file_name()
            .is_some_and(|name| table::is_table(&name.to_string_lossy()))
        {
            if self.people.ped().is_some() || self.people.roles() != Roles::default() {
                let text = "Who is who can only be said about a VCF, and this is a table.";
                return refuse(text.to_owned());
            }
            let folder = path.parent().unwrap_or(&path).to_owned();
            App::with_table(folder, path, service)
        } else {
            // What isn't a VCF is said here, before the screen changes.
            let view = match begin(&path, &self.people) {
                Ok(view) => view,
                Err(error) => return refuse(unread(&error).replace("..", ".")),
            };
            let folder = path.parent().unwrap_or(&path).to_owned();
            App::new(folder, Some((path, view)), service)
        };
        let (end, what, notes) = Session::start()?.run(app);
        tell(what, &notes);
        match end {
            Ok(code) => code.map(ExitCode::from),
            Err(crash) => std::panic::resume_unwind(crash),
        }
    }
}

/// Somebody ended the viewer from outside, and nobody was asked about these notes. What the terminal
/// shows can still be copied.
fn tell(what: &str, notes: &[String]) {
    if notes.is_empty() || !terminal::is_terminal() {
        return;
    }
    terminal::write_line(&format!("These {what}s weren’t saved:"));
    for one in notes {
        terminal::write_line(&draw::clean(one));
    }
}

/// Open the file and read its header, unless that takes long.
fn begin(path: &Path, people: &people::Options) -> Result<VcfView, VcfError> {
    let (mut view, start) = (VcfView::open(path)?, Instant::now());
    let ped = people.ped().map(std::path::absolute).transpose()?;
    let ped = ped.map(hgvs_sh::PedFile::read).transpose()?;
    view.say_who(people.roles(), ped)?;
    while view.about().is_none() && start.elapsed() < TICK {
        view.read_on(Duration::from_millis(1))?;
    }
    Ok(view)
}

/// The terminal while the viewer has it. However this ends, the terminal comes back as it was.
struct Session {
    screen: DefaultTerminal,
    told: signals::Told,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = execute!(self.screen.backend_mut(), DisableBracketedPaste);
        // Nobody is there to hear about it if the connection is gone.
        let _ = ratatui::try_restore();
        if self.screen.show_cursor().is_err() {
            // Ratatui would try once more, say so on a stderr that is gone too, and crash.
            std::process::exit(129);
        }
    }
}

impl Session {
    /// Take the terminal. Ratatui gives it back in a crash too.
    fn start() -> io::Result<Self> {
        let told = signals::Told::listen()?;
        Ok(Self {
            screen: Self::take()?,
            told,
        })
    }

    fn take() -> io::Result<DefaultTerminal> {
        let mut screen = ratatui::try_init()?;
        // Otherwise the letters of a pasted text would be keys. An old console of Windows can't.
        let _ = execute!(screen.backend_mut(), EnableBracketedPaste);
        Ok(screen)
    }

    /// The code to end with, and the notes that somebody lost without being asked. A crash gives
    /// them back too.
    fn run(mut self, mut app: App) -> (thread::Result<io::Result<u8>>, &'static str, Vec<String>) {
        let end = catch_unwind(AssertUnwindSafe(|| self.talk(&mut app)));
        let is_asked = app.quits.is_some();
        let notes = if is_asked {
            Vec::new()
        } else {
            app.unsaved_notes()
        };
        let what = app.kept_here();
        // A file that is half written goes now.
        drop(app);
        (end, what, notes)
    }

    fn talk(&mut self, app: &mut App) -> io::Result<u8> {
        let has_colors = std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
        let mut drawn = Instant::now();
        // Something to draw at once, and something that can wait for the next tick.
        let (mut is_new, mut is_old) = (true, false);
        loop {
            let size = self.screen.size()?;
            app.resize(Room::new(size.width, size.height));
            // What the service or the disk does changes the screen without a key, and the last of it
            // comes when nobody waits any more.
            is_old |= app.is_busy() || app.is_waiting();
            if is_new || is_old && drawn.elapsed() >= TICK {
                self.screen
                    .draw(|frame| draw::draw(app, has_colors, frame))?;
                app.is_drawn();
                drawn = Instant::now();
                (is_new, is_old) = (false, app.is_busy() || app.is_waiting());
            }
            let wait = match (app.is_busy(), is_old) {
                (true, _) => Duration::ZERO,
                _ if app.is_waiting() => SOON,
                (false, true) => TICK,
                (false, false) => IDLE,
            };
            let mut is_settled = false;
            // Take every key that waits before the next drawing, so that a slow line never lags.
            while event::poll(if is_new { Duration::ZERO } else { wait })? {
                (is_new, is_settled) = (true, false);
                match event::read()? {
                    Event::Key(key)
                        if key.code == KeyCode::Char('z')
                            && key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        self.pause()?;
                    }
                    Event::Key(key) => is_settled = app.press(key),
                    Event::Paste(text) => app.paste(&text),
                    _ => {}
                }
                if let Some(code) = app.quits {
                    return Ok(code);
                }
            }
            if is_new && !is_settled {
                app.settle();
            }
            if let Some(text) = app.copies.take() {
                self.copy(&text)?;
            }
            if signals::is_interrupted() {
                return Ok(130);
            }
            if let Some(code) = self.told.to_end() {
                return Ok(code);
            }
            if self.told.to_pause() {
                self.pause()?;
                is_new = true;
            }
            if self.told.is_back() {
                self.resume()?;
                is_new = true;
            }
            app.work();
        }
    }

    /// Put a text into the clipboard of the terminal, also of one at the other end of ssh. Most know
    /// this command or skip it, but the console of Linux would write it on the screen.
    fn copy(&mut self, text: &str) -> io::Result<()> {
        if std::env::var_os("TERM").is_some_and(|name| name == "linux") {
            return Ok(());
        }
        let terminal = self.screen.backend_mut();
        write!(terminal, "\x1b]52;c;{}\x07", base64(text.as_bytes()))?;
        terminal.flush()
    }

    /// Give the terminal back while the program is stopped.
    fn pause(&mut self) -> io::Result<()> {
        if !signals::Told::CAN_PAUSE {
            return Ok(());
        }
        let _ = execute!(self.screen.backend_mut(), DisableBracketedPaste);
        ratatui::try_restore()?;
        self.screen.show_cursor()?;
        signals::Told::pause()?;
        self.told.is_back();
        self.resume()
    }

    /// Take the terminal again, whatever the shell did with it meanwhile.
    fn resume(&mut self) -> io::Result<()> {
        let _ = ratatui::try_restore();
        // A new one knows nothing of the old screen, so it draws everything.
        self.screen = Self::take()?;
        Ok(())
    }
}

/// The letters in which a terminal takes a text for its clipboard.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut said = String::new();
    for three in bytes.chunks(3) {
        let all = (0..3).fold(0, |all, at| {
            all << 8 | usize::from(three.get(at).copied().unwrap_or(0))
        });
        for at in 0..4 {
            let letter = LETTERS.get(all >> (18 - 6 * at) & 63);
            let letter = letter.filter(|_| at <= three.len());
            said.push(letter.map_or('=', |letter| char::from(*letter)));
        }
    }
    said
}
