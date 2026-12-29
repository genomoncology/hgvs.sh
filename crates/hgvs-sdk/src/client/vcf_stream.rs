//! Native, single-pass VCF driver. Callers supply a writer, cancellation and progress.
//! Keep the header available to the caller until the build and sample choices are settled.

use super::super::vcf::{People, Reads, Roles, read_filter, session::Ask};
pub use super::atomic::{Destination, OutputSink, exit_without_files, file};
mod paired;
use super::files::{Cancel, VcfError, check_path};
pub use super::pipe::interruptible;
use super::sort::Sorter;
use crate::{
    AnnotationResult, BatchItem, BatchQueue, BatchRequest, Client, Failure, Transcripts,
    filter::{Answer, Filter},
    vcf::{
        AnnotatedVcf, Cast, Column, Header, LOOKUP_OFF, LineFault, Lookup, MAX_LINE_BYTES,
        NO_HEADER, NoteField, Outcome, Question, Row, Screened, Selection, SortKey, SortOrder,
        Summary, Table, TableColumns, blank_line, line, on_build, without_mark,
    },
    wants_path,
};
use flate2::read::MultiGzDecoder;
use paired::Paired;
use serde::Serialize;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufRead, BufReader, Cursor, Read},
    path::Path,
};
use std::{path::PathBuf, sync::Arc};

/// The part of a reply that says how common a variant is.
const GNOMAD: &str = "gnomad";
pub(super) const PAIR_RESTART: &str = "This two_hits question needs the whole file again.";
const ROW_BUFFER_FLOOR: usize = 256;
/// How many rows without an answer may wait for the first one, whose release the header names.
const MOST_HELD_ROWS: usize = 1000;
const BYTE_BUFFER_CAP: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Ndjson,
    Vcf,
    Tsv,
    Xlsx,
}

use super::vcf::SaveFormat as Named;
use crate::vcf::session::Format as SaveFormat;

/// Both Rust save calls take their format solely from the output name.
pub(super) fn save_format(path: &Path) -> Result<SaveFormat, VcfError> {
    if path.extension().is_none() {
        return Ok(SaveFormat::Vcf);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some((format, _)) = Named::of(&name).filter(|(format, _)| *format != Named::Csv) {
        return Ok(format.into());
    }
    Err(VcfError::new(
        "usage",
        "Choose a file ending in .vcf, .vcf.gz, .vcf.bgz, .tsv or .xlsx.",
    ))
}

impl Format {
    pub fn for_path(path: &Path) -> Self {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"))
        {
            Self::Xlsx
        } else {
            Self::Vcf
        }
    }

    fn is_table(self) -> bool {
        matches!(self, Self::Tsv | Self::Xlsx)
    }
}

/// Choices already parsed by the caller. A missing client disables requests.
#[derive(Debug)]
pub struct Options {
    pub assembly: String,
    pub transcripts: Transcripts,
    pub fields: Vec<String>,
    pub out_format: Format,
    pub filter: Option<Filter<Column>>,
    pub order: Option<SortOrder>,
    pub columns: Option<TableColumns>,
    pub keep_unknown: bool,
    pub left_out_by_share: bool,
    /// Whether the reader can pause between two rows.
    pub may_wait: bool,
}

/// Both counts are cumulative, in finished rows and refused alleles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Tick(usize, usize),
    Batch(usize, usize),
    Writing,
    Sorting,
    Finishing,
}

#[derive(Debug)]
pub enum InputError {
    Open(io::Error),
    Directory,
    Prefix(io::Error),
    Header(io::Error),
    Invalid(String),
    Cancelled,
}

#[derive(Debug)]
pub enum Cause {
    Cancelled,
    Read(io::Error),
    Invalid(String),
    Lookup {
        failure: Failure,
        missing_frequencies: Option<(String, Vec<String>)>,
    },
}

#[derive(Debug)]
pub enum Stop {
    Write(io::Error),
    Workbook(String),
    Sorting {
        written: usize,
        total: usize,
    },
    Rows {
        cause: Cause,
        restart: Option<&'static str>,
        first_unfinished: usize,
        refused: usize,
        faults: usize,
        destination: Destination,
    },
}

impl From<io::Error> for Stop {
    fn from(err: io::Error) -> Self {
        if err
            .get_ref()
            .is_some_and(|cause| cause.is::<crate::core::xlsx::Limit>())
        {
            Self::Workbook(err.to_string())
        } else {
            Self::Write(err)
        }
    }
}

#[derive(Serialize)]
struct NdjsonRow<'a> {
    row: usize,
    chrom: &'a str,
    pos: u64,
    id: &'a str,
    #[serde(rename = "ref")]
    ref_allele: &'a str,
    /// The alleles that met the filter.
    #[serde(skip_serializing_if = "Option::is_none")]
    matched: Option<Vec<&'a str>>,
    alts: &'a [AltEntry],
}

/// One alternate allele of a streamed VCF row.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct AltEntry {
    /// Original ALT.
    pub alt: String,
    #[serde(flatten)]
    pub outcome: Outcome,
    /// Other changes on the opposite copy, only with the two_hits filter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partners: Option<Vec<crate::vcf::Partner>>,
    /// Service warnings in JSON Lines. Empty after a quiet lookup, omitted without an answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings: Option<String>,
    /// What the output shows, when it can't be cut from the reply that the filter reads.
    #[serde(skip)]
    shown: Option<Box<AnnotationResult>>,
    /// The filter's answer for each line of a table, when the transcripts may differ.
    #[serde(skip)]
    lines: Vec<Answer>,
}

enum AltSlot {
    Pending { alt: String },
    Ready(Box<AltEntry>),
}

struct PendingRow {
    /// Its place among the rows that wait or waited here.
    place: usize,
    number: usize,
    line: String,
    screened: Option<Vec<Screened>>,
    alts: Vec<AltSlot>,
    unresolved: usize,
}

enum LineError {
    Io(io::Error),
    Text(LineFault),
}

/// A reader positioned just after the column header.
struct Input {
    header: Header,
    header_lines: Vec<String>,
    reader: BufReader<Box<dyn Read>>,
}

impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Input")
            .field("header_lines", &self.header_lines.len())
            .finish_non_exhaustive()
    }
}

impl Input {
    fn open(
        path: &Path,
        keep_header: bool,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Self, InputError> {
        if let Some(pipe) = super::pipe::named_pipe(path).map_err(InputError::Open)? {
            return Self::read(pipe, keep_header, stopped);
        }
        #[cfg(windows)]
        if path.is_dir() {
            return Err(InputError::Directory);
        }
        let file = File::open(path).map_err(InputError::Open)?;
        if file.metadata().is_ok_and(|meta| meta.is_dir()) {
            return Err(InputError::Directory);
        }
        Self::read(Box::new(file), keep_header, stopped)
    }

    fn read(
        raw: Box<dyn Read>,
        keep_header: bool,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Self, InputError> {
        let mut reader = open_vcf_reader(raw, stopped)?;
        let (header, header_lines) = read_header(&mut reader, keep_header, stopped)?;
        Ok(Self {
            header,
            header_lines,
            reader,
        })
    }
}

fn open_vcf_reader(
    mut raw: Box<dyn Read>,
    stopped: &dyn Fn() -> bool,
) -> Result<BufReader<Box<dyn Read>>, InputError> {
    let mut magic = [0u8; 2];
    let mut read_so_far = 0;
    while read_so_far < magic.len() {
        if stopped() {
            return Err(InputError::Cancelled);
        }
        let Some(slice) = magic.get_mut(read_so_far..) else {
            break;
        };
        match raw.read(slice) {
            Ok(0) => break,
            Ok(n) => read_so_far += n,
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(_) if stopped() => {
                return Err(InputError::Cancelled);
            }
            Err(err) => return Err(InputError::Prefix(err)),
        }
    }
    let prefix = magic.get(..read_so_far).unwrap_or(&[]).to_vec();
    let chained = Cursor::new(prefix).chain(raw);
    let stream: Box<dyn Read> = if read_so_far == 2 && magic == [0x1f, 0x8b] {
        Box::new(MultiGzDecoder::new(chained))
    } else {
        Box::new(chained)
    };
    Ok(BufReader::with_capacity(64 * 1024, stream))
}

fn read_bounded_line<'a>(
    reader: &mut BufReader<Box<dyn Read>>,
    buf: &'a mut Vec<u8>,
) -> Result<Option<&'a str>, LineError> {
    let limit = (MAX_LINE_BYTES + 3 - buf.len()) as u64;
    reader
        .by_ref()
        .take(limit)
        .read_until(b'\n', buf)
        .map_err(LineError::Io)?;
    if buf.is_empty() {
        return Ok(None);
    }
    line(buf).map(Some).map_err(LineError::Text)
}

/// The header, and its lines when the output repeats them.
fn read_header(
    reader: &mut BufReader<Box<dyn Read>>,
    keep_header: bool,
    stopped: &dyn Fn() -> bool,
) -> Result<(Header, Vec<String>), InputError> {
    let mut line_buf = Vec::new();
    let mut header = Header::default();
    let mut lines = Vec::new();
    for line_no in 1.. {
        line_buf.clear();
        let line = loop {
            if stopped() {
                return Err(InputError::Cancelled);
            }
            match read_bounded_line(reader, &mut line_buf) {
                Err(LineError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Ok(Some(line)) => break line,
                Ok(None) => return Err(InputError::Invalid(NO_HEADER.to_owned())),
                Err(LineError::Io(_)) if stopped() => return Err(InputError::Cancelled),
                Err(LineError::Io(e)) => return Err(InputError::Header(e)),
                Err(LineError::Text(fault)) => {
                    return Err(InputError::Invalid(fault.in_header(line_no)));
                }
            }
        };
        let line = without_mark(line, line_no);
        let done = header.read(line, line_no).map_err(InputError::Invalid)?;
        if keep_header {
            lines.push(line.to_owned());
        }
        if done {
            break;
        }
    }
    Ok((header, lines))
}

/// What the service says about one variant.
struct Reply {
    result: AnnotationResult,
    /// What the output shows, when it can't be cut from `result`.
    shown: Option<AnnotationResult>,
}

/// Ask about rows of the file, each with the file's genome build.
///
/// A row that the service refuses is asked again without the build. An older service can refuse it for
/// the build alone, and only then does it say whether the bases fit the other build.
fn ask_rows(
    client: &Client,
    rows: &[String],
    assembly: &str,
    transcripts: &Transcripts,
    fields: &[String],
) -> Result<Vec<BatchItem<AnnotationResult>>, Failure> {
    let ask = |names: &[String]| {
        let request = BatchRequest::new(names)
            .assembly(assembly)
            .transcripts(transcripts.clone())
            .fields(fields);
        client
            .annotate_batch(request)
            .collect::<Result<Vec<_>, _>>()
    };
    let names: Vec<_> = rows.iter().map(|row| on_build(row, assembly)).collect();
    let mut items = ask(&names)?;
    let mut refused = Vec::new();
    for ((item, row), name) in items.iter_mut().zip(rows).zip(&names) {
        match item {
            BatchItem::Ok { result } => result.answer_row(row),
            BatchItem::Error { input, error, .. } => {
                row.clone_into(input);
                if name != row && !error.is_row_fault() {
                    refused.push((row.clone(), item));
                }
            }
        }
    }
    if refused.is_empty() {
        return Ok(items);
    }
    let (rows, places): (Vec<_>, Vec<_>) = refused.into_iter().unzip();
    for ((place, item), row) in places.into_iter().zip(ask(&rows)?).zip(&rows) {
        *place = item;
        if let BatchItem::Ok { result } = place {
            result.answer_row(row);
        }
    }
    Ok(items)
}

fn ask(
    question: &Question,
    assembly: &str,
    client: &Client,
    variants: &[String],
) -> Result<Vec<BatchItem<Reply>>, Failure> {
    let ask = |transcripts: &Transcripts, fields: &[String]| {
        ask_rows(client, variants, assembly, transcripts, fields)
    };
    let replies = ask(question.scope(), &question.asked)?.into_iter();
    let replies = replies.map(|item| match item {
        BatchItem::Ok { result } => BatchItem::Ok {
            result: Reply {
                result,
                shown: None,
            },
        },
        BatchItem::Error { input, error, more } => BatchItem::Error { input, error, more },
    });
    let mut replies: Vec<_> = replies.collect();
    if question.shows_another() && wants_path(&question.sorted, "names") {
        for (reply, item) in replies
            .iter_mut()
            .zip(ask(&question.transcripts, &question.sorted)?)
        {
            match (&mut *reply, item) {
                (BatchItem::Ok { result: reply }, BatchItem::Ok { result }) => {
                    reply.shown = Some(result);
                }
                (BatchItem::Ok { .. }, BatchItem::Error { input, error, more }) => {
                    *reply = BatchItem::Error { input, error, more };
                }
                (BatchItem::Error { .. }, _) => {}
            }
        }
    }
    Ok(replies)
}

/// Why the service refused a question about gnomAD, if it holds it only for other builds. Its own
/// message names no source.
fn no_frequencies(
    failure: &Failure,
    client: &Client,
    asked: &[String],
    assembly: &str,
) -> Option<Vec<String>> {
    if failure.body.error.code != "source_unavailable" || !wants_path(asked, GNOMAD) {
        return None;
    }
    let info = client.info().ok()?;
    let has_it = |sources: &[String]| sources.iter().any(|source| source == GNOMAD);
    let holding = info
        .assemblies
        .into_iter()
        .filter(|build| has_it(&build.sources));
    let holding: Vec<_> = holding.map(|build| build.name).collect();
    (!holding.iter().any(|name| name == assembly)).then_some(holding)
}

struct Service {
    client: Arc<Client>,
    queue: BatchQueue<Reply>,
}

struct VcfRunner<'a> {
    paired: Option<Box<Paired>>,
    assembly: String,
    question: Question,
    selection: Option<Selection>,
    /// The sample whose values a field without a name in front has.
    sample: Option<usize>,
    /// None when nothing may be looked up.
    service: Option<Service>,
    out_format: Format,
    /// None when the output is no table.
    table: Option<Table>,
    book: Option<crate::core::xlsx::Book>,
    annotated: AnnotatedVcf,
    stopped: Box<dyn Fn() -> bool + 'a>,
    sink: OutputSink<'a>,
    header: Header,
    header_lines: Vec<String>,
    header_written: bool,
    /// Rows of a VCF that are done, and wait for the header.
    held: Vec<u8>,
    progress: Box<dyn FnMut(Event) + 'a>,
    rows: Option<VecDeque<VcfRow>>,
    summary: Summary,
    hidden_warnings: (usize, String),
    rows_queued: usize,
    rows_emitted: usize,
    pending_rows: VecDeque<PendingRow>,
    pending_bytes: usize,
    batch_targets: VecDeque<(usize, usize)>,
    scratch: String,
}

impl Options {
    /// Bind columns and filters to the samples in this header before planning any requests.
    fn selection(
        &mut self,
        cast: Option<&Cast>,
        header: &Header,
        looks_up: bool,
    ) -> (Option<Selection>, Option<Table>) {
        let mut filter = self.filter.take();
        let mut columns = self.columns.take();
        let mut samples = Vec::new();
        if let Some(cast) = cast {
            filter = filter.map(|filter| cast.filter(filter));
            columns = columns.map(|columns| cast.columns(columns));
            samples = cast.samples().to_vec();
        }
        let sample = samples.first().copied();
        let table = self.out_format.is_table().then(|| {
            let fields = looks_up.then_some(&*self.fields);
            let mut table = Table::new(
                fields,
                columns.as_ref(),
                filter.as_ref(),
                self.order.as_ref(),
                sample,
            );
            if columns.is_none() && header.notes().is_declared() {
                table.show_notes();
            }
            table
        });
        let selection = filter.map(|filter| {
            let mut rows = Selection::new(filter, samples, self.keep_unknown);
            if self.left_out_by_share {
                rows = rows.left_out_by_share();
            }
            if rows.filter.sample().is_none() {
                rows.note_samples(header);
            }
            rows
        });
        (selection, table)
    }

    fn runner<'a>(
        mut self,
        stream: VcfStream,
        cast: Option<&Cast>,
        sink: OutputSink<'a>,
        stopped: Box<dyn Fn() -> bool + 'a>,
        progress: Box<dyn FnMut(Event) + 'a>,
    ) -> (VcfRunner<'a>, Lines) {
        let Input {
            reader,
            header,
            header_lines,
        } = stream.input;
        let client = stream.client;
        let has_columns = self.columns.is_some();
        let (selection, table) = self.selection(cast, &header, client.is_some());
        let sample = cast.and_then(|cast| cast.samples().first().copied());
        let Options {
            assembly,
            transcripts,
            fields,
            out_format,
            order,
            may_wait,
            ..
        } = self;
        let question = Question::new(
            fields,
            transcripts,
            selection.as_ref().map(|rows| &rows.filter),
            order.as_ref(),
            (out_format.is_table(), has_columns),
        );
        let sink = match order {
            Some(order) => OutputSink::Sorted(Box::new(Sorter::new(order, sample)), Box::new(sink)),
            None => sink,
        };
        let service = client.map(|client| {
            let (mut question, assembly) = (question.clone(), assembly.clone());
            if selection.as_ref().is_some_and(|s| s.filter.before_gene()) {
                question.asked.retain(|field| !field.starts_with("names"));
            }
            let queue = client
                .batch_queue(move |worker, variants| ask(&question, &assembly, worker, variants));
            Service { client, queue }
        });
        let looked_up = service.is_some().then_some(&*question.fields);
        let annotated = AnnotatedVcf::new(selection.is_some(), looked_up);
        let mut summary = Summary::new(selection.as_ref(), question.is_only_listed());
        if table.as_ref().is_some_and(Table::hides_answers) {
            summary.count_lines();
        }

        if let Some(cast) = cast {
            summary.read_from(cast);
            summary.count_people(cast.family().cloned(), cast.shares().to_vec());
            summary.read_as(&header);
        }
        let mut runner = VcfRunner {
            paired: None,
            rows: None,
            assembly,
            question,
            table,
            book: None,
            annotated,
            selection,
            sample,
            service,
            out_format,
            stopped,
            sink,
            header,
            header_lines,
            header_written: false,
            held: Vec::new(),
            progress,
            summary,
            hidden_warnings: Default::default(),
            rows_queued: 0,
            rows_emitted: 0,
            pending_rows: VecDeque::new(),
            pending_bytes: 0,
            batch_targets: VecDeque::new(),
            scratch: String::new(),
        };
        runner.ask_for_names();
        (
            runner,
            Lines {
                reader,
                may_wait,
                buf: Vec::new(),
                next_row: 0,
                pending_blank: None,
            },
        )
    }
}

impl VcfRunner<'_> {
    fn restart(&self) -> Option<&'static str> {
        self.selection.as_ref()?.filter.pairs.map(|_| PAIR_RESTART)
    }

    /// The rows of the file that are done: written, or left out by the filter.
    fn finished_rows(&self) -> usize {
        if self.restart().is_some() {
            return 0;
        }
        self.pending_rows
            .front()
            .map_or(self.summary.rows_read(), |row| row.number - 1)
    }

    fn ensure_header_written(&mut self) -> io::Result<()> {
        // A sorted list writes its header at the end, so a run that stops early leaves nothing.
        if matches!(self.sink, OutputSink::Sorted(..)) {
            return Ok(());
        }
        let is_waiting = !self.header_written
            && self.out_format == Format::Vcf
            && self.annotated.has_clinvar()
            && self.summary.clinvar().is_none();
        if is_waiting {
            if self.rows_emitted < MOST_HELD_ROWS {
                return Ok(());
            }
            if let Some(release) = self.clinvar_release() {
                self.summary.see_clinvar(&release);
            }
        }
        self.let_go()
    }

    /// Write the header, and the rows that waited for it.
    fn let_go(&mut self) -> io::Result<()> {
        if std::mem::replace(&mut self.header_written, true) {
            return Ok(());
        }
        self.write_header()?;
        self.sink.write_all(&std::mem::take(&mut self.held))
    }

    fn write_header(&mut self) -> io::Result<()> {
        match self.out_format {
            Format::Ndjson => Ok(()),
            Format::Vcf => self.write_vcf_header(),
            Format::Tsv | Format::Xlsx => self.write_table_header(),
        }
    }

    fn write_vcf_header(&mut self) -> io::Result<()> {
        let lines = std::mem::take(&mut self.header_lines);
        let release = self.summary.clinvar();
        let header = self.annotated.header(&self.header, &lines, release);
        self.sink.write_all(header.as_bytes())
    }

    /// What the service has, if so many rows have no answer that the header can't wait for one.
    fn clinvar_release(&self) -> Option<String> {
        let info = self.service.as_ref()?.client.info().ok()?;
        let mut builds = info.assemblies.into_iter();
        let build = builds.find(|build| build.name == self.assembly)?;
        build.releases.get("clinvar").cloned()
    }

    fn write_table_header(&mut self) -> io::Result<()> {
        if self.out_format == Format::Xlsx {
            self.book = Some(crate::core::xlsx::Book::new()?);
        }
        match &self.table {
            Some(table) => self.sink.write_cells(table.header(), &mut self.book, table),
            None => Ok(()),
        }
    }

    /// Ask whether the service has ClinVar's list of names, if the filter wants to know why there is
    /// no classification. Without an answer nobody can tell, and the filter says so.
    fn ask_for_names(&mut self) {
        let (Some(rows), Some(service)) = (&mut self.selection, &self.service) else {
            return;
        };
        let names = service.client.clinvar_names(rows.filter.filter());
        rows.filter = rows.filter.clone().with_names(names);
    }

    // Stop when the iterator has a row, or finish the entire file for a writer.
    fn advance(&mut self, lines: &mut Lines) -> Result<bool, Stop> {
        let Lines {
            reader,
            buf: line_buf,
            next_row,
            pending_blank,
            may_wait,
        } = lines;
        'rows: loop {
            if (self.stopped)() {
                return Err(self.stop(Cause::Cancelled));
            }
            let line = loop {
                match read_bounded_line(reader, line_buf) {
                    Ok(Some(line)) => break line,
                    Ok(None) => break 'rows,
                    Err(LineError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                        if (self.stopped)() {
                            return Err(self.stop(Cause::Cancelled));
                        }
                        self.hand_over(BatchQueue::pause)?;
                        if self.rows.as_ref().is_some_and(|r| !r.is_empty()) {
                            return Ok(true);
                        }
                        // Nothing is on its way. Show what is ready while the input pauses.
                        if self.service.is_none() && self.sink.is_writer() {
                            self.sink.flush()?;
                        }
                    }
                    Err(_) if (self.stopped)() => return Err(self.stop(Cause::Cancelled)),
                    Err(err) => {
                        self.abandon_input()?;
                        let cause = match err {
                            LineError::Io(err) => Cause::Read(err),
                            LineError::Text(fault) => Cause::Invalid(fault.in_row(*next_row + 1)),
                        };
                        return Err(self.stop(cause));
                    }
                }
            };
            if (self.stopped)() {
                return Err(self.stop(Cause::Cancelled));
            }
            if line.trim().is_empty() {
                line_buf.clear();
                pending_blank.get_or_insert(*next_row + 1);
                continue;
            }
            if let Some(blank_row) = pending_blank.take() {
                self.abandon_input()?;
                return Err(self.stop(Cause::Invalid(blank_line(blank_row))));
            }
            *next_row += 1;
            self.ingest_row(line, *next_row)?;
            line_buf.clear();
            self.drain_batches(false)?;
            if *may_wait && !reader.buffer().contains(&b'\n') {
                self.hand_over_waiting()?;
            }
            if self.rows.as_ref().is_some_and(|r| !r.is_empty()) {
                return Ok(true);
            }
        }
        self.drain_batches(true)?;
        self.drain_ready_rows()?;
        self.replay()
    }

    fn replay(&mut self) -> Result<bool, Stop> {
        while let Some(paired) = &mut self.paired {
            let Some((number, line, entries)) = paired.next()? else {
                break;
            };
            if (self.stopped)() {
                return Err(self.stop(Cause::Cancelled));
            }
            let row = Row::parse(&line, number).map_err(io::Error::other)?;
            let screened = self.selection.as_ref().map(|rows| rows.filter.screen(&row));
            self.finish_row(&line, &row, screened, entries)?;
            if self.rows.as_ref().is_some_and(|rows| !rows.is_empty()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn classify_alleles(
        &mut self,
        row: &Row<'_>,
        screened: Option<&[Screened]>,
        ready: &mut Vec<AltEntry>,
    ) -> (Vec<AltSlot>, Vec<(usize, String)>) {
        let skip = self
            .service
            .is_some()
            .then(|| {
                let header = &self.header;
                self.summary
                    .mitochondrial_skip(header, row.chrom, &self.assembly)
            })
            .flatten();
        let (mut slots, mut lookups) = (Vec::new(), Vec::new());
        for (place, alt) in row.alleles().enumerate() {
            let screened = screened.and_then(|screened| screened.get(place).copied());
            let alt = alt.to_owned();
            let held_back = match (&self.selection, screened) {
                (Some(selection), Some(screened)) => selection.holds_back(screened),
                _ => None,
            };
            let lookup = match held_back {
                Some(lookup) => lookup,
                None if self.service.is_none() => Lookup::Skip(LOOKUP_OFF),
                None => row.lookup(&alt, skip),
            };
            slots.push(match lookup {
                Lookup::Send(wire) => {
                    lookups.push((place, wire));
                    AltSlot::Pending { alt }
                }
                Lookup::Skip(reason) => {
                    self.summary.skip(reason);
                    let entry = AltEntry {
                        alt,
                        outcome: Outcome::NotLookedUp { reason },
                        partners: None,
                        warnings: None,
                        shown: None,
                        lines: Vec::new(),
                    };
                    // No request can be outstanding when the whole pass is local.
                    if self.service.is_none() {
                        ready.push(entry);
                        continue;
                    }
                    AltSlot::Ready(Box::new(entry))
                }
            });
        }
        (slots, lookups)
    }

    fn ingest_row(&mut self, line: &str, row_number: usize) -> Result<(), Stop> {
        let row = match Row::parse(line, row_number) {
            Ok(row) => row,
            Err(message) => {
                self.abandon_input()?;
                return Err(self.stop(Cause::Invalid(message)));
            }
        };
        let screened = self.selection.as_ref().map(|rows| rows.filter.screen(&row));
        self.summary.read(screened.as_deref());
        if self.summary.counts_people() {
            self.summary.see_people(row.with_sample(self.sample));
        }
        if let (Some(selection), Some(screened)) = (&self.selection, &screened)
            && !screened
                .iter()
                .any(|allele| selection.considers(allele.outlook))
        {
            // Nothing a lookup could say would keep the row.
            self.summary.leave_out(selection, screened);
            let done = self.finished_rows();
            (self.progress)(Event::Tick(done, self.summary.refused()));
            return self.hand_over_waiting();
        }
        let mut entries = Vec::new();
        let (slots, lookups) = self.classify_alleles(&row, screened.as_deref(), &mut entries);
        if lookups.is_empty() && self.pending_rows.is_empty() {
            if !slots.is_empty() {
                entries = collect_ready_entries(slots);
            }
            self.finish_row(line, &row, screened, entries)?;
            let flush_every = self
                .service
                .as_ref()
                .map_or(ROW_BUFFER_FLOOR, |service| service.client.batch_size());
            if self.sink.is_writer()
                && (self.rows_emitted == 1 || self.rows_emitted.is_multiple_of(flush_every))
            {
                self.sink.flush()?;
            }
            let done = self.finished_rows();
            (self.progress)(Event::Tick(done, self.summary.refused()));
            return Ok(());
        }

        self.pending_bytes += line.len();
        self.rows_queued += 1;
        let place = self.rows_queued;
        self.pending_rows.push_back(PendingRow {
            place,
            number: row_number,
            line: line.to_owned(),
            screened,
            alts: slots,
            unresolved: lookups.len(),
        });

        if lookups.is_empty() {
            return self.hand_over_waiting();
        }
        for (alt_idx, wire) in lookups {
            let Some(service) = &mut self.service else {
                break;
            };
            service.queue.add(wire);
            self.batch_targets.push_back((place, alt_idx));
            self.drain_batches(false)?;
        }
        Ok(())
    }

    /// Whether the queue has no room for another row.
    fn is_full(&self, service: &Service) -> bool {
        // At the row or byte cap prefer freeing the oldest rows. The queue only
        // sends a partial chunk if no outstanding request can free space.
        self.pending_rows.len() >= service.client.batch_window().max(ROW_BUFFER_FLOOR)
            || self.pending_bytes >= BYTE_BUFFER_CAP
            || !service.queue.has_capacity()
    }

    /// Take answers until there is room to read on, or until the last one.
    fn drain_batches(&mut self, all: bool) -> Result<(), Stop> {
        if all && let Some(service) = &mut self.service {
            service.queue.finish();
        }
        while !self.batch_targets.is_empty()
            && (all
                || self
                    .service
                    .as_ref()
                    .is_some_and(|service| self.is_full(service)))
        {
            self.take_answer()?;
        }
        Ok(())
    }

    /// Rows that wait for a fuller request may have waited long enough, and answers may have come.
    /// A pipe can be slow, and so can a long run of rows that need no lookup.
    fn hand_over_waiting(&mut self) -> Result<(), Stop> {
        self.hand_over(BatchQueue::check_time)
    }

    fn hand_over(&mut self, is_ready: fn(&mut BatchQueue<Reply>) -> bool) -> Result<(), Stop> {
        while self
            .service
            .as_mut()
            .is_some_and(|service| is_ready(&mut service.queue))
        {
            self.take_answer()?;
        }
        Ok(())
    }

    /// A strict iterator must deliver every preceding row. The command stops sending
    /// on bad input and reports where the unfinished batch began.
    fn abandon_input(&mut self) -> Result<(), Stop> {
        if self.rows.is_none()
            && let Some(service) = &mut self.service
        {
            let answered = self.batch_targets.len() - service.queue.abandon();
            self.batch_targets.truncate(answered);
        }
        self.drain_batches(true)
    }

    fn take_answer(&mut self) -> Result<(), Stop> {
        let (done, refused) = (self.finished_rows(), self.summary.refused());
        let Some(service) = &mut self.service else {
            return Ok(());
        };

        let reply = service.queue.pop(|| {
            (self.progress)(Event::Tick(done, refused));
        });
        if (self.stopped)() {
            return Err(self.stop(Cause::Cancelled));
        }
        let reply = match (reply, &self.selection) {
            (Some(Ok(mut items)), Some(rows)) if rows.filter.before_gene() => {
                let mut passed = Vec::new();
                let mut variants = Vec::new();
                let first = self.pending_rows.front().map_or(0, |r| r.place);
                for ((place, alt), item) in self.batch_targets.iter().zip(&mut items) {
                    let (input, reply) = match &*item {
                        BatchItem::Ok { result } => (&result.result.input, Some(&result.result)),
                        BatchItem::Error { input, .. } => (input, None),
                    };
                    let Some(row) = self.pending_rows.get(place.saturating_sub(first)) else {
                        continue;
                    };
                    let row = Row::parse(&row.line, row.number).map_err(io::Error::other)?;
                    if rows.filter.decide(&row, *alt, reply) != Answer::No {
                        variants.push(input.clone());
                        passed.push(item);
                    }
                }
                if variants.is_empty() {
                    Some(Ok(items))
                } else {
                    Some(
                        match ask(&self.question, &self.assembly, &service.client, &variants) {
                            Ok(answers) => {
                                for (item, answer) in passed.into_iter().zip(answers) {
                                    *item = answer
                                }
                                Ok(items)
                            }
                            Err(error) => Err(error),
                        },
                    )
                }
            }
            (reply, _) => reply,
        };
        let outcomes = match reply {
            Some(Ok(items)) => items,
            Some(Err(failure)) => {
                let missing_frequencies = no_frequencies(
                    &failure,
                    &service.client,
                    &self.question.asked,
                    &self.assembly,
                )
                .map(|builds| (self.assembly.clone(), builds));
                return Err(self.stop(Cause::Lookup {
                    failure,
                    missing_frequencies,
                }));
            }
            None => return Err(io::Error::other("a row has no answer").into()),
        };
        for item in outcomes {
            if let Some((place, alt_idx)) = self.batch_targets.pop_front() {
                self.apply_outcome(place, alt_idx, item);
            }
            // Write each row at once, so its answer needn't wait for the rest of the reply.
            self.drain_ready_rows()?;
        }
        if self.sink.is_writer() {
            self.sink.flush()?;
        }
        let done = self.finished_rows();
        (self.progress)(Event::Batch(done, self.summary.refused()));
        Ok(())
    }

    fn apply_outcome(&mut self, place: usize, alt_idx: usize, item: BatchItem<Reply>) {
        let (outcome, shown) = match item {
            BatchItem::Ok { result: reply } => {
                let result = Box::new(reply.result);
                (Outcome::Ok { result }, reply.shown.map(Box::new))
            }
            BatchItem::Error { input, error, more } => {
                (Outcome::Error { input, error, more }, None)
            }
        };
        self.summary.looked_up(&outcome);
        if self.out_format == Format::Vcf
            && let Some(reply) = outcome.reply().filter(|reply| reply.clinvar.is_some())
            && let Some(release) = reply.releases.get("clinvar")
        {
            self.summary.see_clinvar(release);
        }
        let Some(first) = self.pending_rows.front().map(|row| row.place) else {
            return;
        };
        let Some(offset) = place.checked_sub(first) else {
            return;
        };
        let Some(row) = self.pending_rows.get_mut(offset) else {
            return;
        };
        if let Some(slot) = row.alts.get_mut(alt_idx) {
            let alt = match slot {
                AltSlot::Pending { alt } => std::mem::take(alt),
                AltSlot::Ready(entry) => std::mem::take(&mut entry.alt),
            };
            *slot = AltSlot::Ready(Box::new(AltEntry {
                alt,
                outcome,
                warnings: None,
                shown,
                partners: None,
                lines: Vec::new(),
            }));
            row.unresolved = row.unresolved.saturating_sub(1);
        }
    }

    fn drain_ready_rows(&mut self) -> io::Result<()> {
        while self
            .pending_rows
            .front()
            .is_some_and(|row| row.unresolved == 0)
        {
            let Some(row) = self.pending_rows.pop_front() else {
                break;
            };
            self.pending_bytes = self.pending_bytes.saturating_sub(row.line.len());
            let entries = collect_ready_entries(row.alts);
            let columns = Row::parse(&row.line, row.number).map_err(io::Error::other)?;
            self.finish_row(&row.line, &columns, row.screened, entries)?;
        }
        Ok(())
    }

    /// Every lookup for the row is done. Write it, unless the filter leaves it out.
    fn finish_row(
        &mut self,
        line: &str,
        row: &Row<'_>,
        screened: Option<Vec<Screened>>,
        mut entries: Vec<AltEntry>,
    ) -> io::Result<()> {
        if self.paired.as_ref().is_none_or(|p| !p.reading()) {
            self.summary
                .compare_row(entries.iter().map(|entry| &entry.outcome));
        }
        let mut answers = None;
        if let (Some(selection), Some(mut screened)) = (&mut self.selection, screened) {
            for reply in entries.iter().filter_map(|entry| entry.outcome.reply()) {
                selection.sought.see(reply);
            }
            let mut replies: Vec<_> = entries.iter().map(|entry| entry.outcome.reply()).collect();
            let mut found = selection.answers(row, &mut screened, &replies);
            if let Some(trio) = selection.filter.pairs {
                if self.paired.is_none() {
                    self.paired = Some(Box::new(Paired::new()?));
                }
                if let Some(paired) = &mut self.paired {
                    if !paired.reading() {
                        paired.collect(
                            trio.child_place(self.sample),
                            row,
                            &found,
                            &screened,
                            &entries,
                            &self.question,
                        );
                        return paired.write(row.number, line, entries);
                    }
                    paired.resolve(&mut found, &mut entries, self.out_format == Format::Ndjson);
                    replies = entries.iter().map(|entry| entry.outcome.reply()).collect();
                }
            }
            selection.count_unsaid(row, &found, &replies, &mut self.summary);
            let outcomes = entries.iter().map(|entry| &entry.outcome);
            if !self.summary.keeps(selection, &screened, &found, outcomes) {
                if let Some(near) = selection.near_miss(row, &replies) {
                    self.summary.near_miss(near);
                }
                if let Some(found) = selection.other_record(row, &replies) {
                    self.summary.in_other_record(found);
                }
                return Ok(());
            }
            let alleles = row.with_sample(selection.filter.sample());
            self.summary.family_kept(selection, alleles, &found);
            answers = Some(found);
        }
        self.write_decided(row, answers, entries)
    }

    fn write_decided(
        &mut self,
        row: &Row<'_>,
        answers: Option<Vec<Answer>>,
        mut entries: Vec<AltEntry>,
    ) -> io::Result<()> {
        let marks = self.table.as_ref().is_some_and(Table::marks_lines);
        let selection = self.selection.as_ref().filter(|_| marks);
        let sample = selection.and_then(|rows| rows.filter.sample());
        for (place, (entry, allele)) in entries.iter_mut().zip(row.with_sample(sample)).enumerate()
        {
            let Outcome::Ok { result } = &mut entry.outcome else {
                continue;
            };
            let had_names = result.names.as_ref().is_some_and(|names| !names.is_empty());
            let shown = entry.shown.take();
            if shown.is_none() {
                self.question.cut_transcripts(result);
            }
            let answer = answers.as_ref().and_then(|found| found.get(place));
            if let (Some(rows), Some(answer)) = (selection, answer) {
                let shows = shown.as_deref().unwrap_or(result);
                entry.lines = rows.line_answers(&allele, *answer, result, had_names, shows);
            }
            if let Some(shown) = shown {
                *result = shown;
            }
        }
        let keys = self.sort_keys(row, answers.as_deref(), &entries);
        for entry in &mut entries {
            if let Outcome::Ok { result } = &mut entry.outcome {
                self.question.cut_fields(result);
                if self.out_format == Format::Ndjson {
                    entry.warnings = Some(result.allele_warnings());
                }
            }
        }
        if let Some(rows) = &mut self.rows {
            rows.push_back(VcfRow {
                row: row.number,
                chrom: row.chrom.into(),
                pos: row.pos,
                id: row.id.into(),
                ref_allele: row.ref_allele.into(),
                matched: answers
                    .as_deref()
                    .map(|a| matched(&entries, a).map(str::to_owned).collect()),
                alts: entries,
            });
            return Ok(());
        }
        self.emit_row(row, answers.as_deref(), &entries)?;
        match (&mut self.sink, keys) {
            (OutputSink::Sorted(sorter, _), Some(keys)) => sorter.end_row(keys),
            _ => Ok(()),
        }
    }

    /// The place of each line that the row writes, when the output is sorted.
    fn sort_keys(
        &self,
        row: &Row<'_>,
        answers: Option<&[Answer]>,
        entries: &[AltEntry],
    ) -> Option<Vec<SortKey>> {
        let OutputSink::Sorted(sorter, _) = &self.sink else {
            return None;
        };
        let order = sorter.order();
        let key = |place, entry: &AltEntry, transcript| {
            let reply = entry.outcome.reply();
            order.key(row, place, sorter.sample(), reply, transcript)
        };
        let answer = |place| answers.and_then(|answers: &[Answer]| answers.get(place).copied());
        let alleles = entries.iter().enumerate();
        if self.out_format == Format::Ndjson {
            // The alleles that the filter kept, or the ones it couldn't decide if it kept none.
            let kept = answers.map(|answers| Answer::any(answers.iter().copied()));
            let places = alleles
                .filter(|(place, _)| answer(*place) == kept)
                .map(|(place, entry)| key(place, entry, None));
            let first = places.min_by(|one, other| order.compare(one, other));
            return Some(first.into_iter().collect());
        }
        let shows_names = wants_path(&self.question.fields, "names");
        let lines = row.with_sample(sorter.sample()).zip(alleles);
        let shown = lines.filter(|(_, (place, _))| self.is_listed(answer(*place)));
        let keys = shown
            .flat_map(|(allele, (_, entry))| {
                order.line_keys(&allele, entry.outcome.reply(), shows_names)
            })
            .collect();
        Some(keys)
    }

    fn emit_row(
        &mut self,
        row: &Row<'_>,
        answers: Option<&[Answer]>,
        entries: &[AltEntry],
    ) -> io::Result<()> {
        if self.sink.is_writer() {
            (self.progress)(Event::Writing);
        }
        self.ensure_header_written()?;
        match self.out_format {
            Format::Ndjson => {
                let matched = answers.map(|a| matched(entries, a).collect());
                let record = NdjsonRow {
                    row: row.number,
                    chrom: row.chrom,
                    pos: row.pos,
                    id: row.id,
                    ref_allele: row.ref_allele,
                    matched,
                    alts: entries,
                };
                let mut line = serde_json::to_vec(&record).map_err(io::Error::other)?;
                line.push(b'\n');
                self.sink.write_all(&line)?;
            }
            Format::Vcf => {
                let outcomes: Vec<_> = entries.iter().map(|entry| &entry.outcome).collect();
                self.scratch.clear();
                let line = &mut self.scratch;
                self.annotated
                    .line(&self.header, row, answers, &outcomes, line);
                if self.header_written || matches!(self.sink, OutputSink::Sorted(..)) {
                    self.sink.write_all(line.as_bytes())?;
                } else {
                    self.held.extend_from_slice(line.as_bytes());
                }
            }
            Format::Tsv | Format::Xlsx => self.write_table_lines(row, answers, entries)?,
        }
        self.rows_emitted += 1;
        Ok(())
    }

    /// Whether a table has lines for an allele with this answer.
    fn is_listed(&self, answer: Option<Answer>) -> bool {
        let selection = self.selection.as_ref().zip(answer);
        selection.is_none_or(|(rows, answer)| rows.lets_through(answer.into()))
    }

    /// The lines of each allele that matches, and of the unknown ones if they were asked for.
    fn write_table_lines(
        &mut self,
        row: &Row<'_>,
        answers: Option<&[Answer]>,
        entries: &[AltEntry],
    ) -> io::Result<()> {
        let Some(table) = &self.table else {
            return Ok(());
        };
        let wants_notes = table.has_notes() || table.is_usual();
        let (mut notes, mut is_new) = (Vec::new(), false);
        if wants_notes && NoteField::may_be_in(row.info) {
            is_new = self.header.see_notes(row.info);
            notes = self.header.notes().read(row.info, entries.len());
        }
        let mut left_out = 0;
        for (place, entry) in entries.iter().enumerate() {
            let answer = answers.and_then(|answers| answers.get(place).copied());
            if !self.is_listed(answer) {
                continue;
            }
            let note = notes.get(place).map_or("", String::as_str);
            let outcome = Some(&entry.outcome);
            let lines = table.lines(row, place, answer, &entry.lines, outcome, note);
            if table.hides_warnings()
                && let Some(reply) = entry.outcome.reply()
            {
                let warnings = reply.allele_warnings();
                if !warnings.is_empty() {
                    if self.hidden_warnings.0 == 0 {
                        self.hidden_warnings.1 = format!("{} — {warnings}", reply.input);
                    }
                    self.hidden_warnings.0 += lines.len();
                }
            }
            for cells in table.to_save(lines, outcome) {
                self.sink.write_cells(&cells, &mut self.book, table)?;
            }
            self.summary.lines_written(&entry.lines);
            left_out += usize::from(!table.has_notes() && !note.is_empty());
        }
        if is_new || left_out > 0 {
            self.summary.leave_out_notes(row.number, left_out, is_new);
        }
        Ok(())
    }

    fn finish(mut self, refuse_omissions: bool) -> Result<Summary, Stop> {
        if matches!(self.sink, OutputSink::Sorted(..)) {
            self.write_header()?;
            self.header_written = true;
        }
        if let OutputSink::Sorted(sorter, out) = self.sink {
            self.sink = *out;
            (self.progress)(Event::Sorting);
            let sink = &mut self.sink;
            let (done, total) = sorter.finish(&*self.stopped, |line| {
                sink.write_line(line, &mut self.book, self.table.as_ref())
            })?;
            if done < total {
                sink.flush()?;
                let written = if sink.is_writer() { done } else { 0 };
                return Err(Stop::Sorting { written, total });
            }
        }
        (self.progress)(Event::Finishing);
        self.let_go()?;
        if let Some(book) = self.book.take() {
            self.sink.write_all(&book.finish()?)?;
        }
        self.summary.compare_builds(&self.header);
        if (self.stopped)() {
            return Err(self.stop(Cause::Cancelled));
        }
        if refuse_omissions && let Some(lost) = self.summary.notes_left_out() {
            let declaration = self.header.notes().header_line();
            return Err(Stop::Rows {
                cause: Cause::Invalid(format!(
                    "The table would lose a note. Vcf::save keeps it. Declare {declaration} in the header or include hgvs_my_note in hgvs vcf --columns."
                )),
                restart: self.restart(),
                first_unfinished: if self.restart().is_some() {
                    1
                } else {
                    lost.first_row
                },
                refused: self.summary.refused(),
                faults: self.summary.faults(),
                destination: self.sink.destination(),
            });
        }
        self.sink.commit()?;
        if let Some(rows) = &self.selection {
            self.summary.not_found(&rows.sought);
        }

        if let Some(table) = &self.table {
            self.summary
                .leave_out_warnings(self.hidden_warnings, table.header());
        }
        Ok(self.summary)
    }

    fn stop(&mut self, cause: Cause) -> Stop {
        (self.progress)(Event::Finishing);
        self.leave_what_is_done();
        Stop::Rows {
            cause,
            restart: self.restart(),
            first_unfinished: self.finished_rows() + 1,
            refused: self.summary.refused(),
            faults: self.summary.faults(),
            destination: self.sink.destination(),
        }
    }

    /// A run that stops leaves its rows on the supplied writer.
    fn leave_what_is_done(&mut self) {
        if self.sink.is_writer() {
            let written = if self.held.is_empty() {
                Ok(())
            } else {
                self.let_go()
            };
            let _ = written.and_then(|()| self.sink.flush());
        }
    }
}

fn collect_ready_entries(slots: Vec<AltSlot>) -> Vec<AltEntry> {
    slots
        .into_iter()
        .filter_map(|slot| match slot {
            AltSlot::Ready(entry) => Some(*entry),
            AltSlot::Pending { .. } => None,
        })
        .collect()
}

fn matched<'a>(entries: &'a [AltEntry], answers: &'a [Answer]) -> impl Iterator<Item = &'a str> {
    entries
        .iter()
        .zip(answers)
        .filter(|(_, answer)| **answer == Answer::Yes)
        .map(|(entry, _)| entry.alt.as_str())
}

struct Lines {
    reader: BufReader<Box<dyn Read>>,
    buf: Vec<u8>,
    next_row: usize,
    pending_blank: Option<usize>,
    may_wait: bool,
}

/// One row of a VCF, including every alternate allele in its original order.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct VcfRow {
    /// Data row, starting at one.
    pub row: usize,
    /// Chromosome.
    pub chrom: String,
    /// Position on the chromosome.
    pub pos: u64,
    /// Original ID.
    pub id: String,
    /// Reference bases.
    #[serde(rename = "ref")]
    pub ref_allele: String,
    /// Alternate alleles that met the filter, if one was supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<Vec<String>>,
    /// Each alternate allele and its outcome.
    pub alts: Vec<AltEntry>,
}

/// A single pass over a file or pipe. No requests are made without [with_client](Self::with_client).
#[derive(Debug)]
pub struct VcfStream {
    input: Input,
    path: Option<PathBuf>,
    filter: Option<String>,
    assembly: Option<String>,
    client: Option<Arc<Client>>,
    cancel: Cancel,
}

impl VcfStream {
    /// Read a plain, gzip or block gzip VCF.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, VcfError> {
        Self::open_with_cancel(path, Cancel::new())
    }

    /// Attach a token before reading the file prefix or header.
    pub fn open_with_cancel(path: impl AsRef<Path>, cancel: Cancel) -> Result<Self, VcfError> {
        cancel.check()?;
        #[cfg(windows)]
        super::disk_path(path.as_ref())?;
        let path = path.as_ref().canonicalize()?;
        let stream = Self::source(&path, None, true, &|| cancel.stopped());
        cancel.check()?;
        Ok(stream?.with_cancel(cancel))
    }

    /// Read from a pipe, standard input or another byte source.
    /// A blocked producer can finish its current read after the iterator is dropped.
    pub fn read(reader: impl Read + Send + 'static) -> Result<Self, VcfError> {
        Self::read_with_cancel(reader, Cancel::new())
    }

    /// Open a pipe with cancellation active even before the first byte arrives.
    pub fn read_with_cancel(
        reader: impl Read + Send + 'static,
        cancel: Cancel,
    ) -> Result<Self, VcfError> {
        cancel.check()?;
        let input = Input::read(interruptible(reader, || false)?, true, &|| cancel.stopped());
        cancel.check()?;
        Ok(Self::new(input?, None).with_cancel(cancel))
    }

    #[doc(hidden)]
    pub fn source(
        path: &Path,
        pipe: Option<Box<dyn Read>>,
        keep_header: bool,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Self, InputError> {
        match pipe {
            Some(raw) => Ok(Self::new(Input::read(raw, keep_header, stopped)?, None)),
            None => Ok(Self::new(
                Input::open(path, keep_header, stopped)?,
                Some(path.into()),
            )),
        }
    }

    #[doc(hidden)]
    pub fn header_mut(&mut self) -> &mut Header {
        &mut self.input.header
    }

    #[doc(hidden)]
    pub fn cast(
        &self,
        reads: Reads<'_>,
        chosen: Option<&str>,
        assembly: Option<&str>,
        roles: &Roles,
        ped: Option<&Path>,
    ) -> Result<Cast, String> {
        let header = &self.input.header;
        let text = ped.map(super::files::read_ped).transpose()?;
        let ped = text
            .as_deref()
            .map(crate::vcf::Ped::parse)
            .transpose()
            .map_err(|e| e.to_string())?;
        let people = People::find(header, ped.as_ref(), roles).map_err(|e| e.to_string())?;
        Cast::new(header, &people, reads, chosen, assembly).map_err(|e| e.message())
    }

    #[doc(hidden)]
    pub fn process(
        self,
        run: Options,
        cast: Option<&Cast>,
        sink: OutputSink<'_>,
        stopped: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(Event),
    ) -> Result<Summary, Stop> {
        let sink = if run.out_format == Format::Xlsx {
            sink.stage()?
        } else {
            sink
        };
        let (mut runner, mut lines) =
            run.runner(self, cast, sink, Box::new(stopped), Box::new(progress));
        runner.advance(&mut lines)?;
        runner.finish(false)
    }

    fn new(input: Input, path: Option<PathBuf>) -> Self {
        Self {
            input,
            path,
            filter: None,
            assembly: None,
            client: None,
            cancel: Cancel::new(),
        }
    }

    /// Look up the alleles' coordinates using this client.
    pub fn with_client(mut self, client: &Client) -> Self {
        self.client = Some(Arc::new(client.clone()));
        self
    }
    /// Supply the genome build when the header doesn't name it.
    pub fn assembly(mut self, build: &str) -> Self {
        self.assembly = Some(build.into());
        self
    }
    /// Keep rows with a matching allele.
    pub fn filter(mut self, line: &str) -> Self {
        self.filter = Some(line.into());
        self
    }
    /// Attach a cancellation token before iterating or saving.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.cancel = cancel;
        self
    }

    fn prepare(&mut self, format: Format) -> Result<(Options, Cast), VcfError> {
        self.cancel.check()?;
        let header = &self.input.header;
        let filter = self
            .filter
            .as_deref()
            .map(read_filter)
            .transpose()
            .map_err(|e| VcfError::new("invalid_filter", e.message))?;
        if self.client.is_none()
            && filter
                .as_ref()
                .is_some_and(|f| crate::vcf::lookup_field(|c| f.names(&|x| x == c)).is_some())
        {
            return Err(VcfError::offline());
        }
        let named = self.assembly.as_deref();
        let assembly = if self.client.is_some() || named.is_some() {
            Ask::file_build(header, named)?
        } else {
            String::new()
        };
        let reads = Reads {
            filter: filter.as_ref(),
            order: None,
            columns: None,
        };
        let cast = self
            .cast(reads, None, named, &Roles::default(), None)
            .map_err(|e| VcfError::new("usage", e))?;
        let client = self.client.as_ref().map(|c| self.cancel.client(c));
        let run = Options {
            assembly,
            transcripts: Transcripts::Canonical,
            fields: client
                .as_ref()
                .map(|c| c.defaults.named_fields())
                .unwrap_or_default(),
            out_format: format,
            filter,
            order: None,
            columns: None,
            keep_unknown: false,
            left_out_by_share: false,
            may_wait: self.path.as_ref().is_none_or(|p| !p.is_file()),
        };
        self.client = client;
        Ok((run, cast))
    }

    /// Atomically write a table (.tsv or .xlsx) or VCF (.vcf, .vcf.gz or .vcf.bgz).
    /// Returns the counts and warnings for this run. A table that would omit a note
    /// because its field is undeclared fails before replacing the destination.
    pub fn save(mut self, path: impl AsRef<Path>) -> Result<Summary, VcfError> {
        let path = path.as_ref();
        check_path(self.path.as_deref(), path)?;
        let format = match save_format(path)? {
            SaveFormat::Tsv => Format::Tsv,
            SaveFormat::Xlsx => Format::Xlsx,
            SaveFormat::Vcf => Format::Vcf,
        };
        let (run, cast) = self.prepare(format)?;
        let token = self.cancel.clone();
        let (mut runner, mut lines) = run.runner(
            self,
            Some(&cast),
            file(path)?,
            Box::new(|| token.stopped()),
            Box::new(|_| {}),
        );
        runner.advance(&mut lines)?;
        Ok(runner.finish(true)?)
    }
}

impl IntoIterator for VcfStream {
    type Item = Result<VcfRow, VcfError>;
    type IntoIter = Box<dyn Iterator<Item = Self::Item>>;

    fn into_iter(mut self) -> Self::IntoIter {
        let (run, cast) = match self.prepare(Format::Ndjson) {
            Ok(ready) => ready,
            Err(error) => return Box::new(std::iter::once(Err(error))),
        };
        let token = self.cancel.clone();
        let sink = OutputSink::Writer(io::BufWriter::new(Box::new(io::sink())));
        let (mut runner, mut lines) = run.runner(
            self,
            Some(&cast),
            sink,
            Box::new(move || token.stopped()),
            Box::new(|_| {}),
        );
        runner.rows = Some(VecDeque::new());
        let mut done = false;
        let mut error = None;
        Box::new(std::iter::from_fn(move || {
            loop {
                if (runner.stopped)() && (!done || !runner.rows.as_ref()?.is_empty()) {
                    done = true;
                    error = None;
                    if runner.restart().is_some() {
                        runner.rows.as_mut()?.clear();
                        return Some(Err(runner.stop(Cause::Cancelled).into()));
                    }
                    let first = runner
                        .rows
                        .as_ref()?
                        .front()
                        .map_or_else(|| runner.finished_rows() + 1, |row| row.row);
                    runner.rows.as_mut()?.clear();
                    return Some(Err(VcfError::cancelled().before(first)));
                }
                if let Some(row) = runner.rows.as_mut()?.pop_front() {
                    return Some(Ok(row));
                }
                if done {
                    return error.take().map(Err);
                }
                match runner.advance(&mut lines) {
                    Ok(more) => done = !more,
                    Err(stop) => {
                        error = Some(stop.into());
                        done = true;
                    }
                }
            }
        }))
    }
}

impl From<InputError> for VcfError {
    fn from(error: InputError) -> Self {
        match error {
            InputError::Open(e) | InputError::Prefix(e) | InputError::Header(e) => e.into(),
            InputError::Directory => Self::new("usage", "Expected a VCF file, found a directory."),
            InputError::Invalid(msg) => Self::new("invalid_vcf", msg),
            InputError::Cancelled => Self::cancelled(),
        }
    }
}
impl From<Stop> for VcfError {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Write(e) => e.into(),
            Stop::Workbook(message) => Self::new("xlsx", message),
            Stop::Sorting { .. } => Self::cancelled(),
            Stop::Rows {
                cause,
                first_unfinished,
                restart,
                ..
            } => {
                let error = match cause {
                    Cause::Read(e) => Self::from(e),
                    Cause::Invalid(msg) => Self::new("invalid_vcf", msg),
                    Cause::Lookup { failure, .. } => Self::new(failure.code(), failure.message()),
                    Cause::Cancelled => Self::cancelled(),
                };
                let error = match restart {
                    Some(message) => error.explain(message),
                    None => error,
                };
                error.before(first_unfinished)
            }
        }
    }
}
