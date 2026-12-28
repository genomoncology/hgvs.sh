//! Native I/O for the same whole-file session used by the browser.
use super::{
    Cancel, Client, Failure, atomic,
    files::{Stamp, read_all},
    pipe,
};
use crate::{
    BatchItem,
    excel::Workbook,
    table::{
        Asker, Choices, Difference, Finished, Need, OneReason, OneRow, Plan, Questions, Replies,
        Rows, Saved, Stage, Summary, Which, Wish,
        session::{
            Fault, Session,
            plan::{Later, Sent},
        },
    },
};
mod view;
pub use view::{AboutTable, Asking, TableView};

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Weak, atomic::AtomicBool},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, TableError>;

/// An opening, planning, lookup or output failure.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct TableError {
    code: String,
    message: String,
    /// Original diagnostic for a failed service request.
    #[serde(skip)]
    pub service: Option<Failure>,
}

impl TableError {
    /// Stable reason for the failure.
    pub fn code(&self) -> &str {
        &self.code
    }

    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            service: None,
        }
    }
    fn at(mut self, operation: &str, path: &Path) -> Self {
        if self.code == "io_error" {
            self.message = format!(
                "Cannot {operation} table '{}': {}",
                crate::shown_path(path),
                self.message
            );
        }
        self
    }

    fn cancelled() -> Self {
        Self::new("cancelled", "Table operation cancelled.")
    }
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for TableError {}
impl From<Fault> for TableError {
    fn from(error: Fault) -> Self {
        Self::new(error.code, error.message)
    }
}
impl From<io::Error> for TableError {
    fn from(error: io::Error) -> Self {
        Self::new("io_error", error.to_string())
    }
}
impl From<Failure> for TableError {
    fn from(error: Failure) -> Self {
        let mut failure = Self::new(error.code(), error.message());
        failure.service = Some(error);
        failure
    }
}

fn check(cancel: &Cancel) -> Result<()> {
    if cancel.stopped() {
        Err(TableError::cancelled())
    } else {
        Ok(())
    }
}

fn today() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let days = i64::try_from(since.as_secs() / 86_400).unwrap_or_default();
    let (year, month, day) = crate::excel::civil(days);
    format!("{year}-{month:02}-{day:02}")
}

fn ending(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

/// Choices applied before the first row is read.
#[derive(Debug, Default)]
pub struct TableOptions {
    /// Sheet name or one-based sheet number.
    pub sheet: Option<String>,
    /// Column choices, build and gene or transcript for the whole sheet.
    pub wish: Wish,
    /// Default build when neither the rows nor a choice name one.
    pub assembly: Option<String>,
    /// Include the service's path in an additional column.
    pub address: bool,
    /// Cancellation also covers opening the file.
    pub cancel: Cancel,
}

#[derive(Clone, Copy)]
enum Caller<'a> {
    Package,
    Command(Option<&'a Path>),
    /// Somebody who goes on choosing for each table of the sheet by itself.
    Window,
}

struct Source {
    path: PathBuf,
    stamp: Stamp,
    regular: bool,
}

impl Source {
    fn is_output(&self, output: &Path) -> io::Result<bool> {
        if self.path == std::path::absolute(output)? {
            return Ok(true);
        }
        #[cfg(windows)]
        return super::same_file(&self.path, output);
        #[cfg(not(windows))]
        match output.metadata() {
            Ok(meta) => Ok(self.stamp.same_file(&Stamp::of(&meta)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
}

impl TableOptions {
    /// Open a file with these choices.
    pub fn open(self, path: impl AsRef<Path>) -> Result<Table> {
        let path = path.as_ref();
        self.open_path(path, Caller::Package)
            .map_err(|error| error.at("read", path))
    }

    fn open_path(self, path: &Path, caller: Caller<'_>) -> Result<Table> {
        check(&self.cancel)?;
        let path = std::path::absolute(path)?;
        let (input, stamp, regular): (Box<dyn Read>, _, _) =
            if let Some(pipe) = pipe::named_pipe(&path)? {
                (pipe, Stamp::at(&path)?, false)
            } else {
                let file = File::open(&path)?;
                let stamp = Stamp::opened(&file)?;
                let regular = file.metadata()?.is_file();
                (Box::new(file), stamp, regular)
            };
        let extension = ending(&path);
        let source = Source {
            path,
            stamp,
            regular,
        };
        self.load(input, &extension, Some(source), caller)
    }

    /// Read a pipe or memory buffer. Use csv, tsv, jsonl or xlsx as the file extension.
    pub fn read(self, input: impl Read + Send + 'static, extension: &str) -> Result<Table> {
        check(&self.cancel)?;
        self.load(
            pipe::interruptible(input, || false)?,
            extension,
            None,
            Caller::Package,
        )
    }

    fn load(
        mut self,
        input: Box<dyn Read>,
        extension: &str,
        source: Option<Source>,
        caller: Caller<'_>,
    ) -> Result<Table> {
        let bytes = read_all(input, &self.cancel).map_err(|err| {
            if self.cancel.stopped() {
                TableError::cancelled()
            } else {
                TableError::new(err.code(), err.to_string())
            }
        })?;
        let book = Workbook::is_one(&bytes);
        if !book && self.sheet.is_some() {
            return Err(TableError::new(
                "no_sheet",
                "Only an Excel file has sheets. Leave out --sheet.",
            ));
        }
        if !book && let Caller::Command(output) = caller {
            output_format(None, output, true)?;
        }
        let json = matches!(extension, "jsonl" | "ndjson") && !book;
        let is_window = matches!(caller, Caller::Window);
        if json {
            self.wish.columns.header_row = Some(1);
        }
        if self.assembly.is_some() && matches!(caller, Caller::Package) {
            self.wish.configured = true;
        }
        let build = self.wish.assembly.as_deref().or(self.assembly.as_deref());
        let replies = if matches!(caller, Caller::Command(_)) {
            Replies::new(today())
        } else {
            Replies::for_page(today())
        };
        let mut session = Box::new(Session::open_as(
            bytes,
            extension == "csv",
            build,
            replies,
            json,
        )?);
        if book && let Caller::Command(output) = caller {
            output_format(session.ending(), output, true)?;
        }
        // JSON Lines are always one table.
        let each = (is_window && !json).then(BTreeMap::new);
        let choices = match &each {
            Some(each) => Choices::Each(each.clone()),
            None => Choices::Whole(self.wish.clone()),
        };
        session.prepare(choices, self.address, build, self.sheet.clone())?;
        let mut table = Table {
            session,
            each,
            options: self,
            source,
            changed: false,
            client: None,
            client_build: None,
            previewed: None,
            complete: false,
        };
        table.finish_steps()?;
        table.session.opened()?;
        Ok(table)
    }
}

// A preview limits logical questions. A retry, including one after a partial
// batch, can repeat a question or leave out any number already answered.
struct Preview {
    names: BTreeMap<String, usize>,
    later: Later,
    places: BTreeSet<(String, String)>,
    other_build: BTreeSet<(String, String)>,
}

impl Preview {
    fn new(sent: &Sent) -> Self {
        let mut names = BTreeMap::new();
        for name in &sent.names {
            *names.entry(name.clone()).or_default() += 1;
        }
        Self {
            names,
            later: sent.later,
            places: BTreeSet::new(),
            other_build: BTreeSet::new(),
        }
    }

    fn check(&self, pending: &Sent) -> Result<()> {
        let mut counts = BTreeMap::new();
        for name in &pending.names {
            let count = counts.entry(name).or_insert(0);
            *count += 1;
            if self.names.get(name).is_none_or(|max| *count > *max) {
                return Err(plan_changed());
            }
        }
        if pending.later.frequencies > self.later.frequencies
            || pending.later.other_build > self.later.other_build
            || pending.later.other_transcripts > self.later.other_transcripts
        {
            return Err(plan_changed());
        }
        Ok(())
    }

    fn check_next(&mut self, need: &Need) -> Result<()> {
        let (sent, limit) = match need.stage {
            Stage::Service | Stage::Names => return Ok(()),
            Stage::Frequencies => (&mut self.places, self.later.frequencies),
            Stage::OtherBuild => (&mut self.other_build, self.later.other_build),
            Stage::Genes | Stage::Transcripts | Stage::OtherTranscripts => {
                return if self.later.other_transcripts == 0 {
                    Err(plan_changed())
                } else {
                    Ok(())
                };
            }
        };
        sent.extend(
            need.texts
                .iter()
                .map(|text| (need.assembly.clone(), text.clone())),
        );
        if sent.len() > limit {
            return Err(plan_changed());
        }
        Ok(())
    }
}

fn plan_changed() -> TableError {
    TableError::new(
        "plan_changed",
        "The questions exceed the preview. Check the plan again.",
    )
}

/// A local table with editable readings. Only [annotate](Self::annotate) uses the network.
/// A regular file that changes identity, size or modification time gives `file_changed`.
/// An in-place edit preserving both size and time leaves the original in-memory copy in use.
pub struct Table {
    session: Box<Session>,
    /// What somebody chose for each table of the sheet, if not one thing holds for all.
    each: Option<BTreeMap<usize, Wish>>,
    options: TableOptions,
    source: Option<Source>,
    changed: bool,
    // Clones share the client's close flag. A weak reference distinguishes a new
    // client at the same URL without keeping the client or its connections alive.
    client: Option<Weak<AtomicBool>>,
    client_build: Option<String>,
    previewed: Option<Preview>,
    complete: bool,
}

// A handle can contain every cell, file path and answer. Keep them out of logs.
impl fmt::Debug for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Table")
            .field("complete", &self.complete)
            .finish_non_exhaustive()
    }
}

impl Table {
    /// Read CSV, TSV, JSON Lines (.jsonl or .ndjson) or an Excel workbook.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        TableOptions::default().open(path)
    }

    /// Attach the stop token before reading the first byte.
    pub fn open_with_cancel(path: impl AsRef<Path>, cancel: Cancel) -> Result<Self> {
        TableOptions {
            cancel,
            ..Default::default()
        }
        .open(path)
    }

    /// Read a pipe. A pause in the input is not the end of the table.
    pub fn read(input: impl Read + Send + 'static) -> Result<Self> {
        Self::read_with_cancel(input, Cancel::new())
    }

    /// Like [read](Self::read), with cancellation during the read.
    pub fn read_with_cancel(input: impl Read + Send + 'static, cancel: Cancel) -> Result<Self> {
        TableOptions {
            cancel,
            ..Default::default()
        }
        .read(input, "")
    }

    fn verify(&mut self) -> Result<()> {
        check(&self.options.cancel)?;
        if let Some(Source {
            path,
            stamp,
            regular: true,
        }) = &self.source
        {
            self.changed |= Stamp::at(path).as_ref().ok() != Some(stamp);
            if self.changed {
                return Err(TableError::new(
                    "file_changed",
                    "The table changed while it was open. Open it again.",
                ));
            }
        }
        Ok(())
    }

    fn finish_steps(&mut self) -> Result<()> {
        while self.session.step() {
            check(&self.options.cancel)?;
        }
        self.verify()
    }

    fn forget(&mut self) {
        self.complete = false;
        self.session.answers().forget_all();
    }

    /// Replace the token. Keep completed annotations when resuming after a stop.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        if !self.complete || !self.options.cancel.stopped() {
            self.forget();
        }
        self.options.cancel = cancel;
        self
    }

    /// Replan on another genome build, discarding previous answers.
    pub fn assembly(mut self, build: &str) -> Result<Self> {
        self.verify()?;
        self.forget();
        self.options.wish.assembly = Some(build.to_owned());
        self.replan()?;
        Ok(self)
    }

    fn replan(&mut self) -> Result<()> {
        let mut wish = self.options.wish.clone();
        let build = self
            .options
            .assembly
            .as_deref()
            .or(self.client_build.as_deref());
        wish.configured |= self.client_build.is_some();
        self.session.configured(self.client_build.is_some());
        self.session.prepare(
            match &self.each {
                Some(each) => Choices::Each(each.clone()),
                None => Choices::Whole(wish),
            },
            self.options.address,
            build,
            self.options.sheet.clone(),
        )?;
        self.finish_steps()?;
        self.session.opened()?;
        Ok(())
    }

    fn select(&mut self, client: &Client) -> Result<()> {
        self.verify()?;
        let identity = Arc::downgrade(&client.closed);
        let changed = self
            .client
            .as_ref()
            .is_some_and(|prior| !prior.ptr_eq(&identity));
        let inherited = self.options.wish.assembly.is_none() && self.options.assembly.is_none();
        let build = client.defaults.assembly.as_ref().filter(|_| inherited);
        if self.client_build.as_ref() != build {
            self.forget();
            self.client_build = build.cloned();
            self.replan()?;
        } else if changed {
            self.forget();
        }
        self.client = Some(identity);
        Ok(())
    }

    /// Preview a different client's pending requests, including its configured build.
    /// Selecting another client clears cached answers without sending any requests.
    pub fn plan_for(&mut self, client: &Client) -> Result<Plan<'_>> {
        self.select(client)?;
        self.plan()
    }

    /// Inspect the pending names, columns, sheets and possible follow-up questions locally.
    pub fn plan(&mut self) -> Result<Plan<'_>> {
        self.verify()?;
        let plan = self.session.preview(true)?;
        self.previewed = Some(Preview::new(&plan.to_send));
        Ok(plan)
    }

    /// Use this text for one row. The original cells stay in the file.
    pub fn correct(&mut self, row: usize, text: &str) -> Result<OneRow<'_>> {
        self.verify()?;
        let result = self
            .session
            .correct(row, Some(text))?
            .ok_or_else(incomplete)?;
        self.complete = false;
        Ok(result)
    }

    /// Remove a correction and read the row's original cells again.
    pub fn restore(&mut self, row: usize) -> Result<OneRow<'_>> {
        self.correct(row, "")
    }

    fn judge(&mut self) -> Result<()> {
        self.verify()?;
        self.session.start_judging()?;
        self.finish_steps()
    }

    /// Every data row, including rows with no answer.
    pub fn rows(&mut self) -> Result<Vec<OneRow<'_>>> {
        Ok(self
            .page(&Which {
                count: Some(usize::MAX),
                ..Default::default()
            })?
            .rows)
    }

    /// Read selected rows, with the total number matching before pagination.
    pub fn page(&mut self, which: &Which) -> Result<Rows<'_>> {
        self.judge()?;
        self.session.rows(which)?.ok_or_else(incomplete)
    }

    /// Reasons for doubt, with examples from the table.
    pub fn reasons(&mut self) -> Result<Vec<OneReason>> {
        self.judge()?;
        self.session.reasons()?.ok_or_else(incomplete)
    }

    /// Rows whose classification differs from ClinVar.
    pub fn differences(&mut self) -> Result<Vec<Difference>> {
        self.judge()?;
        let rows = self.session.differing_rows()?.ok_or_else(incomplete)?;
        rows.map(|row| {
            check(&self.options.cancel)?;
            Ok(row)
        })
        .collect()
    }

    /// Local counts and remarks, including unanswered rows.
    pub fn summary(&mut self) -> Result<Summary> {
        self.judge()?;
        self.session.summary()?.ok_or_else(incomplete)
    }

    /// Look up pending names. Repeat after an interruption or service failure.
    /// Passing no client refuses the lookup without changing the preview.
    pub fn annotate<'a>(&mut self, client: impl Into<Option<&'a Client>>) -> Result<&mut Self> {
        let client = client.into().ok_or_else(|| {
            TableError::new("usage", "Annotation needs a lookup. Lookups are disabled.")
        })?;
        self.annotate_with(client, |_, _| {})
    }

    /// Report completed and refused names as batches arrive.
    pub fn annotate_with(
        &mut self,
        client: &Client,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<&mut Self> {
        self.look_up(client, None, false, |asking| {
            if asking.stage == Stage::Names {
                progress(asking.done, asking.refused);
            }
        })
    }

    /// With a row, only what that one needs is asked, and what the service failed on isn't again.
    /// If somebody has to agree first, nothing goes out that they didn't agree to.
    fn look_up(
        &mut self,
        client: &Client,
        row: Option<usize>,
        asks_first: bool,
        mut told: impl FnMut(Asking),
    ) -> Result<&mut Self> {
        self.select(client)?;
        self.complete = false;
        let (_, questions, _) = self.session.parts()?;
        if let Some(refusal) = questions.refusal() {
            return Err(Fault::from(&refusal).into());
        }
        let only = row.map(|row| questions.only(row));
        if only.is_none() {
            self.session.retry();
        } else {
            self.previewed = None;
        }
        let client = self.options.cancel.client(client);
        for _ in 0..3 {
            if let Some(preview) = &self.previewed {
                preview.check(&self.session.preview(true)?.to_send)?;
            }
            let (mut done, mut refused) = (0, 0);
            loop {
                self.verify()?;
                let (_, questions, replies) = self.session.parts()?;
                let asked = only.as_ref().unwrap_or(questions);
                let Some(need) = asked.next(replies) else {
                    self.complete = only.is_none() || questions.next(replies).is_none();
                    self.previewed = None;
                    return Ok(self);
                };
                if let Some(preview) = &mut self.previewed {
                    preview.check_next(&need)?;
                }
                if asks_first && !self.session.may_send(&need) {
                    let message = "Nobody agreed yet that this goes to the service.";
                    return Err(TableError::new("not_agreed", message));
                }
                let answers = self.session.answers();
                let (stage, mut left) = (need.stage, need.texts.len());
                let result = ask(&client, need, answers, |error| {
                    left = left.saturating_sub(1);
                    if stage == Stage::Names {
                        done += 1;
                        refused += usize::from(error);
                    }
                    told(Asking {
                        stage,
                        done,
                        refused,
                        left,
                    });
                });
                self.verify()?;
                if !result? {
                    self.forget();
                    break;
                }
            }
        }
        Err(TableError::new(
            "data_changed",
            "The service data changed repeatedly. Try again when the release is stable.",
        ))
    }

    fn render(&mut self, form: Option<&str>, display: bool) -> Result<(Finished, Saved)> {
        self.verify()?;
        if !self.complete {
            return Err(incomplete());
        }
        self.make(form, display)
    }

    fn make(&mut self, form: Option<&str>, display: bool) -> Result<(Finished, Saved)> {
        self.session.display(display);
        self.session.save(form)?;
        self.finish_steps()?;
        self.session.take_finished().map_err(Into::into)
    }

    /// Atomically write the completed table, leaving its source intact.
    pub fn save(&mut self, path: impl AsRef<Path>) -> Result<Saved> {
        let path = path.as_ref();
        let form = output_format(self.session.ending(), Some(path), false)?;
        self.write(Some(path), form)
            .map(|(_, saved)| saved)
            .map_err(|error| error.at("write", path))
    }

    fn write(&mut self, path: Option<&Path>, form: Option<&str>) -> Result<(Finished, Saved)> {
        let (finished, saved) = self.render(form, path.is_none())?;
        if let Some(path) = path {
            #[cfg(windows)]
            super::disk_path(path)?;
            if let Some(source) = &self.source
                && source.is_output(path)?
            {
                return Err(TableError::new(
                    "usage",
                    "The output must not overwrite the input table.",
                ));
            }
            let mut out = atomic::file(path)?;
            for part in finished.bytes.chunks(64 * 1024) {
                check(&self.options.cancel)?;
                out.write_all(part)?;
            }
            self.verify()?;
            out.commit()?;
        }
        Ok((finished, saved))
    }
}

fn output_format(
    input: Option<&str>,
    path: Option<&Path>,
    command: bool,
) -> Result<Option<&'static str>> {
    let ext = path.map(ending).unwrap_or_default();
    let book = matches!(
        ext.as_str(),
        "xlsx" | "xlsm" | "xltx" | "xltm" | "xls" | "xlsb" | "ods"
    );
    match input {
        None if book => Err(TableError::new(
            "usage",
            "A text table can't become an Excel file. Name the output .csv or .tsv.",
        )),
        Some(kind) if book && ext != kind => Err(TableError::new(
            "usage",
            format!(
                "The new file is of the same kind as the one that was read, so name it .{kind}."
            ),
        )),
        Some(_) if !book && !command && !matches!(ext.as_str(), "csv" | "tsv") => Ok(None),
        Some(_) if !book => Ok(Some(if ext == "csv" { "csv" } else { "tsv" })),
        _ => Ok(None),
    }
}

/// The command's presentation and standard streams.
#[doc(hidden)]
pub struct TableCommand {
    table: Table,
    output: Option<PathBuf>,
    form: Option<&'static str>,
}

impl fmt::Debug for TableCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.table.fmt(f)
    }
}

impl TableCommand {
    pub fn annotate_with(
        &mut self,
        client: &Client,
        progress: impl FnMut(usize, usize),
    ) -> Result<()> {
        self.table.annotate_with(client, progress).map(|_| ())
    }

    pub fn open(
        options: TableOptions,
        input: Option<&Path>,
        output: Option<PathBuf>,
    ) -> Result<Self> {
        let caller = Caller::Command(output.as_deref());
        let table = match input {
            Some(path) => options.open_path(path, caller)?,
            None => options.load(
                pipe::interruptible(io::stdin(), || false)?,
                "",
                None,
                caller,
            )?,
        };
        let form = output_format(table.session.ending(), output.as_deref(), true)?;
        Ok(Self {
            table,
            output,
            form,
        })
    }

    pub fn questions(&self) -> Result<&Questions> {
        Ok(self.table.session.parts()?.1)
    }

    pub fn has_frequencies(&self, build: &str) -> bool {
        self.table
            .session
            .parts()
            .is_ok_and(|(_, _, replies)| replies.has_frequencies(build) == Some(true))
    }

    pub fn place(number: usize, book: bool) -> String {
        crate::table::session::plan::place(number, book)
    }

    pub fn plan(&mut self) -> Result<Plan<'_>> {
        let (_, questions, _) = self.table.session.parts()?;
        if let Some(refusal) = questions.refusal() {
            return Err(TableError::new(
                "nothing_to_ask",
                refusal.advice(Asker::Command),
            ));
        }
        self.table.verify()?;
        let plan = self.table.session.preview(false)?;
        if self.form.is_none()
            && let Some(fault) = plan.no_room
        {
            return Err(fault.into());
        }
        Ok(plan)
    }

    pub fn write(&mut self) -> Result<Finished> {
        self.table
            .write(self.output.as_deref(), self.form)
            .map(|(finished, _)| finished)
    }
}

fn incomplete() -> TableError {
    TableError::new(
        "not_finished",
        "Finish annotating the table before saving it.",
    )
}

// The native batch queue handles parallelism, pauses, retries and request sizes.
// A false return discards the entire run, including answers from earlier stages.
fn ask(
    client: &Client,
    need: Need,
    replies: &mut Replies,
    mut answered: impl FnMut(bool),
) -> Result<bool> {
    let build = &need.assembly;
    let accepts = |replies: &mut Replies,
                   actual: &str,
                   releases: &BTreeMap<String, String>|
     -> Result<bool> {
        if actual != build {
            return Err(Failure::local(
                "invalid_response",
                "The reply names a different genome build.",
            )
            .into());
        }
        Ok(replies.accepts(build, releases))
    };
    match need.stage {
        Stage::Service => {
            let info = client.info()?;
            let limit = info
                .limits
                .max_batch_size
                .get()
                .min(super::limits::LARGEST_BATCH);
            client.note_limits(
                limit as usize,
                info.limits.max_body_bytes.get().try_into().ok(),
            );
            replies.hear(&info);
        }
        Stage::Names | Stage::OtherTranscripts | Stage::OtherBuild => {
            for (name, item) in need.texts.iter().zip(client.search_batch(need.search())) {
                let item = item?;
                if let BatchItem::Ok { result } = &item
                    && !accepts(replies, &result.assembly, &result.releases)?
                {
                    return Ok(false);
                }
                answered(matches!(item, BatchItem::Error { .. }));
                replies.named(build, name.clone(), item);
            }
        }
        Stage::Transcripts | Stage::Frequencies => {
            for (place, item) in need
                .texts
                .iter()
                .zip(client.annotate_batch(need.annotation()))
            {
                let item = item?;
                if let BatchItem::Ok { result } = &item
                    && !accepts(replies, &result.assembly, &result.releases)?
                {
                    return Ok(false);
                }
                answered(matches!(item, BatchItem::Error { .. }));
                replies.placed(need.stage, build, place.clone(), item);
            }
        }
        Stage::Genes => {
            for gene in need.texts {
                replies.listed(build, gene.clone(), client.gene_transcripts(&gene, build)?);
                answered(false);
            }
        }
    }
    Ok(true)
}
