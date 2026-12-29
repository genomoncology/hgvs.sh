//! Drive the same byte ranges, requests, pages and save transactions as the browser.
use super::{
    Client, atomic,
    files::{Cancel, Stamp, VcfError, check_path},
};
use crate::vcf::{
    self, Roles, SortOrder, TableColumns,
    session::{
        Ask, Asker, Choices, ChoicesWish, Counts, DiagramData, DiagramKind, DiagramResult,
        DiagramWho, Form, Held, Named, Note, Session, Shown, Step, Unreadables, View,
    },
};
use std::{
    fs::File,
    io::{self, Cursor, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

mod view;
pub use view::{
    BeforeSaving, LookUps, LookingUp, PedFile, SaveAs, SaveFormat, SaveWhat, Saved, SavingNow,
    Selection, VcfAbout, VcfView, ViewRow, rough_time,
};

type Result<T> = std::result::Result<T, VcfError>;

/// The last question's progress. Counts are of alleles, including each ALT separately.
#[derive(Debug, Default, serde::Serialize, schemars::JsonSchema)]
pub struct VcfProgress {
    /// Bytes read during the scan.
    pub bytes_read: u64,
    /// Size of the file.
    pub bytes_total: u64,
    /// Alleles read.
    pub variants: usize,
    /// Matching alleles.
    pub results: usize,
    /// Undecided alleles.
    pub unknown: usize,
    /// Lookups still needed.
    pub to_look_up: usize,
    /// Lookups that finished.
    pub looked_up: usize,
    /// Failed lookups.
    pub failed: usize,
    /// Why the session is waiting for a service and when it will retry.
    pub held: Option<Held>,
    /// Whether the count is final.
    pub done: bool,
}

trait Source: Read + Seek + std::fmt::Debug {}
impl Source for File {}
impl Source for Cursor<Vec<u8>> {}

#[derive(Debug)]
struct Reader {
    source: Option<(PathBuf, Stamp)>,
    changed: bool,
    read_failed: bool,
    // Keep the index off the caller's stack when it moves a handle or Result.
    session: Box<Session>,
    file: io::BufReader<Box<dyn Source>>,
    at: Option<u64>,
    buffer: Vec<u8>,
    start: Instant,
}

impl Reader {
    /// Nothing of the file is read yet.
    fn new(source: Option<(PathBuf, Stamp)>, session: Session, file: Box<dyn Source>) -> Self {
        Self {
            source,
            changed: false,
            read_failed: false,
            session: Box::new(session),
            file: io::BufReader::with_capacity(128 * 1024, file),
            at: Some(0),
            buffer: Vec::new(),
            start: Instant::now(),
        }
    }

    // Check the original name as well as the file we opened. A replacement may
    // have exactly the old length and modification time. Never revive a stale index.
    fn verify(&mut self) -> Result<()> {
        let Some((path, original)) = &self.source else {
            return Ok(());
        };
        if !self.changed {
            let current = Stamp::at(path);
            self.changed = current.as_ref().ok() != Some(original);
        }
        if self.changed {
            return Err(VcfError::new(
                "file_changed",
                "The VCF changed while it was open. Open it again.",
            ));
        }
        Ok(())
    }

    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn read_steps(&mut self, cancel: &Cancel) -> Result<()> {
        let mut read = false;
        loop {
            cancel.check()?;
            if self.session.has_saved_chunk() {
                break;
            }
            match self.session.step() {
                Step::Busy => (),
                Step::Idle => break,
                Step::Read { from, to, why } => {
                    self.read_piece(from, to, why)?;
                    read = true;
                }
            }
        }
        if read {
            self.verify()?;
        }
        Ok(())
    }

    fn read_piece(&mut self, from: u64, to: u64, why: Asker) -> Result<()> {
        let row = self.session.next_row();
        // A small gzip member can expand to many thousands of rows. Feed the
        // decoder a little at a time, keeping sequential disk reads buffered.
        let length = (to - from).min(1024);
        self.buffer.resize(length as usize, 0);
        let seek = self.at.take() != Some(from);
        if seek || self.file.buffer().len() < self.buffer.len() {
            self.verify()?;
        }
        self.read_failed = true;
        if seek {
            self.file
                .seek(SeekFrom::Start(from))
                .map_err(|e| VcfError::from(e).before(row))?;
        }
        if let Err(e) = self.file.read_exact(&mut self.buffer) {
            self.verify()?;
            return Err(VcfError::from(e).before(row));
        }
        self.at = Some(from + length);
        if let Err(e) = self.session.feed(&self.buffer) {
            self.verify()?;
            // One scan chunk can contain good records before the first bad one.
            let next = if why == Asker::Scan {
                self.session.next_row()
            } else {
                row
            };
            return Err(VcfError::from(e).before(next));
        }
        self.read_failed = false;
        Ok(())
    }

    fn progress(&self) -> VcfProgress {
        let Some(p) = self.session.progress() else {
            return VcfProgress::default();
        };
        let held = p.held.filter(|_| self.session.first_pending().is_some());
        VcfProgress {
            bytes_read: p.bytes_read,
            bytes_total: p.bytes_total,
            variants: p.variants,
            results: p.results,
            unknown: p.unknown,
            to_look_up: p.to_look_up + p.counts_to_look_up,
            looked_up: p.looked_up,
            failed: p.failed,
            done: !self.read_failed && p.done && p.counts_to_look_up == 0 && held.is_none(),
            held,
        }
    }

    fn work(&mut self, client: Option<&Client>, cancel: &Cancel) -> Result<()> {
        self.complete(client, cancel).map_err(|error| {
            if self.session.pairs_pending() {
                error.explain(super::vcf_stream::PAIR_RESTART).before(1)
            } else {
                error
            }
        })
    }

    fn complete(&mut self, client: Option<&Client>, cancel: &Cancel) -> Result<()> {
        self.read_steps(cancel)?;
        if self.session.has_saved_chunk() {
            return Ok(());
        }
        let Some(client) = client else { return Ok(()) };
        if let Err(error) = self.look_up(client, cancel) {
            self.session.lose_pending(&error.to_string(), self.now());
            cancel.check()?;
            return Err(match self.session.first_pending() {
                Some(n) if error.code() == "connection_error" => error.before(n),
                _ => error,
            });
        }
        cancel.check()?;
        if let Some(held) = self.progress().held {
            let error = VcfError::new("connection_error", held.message);
            return Err(match self.session.first_pending() {
                Some(n) => error.before(n),
                None => error,
            });
        }
        Ok(())
    }

    // Only combine inputs with identical fields, transcripts and build. The session
    // tracks logical batches while the queue fills and splits actual requests.
    fn look_up(&mut self, client: &Client, cancel: &Cancel) -> Result<()> {
        let next_batch = |reader: &mut Self| {
            let (_, mut batch) = reader
                .session
                .next_batch(Some(client.request_size()), reader.now())?;
            Some((std::mem::take(&mut batch.variants), batch))
        };
        let mut next = next_batch(self);
        while let Some((mut names, selection)) = next.take() {
            let request = selection.clone();
            let mut queue = client.batch_queue(move |worker, variants| {
                worker.annotate_chunk(
                    variants,
                    request.assembly.as_deref(),
                    &request.transcripts,
                    request.fields.as_deref().unwrap_or_default(),
                )
            });
            let mut changed = false;
            loop {
                cancel.check()?;
                for name in names.drain(..) {
                    queue.add(name);
                }
                if !changed
                    && next.is_none()
                    && queue.has_capacity()
                    && let Some((more, batch)) = next_batch(self)
                {
                    if batch == selection {
                        names = more;
                        continue;
                    }
                    next = Some((more, batch));
                    queue.finish();
                }
                let Some(answer) = queue.pop(|| {}) else {
                    break;
                };
                let items = answer.map_err(VcfError::lookup)?;
                changed |= self.session.receive_items(items, self.now())?;
                self.verify()?;
                // Drain outstanding replies, then restart the whole question.
                if !changed {
                    self.read_steps(cancel)?;
                }
            }
            if changed {
                return Err(VcfError::new(
                    "data_changed",
                    "The service data changed during this question.",
                ));
            }
        }
        Ok(())
    }
}

/// The file, its real path, and what to compare it with later.
fn open_file(path: &Path) -> Result<(PathBuf, File, (PathBuf, Stamp))> {
    let original = std::path::absolute(path)?;
    let path = original.canonicalize()?;
    let file = File::open(&path)?;
    let stamp = Stamp::opened(&file)?;
    Ok((path, file, (original, stamp)))
}

fn incomplete() -> VcfError {
    VcfError::new(
        "incomplete",
        "The VCF reader could not finish this request.",
    )
}

// Queries mutate the cache and seek position, but never the user's rows or notes.
#[expect(
    clippy::disallowed_types,
    reason = "Read-only queries share the file position and the session's cache"
)]
type OpenReader = std::cell::RefCell<Reader>;
type Chart = (DiagramKind, Option<DiagramWho>, Option<DiagramData>);

/// An indexed VCF. Open once, then filter, count, edit notes or save it repeatedly.
/// Only [with_client](Self::with_client) permits coordinate lookups.
/// Use one thread per handle. Questions share a mutable cache and file cursor.
/// After a failed lookup, repeat the question to retry immediately.
/// After a stop, attach a fresh [Cancel] with [with_cancel](Self::with_cancel) and ask again.
/// Rows and edits survive the stop. Retry an interrupted save from the beginning.
/// If the input changes, questions fail with `file_changed`. Reopen the file before continuing.
#[derive(Debug)]
pub struct Vcf {
    reader: OpenReader,
    path: PathBuf,
    base: Ask,
    client: Option<Arc<Client>>,
    cancel: Cancel,
    save_id: u64,
}

impl Vcf {
    /// Index the file without contacting a service. Inspect [unreadable](Self::unreadable)
    /// for lines skipped during the scan.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with_cancel(path, Cancel::new())
    }

    /// Attach the token before reading the first byte.
    pub fn open_with_cancel(path: impl AsRef<Path>, cancel: Cancel) -> Result<Self> {
        Self::open_named(
            path.as_ref(),
            Named::default(),
            cancel,
            None,
            &crate::Transcripts::Canonical,
            None,
            |_| Ok(()),
        )
    }

    /// Index a pipe in memory. The token can interrupt the wait for its first byte.
    /// An already blocked producer may finish its read after this call returns.
    pub fn read_with_cancel(reader: impl Read + Send + 'static, cancel: Cancel) -> Result<Self> {
        cancel.check()?;
        let pipe = super::pipe::interruptible(reader, || false)?;
        Self::open_named(
            Path::new("-"),
            Named::default(),
            cancel,
            Some(pipe),
            &crate::Transcripts::Canonical,
            None,
            |_| Ok(()),
        )
    }

    #[doc(hidden)]
    pub fn open_named(
        path: &Path,
        named: Named,
        cancel: Cancel,
        pipe: Option<Box<dyn Read>>,
        transcripts: &crate::Transcripts,
        focus: Option<(
            &vcf::session::Search,
            Option<&crate::filter::Filter<vcf::Column>>,
        )>,
        check_build: impl FnOnce(&vcf::Header) -> std::result::Result<(), String>,
    ) -> Result<Self> {
        cancel.check()?;
        let pipe = match pipe {
            Some(p) => Some(p),
            None => super::pipe::named_pipe(path)?,
        };
        // Counts need random access even when the command got its input from a pipe.
        let mut source = None;
        let (path, file, size): (PathBuf, Box<dyn Source>, u64) = if let Some(input) = pipe {
            let bytes = super::files::read_all(input, &cancel)?;
            let size = bytes.len() as u64;
            (path.into(), Box::new(Cursor::new(bytes)), size)
        } else {
            let (path, file, found) = open_file(path)?;
            let size = found.1.size;
            source = Some(found);
            (path, Box::new(file), size)
        };
        let base = Ask::local(transcripts);
        let mut session = Session::new(size, named, base.clone())?;
        if let Some((search, filter)) = focus {
            session.focus(search, filter)
        }
        let mut reader = Reader::new(source, session, file);
        reader.read_steps(&cancel)?;
        check_build(reader.session.known_header().ok_or_else(incomplete)?)
            .map_err(|message| VcfError::new("unsupported_assembly", message))?;
        Ok(Self {
            reader: OpenReader::new(reader),
            base,
            path,
            client: None,
            cancel,
            save_id: 0,
        })
    }

    /// Allow requests for variant coordinates when the question requires them.
    pub fn with_client(mut self, client: &Client) -> Self {
        self.reader.get_mut().session.forget_answers();
        self.client = Some(self.cancel.client(client));
        self
    }

    /// Attach a token to subsequent work.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.reader.get_mut().session.forget_answers();
        self.client = self.client.as_deref().map(|c| cancel.client(c));
        self.cancel = cancel;
        self
    }

    /// Name the build for a file whose header omits it.
    pub fn assembly(mut self, build: &str) -> Result<Self> {
        let reader = self.reader.get_mut();
        reader.verify()?;
        let header = reader.session.known_header().ok_or_else(incomplete)?;
        Ask::file_build(header, Some(build))?;
        let named = Named {
            assembly: Some(build.into()),
            over_header: false,
        };
        reader.session.forget_answers();
        reader.session.ask_on(named, self.base.clone())?;
        reader.read_steps(&self.cancel)?;
        Ok(self)
    }

    /// Select transcripts for subsequent questions, discarding earlier answers.
    pub fn transcripts(mut self, transcripts: crate::Transcripts) -> Self {
        self.reader.get_mut().session.forget_answers();
        self.base.choose_transcripts(transcripts);
        self
    }

    /// Read relationships from a PED file.
    pub fn ped(mut self, path: impl AsRef<Path>) -> Result<Self> {
        self.reader.get_mut().session.forget_answers();
        self.reader.get_mut().verify()?;
        self.base.ped =
            Some(super::files::read_ped(path.as_ref()).map_err(|e| VcfError::new("usage", e))?);
        self.ask(self.base.clone(), None)?;
        Ok(self)
    }

    /// Assign samples to roles for the following questions.
    pub fn roles(mut self, roles: Roles) -> Self {
        self.reader.get_mut().session.forget_answers();
        self.base.roles = roles;
        self
    }
    /// Choose a sample for unqualified fields.
    pub fn sample(mut self, name: &str) -> Self {
        self.reader.get_mut().session.forget_answers();
        self.base.sample = Some(name.into());
        self
    }

    // A session restart invalidates even pages and chart parts we have already collected.
    // Repeat the entire operation, including opening a new temporary output for saves.
    fn stable<T>(&self, mut operation: impl FnMut() -> Result<T>) -> Result<T> {
        for _ in 0..3 {
            match operation() {
                Err(e) if e.code() == "data_changed" => continue,
                result => return result,
            }
        }
        // An older answer may have arrived last. The next call needs a fresh
        // release history so it can use whichever release has settled.
        self.reader.borrow_mut().session.forget_answers();
        Err(VcfError::new(
            "data_changed",
            "The service data changed repeatedly. Try again when the release is stable.",
        ))
    }

    fn ask(&self, mut ask: Ask, within: Option<&str>) -> Result<()> {
        self.reader.borrow_mut().verify()?;
        self.cancel.check()?;
        if let Some(line) = within
            .or(ask.filter.as_deref())
            .filter(|s| !s.trim().is_empty())
        {
            let filter =
                vcf::read_filter(line).map_err(|e| VcfError::new("invalid_filter", e.message))?;
            if let Some(client) = &self.client {
                ask.combinations = client.clinvar_names(&filter);
            } else if vcf::lookup_field(|c| filter.names(&|x| x == c)).is_some() {
                return Err(VcfError::offline());
            }
        }
        if self.client.is_none() {
            if let Some(line) = &ask.sort {
                let order =
                    SortOrder::parse(line).map_err(|e| VcfError::new("invalid_sort", e.message))?;
                if order.reply_fields().next().is_some() {
                    return Err(VcfError::offline());
                }
            }
            if let Some(names) = &ask.columns {
                let cols = TableColumns::parse(&names.join(","))
                    .map_err(|e| VcfError::new("invalid_columns", e.message))?;
                if cols.lookup_field().is_some() {
                    return Err(VcfError::offline());
                }
            }
        }
        let mut reader = self.reader.borrow_mut();
        reader.session.ask(ask)?;
        // A new call can retry held lookups immediately. Only this question's
        // missing answers will be requested.
        reader.session.try_again(None);
        reader.read_failed = false;
        reader.work(self.client.as_deref(), &self.cancel)
    }

    /// Explain a row, site or gene against the filter. Without a client,
    /// report pending conditions using only the values already available.
    #[doc(hidden)]
    pub fn why(
        &self,
        mut search: vcf::session::Search,
        filter: Option<&str>,
        keep_unknown: bool,
    ) -> Result<(vcf::session::Explanation, vcf::Summary)> {
        self.require_readable()?;
        let failed = if search.gene() {
            self.choices("gene")?;
            self.reader.borrow().session.failed_lookups().clone()
        } else {
            Default::default()
        };
        let mut ask = self.base.clone();
        ask.filter = filter.map(str::to_owned);
        ask.keep_unknown = keep_unknown;
        if self.client.is_some() {
            self.stable(|| self.ask(ask.clone(), None))?;
        } else {
            let mut reader = self.reader.borrow_mut();
            reader.session.ask(ask)?;
            reader.read_steps(&self.cancel)?;
        }
        let reader = self.reader.borrow();
        loop {
            self.cancel.check()?;
            if let Some(found) = reader.session.why(&mut search) {
                return Ok((found, reader.session.report_after(&failed)));
            }
        }
    }

    /// Number of matching alleles. None selects the whole file.
    /// Check [progress](Self::progress) for failed lookups after counting.
    pub fn count(&self, filter: Option<&str>) -> Result<usize> {
        self.stable(|| {
            let mut ask = self.base.clone();
            ask.filter = filter.map(String::from);
            self.ask(ask, None)?;
            let progress = self.reader.borrow().progress();
            if !progress.done {
                return Err(incomplete());
            }
            Ok(progress.results)
        })
    }

    /// Choose a filter, order and columns for one question.
    pub fn rows(&self) -> VcfRows<'_> {
        VcfRows {
            file: self,
            ask: self.base.clone(),
        }
    }

    /// Values and counts for a column across the whole file, regardless of the last filter.
    /// For `two_hits`, reuse the last unqualified `two_hits` result or explain what it needs.
    pub fn choices(&self, field: &str) -> Result<Choices> {
        self.stable(|| {
            self.reader.borrow_mut().verify()?;
            let wish = ChoicesWish {
                complete: true,
                field: field.into(),
                search: None,
                most: None,
            };
            let column = wish.field()?.1;
            if column.two_hits() {
                self.cancel.check()?;
                return self
                    .reader
                    .borrow_mut()
                    .session
                    .choices(wish)?
                    .ok_or_else(incomplete);
            }
            if column.reply_field().is_some() && self.client.is_none() {
                return Err(VcfError::offline());
            }
            self.ask(self.base.clone(), None)?;
            let mut reader = self.reader.borrow_mut();
            if let Some(found) = reader.session.choices(wish.clone())? {
                return Ok(found);
            }
            reader.work(self.client.as_deref(), &self.cancel)?;
            reader.session.choices(wish)?.ok_or_else(incomplete)
        })
    }

    /// Count one diagram, specifying the focal role when both child and tumor are present.
    pub fn diagram(
        &self,
        kind: DiagramKind,
        within: Option<&str>,
        who: Option<DiagramWho>,
    ) -> Result<DiagramData> {
        if kind == DiagramKind::Effects && self.client.is_none() {
            self.reader.borrow_mut().verify()?;
            return Err(VcfError::offline());
        }
        self.stable(|| {
            self.ask(self.base.clone(), within)?;
            self.finish_diagram(kind, within, who)
        })
    }

    fn finish_diagram(
        &self,
        kind: DiagramKind,
        within: Option<&str>,
        who: Option<DiagramWho>,
    ) -> Result<DiagramData> {
        let mut reader = self.reader.borrow_mut();
        let line = within.map(String::from);
        reader.session.diagram(kind, line.clone(), who)?;
        reader.work(self.client.as_deref(), &self.cancel)?;
        match reader.session.diagram(kind, line, who)? {
            Some(DiagramResult::Final(data)) => Ok(data),
            _ => Err(incomplete()),
        }
    }

    /// Every available diagram for the same filter. Keep omissions distinct from empty bars.
    #[doc(hidden)]
    pub fn diagrams(&self, within: Option<&str>) -> Result<(Vec<Chart>, vcf::Summary)> {
        self.stable(|| {
            self.require_readable()?;
            self.ask(self.base.clone(), within)?;
            let kinds = self.reader.borrow().session.diagrams();
            let charts = kinds
                .into_iter()
                .map(|(kind, who)| {
                    let include = self.client.is_some() || kind != DiagramKind::Effects;
                    let data = include
                        .then(|| self.finish_diagram(kind, within, who))
                        .transpose()?;
                    Ok((kind, who, data))
                })
                .collect::<Result<_>>()?;
            Ok((charts, self.reader.borrow().session.report_build()))
        })
    }

    /// Family circle parts and questions. With `two_hits`, only the whole has a filter because another condition would retest both partners.
    pub fn family_counts(&self, within: Option<&str>) -> Result<DiagramData> {
        self.diagram(DiagramKind::Family, within, None)
    }
    /// Tumor and normal circle parts.
    pub fn tumor_normal_counts(&self, within: Option<&str>) -> Result<DiagramData> {
        self.diagram(DiagramKind::TumorNormal, within, None)
    }
    /// Share of reads in the focal sample.
    pub fn share_bars(&self, within: Option<&str>) -> Result<DiagramData> {
        self.diagram(DiagramKind::Shares, within, None)
    }
    /// Kinds of effects reported by the service.
    pub fn effect_bars(&self, within: Option<&str>) -> Result<DiagramData> {
        self.diagram(DiagramKind::Effects, within, None)
    }

    /// Snapshot of the active question, including any held requests.
    pub fn progress(&self) -> VcfProgress {
        let mut reader = self.reader.borrow_mut();
        if reader.verify().is_err() || self.cancel.stopped() {
            return VcfProgress::default();
        }
        reader.progress()
    }

    /// Lines skipped by the reader, including the first reasons.
    pub fn unreadable(&self) -> Unreadables {
        self.reader.borrow().session.unreadable().clone()
    }

    /// Set or clear a note by data row (starting at one) and alternate allele.
    pub fn set_note(&mut self, row: usize, alt: &str, note: &str) -> Result<()> {
        self.reader.get_mut().verify()?;
        self.reader.get_mut().session.set_note(row, alt, note)?;
        Ok(())
    }
    /// Current notes and pending removals.
    pub fn notes(&self) -> Vec<Note> {
        self.reader
            .borrow()
            .session
            .my_notes()
            .into_iter()
            .map(Note::from)
            .collect()
    }
    /// Number of notes and unsaved edits.
    pub fn note_counts(&self) -> Counts {
        self.reader.borrow().session.note_counts()
    }

    fn require_readable(&self) -> Result<()> {
        self.reader.borrow_mut().verify()?;
        if let Some(line) = self.unreadable().first.first() {
            return Err(VcfError::new(
                "invalid_vcf",
                format!("Unreadable line {}: {}", line.line, line.reason),
            ));
        }
        Ok(())
    }

    /// Write the full VCF with notes, or the usual table for .tsv and .xlsx, adding annotations if a client is attached.
    /// An unsuccessful write leaves both the destination and saved-note state alone.
    pub fn save(&mut self, path: impl AsRef<Path>) -> Result<()> {
        self.save_id += 1;
        self.stable(|| self.save_once(path.as_ref()))
    }

    fn save_once(&self, path: &Path) -> Result<()> {
        self.require_readable()?;
        check_path(Some(&self.path), path)?;
        let format = super::vcf_stream::save_format(path)?;
        self.ask(self.base.clone(), None)?;
        let id = self.save_id;
        let mut reader = self.reader.borrow_mut();
        let mut out = atomic::file(path)?;
        reader
            .session
            .save(id, Form::native(self.client.is_none(), format))?
            .ok_or_else(incomplete)?;
        let write = || -> Result<()> {
            loop {
                self.cancel.check()?;
                if let Some(chunk) = reader.session.next_saved(id)? {
                    out.write_all(chunk.bytes.as_deref().unwrap_or(chunk.text.as_bytes()))?;
                    if chunk.done {
                        break;
                    }
                } else {
                    reader.work(self.client.as_deref(), &self.cancel)?;
                }
            }
            self.cancel.check()?;
            reader.verify()?;
            out.commit()?;
            reader.session.confirm_saved(id, None)?;
            Ok(())
        };
        let result = write();
        if result.is_err() {
            reader.session.stop_saving(id);
        }
        result
    }
}

/// The filter, order and columns for one [Vcf::rows] call.
#[derive(Debug)]
pub struct VcfRows<'a> {
    file: &'a Vcf,
    ask: Ask,
}
impl VcfRows<'_> {
    /// Select matching alleles.
    pub fn filter(mut self, line: &str) -> Self {
        self.ask.filter = Some(line.into());
        self
    }
    /// Sort as in the command, for example `position desc`.
    pub fn order(mut self, line: &str) -> Self {
        self.ask.sort = Some(line.into());
        self
    }
    /// Select table columns in this order.
    pub fn columns(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.ask.columns = Some(names.into_iter().map(Into::into).collect());
        self
    }

    /// Collect one entry per matching allele. Its lines follow the requested column order.
    pub fn collect(self) -> Result<Vec<Shown>> {
        self.file.stable(|| {
            let mut rows = Vec::new();
            self.visit(false, |page| {
                rows.extend(page);
                Ok(())
            })?;
            Ok(rows)
        })
    }

    /// Collect nullable columns, preserving the cause of each absent value.
    pub fn frame(self) -> Result<Vec<vcf::FrameColumn>> {
        let names = self.ask.columns.as_ref().ok_or_else(incomplete)?;
        let columns = TableColumns::parse(&names.join(","))
            .map_err(|e| VcfError::new("invalid_columns", e.message))?;
        self.file.stable(|| {
            let mut data: Vec<_> = columns
                .iter()
                .map(|(name, c)| vcf::FrameColumn {
                    name: name.to_owned(),
                    values: c.values(),
                    states: Vec::new(),
                })
                .collect();
            let mut partners = Vec::new();
            self.visit(true, |page| {
                for entry in page {
                    if let Some(list) = entry.partners {
                        partners.extend(std::iter::repeat_n(list, entry.lines.len()));
                    }
                    for line in entry.lines {
                        if line.len() != data.len() {
                            return Err(incomplete());
                        }
                        for (column, cell) in data.iter_mut().zip(line) {
                            column
                                .push(cell)
                                .map_err(|e| VcfError::new("invalid_value", e))?;
                        }
                    }
                }
                Ok(())
            })?;
            if !partners.is_empty() {
                data.push(vcf::FrameColumn {
                    name: "partners".into(),
                    values: vcf::Values::Partners(partners),
                    states: Vec::new(),
                });
            }
            Ok(data)
        })
    }

    fn visit(&self, frame: bool, mut append: impl FnMut(Vec<Shown>) -> Result<()>) -> Result<()> {
        let file = self.file;
        file.ask(self.ask.clone(), None)?;
        let mut reader = file.reader.borrow_mut();
        let mut from = 0;
        let progress = reader.progress();
        if !progress.done {
            return Err(incomplete());
        }
        while from < progress.results {
            let view = View {
                from,
                // Give even the first page room to grow while /info is in flight.
                count: file.client.as_deref().map_or(200, |c| {
                    c.batch_window()
                        .max(super::limits::LARGEST_BATCH as usize)
                        .min(progress.results)
                }),
                noted: false,
            };
            reader.session.page(view);
            reader.work(file.client.as_deref(), &file.cancel)?;
            let page = reader
                .session
                .page_for(view, frame)
                .ok_or_else(incomplete)?;
            if page.total != progress.results
                || page.entries.len() != view.count.min(page.total - view.from)
            {
                return Err(incomplete());
            }
            from += page.entries.len();
            append(page.entries)?;
        }
        reader.verify()
    }
}

#[cfg(test)]
mod tests {
    use super::{Cancel, Cursor, Vcf};
    use std::io::BufReader;

    #[test]
    fn reread_errors_name_the_requested_row() {
        let mut text =
            "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n".to_owned();
        for n in 1..=400 {
            text.push_str(&format!("chr1\t{n}\t.\tA\tG\t90\tPASS\t.\n"));
        }
        for (filter, row) in [("pass", 201), ("position > 323", 324)] {
            let mut v = Vcf::read_with_cancel(Cursor::new(text.clone()), Cancel::new()).unwrap();
            // An I/O failure after a successful scan, independent of any metadata change.
            v.reader.get_mut().file = BufReader::new(Box::new(Cursor::new(Vec::new())));
            let e = v.rows().filter(filter).collect().unwrap_err();
            assert_eq!((e.code(), e.first_unfinished()), ("io_error", Some(row)));
            assert!(!v.progress().done);
            assert_eq!(v.count(None).unwrap(), 400);
        }

        let mut v = Vcf::read_with_cancel(Cursor::new(text), Cancel::new()).unwrap();
        v.set_note(300, "G", "pending").unwrap();
        v.reader.get_mut().file = BufReader::new(Box::new(Cursor::new(Vec::new())));
        let out = std::env::temp_dir().join(format!("vcf-reread-{}.vcf", std::process::id()));
        let e = v.save(&out).unwrap_err();
        assert_eq!((e.code(), e.first_unfinished()), ("io_error", Some(1)));
        assert!(!out.exists() && !v.notes()[0].saved && !v.progress().done);
    }
}
