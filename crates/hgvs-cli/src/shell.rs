//! Interactive prompt for exploratory variant lookups.

use super::{
    Lookup, LookupRun, Options, Output, connect, diagnostic, early_structured_stderr,
    input::{self, PrepareContext, format_input_excerpt},
    progress::Progress,
    report, report_sigint_line, resolve_settings, run_lookup, setting_exit_code, signals, stderr,
    write_single,
};
use clap::{Args, CommandFactory, FromArgMatches, Parser};
use hgvs_sh::{
    Client, ClientOptions, ErrorEnvelope, Failure, OutputFormat, ResolvedSettings, SettingFailure,
    SettingOrigin, shown_path,
};
use rustyline::{Config, DefaultEditor, config::Behavior, error::ReadlineError};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, BufRead, Write},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::ExitCode,
};

const PUBLIC_URL: &str = "https://hgvs.sh";
const DEFAULT_VERB: &str = "annotate";
const MAX_HISTORY: usize = 1000;
const LOOKUP_VERBS: &[&str] = &[
    "parse",
    "validate",
    "normalize",
    "c-to-p",
    "g-to-c",
    "c-to-g",
    "transcripts",
    "search",
    "annotate",
];

#[derive(Args)]
pub(super) struct Shell {
    /// Initial reference assembly (HGVS_ASSEMBLY, default GRCh38).
    #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
    assembly: Option<String>,
    /// Initial maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job).
    #[arg(long)]
    batch_size: Option<NonZeroUsize>,
    /// Initial reply field paths, such as names,clinvar (HGVS_FIELDS).
    #[arg(long, value_delimiter = ',')]
    fields: Option<Vec<String>>,
    /// Read lines from any input without line editing (for scripts or tests).
    #[arg(long)]
    pub(super) force_interactive: bool,
    /// Save history to $XDG_STATE_HOME/hgvs/history. On Windows the default folder is %LOCALAPPDATA%. Off by default because variants can be sensitive.
    #[arg(long)]
    save_history: bool,
}

#[derive(Parser)]
#[command(name = "hgvs")]
struct ShellLine {
    #[command(flatten)]
    options: Options,
    #[command(subcommand)]
    lookup: Lookup,
}

enum LineInput {
    Line(String),
    Interrupted,
    Eof,
}

enum Step {
    Continue { record: bool },
    Quit,
}

struct History {
    entries: Vec<String>,
    path: Option<PathBuf>,
}

impl History {
    fn open(save: bool) -> Result<Self, Box<ErrorEnvelope>> {
        if !save {
            return Ok(Self {
                entries: Vec::new(),
                path: None,
            });
        }
        let path = history_path().ok_or_else(|| {
            Box::new(ErrorEnvelope::new(
                "invalid_config",
                if cfg!(windows) {
                    "Cannot locate history directory. Set XDG_STATE_HOME or LOCALAPPDATA to an absolute path."
                } else {
                    "Cannot locate history directory. Set XDG_STATE_HOME or HOME to an absolute path."
                },
            ))
        })?;
        #[cfg(windows)]
        hgvs_sh::disk_path(&path)
            .map_err(|err| Box::new(ErrorEnvelope::new("io_error", &err.to_string())))?;
        let mut entries = Vec::new();
        match fs::read_to_string(&path) {
            Ok(text) => {
                #[cfg(windows)]
                if !inside_profile(&path) {
                    stderr::write_line(
                        "Others may be able to read this history file. Check its permissions or run without --save-history.",
                    );
                }
                for line in text.lines() {
                    if contains_url_userinfo(line) {
                        continue;
                    }
                    let normalized = normalize_history_line(line);
                    if !normalized.is_empty() {
                        push_entry(&mut entries, normalized);
                    }
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(Box::new(ErrorEnvelope::new(
                    "io_error",
                    "Cannot read the shell history file.",
                )));
            }
        }
        Ok(Self {
            entries,
            path: Some(path),
        })
    }

    fn record(&mut self, line: &str, editor: Option<&mut DefaultEditor>) -> io::Result<()> {
        if contains_url_userinfo(line) {
            return Ok(());
        }
        let normalized = normalize_history_line(line);
        if normalized.is_empty() {
            return Ok(());
        }
        if self.entries.last().is_some_and(|prev| prev == &normalized) {
            return Ok(());
        }
        push_entry(&mut self.entries, normalized.clone());
        if let Some(editor) = editor {
            let _ = editor.add_history_entry(&normalized);
        }
        if let Some(path) = &self.path {
            append_history_line(path, &normalized)?;
        }
        Ok(())
    }
}

fn contains_url_userinfo(line: &str) -> bool {
    if line.split_whitespace().any(|word| {
        let trimmed = word.trim_matches(|ch| matches!(ch, '\'' | '"'));
        trimmed.contains('@') && trimmed.contains(':')
    }) {
        return true;
    }
    let mut rest = line;
    while let Some((before, after)) = rest.split_once("://") {
        let scheme = before
            .rsplit(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')))
            .next()
            .unwrap_or("");
        let valid_scheme = scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic);
        if valid_scheme {
            let token = after
                .split(|ch: char| ch.is_whitespace() || matches!(ch, '\'' | '"'))
                .next()
                .unwrap_or("");
            if token.contains('@') {
                return true;
            }
            let authority = token.split(['/', '?', '#']).next().unwrap_or("");
            if let Some((_, port)) = authority.split_once(':')
                && !authority.starts_with('[')
                && (port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()))
            {
                return true;
            }
        }
        rest = after;
    }
    false
}

fn normalize_history_line(line: &str) -> String {
    // Check before trimming. A bare return must never turn into a different command.
    if line.contains(hgvs_sh::cells::is_harmful) {
        String::new()
    } else {
        line.trim().to_owned()
    }
}

fn push_entry(entries: &mut Vec<String>, line: String) {
    if entries.last().is_some_and(|prev| prev == &line) {
        return;
    }
    if entries.len() >= MAX_HISTORY {
        entries.remove(0);
    }
    entries.push(line);
}

fn history_path() -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let state_home = absolute("XDG_STATE_HOME").or_else(|| {
        if cfg!(windows) {
            absolute("LOCALAPPDATA")
        } else {
            absolute("HOME").map(|home| home.join(".local/state"))
        }
    })?;
    Some(state_home.join("hgvs/history"))
}

fn append_history_line(path: &Path, line: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        create_private_dir(dir)?;
    }
    let mut file = open_private_history(path)?;
    writeln!(file, "{line}")?;
    file.flush()
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    if !dir.exists() {
        fs::DirBuilder::new().mode(0o700).create(dir)?;
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

#[cfg(unix)]
fn open_private_history(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(windows)]
fn inside_profile(path: &Path) -> bool {
    let Some(profile) = env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .and_then(|dir| dir.canonicalize().ok())
    else {
        return false;
    };
    path.canonicalize()
        .is_ok_and(|file| file.starts_with(profile))
}

#[cfg(windows)]
fn open_private_history(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.append(true).share_mode(0);
    match options.create_new(true).open(path) {
        Ok(file) => {
            if let Err(error) = super::config::protect(path) {
                drop(file);
                let _ = fs::remove_file(path);
                return Err(error);
            }
            Ok(file)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            options.create_new(false).open(path)
        }
        Err(error) => Err(error),
    }
}

#[cfg(not(any(unix, windows)))]
fn open_private_history(path: &Path) -> io::Result<fs::File> {
    OpenOptions::new().append(true).create(true).open(path)
}

fn has_any_option(opts: &ClientOptions) -> bool {
    opts.url.is_some()
        || opts.allow_insecure_http.is_some()
        || opts.config.is_some()
        || opts.profile.is_some()
        || opts.assembly.is_some()
        || opts.fields.is_some()
        || opts.batch_size.is_some()
        || opts.parallel.is_some()
        || opts.max_retries.is_some()
        || opts.timeout_ms.is_some()
}

fn clear_profile_shadowed(target: &mut ClientOptions, probe: &ResolvedSettings) {
    if probe.fields_origin == SettingOrigin::Profile {
        target.fields = None;
    }
    if probe.url_origin == SettingOrigin::Profile {
        target.url = None;
    }
    if probe.allow_insecure_http_origin == SettingOrigin::Profile {
        target.allow_insecure_http = None;
    }
    if probe.assembly_origin == SettingOrigin::Profile {
        target.assembly = None;
    }
    if probe.batch_size_origin == SettingOrigin::Profile {
        target.batch_size = None;
    }
    if probe.parallel_origin == SettingOrigin::Profile {
        target.parallel = None;
    }
    if probe.max_retries_origin == SettingOrigin::Profile {
        target.max_retries = None;
    }
    if probe.timeout_ms_origin == SettingOrigin::Profile {
        target.timeout_ms = None;
    }
}

struct Session {
    client: Client,
    startup_flags: ClientOptions,
    startup_format: Option<OutputFormat>,
    session_overrides: ClientOptions,
    session_format: Option<OutputFormat>,
    resolved: ResolvedSettings,
    verb: String,
    verb_origin: SettingOrigin,
    quiet: bool,
}

impl Shell {
    pub(super) fn run(
        self,
        cli: Options,
        flag_format: Option<OutputFormat>,
    ) -> io::Result<ExitCode> {
        let early = early_structured_stderr(flag_format);
        let mut history = match History::open(self.save_history) {
            Ok(history) => history,
            Err(body) => return Ok(report(early, 5, &body)),
        };
        let mut session = match Session::new(cli, flag_format, &self) {
            Ok(session) => session,
            Err(err) => return Ok(report(early, setting_exit_code(&err), &err.failure.body)),
        };
        session.print_banner();
        let mut reader = if self.force_interactive {
            Reader::Plain(io::stdin().lock())
        } else {
            Reader::Terminal(Box::new(build_editor(&history.entries)?))
        };
        loop {
            let prompt = session.prompt();
            let input = reader.read_line(&prompt)?;
            let line = match input {
                LineInput::Line(line) => line,
                LineInput::Interrupted => continue,
                LineInput::Eof => return Ok(ExitCode::SUCCESS),
            };
            match session.handle_line(&line)? {
                Step::Quit => return Ok(ExitCode::SUCCESS),
                Step::Continue { record } => {
                    if record {
                        history.record(&line, reader.editor_mut())?;
                    }
                }
            }
        }
    }
}

impl Session {
    fn new(
        cli: Options,
        startup_format: Option<OutputFormat>,
        shell: &Shell,
    ) -> Result<Self, SettingFailure> {
        let startup_flags = ClientOptions {
            allow_insecure_http: cli.allows_insecure_http(),
            url: cli.url,
            config: cli.config,
            profile: cli.profile,
            assembly: shell.assembly.clone(),
            fields: shell.fields.clone(),
            batch_size: shell.batch_size,
            parallel: cli.parallel,
            max_retries: cli.max_retries,
            timeout_ms: cli.timeout,
            api_key: None,
        };
        let resolved = resolve_settings(
            &[(&startup_flags, SettingOrigin::Flag)],
            &[(startup_format, SettingOrigin::Flag)],
        )?;
        let client = connect(&resolved).map_err(|failure| SettingFailure {
            failure,
            origin: None,
        })?;
        resolved.check_selection(&client)?;
        Ok(Self {
            client,
            startup_flags,
            startup_format,
            session_overrides: ClientOptions::default(),
            session_format: None,
            resolved,
            verb: DEFAULT_VERB.into(),
            verb_origin: SettingOrigin::Default,
            quiet: cli.quiet,
        })
    }

    fn structured_stderr(&self) -> bool {
        matches!(self.resolved.format, OutputFormat::Json | OutputFormat::Tsv)
    }

    fn reconfigure(
        &mut self,
        next_flags: ClientOptions,
        next_session: ClientOptions,
        next_startup_format: Option<OutputFormat>,
        next_session_format: Option<OutputFormat>,
    ) -> Result<(), Failure> {
        let resolved = resolve_settings(
            &[
                (&next_session, SettingOrigin::Session),
                (&next_flags, SettingOrigin::Flag),
            ],
            &[
                (next_session_format, SettingOrigin::Session),
                (next_startup_format, SettingOrigin::Flag),
            ],
        )
        .map_err(|err| err.failure)?;
        let client = if resolved.url != self.resolved.url {
            connect(&resolved)?
        } else {
            resolved.apply_to(self.client.clone())?
        };
        resolved
            .check_selection(&client)
            .map_err(|err| err.failure)?;
        self.client = client;
        self.startup_flags = next_flags;
        self.startup_format = next_startup_format;
        self.session_overrides = next_session;
        self.session_format = next_session_format;
        self.resolved = resolved;
        Ok(())
    }

    fn print_banner(&self) {
        stderr::write_line(&format!(
            "hgvs shell: url={} assembly={} fields={} (:help for commands)",
            self.resolved.url,
            self.resolved.assembly,
            self.resolved.fields.join(","),
        ));
    }

    fn prompt(&self) -> String {
        match prompt_host(&self.resolved.url) {
            Some(host) => format!(
                "hgvs [{} @ {}] > ",
                self.resolved.assembly,
                shown_path(Path::new(host))
            ),
            None => format!("hgvs [{}] > ", self.resolved.assembly),
        }
    }

    fn handle_line(&mut self, line: &str) -> io::Result<Step> {
        if signals::is_interrupted() {
            self.client = connect(&self.resolved).map_err(io::Error::other)?;
            signals::reset_interrupt();
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(Step::Continue { record: false });
        }
        let tokens = match split_tokens(trimmed) {
            Ok(tokens) => tokens,
            Err(message) => {
                self.emit_error(&ErrorEnvelope::new("usage", &message));
                return Ok(Step::Continue { record: true });
            }
        };
        let Some(first) = tokens.first() else {
            return Ok(Step::Continue { record: false });
        };
        if first.starts_with(':') {
            return self.handle_meta(&tokens);
        }
        // A name to search for holds spaces, and here nothing else stands beside it.
        let typed = trimmed.strip_prefix("search ").or_else(|| {
            let is_verb = LOOKUP_VERBS.contains(&first.as_str());
            (self.verb == "search" && !is_verb).then_some(trimmed)
        });
        let plain = |name: &&str| !name.contains(['\'', '"']) && !name.contains(" -");
        let tokens = match typed.map(str::trim).filter(plain) {
            Some(name) if !name.starts_with('-') => vec!["search".to_owned(), name.to_owned()],
            _ => tokens,
        };
        self.handle_lookup(&tokens)?;
        Ok(Step::Continue { record: true })
    }

    fn handle_meta(&mut self, tokens: &[String]) -> io::Result<Step> {
        let Some((cmd, args)) = tokens.split_first() else {
            return Ok(Step::Continue { record: false });
        };
        match cmd.as_str() {
            ":quit" => {
                if !args.is_empty() {
                    self.emit_error(&ErrorEnvelope::new("usage", ":quit takes no arguments."));
                    return Ok(Step::Continue { record: true });
                }
                Ok(Step::Quit)
            }
            ":help" => {
                print_help();
                Ok(Step::Continue { record: true })
            }
            ":show" => {
                self.print_show();
                Ok(Step::Continue { record: true })
            }
            ":info" => {
                if !args.is_empty() {
                    self.emit_error(&ErrorEnvelope::new("usage", ":info takes no arguments."));
                    return Ok(Step::Continue { record: true });
                }
                signals::reset_interrupt();
                let output = Output::new(self.resolved.format, false, self.quiet, false);
                let mut progress = Progress::for_single(self.quiet, self.client.target());
                match signals::run_interruptible(
                    &self.client,
                    || progress.tick_waiting(),
                    |worker| worker.info(),
                ) {
                    Ok(reply) => {
                        progress.clear();
                        let _ = write_single(reply, output, |answer| answer)?;
                    }
                    Err(signals::Interrupted) => {
                        progress.clear();
                        let _ = report_sigint_line(self.structured_stderr(), 1, 0, 0);
                    }
                }
                Ok(Step::Continue { record: true })
            }
            ":assembly" => {
                self.set_assembly(args);
                Ok(Step::Continue { record: true })
            }
            ":fields" => {
                self.set_fields(args);
                Ok(Step::Continue { record: true })
            }
            ":profile" => {
                self.set_profile(args);
                Ok(Step::Continue { record: true })
            }
            ":url" => {
                let ok = self.set_url(args);
                Ok(Step::Continue { record: ok })
            }
            ":verb" => {
                self.set_verb(args);
                Ok(Step::Continue { record: true })
            }
            ":format" => {
                self.set_format(args);
                Ok(Step::Continue { record: true })
            }
            other => {
                let message = if contains_url_userinfo(other) {
                    "Unknown shell command. Type :help for available commands.".to_owned()
                } else {
                    let shown = format_input_excerpt(other);
                    format!("Unknown shell command '{shown}'. Type :help for available commands.")
                };
                self.emit_error(&ErrorEnvelope::new("usage", &message));
                Ok(Step::Continue { record: true })
            }
        }
    }

    fn set_assembly(&mut self, args: &[String]) {
        let [value] = args else {
            self.emit_error(&ErrorEnvelope::new(
                "usage",
                "Expected one assembly: GRCh37 or GRCh38.",
            ));
            return;
        };
        let next_flags = self.startup_flags.clone();
        let mut next_session = self.session_overrides.clone();
        next_session.assembly = Some(value.clone());
        match self.reconfigure(
            next_flags,
            next_session,
            self.startup_format,
            self.session_format,
        ) {
            Ok(()) => stderr::write_line(&format!("assembly = {}", self.resolved.assembly)),
            Err(failure) => self.emit_error(&failure.body),
        }
    }

    fn set_fields(&mut self, args: &[String]) {
        let Some(list) = parse_csv_arg(args) else {
            self.emit_error(&ErrorEnvelope::new(
                "usage",
                "Expected a comma-separated list of fields, such as names,clinvar or names.protein.hgvs_p.",
            ));
            return;
        };
        let next_flags = self.startup_flags.clone();
        let mut next_session = self.session_overrides.clone();
        next_session.fields = Some(list);
        match self.reconfigure(
            next_flags,
            next_session,
            self.startup_format,
            self.session_format,
        ) {
            Ok(()) => stderr::write_line(&format!("fields = {}", self.resolved.fields.join(","))),
            Err(failure) => self.emit_error(&failure.body),
        }
    }

    fn set_profile(&mut self, args: &[String]) {
        let [name] = args else {
            self.emit_error(&ErrorEnvelope::new("usage", "Expected one profile name."));
            return;
        };
        let probe_options = ClientOptions {
            config: self.startup_flags.config.clone(),
            profile: Some(name.clone()),
            ..Default::default()
        };
        let probe = match resolve_settings(&[(&probe_options, SettingOrigin::Flag)], &[]) {
            Ok(probe) => probe,
            Err(err) => {
                self.emit_error(&err.failure.body);
                return;
            }
        };
        let mut next_flags = self.startup_flags.clone();
        let mut next_session = self.session_overrides.clone();
        clear_profile_shadowed(&mut next_flags, &probe);
        clear_profile_shadowed(&mut next_session, &probe);
        next_session.profile = Some(name.clone());
        match self.reconfigure(
            next_flags,
            next_session,
            self.startup_format,
            self.session_format,
        ) {
            Ok(()) => stderr::write_line(&format!(
                "profile = {name} (url = {}, assembly = {}, fields = {})",
                self.resolved.url,
                self.resolved.assembly,
                self.resolved.fields.join(","),
            )),
            Err(failure) => self.emit_error(&failure.body),
        }
    }

    fn set_url(&mut self, args: &[String]) -> bool {
        let [value] = args else {
            self.emit_error(&ErrorEnvelope::new("usage", "Expected one service URL."));
            return false;
        };
        let next_flags = self.startup_flags.clone();
        let mut next_session = self.session_overrides.clone();
        next_session.url = Some(value.clone());
        match self.reconfigure(
            next_flags,
            next_session,
            self.startup_format,
            self.session_format,
        ) {
            Ok(()) => {
                stderr::write_line(&format!("url = {}", self.resolved.url));
                true
            }
            Err(failure) => {
                self.emit_error(&failure.body);
                false
            }
        }
    }

    fn set_verb(&mut self, args: &[String]) {
        let [value] = args else {
            self.emit_error(&ErrorEnvelope::new(
                "usage",
                &format!("Expected one verb: {}.", LOOKUP_VERBS.join(", ")),
            ));
            return;
        };
        if !LOOKUP_VERBS.contains(&value.as_str()) {
            self.emit_error(&ErrorEnvelope::new(
                "usage",
                &format!(
                    "Unknown verb. Expected one of: {}.",
                    LOOKUP_VERBS.join(", ")
                ),
            ));
            return;
        }
        self.verb.clone_from(value);
        self.verb_origin = SettingOrigin::Session;
        stderr::write_line(&format!("verb = {}", self.verb));
    }

    fn set_format(&mut self, args: &[String]) {
        let [value] = args else {
            self.emit_error(&ErrorEnvelope::new(
                "usage",
                "Expected 'text', 'json' or 'tsv'.",
            ));
            return;
        };
        let Ok(fmt) = value.parse::<OutputFormat>() else {
            self.emit_error(&ErrorEnvelope::new(
                "usage",
                "Invalid format. Expected 'text', 'json' or 'tsv'.",
            ));
            return;
        };
        match self.reconfigure(
            self.startup_flags.clone(),
            self.session_overrides.clone(),
            self.startup_format,
            Some(fmt),
        ) {
            Ok(()) => stderr::write_line(&format!("format = {}", self.resolved.format)),
            Err(failure) => self.emit_error(&failure.body),
        }
    }

    fn print_show(&self) {
        let mut lines = Vec::new();
        let _ = super::config::write_settings(
            &mut lines,
            &self.resolved,
            Some((&self.verb, self.verb_origin)),
        );
        stderr::write_bytes(&lines);
    }

    fn resolve_line(
        &self,
        line_flags: &ClientOptions,
        line_format: Option<OutputFormat>,
    ) -> Result<(Client, ResolvedSettings), Failure> {
        if !has_any_option(line_flags) && line_format.is_none() {
            return Ok((self.client.clone(), self.resolved.clone()));
        }
        let mut eff_session = self.session_overrides.clone();
        let mut eff_flags = self.startup_flags.clone();
        if line_flags.profile.is_some() || line_flags.config.is_some() {
            let probe_options = ClientOptions {
                config: line_flags
                    .config
                    .clone()
                    .or_else(|| self.startup_flags.config.clone()),
                profile: line_flags.profile.clone(),
                ..Default::default()
            };
            let probe = resolve_settings(&[(&probe_options, SettingOrigin::Flag)], &[])
                .map_err(|err| err.failure)?;
            clear_profile_shadowed(&mut eff_session, &probe);
            clear_profile_shadowed(&mut eff_flags, &probe);
        }
        let resolved = resolve_settings(
            &[
                (line_flags, SettingOrigin::Flag),
                (&eff_session, SettingOrigin::Session),
                (&eff_flags, SettingOrigin::Flag),
            ],
            &[
                (line_format, SettingOrigin::Flag),
                (self.session_format, SettingOrigin::Session),
                (self.startup_format, SettingOrigin::Flag),
            ],
        )
        .map_err(|err| err.failure)?;
        let client = if resolved.url != self.resolved.url {
            connect(&resolved)?
        } else {
            resolved.apply_to(self.client.clone())?
        };
        resolved
            .check_selection(&client)
            .map_err(|err| err.failure)?;
        Ok((client, resolved))
    }

    fn handle_lookup(&self, tokens: &[String]) -> io::Result<()> {
        let (line_options, mut lookup) = match parse_lookup_line(&self.verb, tokens) {
            Ok(parsed) => parsed,
            Err(err) => {
                let structured = self.structured_stderr()
                    || tokens.iter().any(|t| t == "--json" || t == "--tsv");
                emit_clap_error(structured, &err);
                return Ok(());
            }
        };
        let line_format = match line_options.requested_format() {
            Ok(fmt) => fmt,
            Err(message) => {
                self.emit_error(&ErrorEnvelope::new("usage", message));
                return Ok(());
            }
        };
        let inputs = lookup.take_inputs();
        if inputs.contains_stdin_dash() {
            self.emit_error(&ErrorEnvelope::new(
                "usage",
                "Standard input '-' cannot be used inside hgvs shell. Type variants directly or use -f FILE.",
            ));
            return Ok(());
        }
        let early_structured = match line_format {
            Some(fmt) => matches!(fmt, OutputFormat::Json | OutputFormat::Tsv),
            None => self.structured_stderr(),
        };
        let command_name = lookup.name();
        let example = lookup.example();
        let prepared = match inputs.prepare(&PrepareContext {
            stdin_is_terminal: true,
            quiet: line_options.quiet || self.quiet,
            command_name,
            example,
        }) {
            Ok(prepared) => prepared,
            Err(message) => {
                diagnostic(early_structured, &ErrorEnvelope::new("usage", &message));
                return Ok(());
            }
        };
        let line_flags = lookup.client_options(&line_options, prepared.batch_size);
        let (client, resolved) = match self.resolve_line(&line_flags, line_format) {
            Ok(pair) => pair,
            Err(failure) => {
                diagnostic(early_structured, &failure.body);
                return Ok(());
            }
        };
        let quiet = (line_options.quiet || self.quiet) && matches!(lookup, Lookup::Validate { .. });
        let quiet_progress = line_options.quiet || self.quiet;
        let output = Output::new(
            resolved.format,
            quiet,
            quiet_progress,
            prepared.fail_on_item_error,
        );
        let run = LookupRun { resolved, output };
        signals::reset_interrupt();
        let _ = run_lookup(client, lookup, prepared, run)?;
        Ok(())
    }

    fn emit_error(&self, body: &ErrorEnvelope) {
        diagnostic(self.structured_stderr(), body);
    }
}

fn parse_lookup_line(verb: &str, tokens: &[String]) -> Result<(Options, Lookup), clap::Error> {
    let explicit_verb = tokens
        .first()
        .is_some_and(|token| LOOKUP_VERBS.contains(&token.as_str()));
    if explicit_verb {
        return try_parse_argv(std::iter::once("hgvs").chain(tokens.iter().map(String::as_str)));
    }
    if tokens.first().is_some_and(|token| token.starts_with('-'))
        && let Ok(parsed) =
            try_parse_argv(std::iter::once("hgvs").chain(tokens.iter().map(String::as_str)))
    {
        return Ok(parsed);
    }
    try_parse_argv(
        ["hgvs", verb]
            .into_iter()
            .chain(tokens.iter().map(String::as_str)),
    )
}

fn try_parse_argv<'a>(
    argv: impl IntoIterator<Item = &'a str>,
) -> Result<(Options, Lookup), clap::Error> {
    let mut matches = ShellLine::command()
        .bin_name("hgvs")
        .try_get_matches_from(argv)?;
    let input_indices = matches
        .subcommand()
        .map(|(_, sub)| input::extract_indices(sub));
    let mut parsed = ShellLine::from_arg_matches_mut(&mut matches)?;
    if let Some(indices) = input_indices {
        parsed.lookup.set_input_indices(indices);
    }
    Ok((parsed.options, parsed.lookup))
}

fn emit_clap_error(json: bool, err: &clap::Error) {
    if json && err.use_stderr() {
        diagnostic(
            true,
            &ErrorEnvelope::new("usage", "Invalid arguments. Type :help for commands."),
        );
        return;
    }
    stderr::write_bytes(stderr::parser(err).as_bytes());
}

fn parse_csv_arg(args: &[String]) -> Option<Vec<String>> {
    let [value] = args else {
        return None;
    };
    if value.trim().is_empty() {
        return None;
    }
    Some(
        value
            .split(',')
            .map(|item| item.trim().to_owned())
            .collect(),
    )
}

fn prompt_host(url: &str) -> Option<&str> {
    let trimmed = url.trim_end_matches('/');
    if trimmed == PUBLIC_URL {
        return None;
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let authority = rest.split('/').next().unwrap_or(rest);
    (!authority.is_empty()).then_some(authority)
}

fn split_tokens(input: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                in_token = true;
            }
            None if ch.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            None => {
                current.push(ch);
                in_token = true;
            }
        }
    }
    if quote.is_some() {
        return Err("Unclosed quote in input line.".into());
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

fn print_help() {
    let text = format!(
        ":assembly <GRCh37|GRCh38>   Set the session reference assembly\n\
         :fields <LIST>              Set annotation reply field paths (such as names,clinvar)\n\
         :profile <NAME>             Select a saved configuration profile\n\
         :url <URL>                  Set the service base URL\n\
         :verb <COMMAND>             Set the default command for bare variants\n\
         :format <text|json|tsv>     Set output format\n\
         :show                       Show effective settings and where each came from\n\
         :info                       Query service assemblies, sources, releases and limits\n\
         :help                       Show this command list\n\
         :quit                       Exit the shell\n\
         Type variants directly to run the active verb, or a lookup command ({}).\n",
        LOOKUP_VERBS.join(", ")
    );
    stderr::write_bytes(text.as_bytes());
}

enum Reader {
    Terminal(Box<DefaultEditor>),
    Plain(io::StdinLock<'static>),
}

impl Reader {
    fn read_line(&mut self, prompt: &str) -> io::Result<LineInput> {
        match self {
            Self::Terminal(editor) => read_tty_line(editor, prompt),
            Self::Plain(stdin) => read_plain_line(stdin, prompt),
        }
    }

    fn editor_mut(&mut self) -> Option<&mut DefaultEditor> {
        match self {
            Self::Terminal(editor) => Some(editor),
            Self::Plain(_) => None,
        }
    }
}

fn read_plain_line(stdin: &mut io::StdinLock<'_>, prompt: &str) -> io::Result<LineInput> {
    stderr::write_bytes(prompt.as_bytes());
    let mut line = String::new();
    if stdin.read_line(&mut line)? == 0 {
        return Ok(LineInput::Eof);
    }
    while line.ends_with(['\n', '\r']) {
        line.pop();
    }
    Ok(LineInput::Line(line))
}

fn build_editor(entries: &[String]) -> io::Result<DefaultEditor> {
    let config = Config::builder()
        .behavior(Behavior::PreferTerm)
        .max_history_size(MAX_HISTORY)
        .map_err(readline_io_error)?
        .auto_add_history(false)
        .bracketed_paste(true)
        .build();
    let mut editor = DefaultEditor::with_config(config).map_err(readline_io_error)?;
    for entry in entries {
        let _ = editor.add_history_entry(entry);
    }
    Ok(editor)
}

fn read_tty_line(editor: &mut DefaultEditor, prompt: &str) -> io::Result<LineInput> {
    match editor.readline(prompt) {
        Ok(line) => Ok(LineInput::Line(line)),
        Err(ReadlineError::Interrupted) => Ok(LineInput::Interrupted),
        Err(ReadlineError::Eof) => Ok(LineInput::Eof),
        Err(err) => Err(readline_io_error(err)),
    }
}

fn readline_io_error(err: ReadlineError) -> io::Error {
    match err {
        ReadlineError::Io(io_err) => io_err,
        other => io::Error::other(other),
    }
}
